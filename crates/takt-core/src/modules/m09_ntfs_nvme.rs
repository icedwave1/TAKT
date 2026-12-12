use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_read_dword, run_cmd, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m09.ntfs_fsutil",
        module: ModuleId::NtfsAndNvme,
        name: "Оптимизация NTFS (disablelastaccess, disable8dot3, MFT cache, TRIM)",
        description: "Убирает лишние записи метаданных NTFS и увеличивает кэш MFT в ОЗУ.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m09.nvme_apst_off",
        module: ModuleId::NtfsAndNvme,
        name: "Отключение энергосбережения NVMe (APST Idle Timeout = 0)",
        description: "Убирает микрофризы при пробуждении NVMe SSD во время подгрузки локаций.",
        tier: Tier::Aggressive,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m09.storage_sense_index_off",
        module: ModuleId::NtfsAndNvme,
        name: "Отключение Storage Sense и фоновой индексации дисков",
        description: "Запрещает автоочистку Storage Sense и индексирование содержимого файлов через политики.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
];

pub fn inspect(id: &str) -> TweakState {
    match id {
        "m09.ntfs_fsutil" => {
            let fs = r"SYSTEM\CurrentControlSet\Control\FileSystem";
            let last_acc = reg_read_dword(Hive::Hklm, fs, "NtfsDisableLastAccessUpdate");
            let dot3 = reg_read_dword(Hive::Hklm, fs, "NtfsDisable8dot3NameCreation");
            let mem = reg_read_dword(Hive::Hklm, fs, "NtfsMemoryUsage");
            match (last_acc, dot3, mem) {
                (Some(v), Some(1), Some(2)) if v >= 1 => TweakState::Applied,
                _ => TweakState::NotApplied,
            }
        }
        "m09.storage_sense_index_off" => {
            let ss = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\StorageSense",
                "AllowStorageSenseGlobal",
            );
            let idx = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\Windows Search",
                "PreventIndexingUncachedLocations",
            );
            if ss == Some(0) && idx == Some(1) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        _ => TweakState::Unknown,
    }
}

pub fn apply(id: &str, rec: &mut BackupRecorder) -> Result<String> {
    match id {
        "m09.ntfs_fsutil" => {
            // fsutil is only a thin wrapper over these registry values. Writing
            // them through the recorder keeps rollback exact, including values
            // that did not exist before (they are deleted again).
            let fs = r"SYSTEM\CurrentControlSet\Control\FileSystem";
            rec.set_dword(Hive::Hklm, fs, "NtfsDisableLastAccessUpdate", 1)?;
            rec.set_dword(Hive::Hklm, fs, "NtfsDisable8dot3NameCreation", 1)?;
            rec.set_dword(Hive::Hklm, fs, "NtfsMemoryUsage", 2)?;
            rec.set_dword(Hive::Hklm, fs, "NtfsEncryptPagingFile", 0)?;
            rec.set_dword(Hive::Hklm, fs, "NtfsDisableDeleteNotify", 0)?;
            Ok("Параметры NTFS и TRIM применены (реестр, эквивалент fsutil)".into())
        }
        "m09.nvme_apst_off" => {
            rec.record_active_power_scheme();
            let disk = "0012ee47-9041-4b5d-9b77-535fba8b1442";
            if !rec.dry_run {
                rec.record_powercfg_restore(
                    disk,
                    "d639518a-e56d-4345-8af2-b9f32fb26109",
                    "NVMe APST: Primary NVMe Idle Timeout",
                );
                rec.record_powercfg_restore(
                    disk,
                    "fc95af4d-40e7-4b6d-835a-56d131dbc80e",
                    "NVMe APST: Power State Transition Latency",
                );
                // SUB_DISK (0012ee47-9041-4b5d-9b77-535fba8b1442)
                // Primary NVMe Idle Timeout: d639518a-e56d-4345-8af2-b9f32fb26109
                // NVMe Power State Transition Latency Tolerance: fc95af4d-40e7-4b6d-835a-56d131dbc80e
                let _ = run_cmd(
                    "powercfg",
                    &[
                        "-setacvalueindex",
                        "SCHEME_CURRENT",
                        disk,
                        "d639518a-e56d-4345-8af2-b9f32fb26109",
                        "0",
                    ],
                );
                let _ = run_cmd(
                    "powercfg",
                    &[
                        "-setacvalueindex",
                        "SCHEME_CURRENT",
                        disk,
                        "fc95af4d-40e7-4b6d-835a-56d131dbc80e",
                        "0",
                    ],
                );
                run_cmd("powercfg", &["-setactive", "SCHEME_CURRENT"])?;
            }
            Ok("Энергосбережение NVMe (APST) отключено".into())
        }
        "m09.storage_sense_index_off" => {
            rec.set_dword(
                Hive::Hklm,
                r"SOFTWARE\Policies\Microsoft\Windows\StorageSense",
                "AllowStorageSenseGlobal",
                0,
            )?;
            let ws = r"SOFTWARE\Policies\Microsoft\Windows\Windows Search";
            rec.set_dword(Hive::Hklm, ws, "PreventIndexingUncachedLocations", 1)?;
            rec.set_dword(Hive::Hklm, ws, "DisableIndexing", 1)?;
            Ok("Storage Sense и фоновая индексация дисков отключены".into())
        }
        _ => Ok("Неизвестный твик".into()),
    }
}
