use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::hardware::HardwareProfile;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_enum_subkeys, reg_read_dword, reg_read_string, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m02.msi_mode",
        module: ModuleId::InterruptsAndMsi,
        name: "MSI Mode для GPU, NVMe, USB xHCI и NIC",
        description: "Включает Message-Signaled Interrupts (MSISupported=1) для снижения DPC Latency.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m02.affinity_offload",
        module: ModuleId::InterruptsAndMsi,
        name: "Разгрузка Core 0 (Interrupt Affinity Policy)",
        description: "Динамически переносит прерывания GPU, NIC и USB на свободные физические ядра (без SMT).",
        tier: Tier::Aggressive,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("Использует топологию CPU (GetLogicalProcessorInformationEx) для расчёта масок."),
    },
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum TargetClass {
    Display,
    Net,
    Usb,
    Nvme,
}

fn find_target_pci_devices() -> Vec<(String, TargetClass)> {
    let mut result = Vec::new();
    let pci_root = r"SYSTEM\CurrentControlSet\Enum\PCI";

    for dev_id in reg_enum_subkeys(Hive::Hklm, pci_root) {
        let dev_path = format!(r"{pci_root}\{dev_id}");
        for inst_id in reg_enum_subkeys(Hive::Hklm, &dev_path) {
            let inst_path = format!(r"{dev_path}\{inst_id}");
            let class = reg_read_string(Hive::Hklm, &inst_path, "Class")
                .unwrap_or_default()
                .to_ascii_lowercase();
            let svc = reg_read_string(Hive::Hklm, &inst_path, "Service")
                .unwrap_or_default()
                .to_ascii_lowercase();

            let target = match class.as_str() {
                "display" => Some(TargetClass::Display),
                "net" => Some(TargetClass::Net),
                "usb" if svc.contains("xhci") => Some(TargetClass::Usb),
                "scsiadapter" if svc.contains("stornvme") || svc.contains("nvme") => {
                    Some(TargetClass::Nvme)
                }
                _ => None,
            };

            if let Some(cls) = target {
                result.push((inst_path, cls));
            }
        }
    }
    result
}

pub fn inspect(id: &str) -> TweakState {
    let devices = find_target_pci_devices();
    if devices.is_empty() {
        return TweakState::Unknown;
    }

    match id {
        "m02.msi_mode" => {
            let mut total = 0usize;
            let mut enabled = 0usize;
            for (inst, _) in &devices {
                let msi_key = format!(
                    r"{inst}\Device Parameters\Interrupt Management\MessageSignaledInterruptProperties"
                );
                total += 1;
                if reg_read_dword(Hive::Hklm, &msi_key, "MSISupported") == Some(1) {
                    enabled += 1;
                }
            }
            if enabled == 0 {
                TweakState::NotApplied
            } else if enabled == total {
                TweakState::Applied
            } else {
                TweakState::Partial
            }
        }
        "m02.affinity_offload" => {
            let mut set_count = 0usize;
            for (inst, cls) in &devices {
                if *cls == TargetClass::Nvme {
                    continue;
                }
                let aff_key =
                    format!(r"{inst}\Device Parameters\Interrupt Management\Affinity Policy");
                if reg_read_dword(Hive::Hklm, &aff_key, "DevicePolicy") == Some(4) {
                    set_count += 1;
                }
            }
            if set_count > 0 {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        _ => TweakState::Unknown,
    }
}

pub fn apply(id: &str, hw: &HardwareProfile, rec: &mut BackupRecorder) -> Result<String> {
    let devices = find_target_pci_devices();
    if devices.is_empty() {
        return Ok("Целевые PCI-устройства не найдены".into());
    }

    match id {
        "m02.msi_mode" => {
            let mut count = 0usize;
            for (inst, cls) in &devices {
                let msi_key = format!(
                    r"{inst}\Device Parameters\Interrupt Management\MessageSignaledInterruptProperties"
                );
                // Only flip MSISupported on devices that already advertise the
                // MSI properties key; forcing it on legacy devices can break
                // the driver or cause a BSOD.
                if reg_read_dword(Hive::Hklm, &msi_key, "MSISupported").is_none() {
                    continue;
                }
                rec.set_dword(Hive::Hklm, &msi_key, "MSISupported", 1)?;
                if *cls == TargetClass::Display {
                    let aff_key =
                        format!(r"{inst}\Device Parameters\Interrupt Management\Affinity Policy");
                    rec.set_dword(Hive::Hklm, &aff_key, "DevicePriority", 3)?;
                }
                count += 1;
            }
            Ok(format!("MSI Mode включён для {count} PCI-устройств"))
        }
        "m02.affinity_offload" => {
            let mut count = 0usize;
            for (inst, cls) in &devices {
                let slot = match cls {
                    TargetClass::Display => 0,
                    TargetClass::Net => 1,
                    TargetClass::Usb => 2,
                    TargetClass::Nvme => continue,
                };
                // Vendor-specific mask: P-cores only on Intel hybrid, one
                // thread per CCX/LLC on AMD, core 0 always free.
                let mask = hw.pick_offload_core_mask(slot);
                if mask == 0 {
                    continue;
                }
                let mask_bytes = crate::cpu::common::mask_bytes(mask);
                let aff_key =
                    format!(r"{inst}\Device Parameters\Interrupt Management\Affinity Policy");
                rec.set_dword(Hive::Hklm, &aff_key, "DevicePolicy", 4)?;
                rec.set_binary(Hive::Hklm, &aff_key, "AssignmentSetOverride", &mask_bytes)?;
                count += 1;
            }
            Ok(format!(
                "Interrupt Affinity настроен для {count} устройств ({}; физ. ядер: {})",
                hw.cpu.affinity_note_ru(),
                hw.physical_cores
            ))
        }
        _ => Ok("Неизвестный твик".into()),
    }
}
