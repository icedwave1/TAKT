use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_enum_subkeys, reg_read_dword, reg_read_string, Hive};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m10.usb_power_off",
        module: ModuleId::UsbAndInput,
        name: "Отключение энергосбережения USB-контроллеров и HID",
        description:
            "Выключает Selective Suspend и D3 Idle для всех USB Root Hub / xHCI / HID устройств.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m10.raw_input_queues",
        module: ModuleId::UsbAndInput,
        name: "Отключение акселерации мыши и уменьшение буфера ввода (20)",
        description:
            "MouseSpeed=0, MouseDataQueueSize=20, KeyboardDataQueueSize=20 для снижения Input Lag.",
        tier: Tier::Base,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m10.input_queues_extreme",
        module: ModuleId::UsbAndInput,
        name: "Экстрим: буфер ввода (12) и отключение Sticky/Filter Keys",
        description:
            "MouseDataQueueSize=12, KeyboardDataQueueSize=12, отключает залипание и фильтрацию клавиш.",
        tier: Tier::Extreme,
        requires_reboot: true,
        requires_trusted_installer: false,
        warning: Some("На очень старых/слабых ПК слишком малый буфер может вызывать пропуски при 8000 Hz."),
    },
];

pub fn inspect(id: &str) -> TweakState {
    match id {
        "m10.raw_input_queues" => {
            let ms = reg_read_string(Hive::Hkcu, r"Control Panel\Mouse", "MouseSpeed");
            let mq = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Services\mouclass\Parameters",
                "MouseDataQueueSize",
            );
            let kq = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Services\kbdclass\Parameters",
                "KeyboardDataQueueSize",
            );
            if ms.as_deref() == Some("0") && mq == Some(20) && kq == Some(20) {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m10.input_queues_extreme" => {
            let mq = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Services\mouclass\Parameters",
                "MouseDataQueueSize",
            );
            let kq = reg_read_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Services\kbdclass\Parameters",
                "KeyboardDataQueueSize",
            );
            let sticky = reg_read_string(
                Hive::Hkcu,
                r"Control Panel\Accessibility\StickyKeys",
                "Flags",
            );
            if mq == Some(12) && kq == Some(12) && sticky.as_deref() == Some("506") {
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
        "m10.usb_power_off" => {
            let usb_root = r"SYSTEM\CurrentControlSet\Enum\USB";
            let mut count = 0usize;
            for dev in reg_enum_subkeys(Hive::Hklm, usb_root) {
                let dev_path = format!(r"{usb_root}\{dev}");
                for inst in reg_enum_subkeys(Hive::Hklm, &dev_path) {
                    let params = format!(r"{dev_path}\{inst}\Device Parameters");
                    if reg_read_dword(Hive::Hklm, &params, "EnhancedPowerManagementEnabled")
                        .is_some()
                        || reg_read_dword(Hive::Hklm, &params, "SelectiveSuspendEnabled").is_some()
                    {
                        rec.set_dword(Hive::Hklm, &params, "EnhancedPowerManagementEnabled", 0)?;
                        rec.set_dword(Hive::Hklm, &params, "AllowIdleIrpInD3", 0)?;
                        rec.set_dword(Hive::Hklm, &params, "DeviceSelectiveSuspended", 0)?;
                        rec.set_dword(Hive::Hklm, &params, "SelectiveSuspendEnabled", 0)?;
                        rec.set_dword(Hive::Hklm, &params, "SelectiveSuspendOn", 0)?;
                        count += 1;
                    }
                }
            }
            Ok(format!(
                "Энергосбережение USB/HID отключено на {count} устройствах"
            ))
        }
        "m10.raw_input_queues" => {
            rec.set_sz(Hive::Hkcu, r"Control Panel\Mouse", "MouseSpeed", "0")?;
            rec.set_sz(Hive::Hkcu, r"Control Panel\Mouse", "MouseThreshold1", "0")?;
            rec.set_sz(Hive::Hkcu, r"Control Panel\Mouse", "MouseThreshold2", "0")?;

            rec.set_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Services\mouclass\Parameters",
                "MouseDataQueueSize",
                20,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Services\kbdclass\Parameters",
                "KeyboardDataQueueSize",
                20,
            )?;
            Ok("Акселерация мыши отключена, очереди ввода уменьшены до 20".into())
        }
        "m10.input_queues_extreme" => {
            rec.set_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Services\mouclass\Parameters",
                "MouseDataQueueSize",
                12,
            )?;
            rec.set_dword(
                Hive::Hklm,
                r"SYSTEM\CurrentControlSet\Services\kbdclass\Parameters",
                "KeyboardDataQueueSize",
                12,
            )?;
            rec.set_sz(
                Hive::Hkcu,
                r"Control Panel\Accessibility\StickyKeys",
                "Flags",
                "506",
            )?;
            rec.set_sz(
                Hive::Hkcu,
                r"Control Panel\Accessibility\Keyboard Response",
                "Flags",
                "122",
            )?;
            rec.set_sz(
                Hive::Hkcu,
                r"Control Panel\Accessibility\ToggleKeys",
                "Flags",
                "58",
            )?;
            Ok("Экстрим: очереди ввода = 12, залипание/фильтрация клавиш отключены".into())
        }
        _ => Ok("Неизвестный твик".into()),
    }
}
