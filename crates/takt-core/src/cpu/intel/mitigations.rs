//! Intel mitigation matrix.
//!
//! Intel is affected by the full speculative-execution set (Spectre, Meltdown,
//! MDS, TAA, L1TF, TSX async abort), so the "extreme" value has real meaning
//! here — unlike on Zen, where most of those bits are ignored.

use crate::cpu::MitigationMatrix;

use super::IntelProfile;

pub fn matrix(profile: &IntelProfile, extreme: bool) -> MitigationMatrix {
    if extreme {
        MitigationMatrix {
            override_value: 0x0200_0003,
            mask_value: 3,
            note_ru: if profile.is_hedt {
                "Intel HEDT/Xeon: экстрим-матрица 0x02000003 выключает программные митигации Spectre/MDS/L1TF/TSX; на части SKU микрокод всё равно перекрывает TSX"
            } else {
                "Intel: экстрим-матрица 0x02000003 выключает программные митигации Spectre/Meltdown/MDS/TAA; TSX-митигации задаёт микрокод и BIOS"
            },
        }
    } else {
        MitigationMatrix {
            override_value: 3,
            mask_value: 3,
            note_ru: "Intel: отключены программные митигации Spectre v2 (IBRS/STIBP/RSB); Meltdown/MDS/L1TF остаются на стороне микрокода",
        }
    }
}
