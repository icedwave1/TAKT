//! AMD power policy: CPPC, core parking, PCIe ASPM, USB selective suspend.
//!
//! Design rule: Precision Boost / CPPC must keep working. No `IDLEDISABLE=1`
//! here — killing C-states on Zen measurably lowers boost clocks.

use crate::backup::BackupRecorder;
use crate::cpu::common::{
    activate, fold_states, record_and_set, remember_scheme, state_of, unhide,
};
use crate::error::Result;
use crate::types::TweakState;

use super::AmdProfile;

const SUB_PROCESSOR: &str = "SUB_PROCESSOR";
const SUB_PCIEXPRESS: &str = "SUB_PCIEXPRESS";
const SUB_USB: &str = "2a737441-1930-4402-8d77-b2bebba308a3";
const USB_SELECTIVE_SUSPEND: &str = "48e6b7a6-50f5-4782-a5d4-53bb8f07e226";

/// Apply the Ryzen power policy inside the active scheme.
pub fn apply(profile: &AmdProfile, rec: &mut BackupRecorder) -> Result<String> {
    if rec.dry_run {
        return Ok(format!(
            "[dry-run] AMD {}: CPMINCORES=100, PERFEPP=0, ASPM=off, USB suspend=off, CPPC{}",
            profile.zen.label_ru(),
            if profile.zen.supports_cppc() {
                "=1"
            } else {
                " не поддерживается"
            }
        ));
    }

    remember_scheme(rec);

    // Unpark every core, maximum performance preference, keep boost states.
    let base: [(&str, &str, &str); 4] = [
        ("CPMINCORES", "100", "Парковка ядер (мин. ядра)"),
        ("PERFEPP", "0", "EPP (энергопредпочтение)"),
        ("PROCTHROTTLEMIN", "100", "Минимальное состояние CPU"),
        ("IDLEDISABLE", "0", "C-states (нужны Precision Boost)"),
    ];
    for (setting, value, note) in base {
        record_and_set(rec, SUB_PROCESSOR, setting, note, value)?;
    }

    // PCIe ASPM off and USB selective suspend off: both add wake-up latency.
    let _ = record_and_set(rec, SUB_PCIEXPRESS, "ASPM", "PCIe ASPM", "0");
    let _ = record_and_set(
        rec,
        SUB_USB,
        USB_SELECTIVE_SUSPEND,
        "USB selective suspend",
        "0",
    );

    let mut extras: Vec<&str> = Vec::new();
    if profile.zen.supports_cppc() {
        unhide(SUB_PROCESSOR, "CPPC");
        if record_and_set(rec, SUB_PROCESSOR, "CPPC", "CPPC", "1").is_ok() {
            extras.push("CPPC");
        }
    }
    if profile.zen.supports_cppc_preferred() {
        unhide(SUB_PROCESSOR, "CPPCPREFERREDCORE");
        if record_and_set(
            rec,
            SUB_PROCESSOR,
            "CPPCPREFERREDCORE",
            "CPPC Preferred Cores",
            "1",
        )
        .is_ok()
        {
            extras.push("CPPC Preferred Cores");
        }
    }

    activate(rec)?;

    let ccd_note = if profile.is_hedt() {
        " · HEDT: парковка отключена на всех CCD"
    } else if profile.is_multi_ccd() {
        " · оба CCD распаркованы"
    } else {
        ""
    };
    Ok(format!(
        "AMD {}: парковка 0%, EPP=0, ASPM off, USB suspend off{}, CPPC{}{}",
        profile.zen.label_ru(),
        if profile.is_x3d {
            ", Game Mode не трогаем"
        } else {
            ""
        },
        if extras.is_empty() {
            " н/д".to_string()
        } else {
            format!(": {}", extras.join(", "))
        },
        ccd_note
    ))
}

/// Inspect the values written by [`apply`].
pub fn state(profile: &AmdProfile) -> TweakState {
    let mut states = vec![
        state_of(SUB_PROCESSOR, "CPMINCORES", 100),
        state_of(SUB_PROCESSOR, "PERFEPP", 0),
        state_of(SUB_PROCESSOR, "PROCTHROTTLEMIN", 100),
        state_of(SUB_PCIEXPRESS, "ASPM", 0),
    ];
    if profile.zen.supports_cppc() {
        states.push(state_of(SUB_PROCESSOR, "CPPC", 1));
    }
    if profile.zen.supports_cppc_preferred() {
        states.push(state_of(SUB_PROCESSOR, "CPPCPREFERREDCORE", 1));
    }
    fold_states(&states)
}
