use std::collections::BTreeSet;
use std::path::PathBuf;

use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_read_dword, reg_read_string, run_powershell, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m13.defender_game_exclusions",
        module: ModuleId::DefenderExclusions,
        name: "Исключения Windows Defender для библиотек игр",
        description: "Находит папки Steam, Epic Games, Riot Games, Battle.net и добавляет их в Add-MpPreference -ExclusionPath.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m13.defender_realtime_off",
        module: ModuleId::DefenderExclusions,
        name: "Экстрим: отключение Real-Time Protection и SmartScreen",
        description: "Выключает фоновое сканирование Defender и SmartScreen через групповые политики.",
        tier: Tier::Extreme,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Снижает защиту от вредоносного ПО; при включённом Tamper Protection часть политик может игнорироваться."),
    },
];

pub fn discover_game_library_paths() -> Vec<PathBuf> {
    let mut paths = BTreeSet::new();

    // 1. Steam
    if let Some(steam_path) = reg_read_string(Hive::Hkcu, r"Software\Valve\Steam", "SteamPath")
        .or_else(|| {
            reg_read_string(
                Hive::Hklm,
                r"SOFTWARE\WOW6432Node\Valve\Steam",
                "InstallPath",
            )
        })
    {
        let root = PathBuf::from(steam_path.replace('/', r"\"));
        let common = root.join("steamapps").join("common");
        if common.exists() {
            paths.insert(common);
        }
        // Parse libraryfolders.vdf for additional drives
        let vdf = root.join("steamapps").join("libraryfolders.vdf");
        if let Ok(content) = std::fs::read_to_string(&vdf) {
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("\"path\"") {
                    if let Some(val) = trimmed.split('"').nth(3) {
                        let lib = PathBuf::from(val.replace(r"\\", r"\"))
                            .join("steamapps")
                            .join("common");
                        if lib.exists() {
                            paths.insert(lib);
                        }
                    }
                }
            }
        }
    }

    // 2. Common launcher default / registry paths
    let candidates = [
        r"C:\Program Files\Epic Games",
        r"C:\Program Files (x86)\Epic Games",
        r"C:\Riot Games",
        r"D:\Riot Games",
        r"C:\Program Files (x86)\Battle.net",
        r"C:\Games",
        r"D:\Games",
    ];
    for c in candidates {
        let p = PathBuf::from(c);
        if p.exists() {
            paths.insert(p);
        }
    }

    paths.into_iter().collect()
}

pub fn inspect(id: &str) -> TweakState {
    if id == "m13.defender_realtime_off" {
        let rt = reg_read_dword(
            Hive::Hklm,
            r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection",
            "DisableRealtimeMonitoring",
        );
        let ss = reg_read_dword(
            Hive::Hklm,
            r"SOFTWARE\Policies\Microsoft\Windows\System",
            "EnableSmartScreen",
        );
        return match (rt, ss) {
            (Some(1), Some(0)) => TweakState::Applied,
            (Some(1), _) | (_, Some(0)) => TweakState::Partial,
            _ => TweakState::NotApplied,
        };
    }
    if id != "m13.defender_game_exclusions" {
        return TweakState::Unknown;
    }
    let libs = discover_game_library_paths();
    if libs.is_empty() {
        return TweakState::Unknown;
    }
    let existing = current_exclusions();
    if existing.is_empty() {
        return TweakState::NotApplied;
    }
    let covered = libs
        .iter()
        .filter(|path| {
            let needle = normalize(&path.to_string_lossy());
            existing.iter().any(|ex| {
                let ex = normalize(ex);
                needle == ex || needle.starts_with(&format!("{ex}\\"))
            })
        })
        .count();
    if covered == libs.len() {
        TweakState::Applied
    } else if covered > 0 {
        TweakState::Partial
    } else {
        TweakState::NotApplied
    }
}

fn normalize(path: &str) -> String {
    path.trim_end_matches('\\')
        .replace('/', "\\")
        .to_ascii_lowercase()
}

/// Current Defender exclusion paths, one PowerShell round-trip.
fn current_exclusions() -> Vec<String> {
    let out = match run_powershell(
        "$ErrorActionPreference='SilentlyContinue'; (Get-MpPreference).ExclusionPath",
    ) {
        Ok(out) => out,
        Err(_) => return Vec::new(),
    };
    out.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(|line| line.to_string())
        .collect()
}

pub fn apply(id: &str, rec: &mut BackupRecorder) -> Result<String> {
    if id == "m13.defender_realtime_off" {
        let rtp = r"SOFTWARE\Policies\Microsoft\Windows Defender\Real-Time Protection";
        rec.set_dword(Hive::Hklm, rtp, "DisableRealtimeMonitoring", 1)?;
        rec.set_dword(Hive::Hklm, rtp, "DisableBehaviorMonitoring", 1)?;
        rec.set_dword(Hive::Hklm, rtp, "DisableOnAccessProtection", 1)?;
        rec.set_dword(Hive::Hklm, rtp, "DisableScanOnRealtimeEnable", 1)?;
        rec.set_dword(
            Hive::Hklm,
            r"SOFTWARE\Policies\Microsoft\Windows\System",
            "EnableSmartScreen",
            0,
        )?;
        return Ok("Политики отключения Defender Real-Time и SmartScreen применены".into());
    }
    if id != "m13.defender_game_exclusions" {
        return Ok("Неизвестный твик".into());
    }
    let libs = discover_game_library_paths();
    if libs.is_empty() {
        return Ok("Папки библиотек игр не обнаружены".into());
    }

    // Do not record paths that were already excluded by the user, otherwise
    // rollback would remove pre-existing user exclusions.
    let existing = if rec.dry_run {
        Vec::new()
    } else {
        current_exclusions()
    };

    let mut added = 0usize;
    let mut skipped = 0usize;
    for path in &libs {
        let p_str = path.to_string_lossy();
        let needle = normalize(&p_str);
        if existing.iter().any(|ex| normalize(ex) == needle) {
            skipped += 1;
            continue;
        }
        if rec.add_defender_exclusion(&p_str).is_ok() {
            added += 1;
        }
    }
    Ok(format!(
        "Добавлено {added} папок игр в исключения Defender (уже было: {skipped}, снимаются при откате)"
    ))
}
