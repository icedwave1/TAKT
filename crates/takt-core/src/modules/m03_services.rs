use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_enum_values, reg_read_dword, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m03.autostart_cleanup",
        module: ModuleId::AutostartAndServices,
        name: "Зачистка автозагрузки (с белым списком)",
        description: "Отключает лишние элементы Run/StartupApproved, сохраняя Vanguard, FACEIT AC, Realtek, драйверы периферии.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m03.tasks_cleanup",
        module: ModuleId::AutostartAndServices,
        name: "Отключение фоновых задач Планировщика",
        description: "Выключает задачи телеметрии Windows, Appraiser, CEIP, Maps, Feedback, NVIDIA Telemetry.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m03.services_base",
        module: ModuleId::AutostartAndServices,
        name: "Отключение фоновых служб (Базовый)",
        description: "Отключает SysMain, DiagTrack, MapsBroker, lfsvc, RemoteRegistry, WerSvc, DPS, Fax, RetailDemo, NvTelemetryContainer.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m03.services_aggressive",
        module: ModuleId::AutostartAndServices,
        name: "Отключение служб (Агрессивный: Search, Xbox, Spooler, Wpn)",
        description: "Дополнительно отключает WSearch, Spooler, PcaSvc, Xbox-службы и Push-уведомления.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Отключает индексацию поиска, печать и сервисы Xbox/MS Store."),
    },
    TweakSpec {
        id: "m03.uwp_telemetry_gpo",
        module: ModuleId::AutostartAndServices,
        name: "Запрет фоновых UWP-приложений и телеметрии (GPO)",
        description: "GlobalUserDisabled=1, LetAppsRunInBackground=2, AllowTelemetry=0.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m03.bloat_shell_off",
        module: ModuleId::AutostartAndServices,
        name: "Отключение Copilot, Widgets, Recall, Edge Background и OneDrive",
        description: "Выключает встроенный ИИ/виджеты/автосинхронизацию Windows 11 и фоновый запуск Edge через политики.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Отключает OneDrive, Copilot и виджеты панели задач."),
    },
    TweakSpec {
        id: "m03.windows_update_off",
        module: ModuleId::AutostartAndServices,
        name: "Экстрим: отключение Windows Update и P2P-доставки (DoSvc)",
        description: "Отключает службы wuauserv, UsoSvc, DoSvc и автообновления через GPO.",
        tier: Tier::Extreme,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Отключает автоматические обновления Windows и MS Store до отката."),
    },
];

const AUTOSTART_WHITELIST: &[&str] = &[
    "vgtray",
    "vanguard",
    "faceit",
    "realtek",
    "rthdvcpl",
    "soundblaster",
    "sbconnect",
    "logi",
    "lghub",
    "razer",
    "synapse",
    "steelseries",
    "corsair",
    "icue",
    "wooting",
    "securityhealth",
    "windowsdefender",
    "nvbackend",
    "nvcontainer",
    "nvidia",
    "amd",
    "radeon",
    "intel",
    "bluetooth",
    "synaptics",
    "elan",
    "steam",
    "discord",
    "telegram",
    "wireguard",
    "tailscale",
    "openvpn",
    "asus",
    "msi",
    "gigabyte",
    "nzxt",
];

const TELEMETRY_TASKS: &[&str] = &[
    r"\Microsoft\Windows\Application Experience\Microsoft Compatibility Appraiser",
    r"\Microsoft\Windows\Application Experience\ProgramDataUpdater",
    r"\Microsoft\Windows\Autochk\Proxy",
    r"\Microsoft\Windows\Customer Experience Improvement Program\Consolidator",
    r"\Microsoft\Windows\Customer Experience Improvement Program\UsbCeip",
    r"\Microsoft\Windows\DiskDiagnostic\Microsoft-Windows-DiskDiagnosticDataCollector",
    r"\Microsoft\Windows\Feedback\Siuf\DmClient",
    r"\Microsoft\Windows\Feedback\Siuf\DmClientOnScenarioDownload",
    r"\Microsoft\Windows\Maps\MapsToastTask",
    r"\Microsoft\Windows\Maps\MapsUpdateTask",
    r"\Microsoft\Windows\Power Efficiency Diagnostics\AnalyzeSystem",
    r"\Microsoft\Windows\Windows Error Reporting\QueueReporting",
    r"\NvTmRep_CrashReport1_{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}",
    r"\NvTmRep_CrashReport2_{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}",
    r"\NvTmRep_CrashReport3_{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}",
    r"\NvTmRep_CrashReport4_{B2FE1952-0186-46C3-BAEC-A80AA35AC5B8}",
];

const BASE_SERVICES: &[&str] = &[
    "SysMain",
    "DiagTrack",
    "dmwappushservice",
    "MapsBroker",
    "lfsvc",
    "RemoteRegistry",
    "WerSvc",
    "DPS",
    "WdiServiceHost",
    "WdiSystemHost",
    "TrkWks",
    "Fax",
    "RetailDemo",
    "NvTelemetryContainer",
];

const AGGRESSIVE_SERVICES: &[&str] = &[
    "WSearch",
    "Spooler",
    "PcaSvc",
    "XblAuthManager",
    "XblGameSave",
    "XboxGipSvc",
    "XboxNetApiSvc",
    "WpnService",
];

const UPDATE_SERVICES: &[&str] = &["wuauserv", "UsoSvc", "DoSvc"];

pub fn inspect(id: &str) -> TweakState {
    match id {
        "m03.services_base" => check_services_disabled(BASE_SERVICES),
        "m03.services_aggressive" => check_services_disabled(AGGRESSIVE_SERVICES),
        "m03.windows_update_off" => check_services_disabled(UPDATE_SERVICES),
        "m03.bloat_shell_off" => {
            let copilot = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot",
                "TurnOffWindowsCopilot",
            );
            let widgets = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Dsh",
                "AllowNewsAndInterests",
            );
            let edge = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Edge",
                "BackgroundModeEnabled",
            );
            let onedrive = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\OneDrive",
                "DisableFileSyncNGSC",
            );
            match (copilot, widgets, edge, onedrive) {
                (Some(1), Some(0), Some(0), Some(1)) => TweakState::Applied,
                (Some(1), _, _, _) | (_, Some(0), _, _) | (_, _, Some(0), _) => TweakState::Partial,
                _ => TweakState::NotApplied,
            }
        }
        "m03.uwp_telemetry_gpo" => {
            let bg = reg_read_dword(
                Hive::Hkcu,
                r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
                "GlobalUserDisabled",
            );
            let pol = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy",
                "LetAppsRunInBackground",
            );
            let tel = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
                "AllowTelemetry",
            );
            if bg == Some(1) && pol == Some(2) && tel == Some(0) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m03.autostart_cleanup" | "m03.tasks_cleanup" => TweakState::Unknown,
        _ => TweakState::Unknown,
    }
}

fn check_services_disabled(list: &[&str]) -> TweakState {
    let mut disabled = 0usize;
    let mut checked = 0usize;
    for svc in list {
        let key = format!(r"SYSTEM\CurrentControlSet\Services\{svc}");
        if let Some(start) = reg_read_dword(Hive::Hklm, &key, "Start") {
            checked += 1;
            if start == 4 {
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
    match id {
        "m03.autostart_cleanup" => {
            let run_keys = [
                (
                    Hive::Hkcu,
                    r"Software\Microsoft\Windows\CurrentVersion\Run",
                    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
                ),
                (
                    Hive::Hklm,
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run",
                    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run",
                ),
            ];
            let disabled_bytes: [u8; 12] = [0x03, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
            let mut disabled_count = 0usize;

            for (hive, run_sub, approved_sub) in run_keys {
                for (name, _) in reg_enum_values(hive, run_sub) {
                    let lower = name.to_ascii_lowercase();
                    if AUTOSTART_WHITELIST.iter().any(|w| lower.contains(w)) {
                        continue;
                    }
                    rec.set_binary(hive, approved_sub, &name, &disabled_bytes)?;
                    disabled_count += 1;
                }
            }
            Ok(format!(
                "Отключено {disabled_count} элементов автозагрузки (белый список сохранён)"
            ))
        }
        "m03.tasks_cleanup" => {
            let mut count = 0usize;
            for task in TELEMETRY_TASKS {
                if rec.disable_task(task).is_ok() {
                    count += 1;
                }
            }
            Ok(format!("Отключено {count} фоновых задач Планировщика"))
        }
        "m03.services_base" => {
            let mut count = 0usize;
            for svc in BASE_SERVICES {
                let key = format!(r"SYSTEM\CurrentControlSet\Services\{svc}");
                if reg_read_dword(Hive::Hklm, &key, "Start").is_some() {
                    rec.set_service_start(svc, 4)?;
                    count += 1;
                }
            }
            Ok(format!(
                "Переведено в Disabled {count} базовых фоновых служб"
            ))
        }
        "m03.services_aggressive" => {
            let mut count = 0usize;
            for svc in AGGRESSIVE_SERVICES {
                let key = format!(r"SYSTEM\CurrentControlSet\Services\{svc}");
                if reg_read_dword(Hive::Hklm, &key, "Start").is_some() {
                    rec.set_service_start(svc, 4)?;
                    count += 1;
                }
            }
            Ok(format!("Переведено в Disabled {count} агрессивных служб"))
        }
        "m03.uwp_telemetry_gpo" => {
            rec.set_dword(
                Hive::Hkcu,
                r"Software\Microsoft\Windows\CurrentVersion\BackgroundAccessApplications",
                "GlobalUserDisabled",
                1,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\AppPrivacy",
                "LetAppsRunInBackground",
                2,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
                "AllowTelemetry",
                0,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\DataCollection",
                "DoNotShowFeedbackNotifications",
                1,
            )?;
            Ok("Фоновые UWP-приложения и телеметрия отключены через GPO".into())
        }
        "m03.bloat_shell_off" => {
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\WindowsCopilot",
                "TurnOffWindowsCopilot",
                1,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Dsh",
                "AllowNewsAndInterests",
                0,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\WindowsAI",
                "DisableAIDataAnalysis",
                1,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Edge",
                "StartupBoostEnabled",
                0,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Edge",
                "BackgroundModeEnabled",
                0,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\OneDrive",
                "DisableFileSyncNGSC",
                1,
            )?;
            Ok("Copilot, Widgets, Recall, Edge Background и OneDrive отключены".into())
        }
        "m03.windows_update_off" => {
            let mut count = 0usize;
            for svc in UPDATE_SERVICES {
                let key = format!(r"SYSTEM\CurrentControlSet\Services\{svc}");
                if reg_read_dword(Hive::Hklm, &key, "Start").is_some() {
                    rec.set_service_start(svc, 4)?;
                    count += 1;
                }
            }
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\WindowsUpdate\AU",
                "NoAutoUpdate",
                1,
            )?;
            Ok(format!(
                "Windows Update и Delivery Optimization отключены ({count} служб)"
            ))
        }
        _ => Ok("Неизвестный твик".into()),
    }
}
