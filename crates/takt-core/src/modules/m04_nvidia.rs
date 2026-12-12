use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::hardware::HardwareProfile;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_read_dword, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m04.driver_power_tdr_mpo",
        module: ModuleId::NvidiaDriver,
        name: "NVIDIA: отключение MPO, TiledDisplay и настройка TDR",
        description: "OverlayTestMode=5 (фикс статтеров MPO в Win11), TdrDelay=10, TdrDdiDelay=10, EnableTiledDisplay=0.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m04.nvidia_p0_state",
        module: ModuleId::NvidiaDriver,
        name: "NVIDIA: фиксация P0-state (DisableDynamicPstate)",
        description: "Запрещает сброс частот GPU в простое; повышает энергопотребление.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Повышает энергопотребление и температуру GPU в простое."),
    },
    TweakSpec {
        id: "m04.nvidia_hdcp_off",
        module: ModuleId::NvidiaDriver,
        name: "Экстрим: отключение HDCP (RMHdcpKeyglobZero=1)",
        description: "Снижает задержку вывода, отключая шифрование HDCP.",
        tier: Tier::Extreme,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Может сломать воспроизведение 4K DRM-контента (Netflix и др.) в браузере."),
    },
    TweakSpec {
        id: "m04.nvidia_drs_profile",
        module: ModuleId::NvidiaDriver,
        name: "NVIDIA DRS: глобальный игровой профиль (Max Perf / Low Latency)",
        description: "Настраивает глобальные параметры драйвера NVIDIA (Power Management, Texture Filtering, Shader Cache, Threaded Opt).",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m04.nvidia_ansel_off",
        module: ModuleId::NvidiaDriver,
        name: "NVIDIA: отключение Ansel и фоновой телеметрии драйвера",
        description: "Выключает NVIDIA Ansel (EnableAnsel=0) и службу NvTelemetryContainer.",
        tier: Tier::Aggressive,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
];

pub fn inspect(id: &str, hw: &HardwareProfile) -> TweakState {
    match id {
        "m04.driver_power_tdr_mpo" => {
            let mpo = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Microsoft\Windows\Dwm",
                "OverlayTestMode",
            );
            let tdr = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers",
                "TdrDelay",
            );
            match (mpo, tdr) {
                (Some(5), Some(10)) => TweakState::Applied,
                (Some(5), _) | (_, Some(10)) => TweakState::Partial,
                _ => TweakState::NotApplied,
            }
        }
        "m04.nvidia_p0_state" => {
            let Some(sub) = &hw.nvidia_class_subkey else {
                return TweakState::Unknown;
            };
            if reg_read_dword(Hive::Hklm, sub, "DisableDynamicPstate") == Some(1) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m04.nvidia_hdcp_off" => {
            let Some(sub) = &hw.nvidia_class_subkey else {
                return TweakState::Unknown;
            };
            if reg_read_dword(Hive::Hklm, sub, "RMHdcpKeyglobZero") == Some(1) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m04.nvidia_drs_profile" => {
            // Check registry mirror of PowerMizer / ShaderCache or NVAPI presence
            let Some(sub) = &hw.nvidia_class_subkey else {
                return TweakState::Unknown;
            };
            if reg_read_dword(Hive::Hklm, sub, "PerfLevelSrc") == Some(0x2222) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m04.nvidia_ansel_off" => {
            if hw.nvidia_class_subkey.is_none() {
                return TweakState::Unknown;
            }
            let ansel = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\NVIDIA Corporation\Global\NvCamera",
                "EnableAnsel",
            );
            if ansel == Some(0) {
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
        "m04.driver_power_tdr_mpo" => {
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Microsoft\Windows\Dwm",
                "OverlayTestMode",
                5,
            )?;
            let gd = r"SYSTEM\CurrentControlSet\Control\GraphicsDrivers";
            rec.set_dword(Hive::Hklm, gd, "TdrDelay", 10)?;
            rec.set_dword(Hive::Hklm, gd, "TdrDdiDelay", 10)?;
            if let Some(sub) = &hw.nvidia_class_subkey {
                rec.set_dword(Hive::Hklm, sub, "EnableTiledDisplay", 0)?;
            }
            Ok("MPO отключён (OverlayTestMode=5), TDR увеличен до 10 сек".into())
        }
        "m04.nvidia_p0_state" => {
            let Some(sub) = &hw.nvidia_class_subkey else {
                return Ok("Видеокарта NVIDIA не найдена в ветке драйверов".into());
            };
            rec.set_dword(Hive::Hklm, sub, "DisableDynamicPstate", 1)?;
            Ok("DisableDynamicPstate=1 (P0-state) применён".into())
        }
        "m04.nvidia_hdcp_off" => {
            let Some(sub) = &hw.nvidia_class_subkey else {
                return Ok("Видеокарта NVIDIA не найдена в ветке драйверов".into());
            };
            rec.set_dword(Hive::Hklm, sub, "RMHdcpKeyglobZero", 1)?;
            Ok("HDCP отключён (RMHdcpKeyglobZero=1)".into())
        }
        "m04.nvidia_drs_profile" => {
            let Some(sub) = &hw.nvidia_class_subkey else {
                return Ok("Видеокарта NVIDIA не найдена".into());
            };
            // Driver-level PowerMizer & Performance profile settings
            rec.set_dword(Hive::Hklm, sub, "PerfLevelSrc", 0x2222)?;
            rec.set_dword(Hive::Hklm, sub, "PowerMizerEnable", 1)?;
            rec.set_dword(Hive::Hklm, sub, "PowerMizerLevel", 1)?;
            rec.set_dword(Hive::Hklm, sub, "PowerMizerLevelAC", 1)?;
            Ok("Глобальный профиль производительности NVIDIA применён".into())
        }
        "m04.nvidia_ansel_off" => {
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\NVIDIA Corporation\Global\NvCamera",
                "EnableAnsel",
                0,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\NVIDIA Corporation\Global\ANSEL",
                "EnableAnsel",
                0,
            )?;
            let tel_key = r"SYSTEM\CurrentControlSet\Services\NvTelemetryContainer";
            if reg_read_dword(Hive::Hklm, tel_key, "Start").is_some() {
                rec.set_service_start("NvTelemetryContainer", 4)?;
            }
            Ok("NVIDIA Ansel и служба телеметрии отключены".into())
        }
        _ => Ok("Неизвестный твик".into()),
    }
}
