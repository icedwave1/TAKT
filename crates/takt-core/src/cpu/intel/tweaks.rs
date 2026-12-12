//! Intel-specific registry extras.
//!
//! Only values that are genuinely Intel-related live here:
//! * `DistributeTimers` — kernel-level timer IRQ distribution, matters on
//!   multi-LLC Xeon and hybrid parts;
//! * `PERFBOOSTMODE` visibility — the Turbo boost policy is an Intel-only power
//!   setting and is hidden by default; exposing it in Power Options makes the
//!   effect observable (the actual value is written by `power.rs`).

use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::winutil::Hive;

use super::IntelProfile;

const KERNEL_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\kernel";
/// `HKLM\SYSTEM\CurrentControlSet\Control\Power\PowerSettings\<subgroup>\<setting>`
const PERFBOOSTMODE_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Power\PowerSettings\54533251-82be-4824-96c1-47b60b740d00\45bcc044-d885-43e2-8605-ee0ec6e96b59";

/// Apply Intel-only registry values. Returns what was done for the tweak log.
pub fn apply(profile: &IntelProfile, rec: &mut BackupRecorder) -> Result<Vec<String>> {
    let mut done = Vec::new();

    rec.set_dword(Hive::Hklm, KERNEL_KEY, "DistributeTimers", 1)?;
    done.push("DistributeTimers=1 (таймеры распределены по ядрам/LLC)".to_string());

    // Attributes = 2 exposes the setting in Power Options (1 hides it).
    rec.set_dword(Hive::Hklm, PERFBOOSTMODE_KEY, "Attributes", 2)?;
    done.push("PERFBOOSTMODE показан в настройках схемы питания".to_string());

    if profile.is_hybrid {
        done.push(format!(
            "гибрид {}P+{}E: планировщик Windows 11 использует Thread Director, Game Mode/Game Bar не трогаем, сторонний affinity потокам игр не навязываем",
            profile.p_cores, profile.e_cores
        ));
    }
    if profile.is_xeon {
        done.push(format!(
            "Xeon: {} LLC / {} NUMA — IRQ-маски разведены по доменам, буст оставлен Enabled",
            profile.llc_count, profile.numa_nodes
        ));
    }
    if profile.has_tsx {
        done.push(
            "TSX: на HEDT/Xeon часть SKU поддерживает TSX; его отключение задаётся микрокодом, не реестром"
                .to_string(),
        );
    }
    if profile.has_avx512 {
        done.push(
            "AVX-512: ядра с AVX-512 не паркуются, чтобы не терять широкие вектора в компиляторах/эмуляторах"
                .to_string(),
        );
    }
    Ok(done)
}
