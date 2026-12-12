//! AMD mitigation matrix.
//!
//! Zen is not affected by Meltdown/MDS/L1TF, so the Intel "extreme" bit matrix
//! degenerates to the Spectre v2 part. The function still returns the same
//! registry pair for consistency, but the explanation is vendor-specific.

use crate::cpu::MitigationMatrix;

use super::AmdProfile;

pub fn matrix(profile: &AmdProfile, extreme: bool) -> MitigationMatrix {
    if extreme {
        MitigationMatrix {
            override_value: 0x0200_0003,
            mask_value: 3,
            note_ru: if profile.zen >= super::ZenGen::Zen3 {
                "AMD Zen 3+: экстрим-биты MDS/L1TF игнорируются ядром, реально выключается только Spectre v2 (IBRS/STIBP/RSB); SRSO/Inception задаётся микрокодом и этими ключами не управляется"
            } else {
                "AMD Zen 1/2: из экстрим-матрицы применим только Spectre v2; Meltdown/MDS/L1TF к Zen не относятся, SRSO управляется микрокодом"
            },
        }
    } else {
        MitigationMatrix {
            override_value: 3,
            mask_value: 3,
            note_ru: "AMD: отключены программные митигации Spectre v2; Meltdown/MDS/L1TF к Zen не применимы",
        }
    }
}
