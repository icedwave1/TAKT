//! Vendor-neutral CPU topology collection.
//!
//! Everything in this file is measured, not guessed: the logical processor
//! layout comes from `GetLogicalProcessorInformationEx` (cores, SMT siblings,
//! efficiency classes, L2/L3 sharing) and `GetNumaHighestNodeNumber`.
//! Vendor-specific interpretation of these numbers lives in [`super::amd`]
//! and [`super::intel`].

use std::mem::size_of;
use std::ptr::null_mut;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::SystemInformation::{
    GetLogicalProcessorInformationEx, RelationCache, RelationProcessorCore,
    LOGICAL_PROCESSOR_RELATIONSHIP, SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX,
};
use windows_sys::Win32::System::Threading::GetNumaHighestNodeNumber;

/// A cache level shared by one or more physical cores.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CacheGroup {
    /// Cache level (2 or 3 only).
    pub level: u8,
    /// Size of one cache instance in KiB.
    pub size_kb: u32,
    /// Union of all logical processors that share this cache instance.
    pub mask: u64,
}

/// One physical core as reported by the kernel.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CoreSlot {
    /// All logical threads of this core (SMT siblings), group 0.
    pub full_mask: u64,
    /// The primary (lowest) thread of this core — used for affinity masks.
    pub primary_mask: u64,
    /// Intel hybrid hint: on hybrid parts the "performance" and "efficiency"
    /// cores report different classes. Every core of a homogeneous CPU has
    /// the same value.
    pub efficiency_class: u8,
    /// Index into [`CpuTopology::l3`] for the cache this core belongs to.
    pub l3_index: usize,
    /// Index into [`CpuTopology::l2`].
    pub l2_index: usize,
    /// `true` when the L2 slice is shared with other physical cores
    /// (a reliable E-core cluster marker on Intel hybrid parts).
    pub l2_shared: bool,
}

/// Raw CPU layout shared by the vendor-specific modules.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct CpuTopology {
    pub logical_cores: usize,
    pub cores: Vec<CoreSlot>,
    pub l2: Vec<CacheGroup>,
    pub l3: Vec<CacheGroup>,
    /// Number of NUMA nodes reported by the kernel (1 on consumer CPUs).
    pub numa_nodes: u32,
    /// `true` when the kernel walk succeeded; `false` means a flat fallback
    /// layout had to be synthesised.
    pub measured: bool,
}

impl CpuTopology {
    /// Query the live system. Never fails: falls back to
    /// `available_parallelism()` with one thread per "core".
    pub fn detect() -> Self {
        let mut topo = Self::measure();
        if topo.cores.is_empty() {
            topo = Self::fallback();
        }
        topo
    }

    /// Flat one-thread-per-core layout used when the API walk fails.
    pub fn fallback() -> Self {
        let logical = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(4)
            .min(64);
        let cores: Vec<CoreSlot> = (0..logical)
            .map(|i| CoreSlot {
                full_mask: 1u64 << i,
                primary_mask: 1u64 << i,
                efficiency_class: 0,
                l3_index: 0,
                l2_index: i,
                l2_shared: false,
            })
            .collect();
        let all_mask = if logical >= 64 {
            u64::MAX
        } else {
            (1u64 << logical) - 1
        };
        let l2 = cores
            .iter()
            .map(|c| CacheGroup {
                level: 2,
                size_kb: 0,
                mask: c.full_mask,
            })
            .collect();
        Self {
            logical_cores: logical,
            cores,
            l2,
            l3: vec![CacheGroup {
                level: 3,
                size_kb: 0,
                mask: all_mask,
            }],
            numa_nodes: 1,
            measured: false,
        }
    }

    fn measure() -> Self {
        let mut topo = Self::default();
        let (l2, mut l3) = enumerate_caches();
        topo.l2 = l2;

        if l3.is_empty() && !topo.l2.is_empty() {
            // Some VMs / older kernels do not expose L3; treat the union of
            // all L2 slices as one last-level cache.
            let union = topo.l2.iter().fold(0u64, |acc, c| acc | c.mask);
            l3.push(CacheGroup {
                level: 3,
                size_kb: 0,
                mask: union,
            });
        }
        if l3.is_empty() {
            l3.push(CacheGroup {
                level: 3,
                size_kb: 0,
                mask: 0,
            });
        }
        topo.l3 = l3;

        for (full_mask, efficiency_class) in enumerate_cores() {
            if full_mask == 0 {
                continue;
            }
            let primary_mask = 1u64 << full_mask.trailing_zeros();
            let l3_index = topo
                .l3
                .iter()
                .position(|c| c.mask & primary_mask != 0)
                .unwrap_or(0);
            let l2_index = topo
                .l2
                .iter()
                .position(|c| c.mask & primary_mask != 0)
                .unwrap_or(0);
            let l2_shared = topo
                .l2
                .get(l2_index)
                .map(|c| c.mask.count_ones() > 1)
                .unwrap_or(false);
            topo.logical_cores += full_mask.count_ones() as usize;
            topo.cores.push(CoreSlot {
                full_mask,
                primary_mask,
                efficiency_class,
                l3_index,
                l2_index,
                l2_shared,
            });
        }

        if !topo.cores.is_empty() {
            topo.measured = true;
            topo.numa_nodes = detect_numa_nodes();
        }
        topo
    }

    /// Physical core count (SMT siblings are folded into one slot).
    pub fn physical_cores(&self) -> usize {
        self.cores.len()
    }

    /// Primary-thread masks for every physical core, in kernel order.
    pub fn primary_masks(&self) -> Vec<u64> {
        self.cores.iter().map(|c| c.primary_mask).collect()
    }

    /// Primary-thread masks grouped by their L3/CCX/CCD/LLC instance.
    pub fn masks_by_l3(&self) -> Vec<Vec<u64>> {
        let mut groups: Vec<Vec<u64>> = vec![Vec::new(); self.l3.len().max(1)];
        for core in &self.cores {
            let idx = core.l3_index.min(groups.len() - 1);
            groups[idx].push(core.primary_mask);
        }
        groups.retain(|g| !g.is_empty());
        if groups.is_empty() {
            groups.push(self.primary_masks());
        }
        groups
    }

    /// Core slots that have more than one logical thread (SMT). Used to tell
    /// P-cores from E-cores when the efficiency class is ambiguous.
    pub fn smt_primary_masks(&self) -> Vec<u64> {
        self.cores
            .iter()
            .filter(|c| c.full_mask.count_ones() > 1)
            .map(|c| c.primary_mask)
            .collect()
    }

    /// Distinct efficiency classes, sorted ascending.
    pub fn efficiency_classes(&self) -> Vec<u8> {
        let mut classes: Vec<u8> = self.cores.iter().map(|c| c.efficiency_class).collect();
        classes.sort_unstable();
        classes.dedup();
        classes
    }

    /// One representative primary thread per L3 instance — the least noisy
    /// place for device interrupts on multi-CCD / multi-LLC CPUs.
    pub fn one_thread_per_l3(&self) -> Vec<u64> {
        self.masks_by_l3()
            .into_iter()
            .map(|g| g[0])
            .collect::<Vec<_>>()
    }

    /// Sum of the L3 size in MiB (0 when unknown).
    pub fn l3_total_mb(&self) -> u32 {
        self.l3.iter().map(|c| c.size_kb).sum::<u32>() / 1024
    }
}

/// Open a typed view over the `GetLogicalProcessorInformationEx` buffer and
/// call `visit` for every record with its size and relationship.
fn walk<F: FnMut(LOGICAL_PROCESSOR_RELATIONSHIP, &SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX)>(
    relationship: LOGICAL_PROCESSOR_RELATIONSHIP,
    mut visit: F,
) {
    unsafe {
        let mut len: u32 = 0;
        GetLogicalProcessorInformationEx(relationship, null_mut(), &mut len);
        if len == 0 {
            return;
        }
        // Allocate as Vec<u64> to guarantee 8-byte alignment for
        // SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX.
        let words = (len as usize).div_ceil(size_of::<u64>());
        let mut buf = vec![0u64; words];
        if GetLogicalProcessorInformationEx(
            relationship,
            buf.as_mut_ptr()
                .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>(),
            &mut len,
        ) == 0
        {
            return;
        }

        let base = buf.as_ptr().cast::<u8>();
        let total = (len as usize).min(buf.len() * size_of::<u64>());
        // Minimum header is Relationship (4 bytes) + Size (4 bytes).
        const MIN_HEADER: usize = 8;
        let mut offset = 0usize;
        while offset + MIN_HEADER <= total {
            let info = &*(base
                .add(offset)
                .cast::<SYSTEM_LOGICAL_PROCESSOR_INFORMATION_EX>());
            let rec_size = info.Size as usize;
            if rec_size < MIN_HEADER || offset + rec_size > total {
                break;
            }
            visit(info.Relationship, info);
            offset += rec_size;
        }
    }
}

fn enumerate_cores() -> Vec<(u64, u8)> {
    let mut result = Vec::new();
    walk(RelationProcessorCore, |_, info| {
        let proc_rel = unsafe { &info.Anonymous.Processor };
        if proc_rel.GroupCount > 0 && proc_rel.GroupMask[0].Group == 0 {
            result.push((proc_rel.GroupMask[0].Mask as u64, proc_rel.EfficiencyClass));
        }
    });
    result
}

fn enumerate_caches() -> (Vec<CacheGroup>, Vec<CacheGroup>) {
    let mut l2 = Vec::new();
    let mut l3 = Vec::new();
    walk(RelationCache, |_, info| {
        let cache = unsafe { &info.Anonymous.Cache };
        let gm = unsafe { cache.Anonymous.GroupMask };
        if gm.Group != 0 {
            return;
        }
        let group = CacheGroup {
            level: cache.Level,
            size_kb: cache.CacheSize / 1024,
            mask: gm.Mask as u64,
        };
        match cache.Level {
            2 => l2.push(group),
            3 => l3.push(group),
            _ => {}
        }
    });
    (l2, l3)
}

fn detect_numa_nodes() -> u32 {
    unsafe {
        let mut highest: u32 = 0;
        if GetNumaHighestNodeNumber(&mut highest) != 0 {
            highest.saturating_add(1)
        } else {
            1
        }
    }
}
