//! AMD interrupt/offload affinity policy.
//!
//! Rules that actually matter on Zen:
//! * keep physical core 0 free for the game/render thread;
//! * spread work round-robin across CCX/CCD so no single L3 slice is hammered;
//! * on dual-CCD X3D parts send device IRQs to the *frequency* CCD, because the
//!   game runs on the V-Cache CCD and interrupts would evict its cache lines;
//! * on Threadripper/EPYC there can be many CCX and NUMA nodes — one thread per
//!   CCX is the least destructive starting point.

use crate::cpu::common::interleave;
use crate::cpu::CpuTopology;

use super::AmdProfile;

/// Ordered list of primary-thread masks, best offload target first.
pub fn offload_masks(profile: &AmdProfile, topo: &CpuTopology) -> Vec<u64> {
    let mut groups = topo.masks_by_l3();
    if groups.is_empty() {
        return topo.primary_masks();
    }

    // The OS keeps its own housekeeping on CPU 0; never hand it IRQ work.
    if let Some(core0) = topo.primary_masks().first().copied() {
        for group in &mut groups {
            group.retain(|mask| *mask != core0);
        }
        groups.retain(|group| !group.is_empty());
    }

    // Dual-CCD X3D: cache CCD first in `groups`, swap so IRQ targets start at
    // the frequency CCD.
    if profile.x3d_dual_ccd && groups.len() > 1 {
        groups.rotate_left(1);
    }

    // For Zen 1/2 the measured groups are CCX (two per CCD): interleaving them
    // already balances across CCDs.
    let masks = interleave(&groups);
    if masks.is_empty() {
        topo.primary_masks()
    } else {
        masks
    }
}

/// Explanation appended to the module-2 apply log.
pub fn note_ru(profile: &AmdProfile) -> &'static str {
    if profile.x3d_dual_ccd {
        "IRQ уведены на частотный CCD: V-Cache CCD остаётся под игровые потоки"
    } else if profile.is_x3d {
        "X3D: IRQ остаются внутри кэш-CCD, ядро 0 не используется"
    } else if profile.is_hedt() {
        "HEDT/EPYC: раскладка по одному потоку на каждый CCX, ядро 0 свободно"
    } else if profile.is_multi_ccd() {
        "раскладка по CCX обоих CCD, ядро 0 свободно"
    } else {
        "раскладка по физическим ядрам единственного CCD, ядро 0 свободно"
    }
}

/// One-line scheduling verdict for the UI.
pub fn scheduling_verdict_ru(profile: &AmdProfile) -> &'static str {
    if profile.x3d_dual_ccd || profile.is_x3d {
        "Windows + Game Mode сами выбирают CCD; Game Bar/Game Mode не отключаем"
    } else if profile.is_hedt() {
        "много CCX/NUMA: помогают IRQ-маски и CPPC, ручной affinity играм не нужен"
    } else {
        "один CCD: планировщик Windows распределяет потоки корректно"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::{CacheGroup, CoreSlot, CpuTopology};

    fn topo(l3_groups: usize, cores_per_group: usize) -> CpuTopology {
        let mut cores = Vec::new();
        let mut l3 = Vec::new();
        let mut bit = 0u64;
        for g in 0..l3_groups {
            let mut mask = 0u64;
            for _ in 0..cores_per_group {
                let primary = 1u64 << bit;
                mask |= primary;
                cores.push(CoreSlot {
                    full_mask: primary | (primary << 1),
                    primary_mask: primary,
                    efficiency_class: 0,
                    l3_index: g,
                    l2_index: 0,
                    l2_shared: false,
                });
                bit += 2;
            }
            l3.push(CacheGroup {
                level: 3,
                size_kb: 32 * 1024,
                mask,
            });
        }
        CpuTopology {
            logical_cores: cores.len() * 2,
            cores,
            l2: Vec::new(),
            l3,
            numa_nodes: 1,
            measured: true,
        }
    }

    fn profile(x3d_dual: bool, is_x3d: bool) -> AmdProfile {
        AmdProfile {
            class_ru: "test".into(),
            segment: super::super::AmdSegment::Ryzen7,
            zen: super::super::ZenGen::Zen3,
            codename: "Vermeer".into(),
            series: Some(5),
            is_x3d,
            x3d_dual_ccd: x3d_dual,
            is_threadripper: false,
            is_epyc: false,
            ccx_count: 1,
            ccd_count: 1,
            cores_by_ccx: vec![],
            preferred_masks: vec![],
            vcache_masks: vec![],
            freq_masks: vec![],
            numa_nodes: 1,
            cpuid: Default::default(),
        }
    }

    #[test]
    fn never_targets_core_zero() {
        let t = topo(1, 8);
        let masks = offload_masks(&profile(false, false), &t);
        assert!(!masks.contains(&1), "core 0 must stay free: {masks:?}");
        assert_eq!(masks.len(), 7);
    }

    #[test]
    fn dual_ccd_x3d_starts_on_frequency_ccd() {
        let t = topo(2, 8);
        let masks = offload_masks(&profile(true, true), &t);
        // First eight masks must come from the second L3 group (freq CCD).
        assert!(masks[0] & t.l3[1].mask != 0, "first target: {masks:?}");
    }
}
