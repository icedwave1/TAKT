use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::hardware::HardwareProfile;
use crate::types::{ModuleId, Tier, TweakSpec, TweakState};
use crate::winutil::{reg_read_dword, reg_read_raw, reg_read_string, Hive, SavedRegValue};

pub const SPECS: &[TweakSpec] = &[
    TweakSpec {
        id: "m12.dwm_visual_fx",
        module: ModuleId::DesktopAndDwm,
        name: "Отключение прозрачности (Mica/Acrylic) и анимаций окон",
        description: "EnableTransparency=0, MenuShowDelay=0, MinAnimate=0, отключение анимаций в UserPreferencesMask (сглаживание шрифтов сохранено).",
        tier: Tier::Base,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
    TweakSpec {
        id: "m12.dwm_shell_extreme",
        module: ModuleId::DesktopAndDwm,
        name: "Отключение Aero Shake, Snap Assist, Search Highlights и PresenceWriter",
        description: "Убирает лишние хуки оболочки Windows 11 (GameBarPresenceWriter не трогается на dual-CCD X3D).",
        tier: Tier::Aggressive,
        requires_reboot: false,
        requires_trusted_installer: false,
        warning: None,
    },
];

pub fn inspect(id: &str) -> TweakState {
    match id {
        "m12.dwm_visual_fx" => {
            let transp = reg_read_dword(
                Hive::Hkcu,
                r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "EnableTransparency",
            );
            let menu = reg_read_string(Hive::Hkcu, r"Control Panel\Desktop", "MenuShowDelay");
            let min_anim = reg_read_string(
                Hive::Hkcu,
                r"Control Panel\Desktop\WindowMetrics",
                "MinAnimate",
            );
            if transp == Some(0) && menu.as_deref() == Some("0") && min_anim.as_deref() == Some("0")
            {
                TweakState::Applied
            } else {
                TweakState::NotApplied
            }
        }
        "m12.dwm_shell_extreme" => {
            let shake = reg_read_dword(
                Hive::Hkcu,
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                "DisallowShaking",
            );
            let snap = reg_read_dword(
                Hive::Hkcu,
                r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
                "SnapAssist",
            );
            let search = reg_read_dword(
                Hive::Hkcu,
                r"Software\Microsoft\Windows\CurrentVersion\SearchSettings",
                "IsDynamicSearchBoxEnabled",
            );
            match (shake, snap, search) {
                (Some(1), Some(0), Some(0)) => TweakState::Applied,
                (Some(1), _, _) | (_, Some(0), _) | (_, _, Some(0)) => TweakState::Partial,
                _ => TweakState::NotApplied,
            }
        }
        _ => TweakState::Unknown,
    }
}

pub fn apply(id: &str, hw: &HardwareProfile, rec: &mut BackupRecorder) -> Result<String> {
    match id {
        "m12.dwm_visual_fx" => {
            rec.set_dword(
                Hive::Hkcu,
                r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize",
                "EnableTransparency",
                0,
            )?;
            rec.set_sz(Hive::Hkcu, r"Control Panel\Desktop", "MenuShowDelay", "0")?;
            rec.set_sz(
                Hive::Hkcu,
                r"Control Panel\Desktop\WindowMetrics",
                "MinAnimate",
                "0",
            )?;

            // Clear window/menu animation bits in UserPreferencesMask while preserving ClearType/font smoothing
            // Standard mask with animations off & font smoothing on: 90 12 03 80 10 00 00 00
            let mut mask =
                match reg_read_raw(Hive::Hkcu, r"Control Panel\Desktop", "UserPreferencesMask") {
                    Some(SavedRegValue::Binary(b)) if b.len() >= 4 => b,
                    _ => vec![0x90, 0x12, 0x03, 0x80, 0x10, 0x00, 0x00, 0x00],
                };
            // Clear MenuAnimation (bit 1), ComboBoxAnimation (bit 2), ListBoxSmoothScrolling (bit 3), TooltipAnimation (bit 4)
            mask[0] &= !(0x02 | 0x04 | 0x08 | 0x10);
            rec.set_binary(
                Hive::Hkcu,
                r"Control Panel\Desktop",
                "UserPreferencesMask",
                &mask,
            )?;

            Ok("Прозрачность и анимации Windows 11 отключены".into())
        }
        "m12.dwm_shell_extreme" => {
            let adv = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced";
            rec.set_dword(Hive::Hkcu, adv, "DisallowShaking", 1)?;
            rec.set_dword(Hive::Hkcu, adv, "SnapAssist", 0)?;
            rec.set_dword(
                Hive::Hkcu,
                r"Software\Microsoft\Windows\CurrentVersion\SearchSettings",
                "IsDynamicSearchBoxEnabled",
                0,
            )?;
            // Game Bar PresenceWriter must stay alive on CPUs whose scheduler
            // depends on it: AMD dual-CCD X3D and Intel P/E hybrid.
            if !hw.cpu.keep_game_mode() {
                let presence = r"SOFTWARE\Microsoft\WindowsRuntime\ActivatableClassId\Windows.Gaming.GameBar.PresenceServer.Internal.PresenceWriter";
                if reg_read_dword(Hive::Hklm, presence, "ActivationType").is_some() {
                    rec.set_dword(Hive::Hklm, presence, "ActivationType", 0)?;
                }
            }
            Ok("Aero Shake, Snap Assist и Search Highlights отключены".into())
        }
        _ => Ok("Неизвестный твик".into()),
    }
}
