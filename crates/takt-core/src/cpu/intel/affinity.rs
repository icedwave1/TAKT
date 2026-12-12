//! Intel interrupt/offload affinity policy.
//!
//! * hybrid parts: device IRQs go to P-cores only — E-cores are slow at
//!   interrupt handling and Windows already parks background work there;
//! * Xeon / multi-LLC parts: one target per LLC first, then a second round, so
//!   no single L3 slice takes all MSI traffic (important on NUMA systems);
//! * physical core 0 stays free for the game/render thread.

use crate::cpu::common::interleave;
use crate::cpu::CpuTopology;

use super::IntelProfile;

/// Ordered list of primary-thread masks, best offload target first.
pub fn offload_masks(profile: &IntelProfile, topo: &CpuTopology) -> Vec<u64> {
    let core0 = topo.primary_masks().first().copied();

    // Candidate cores: P-cores on hybrid, everything otherwise.
    let mut candidates: Vec<u64> = if profile.is_hybrid && !profile.p_masks.is_empty() {
        profile.p_masks.clone()
    } else {
        topo.primary_masks()
    };
    if candidates.is_empty() {
        candidates = topo.primary_masks();
    }
    if let Some(first) = core0 {
        candidates.retain(|mask| *mask != first);
    }
    if candidates.is_empty() {
        candidates = topo.primary_masks();
    }

    // Group the candidates by L3/LLC instance and interleave so the first N
    // targets cover N different cache domains (Xeon with several LLCs, hybrid
    // parts with separate P/E clusters).
    let groups: Vec<Vec<u64>> = topo
        .masks_by_l3()
        .into_iter()
        .map(|group| {
            group
                .into_iter()
                .filter(|mask| candidates.contains(mask))
                .collect::<Vec<u64>>()
        })
        .filter(|group| !group.is_empty())
        .collect();

    let masks = if groups.len() > 1 {
        interleave(&groups)
    } else {
        candidates
    };
    if masks.is_empty() {
        topo.primary_masks()
    } else {
        masks
    }
}

/// Explanation appended to the module-2 apply log.
pub fn note_ru(profile: &IntelProfile) -> &'static str {
    if profile.is_hybrid {
        "гибрид Intel: IRQ только на P-ядра, E-ядра не отвлекаются от фоновых задач"
    } else if profile.is_xeon {
        "Xeon: по одному IRQ-таргету на LLC/NUMA-домен, ядро 0 свободно"
    } else if profile.llc_count > 1 {
        "несколько LLC: IRQ разведены по кэш-доменам, ядро 0 свободно"
    } else {
        "раскладка по физическим ядрам, ядро 0 свободно"
    }
}

/// One-line scheduling verdict for the UI.
pub fn scheduling_verdict_ru(profile: &IntelProfile) -> &'static str {
    if profile.is_hybrid {
        "Windows 11 + Thread Director сами решают P/E; ручной affinity играм вредит, Game Mode не трогаем"
    } else if profile.is_xeon {
        "Xeon: LLC/NUMA-aware IRQ-маски, CPPC-подобного предпочтения ядер нет"
    } else {
        "однородные ядра: планировщик Windows распределяет потоки корректно"
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::{CacheGroup, CoreSlot, CpuTopology};

    fn hybrid_topo() -> CpuTopology {
        let mut cores = Vec::new();
        let mut bit = 0u64;
        for _ in 0..4 {
            let primary = 1u64 << bit;
            cores.push(CoreSlot {
                full_mask: primary | (primary << 1),
                primary_mask: primary,
                efficiency_class: 0,
                l3_index: 0,
                l2_index: 0,
                l2_shared: false,
            });
            bit += 2;
        }
        for _ in 0..4 {
            let primary = 1u64 << bit;
            cores.push(CoreSlot {
                full_mask: primary,
                primary_mask: primary,
                efficiency_class: 1,
                l3_index: 1,
                l2_index: 1,
                l2_shared: true,
            });
            bit += 1;
        }
        CpuTopology {
            logical_cores: bit as usize,
            cores,
            l2: Vec::new(),
            l3: vec![
                CacheGroup {
                    level: 3,
                    size_kb: 12 * 1024,
                    mask: 0x00FF,
                },
                CacheGroup {
                    level: 3,
                    size_kb: 4 * 1024,
                    mask: 0x0F00,
                },
            ],
            numa_nodes: 1,
            measured: true,
        }
    }

    fn profile(p_masks: Vec<u64>, hybrid: bool) -> IntelProfile {
        IntelProfile {
            class_ru: "test".into(),
            segment: super::super::IntelSegment::CoreI5,
            family_name: "Alder Lake".into(),
            generation: Some(12),
            is_hybrid: hybrid,
            p_cores: p_masks.len(),
            e_cores: 0,
            p_masks,
            e_masks: vec![],
            llc_count: 2,
            numa_nodes: 1,
            is_xeon: false,
            is_hedt: false,
            has_tsx: false,
            has_avx512: false,
            cpuid: Default::default(),
        }
    }

    #[test]
    fn hybrid_targets_only_p_cores_and_skips_core_zero() {
        let t = hybrid_topo();
        let p_masks = vec![0b1, 0b100, 0b1_0000, 0b100_0000];
        let masks = offload_masks(&profile(p_masks, true), &t);
        assert!(!masks.contains(&1), "core 0 must stay free: {masks:?}");
        assert!(
            masks.iter().all(|m| m & 0x0F00 == 0),
            "E-cores used: {masks:?}"
        );
    }
}
