use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::hardware::HardwareProfile;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_read_dword, run_cmd, run_powershell, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m05.memory_management",
        module: ModuleId::MemoryAndPower,
        name: "Управление памятью ядра (DisablePagingExecutive, LargeSystemCache=0)",
        description: "Держит ядро и драйверы в ОЗУ, отключает раздувание кэша ФС и сбрасывает IoPageLockLimit.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m05.disable_mmagent",
        module: ModuleId::MemoryAndPower,
        name: "Отключение Memory Compression и Page Combining",
        description: "Снижает фоновую нагрузку на CPU при наличии >= 16 ГБ ОЗУ.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Рекомендуется только при 16 ГБ ОЗУ и выше."),
    },
    TweakSpec {
        id: "m05.ryzen_power_plan",
        module: ModuleId::MemoryAndPower,
        name: "AMD Ryzen: схема питания (CPPC, парковка 0%, ASPM Off, USB Suspend Off)",
        description: "Отключает парковку ядер, PCIe ASPM и USB Selective Suspend, включает CPPC и CPPC Preferred Cores, сохраняя Precision Boost. Только для AMD.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m05.intel_power_plan",
        module: ModuleId::MemoryAndPower,
        name: "Intel Core / Xeon / Ultra: схема питания (Turbo Boost, Speed Shift EPP, парковка 0%)",
        description: "Выставляет PERFBOOSTMODE (Turbo Boost) по классу CPU, EPP=0, отключает парковку ядер и PCIe ASPM; на гибридах добавляет latency hint для P-ядер. Только для Intel.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m05.cpu_idle_disable",
        module: ModuleId::MemoryAndPower,
        name: "Экстрим: отключение простоя CPU (IDLEDISABLE = 1)",
        description: "Полностью отключает C-states простоя процессора для минимальной задержки.",
        tier: Tier::Extreme,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: Some("Сильно повышает нагрев и потребление CPU в простое; может мешать Precision Boost."),
    },
    TweakSpec {
        id: "m05.power_throttling_off",
        module: ModuleId::MemoryAndPower,
        name: "Отключение Power Throttling в Windows 11",
        description: "PowerThrottlingOff=1 — запрещает ОС душить частоты фоновых и игровых потоков.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m05.gamedvr_hags",
        module: ModuleId::MemoryAndPower,
        name: "Game Mode ON, отключение GameDVR / FSO и включение HAGS",
        description: "Включает Game Mode и HAGS (HwSchMode=2), отключает запись GameDVR (безопасно для Ryzen X3D).",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m05.hibernation_fastboot_off",
        module: ModuleId::MemoryAndPower,
        name: "Отключение гибернации и Fast Startup",
        description: "powercfg -h off и HiberbootEnabled=0 — чистый старт ядра после перезагрузки и освобождение места на SSD.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m05.power_hidden_tuning",
        module: ModuleId::MemoryAndPower,
        name: "Скрытый тюнинг схемы питания (EPP=0, мин. частота 100%, быстрый буст)",
        description: "Выставляет PROCTHROTTLEMIN=100, PERFEPP=0, PERFINCTHRESHOLD=10, PERFDECTHRESHOLD=5 в активной схеме питания.",
        tier: Tier::Aggressive,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: Some("Увеличивает потребление и температуру CPU в лёгких задачах."),
    },
];

pub fn inspect(id: &str, hw: &HardwareProfile) -> TweakState {
    match id {
        "m05.ryzen_power_plan" | "m05.intel_power_plan" => {
            if id == "m05.ryzen_power_plan" && !hw.is_amd {
                return TweakState::Unknown;
            }
            if id == "m05.intel_power_plan" && !hw.is_intel {
                return TweakState::Unknown;
            }
            hw.cpu.power_policy_state()
        }
        "m05.memory_management" => {
            let mm = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
            let dpe = reg_read_dword(Hive::Hklm, mm, "DisablePagingExecutive");
            let lsc = reg_read_dword(Hive::Hklm, mm, "LargeSystemCache");
            if dpe == Some(1) && lsc == Some(0) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m05.power_throttling_off" => {
            if reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Power\PowerThrottling",
                "PowerThrottlingOff",
            ) == Some(1)
            {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m05.gamedvr_hags" => {
            let dvr = reg_read_dword(Hive::Hkcu, r"System\GameConfigStore", "GameDVR_Enabled");
            let hags = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers",
                "HwSchMode",
            );
            match (dvr, hags) {
                (Some(0), Some(2)) => TweakState::Applied,
                (Some(0), _) | (_, Some(2)) => TweakState::Partial,
                _ => TweakState::NotApplied,
            }
        }
        "m05.hibernation_fastboot_off" => {
            if reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
                "HiberbootEnabled",
            ) == Some(0)
            {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        _ => TweakState::Unknown,
    }
}

pub fn apply(id: &str, hw: &HardwareProfile, rec: &mut BackupRecorder) -> Result<String> {
    match id {
        "m05.memory_management" => {
            let mm = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
            rec.set_dword(Hive::Hklm, mm, "DisablePagingExecutive", 1)?;
            rec.set_dword(Hive::Hklm, mm, "LargeSystemCache", 0)?;
            rec.set_dword(Hive::Hklm, mm, "IoPageLockLimit", 0)?;
            Ok("Параметры Memory Management применены".into())
        }
        "m05.disable_mmagent" => {
            if hw.ram_total_mb > 0 && hw.ram_total_mb < 15360 {
                return Ok(format!(
                    "Пропущено: ОЗУ {} МБ (< 16 ГБ), сжатие памяти лучше оставить",
                    hw.ram_total_mb
                ));
            }
            if !rec.dry_run {
                let prev = run_powershell(
                    "$m = Get-MMAgent -ErrorAction SilentlyContinue; \
                     if ($m) { \"$($m.MemoryCompression),$($m.PageCombining)\" }",
                )
                .unwrap_or_default();
                let mut restore_parts = Vec::new();
                let mut cols = prev.trim().split(',');
                if cols.next().is_some_and(|v| v.eq_ignore_ascii_case("true")) {
                    restore_parts
                        .push("Enable-MMAgent -MemoryCompression -ErrorAction SilentlyContinue");
                }
                if cols.next().is_some_and(|v| v.eq_ignore_ascii_case("true")) {
                    restore_parts
                        .push("Enable-MMAgent -PageCombining -ErrorAction SilentlyContinue");
                }
                if !restore_parts.is_empty() {
                    rec.record_powershell_restore(&restore_parts.join("; "), "MMAgent");
                }
                run_powershell(
                    "Disable-MMAgent -MemoryCompression -ErrorAction Stop; \
                     Disable-MMAgent -PageCombining -ErrorAction SilentlyContinue",
                )?;
            }
            Ok("Memory Compression и Page Combining отключены".into())
        }
        "m05.ryzen_power_plan" => {
            if !hw.is_amd {
                return Ok("Пропущено: схема питания Ryzen применима только к AMD".into());
            }
            hw.cpu.apply_power_policy(rec)
        }
        "m05.intel_power_plan" => {
            if !hw.is_intel {
                return Ok("Пропущено: схема питания Intel применима только к Intel".into());
            }
            hw.cpu.apply_power_policy(rec)
        }
        "m05.cpu_idle_disable" => {
            rec.record_active_power_scheme();
            if !rec.dry_run {
                rec.record_powercfg_restore("SUB_PROCESSOR", "IDLEDISABLE", "CPU idle");
                run_cmd(
                    "powercfg",
                    &[
                        "-setacvalueindex",
                        "SCHEME_CURRENT",
                        "SUB_PROCESSOR",
                        "IDLEDISABLE",
                        "1",
                    ],
                )?;
                run_cmd("powercfg", &["-setactive", "SCHEME_CURRENT"])?;
            }
            Ok("Экстрим: IDLEDISABLE=1 применён".into())
        }
        "m05.power_throttling_off" => {
            rec.set_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Power\PowerThrottling",
                "PowerThrottlingOff",
                1,
            )?;
            Ok("Power Throttling отключён".into())
        }
        "m05.gamedvr_hags" => {
            // Game Mode ON (critically important for Ryzen X3D dual-CCD scheduling!)
            rec.set_dword(
                Hive::Hkcu,
                r"Software\Microsoft\GameBar",
                "AutoGameModeEnabled",
                1,
            )?;
            rec.set_dword(
                Hive::Hkcu,
                r"Software\Microsoft\GameBar",
                "AllowAutoGameMode",
                1,
            )?;

            rec.set_dword(Hive::Hkcu, r"System\GameConfigStore", "GameDVR_Enabled", 0)?;
            rec.set_dword(
                Hive::Hkcu,
                r"System\GameConfigStore",
                "GameDVR_FSEBehaviorMode",
                2,
            )?;
            rec.set_dword(
                Hive::Hkcu,
                r"System\GameConfigStore",
                "GameDVR_HonorUserFSEBehaviorMode",
                1,
            )?;
            rec.set_dword(
                Hive::Hkcu,
                r"System\GameConfigStore",
                "GameDVR_DXGIHonorFSEWindowsCompatible",
                1,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\GameDVR",
                "AllowGameDVR",
                0,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers",
                "HwSchMode",
                2,
            )?;

            if hw.cpu.keep_game_mode() {
                Ok(
                    "GameDVR отключён, HAGS=2, Game Bar/Game Mode сохранены (защита гибридного планировщика: X3D / Intel P+E)"
                        .into(),
                )
            } else {
                Ok("Game Mode=ON, GameDVR=OFF, HAGS=2 применены".into())
            }
        }
        "m05.hibernation_fastboot_off" => {
            rec.set_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Session Manager\Power",
                "HiberbootEnabled",
                0,
            )?;
            if !rec.dry_run {
                // Only schedule re-enabling hibernation on rollback if it was
                // actually enabled before we turned it off.
                if std::path::Path::new(r"C:\hiberfil.sys").exists() {
                    rec.record_restore("powercfg", &["-h", "on"], "Гибернация");
                }
                run_cmd("powercfg", &["-h", "off"])?;
            }
            Ok("Гибернация (powercfg -h off) и Fast Startup отключены".into())
        }
        "m05.power_hidden_tuning" => {
            rec.record_active_power_scheme();
            if !rec.dry_run {
                let settings = [
                    ("PROCTHROTTLEMIN", "100", "Min processor state"),
                    ("PERFEPP", "0", "Energy Performance Preference"),
                    ("PERFINCTHRESHOLD", "10", "Perf increase threshold"),
                    ("PERFDECTHRESHOLD", "5", "Perf decrease threshold"),
                    ("LATENCYHINTPERF", "100", "Latency sensitivity perf"),
                ];
                for (setting, val, note) in settings {
                    rec.record_powercfg_restore("SUB_PROCESSOR", setting, note);
                    let _ = run_cmd(
                        "powercfg",
                        &[
                            "-setacvalueindex",
                            "SCHEME_CURRENT",
                            "SUB_PROCESSOR",
                            setting,
                            val,
                        ],
                    );
                }
                run_cmd("powercfg", &["-setactive", "SCHEME_CURRENT"])?;
            }
            Ok("Скрытые параметры схемы питания (EPP=0, мин. 100%, быстрый буст) применены".into())
        }
        _ => Ok("Неизвестный твик".into()),
    }
}
