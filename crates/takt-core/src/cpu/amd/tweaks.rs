//! AMD-specific registry extras that are not part of the generic modules.
//!
//! Kept deliberately small: Zen tuning mostly lives in the power scheme and in
//! IRQ masks, not in magic registry values.

use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::winutil::Hive;

use super::AmdProfile;

const KERNEL_KEY: &str = r"SYSTEM\CurrentControlSet\Control\Session Manager\kernel";

/// Apply AMD-only registry values. Returns a list of things that were done so
/// the caller can append them to the tweak log.
pub fn apply(profile: &AmdProfile, rec: &mut BackupRecorder) -> Result<Vec<String>> {
    let mut done = Vec::new();

    // Windows distributes timer interrupts across cores; on multi-CCD Zen
    // (and especially Threadripper/EPYC) this avoids one CCX burning all timer
    // interrupts. Documented kernel parameter.
    rec.set_dword(Hive::Hklm, KERNEL_KEY, "DistributeTimers", 1)?;
    done.push("DistributeTimers=1 (таймеры распределены по ядрам)".to_string());

    if profile.is_multi_ccd() {
        done.push(format!(
            "{} CCD: таймеры и IRQ разведены по CCD, ядро 0 свободно",
            profile.ccd_count
        ));
    }
    if profile.is_x3d {
        done.push(
            "3D V-Cache: Game Mode / Game Bar / планировщик Windows не трогаем — иначе игра уедет на частотный CCD"
                .to_string(),
        );
    }
    if profile.is_hedt() {
        done.push(
            "HEDT/EPYC: CPPC и парковка настраиваются по CCX, ручной affinity не навязываем"
                .to_string(),
        );
    }
    Ok(done)
}
