//! Intel power policy: Speed Shift EPP, Turbo boost mode, core parking.
//!
//! `PERFBOOSTMODE` is the Windows power setting that maps to Intel Turbo Boost
//! behaviour (0 = disabled, 1 = enabled, 2 = aggressive, 3/4 = efficient
//! variants). It is Intel-only: AMD firmware ignores it, which is why the AMD
//! back end has its own policy instead of sharing this code.

use crate::backup::BackupRecorder;
use crate::cpu::common::{
    activate, fold_states, record_and_set, remember_scheme, state_of, unhide,
};
use crate::error::Result;
use crate::types::TweakState;

use super::IntelProfile;

const SUB_PROCESSOR: &str = "SUB_PROCESSOR";
const SUB_PCIEXPRESS: &str = "SUB_PCIEXPRESS";

/// Boost mode value written for this SKU.
pub fn boost_mode(profile: &IntelProfile) -> u32 {
    if profile.is_xeon {
        // Servers: keep Turbo "enabled" instead of "aggressive" — aggressive
        // pins the package at its highest turbo bin and ruins efficiency.
        1
    } else if profile.is_hybrid {
        // Hybrid consumer parts: aggressive gives Windows the widest
        // frequency window for P-cores while E-cores stay in their own range.
        2
    } else {
        2
    }
}

/// Apply the Intel power policy inside the active scheme.
pub fn apply(profile: &IntelProfile, rec: &mut BackupRecorder) -> Result<String> {
    let boost = boost_mode(profile);
    if rec.dry_run {
        return Ok(format!(
            "[dry-run] Intel {}: PERFBOOSTMODE={boost}, PERFEPP=0, CPMINCORES=100, ASPM=off",
            profile.segment.label_ru()
        ));
    }

    remember_scheme(rec);

    // PERFBOOSTMODE is hidden by default; unhide before recording/writing.
    unhide(SUB_PROCESSOR, "PERFBOOSTMODE");
    record_and_set(
        rec,
        SUB_PROCESSOR,
        "PERFBOOSTMODE",
        "Режим буста Intel (Turbo)",
        &boost.to_string(),
    )?;

    let settings: [(&str, &str, &str); 3] = [
        (
            "PERFEPP",
            "0",
            "EPP (Speed Shift, 0 = макс. производительность)",
        ),
        ("CPMINCORES", "100", "Парковка ядер (мин. ядра)"),
        ("PROCTHROTTLEMIN", "100", "Минимальное состояние CPU"),
    ];
    for (setting, value, note) in settings {
        record_and_set(rec, SUB_PROCESSOR, setting, note, value)?;
    }

    // PCIe ASPM off — adds latency to GPU traffic on both desktop and server.
    let _ = record_and_set(rec, SUB_PCIEXPRESS, "ASPM", "PCIe ASPM", "0");

    if profile.is_hybrid {
        // Windows already routes latency-sensitive work to P-cores; what the
        // power scheme can still do is ask for the lowest latency hint.
        let _ = record_and_set(
            rec,
            SUB_PROCESSOR,
            "LATENCYHINTPERF",
            "Latency hint (performance)",
            "100",
        );
    }

    activate(rec)?;

    let hybrid_note = if profile.is_hybrid {
        format!(
            " · P/E: {}P+{}E, парковка P-ядер отключена",
            profile.p_cores, profile.e_cores
        )
    } else if profile.is_xeon {
        " · Xeon: буст Enabled, LLC-домены не паркуются".to_string()
    } else {
        String::new()
    };
    Ok(format!(
        "Intel {}: PERFBOOSTMODE={boost} ({}), EPP=0, парковка 0%, ASPM off{}",
        profile.segment.label_ru(),
        boost_label(boost),
        hybrid_note
    ))
}

fn boost_label(value: u32) -> &'static str {
    match value {
        0 => "выключен",
        1 => "включён",
        2 => "агрессивный",
        3 => "эффективный",
        4 => "эффективный агрессивный",
        _ => "неизвестно",
    }
}

/// Inspect the values written by [`apply`].
pub fn state(profile: &IntelProfile) -> TweakState {
    let mut states = vec![
        state_of(SUB_PROCESSOR, "PERFBOOSTMODE", boost_mode(profile)),
        state_of(SUB_PROCESSOR, "PERFEPP", 0),
        state_of(SUB_PROCESSOR, "CPMINCORES", 100),
        state_of(SUB_PROCESSOR, "PROCTHROTTLEMIN", 100),
        state_of(SUB_PCIEXPRESS, "ASPM", 0),
    ];
    if profile.is_hybrid {
        states.push(state_of(SUB_PROCESSOR, "LATENCYHINTPERF", 100));
    }
    fold_states(&states)
}
