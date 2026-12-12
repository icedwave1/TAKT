use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_read_dword, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m08.etw_autologger",
        module: ModuleId::EtwAutologger,
        name: "Отключение фоновых сессий ETW / Autologger",
        description: "Выключает DiagLog, ReadyBoot, SQMLogger, Telemetry, UBPM и др., не трогая EventLog и античиты.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
];

const JUNK_AUTOLOGGERS: &[&str] = &[
    "AutoLogger-Diagtrack-Listener",
    "DiagLog",
    "ReadyBoot",
    "SQMLogger",
    "Telemetry",
    "UBPM",
    "WdiContextLog",
    "CloudExperienceHostOobe",
];

pub fn inspect(id: &str) -> TweakState {
    if id != "m08.etw_autologger" {
        return TweakState::Unknown;
    }
    let mut checked = 0usize;
    let mut disabled = 0usize;
    for session in JUNK_AUTOLOGGERS {
        let sub = format!(r"SYSTEM\CurrentControlSet\Control\WMI\Autologger\{session}");
        if let Some(start) = reg_read_dword(Hive::Hklm, &sub, "Start") {
            checked += 1;
            if start == 0 {
                disabled += 1;
            }
        }
    }
    if checked == 0 || disabled == 0 {
        TweakState::NotApplied
    } else if disabled == checked {
        TweakState::Applied
    } else {
        TweakState::Partial
    }
}

pub fn apply(id: &str, rec: &mut BackupRecorder) -> Result<String> {
    if id != "m08.etw_autologger" {
        return Ok("Неизвестный твик".into());
    }
    let mut count = 0usize;
    for session in JUNK_AUTOLOGGERS {
        let sub = format!(r"SYSTEM\CurrentControlSet\Control\WMI\Autologger\{session}");
        if reg_read_dword(Hive::Hklm, &sub, "Start").is_some() {
            rec.set_dword(Hive::Hklm, &sub, "Start", 0)?;
            count += 1;
        }
    }
    Ok(format!("Отключено {count} фоновых сессий ETW Autologger"))
}
