use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::hardware::HardwareProfile;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_read_dword, reg_read_string, run_cmd, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m01.vbs_hvci_off",
        module: ModuleId::KernelAndBcd,
        name: "Отключение VBS / HVCI / Device Guard",
        description: "Выключает изоляцию ядра и гипервизор (hypervisorlaunchtype off), устраняя 10–15% потерь FPS.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Снижает защиту от атак на уровне гипервизора; отключает WSL2/Hyper-V."),
    },
    TweakSpec {
        id: "m01.cpu_mitigations_off",
        module: ModuleId::KernelAndBcd,
        name: "Отключение митигаций CPU (Spectre/Meltdown)",
        description: "Выставляет FeatureSettingsOverride=3 и Mask=3 для ускорения I/O и 1% Low FPS.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Отключает программные заплатки Spectre/Meltdown."),
    },
    TweakSpec {
        id: "m01.cpu_mitigations_extreme",
        module: ModuleId::KernelAndBcd,
        name: "Экстрим: полное отключение TSX/MDS/L1TF",
        description: "Выставляет FeatureSettingsOverride=0x02000003 для максимального I/O и кэш-производительности.",
        tier: Tier::Extreme,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Экстремальный режим: отключает все митигации спекулятивного выполнения."),
    },
    TweakSpec {
        id: "m01.bcd_timers",
        module: ModuleId::KernelAndBcd,
        name: "Таймеры ядра и BCD (удаление HPET, GlobalTimerResolution)",
        description: "disabledynamictick yes, tscsyncpolicy enhanced, удаление useplatformclock, GlobalTimerResolutionRequests=1.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m01.win32_priority",
        module: ModuleId::KernelAndBcd,
        name: "Планировщик квантов CPU (Win32PrioritySeparation = 0x26)",
        description: "Короткие переменные кванты с высоким бустом активного окна для баланса FPS и отзывчивости.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m01.mmcss_games",
        module: ModuleId::KernelAndBcd,
        name: "Приоритет MMCSS Games & NetworkThrottlingIndex",
        description: "SystemResponsiveness=0, NetworkThrottlingIndex=0xFFFFFFFF, высокий приоритет GPU/CPU/SFIO для игр.",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m01.svchost_split_ram",
        module: ModuleId::KernelAndBcd,
        name: "Объединение svchost.exe под реальный объём ОЗУ",
        description: "Выставляет SvcHostSplitThresholdInKB по объёму RAM, сокращая десятки лишних фоновых процессов svchost.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m01.prefetch_off",
        module: ModuleId::KernelAndBcd,
        name: "Отключение Prefetcher и Superfetch в ядре",
        description: "EnablePrefetcher=0, EnableSuperfetch=0 — убирает фоновые чтения на NVMe SSD.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m01.csrss_priority_high",
        module: ModuleId::KernelAndBcd,
        name: "Высокий приоритет csrss.exe (ввод и DWM)",
        description: "IFEO PerfOptions (CpuPriorityClass=3, IoPriority=3) для csrss.exe снижает задержку ввода.",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
];

pub fn inspect(id: &str, hw: &HardwareProfile) -> TweakState {
    match id {
        "m01.vbs_hvci_off" => {
            let vbs = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\DeviceGuard",
                "EnableVirtualizationBasedSecurity",
            );
            let hvci = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity",
                "Enabled",
            );
            match (vbs, hvci) {
                (Some(0), Some(0)) => TweakState::Applied,
                (Some(0), _) | (_, Some(0)) => TweakState::Partial,
                _ => TweakState::NotApplied,
            }
        }
        "m01.cpu_mitigations_off" => {
            let matrix = hw.cpu.mitigation_matrix(false);
            let ov = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management",
                "FeatureSettingsOverride",
            );
            let mask = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management",
                "FeatureSettingsOverrideMask",
            );
            if ov == Some(matrix.override_value) && mask == Some(matrix.mask_value) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m01.cpu_mitigations_extreme" => {
            let matrix = hw.cpu.mitigation_matrix(true);
            let ov = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management",
                "FeatureSettingsOverride",
            );
            if ov == Some(matrix.override_value) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m01.bcd_timers" => {
            let gtr = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Session Manager\kernel",
                "GlobalTimerResolutionRequests",
            );
            let ser = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\Session Manager\kernel",
                "SerializeTimerExpiration",
            );
            match (gtr, ser) {
                (Some(1), Some(0)) => TweakState::Applied,
                (Some(1), _) | (_, Some(0)) => TweakState::Partial,
                _ => TweakState::NotApplied,
            }
        }
        "m01.win32_priority" => {
            let val = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\PriorityControl",
                "Win32PrioritySeparation",
            );
            if val == Some(0x26) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m01.mmcss_games" => {
            let sr = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                "SystemResponsiveness",
            );
            let net = reg_read_dword(
                Hive::Hklm,
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile",
                "NetworkThrottlingIndex",
            );
            let sched = reg_read_string(
                Hive::Hklm,
                r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games",
                "Scheduling Category",
            );
            if sr == Some(0) && net == Some(0xFFFF_FFFF) && sched.as_deref() == Some("High") {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m01.svchost_split_ram" => {
            let target_kb = (hw.ram_total_mb as u32).saturating_mul(1024);
            if target_kb == 0 {
                return TweakState::Unknown;
            }
            match reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control",
                "SvcHostSplitThresholdInKB",
            ) {
                Some(v) if v >= target_kb => TweakState::Applied,
                _ => TweakState::NotApplied,
            }
        }
        "m01.prefetch_off" => {
            let pp = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters";
            let ep = reg_read_dword(Hive::Hklm, pp, "EnablePrefetcher");
            let es = reg_read_dword(Hive::Hklm, pp, "EnableSuperfetch");
            match (ep, es) {
                (Some(0), Some(0)) => TweakState::Applied,
                (Some(0), _) | (_, Some(0)) => TweakState::Partial,
                _ => TweakState::NotApplied,
            }
        }
        "m01.csrss_priority_high" => {
            let sub = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\csrss.exe\PerfOptions";
            let cpu = reg_read_dword(Hive::Hklm, sub, "CpuPriorityClass");
            let io = reg_read_dword(Hive::Hklm, sub, "IoPriority");
            if cpu == Some(3) && io == Some(3) {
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
        "m01.vbs_hvci_off" => {
            let dg = r"SYSTEM\CurrentControlSet\Control\DeviceGuard";
            rec.set_dword(Hive::Hklm, dg, "EnableVirtualizationBasedSecurity", 0)?;
            rec.set_dword(Hive::Hklm, dg, "RequirePlatformSecurityFeatures", 0)?;
            rec.set_dword(Hive::Hklm, dg, "Locked", 0)?;

            let hvci = r"SYSTEM\CurrentControlSet\Control\DeviceGuard\Scenarios\HypervisorEnforcedCodeIntegrity";
            rec.set_dword(Hive::Hklm, hvci, "Enabled", 0)?;
            rec.set_dword(Hive::Hklm, hvci, "Locked", 0)?;

            if !rec.dry_run {
                run_cmd("bcdedit", &["/set", "hypervisorlaunchtype", "off"])?;
                let _ = run_cmd("bcdedit", &["/set", "vsmlaunchtype", "off"]);
            }
            Ok("VBS/HVCI/DeviceGuard отключены (требуется перезагрузка)".into())
        }
        "m01.cpu_mitigations_off" => {
            let mm = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
            let matrix = hw.cpu.mitigation_matrix(false);
            rec.set_dword(
                Hive::Hklm,
                mm,
                "FeatureSettingsOverride",
                matrix.override_value,
            )?;
            rec.set_dword(
                Hive::Hklm,
                mm,
                "FeatureSettingsOverrideMask",
                matrix.mask_value,
            )?;
            Ok(format!(
                "Митигации отключены ({}/{}). {}",
                matrix.override_value, matrix.mask_value, matrix.note_ru
            ))
        }
        "m01.cpu_mitigations_extreme" => {
            let mm = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";
            let matrix = hw.cpu.mitigation_matrix(true);
            rec.set_dword(
                Hive::Hklm,
                mm,
                "FeatureSettingsOverride",
                matrix.override_value,
            )?;
            rec.set_dword(
                Hive::Hklm,
                mm,
                "FeatureSettingsOverrideMask",
                matrix.mask_value,
            )?;
            Ok(format!(
                "Экстрим-митигации применены ({:#010x}/{}). {}",
                matrix.override_value, matrix.mask_value, matrix.note_ru
            ))
        }
        "m01.bcd_timers" => {
            if !rec.dry_run {
                run_cmd("bcdedit", &["/set", "disabledynamictick", "yes"])?;
                run_cmd("bcdedit", &["/set", "tscsyncpolicy", "enhanced"])?;
                let _ = run_cmd("bcdedit", &["/deletevalue", "useplatformclock"]);
                run_cmd("bcdedit", &["/set", "bootmenupolicy", "legacy"])?;
                let _ = run_cmd("bcdedit", &["/set", "x2apicpolicy", "enable"]);
                let _ = run_cmd("bcdedit", &["/set", "uselegacyapicmode", "no"]);
            }
            let kernel = r"SYSTEM\CurrentControlSet\Control\Session Manager\kernel";
            rec.set_dword(Hive::Hklm, kernel, "GlobalTimerResolutionRequests", 1)?;
            rec.set_dword(Hive::Hklm, kernel, "SerializeTimerExpiration", 0)?;
            let extras = hw.cpu.apply_vendor_registry_extras(rec)?;
            let extra_text = if extras.is_empty() {
                String::new()
            } else {
                format!(" | {}", extras.join("; "))
            };
            Ok(format!(
                "BCD таймеры и GlobalTimerResolutionRequests настроены{extra_text}"
            ))
        }
        "m01.win32_priority" => {
            rec.set_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control\PriorityControl",
                "Win32PrioritySeparation",
                0x26,
            )?;
            Ok("Win32PrioritySeparation = 0x26 применён".into())
        }
        "m01.mmcss_games" => {
            let sys_prof = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile";
            rec.set_dword(Hive::Hklm, sys_prof, "SystemResponsiveness", 0)?;
            rec.set_dword(Hive::Hklm, sys_prof, "NetworkThrottlingIndex", 0xFFFF_FFFF)?;

            let games = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Multimedia\SystemProfile\Tasks\Games";
            rec.set_dword(Hive::Hklm, games, "GPU Priority", 8)?;
            rec.set_dword(Hive::Hklm, games, "Priority", 6)?;
            rec.set_sz(Hive::Hklm, games, "Scheduling Category", "High")?;
            rec.set_sz(Hive::Hklm, games, "SFIO Priority", "High")?;
            rec.set_dword(Hive::Hklm, games, "Affinity", 0)?;
            rec.set_sz(Hive::Hklm, games, "Background Only", "False")?;
            Ok("MMCSS Games и NetworkThrottlingIndex настроены".into())
        }
        "m01.svchost_split_ram" => {
            if hw.ram_total_mb < 4096 {
                return Ok("Пропущено: недостаточно ОЗУ для объединения svchost".into());
            }
            let kb = (hw.ram_total_mb as u32).saturating_mul(1024);
            rec.set_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Control",
                "SvcHostSplitThresholdInKB",
                kb,
            )?;
            Ok(format!("SvcHostSplitThresholdInKB = {kb} КБ применён"))
        }
        "m01.prefetch_off" => {
            let pp = r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management\PrefetchParameters";
            rec.set_dword(Hive::Hklm, pp, "EnablePrefetcher", 0)?;
            rec.set_dword(Hive::Hklm, pp, "EnableSuperfetch", 0)?;
            Ok("Prefetcher и Superfetch отключены".into())
        }
        "m01.csrss_priority_high" => {
            let sub = r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\csrss.exe\PerfOptions";
            rec.set_dword(Hive::Hklm, sub, "CpuPriorityClass", 3)?;
            rec.set_dword(Hive::Hklm, sub, "IoPriority", 3)?;
            Ok("Приоритет csrss.exe (CPU/IO = High) установлен".into())
        }
        _ => Ok("Неизвестный твик".into()),
    }
}
