pub mod m01_kernel;
pub mod m02_interrupts;
pub mod m03_services;
pub mod m04_nvidia;
pub mod m05_memory_power;
pub mod m06_network;
pub mod m08_etw;
pub mod m09_ntfs_nvme;
pub mod m10_usb_input;
pub mod m11_audio;
pub mod m12_dwm;
pub mod m13_defender;

use crate::backup::BackupRecorder;
use crate::cpu::tweak_vendor_scope;
use crate::error::Result;
use crate::hardware::HardwareProfile;
use crate::types::{ModuleId, ModuleInfo, Tier, TweakSpec, TweakState};

/// Full catalogue of tweaks that make sense for this machine.
///
/// Vendor-scoped tweaks (AMD Ryzen power plan vs. Intel boost policy) are
/// filtered here so the UI never shows a tweak that cannot apply.
pub fn all_tweaks(hw: &HardwareProfile) -> Vec<TweakSpec> {
    let mut all = Vec::new();
    all.extend_from_slice(m01_kernel::SPECS);
    all.extend_from_slice(m02_interrupts::SPECS);
    all.extend_from_slice(m03_services::SPECS);
    all.extend_from_slice(m04_nvidia::SPECS);
    all.extend_from_slice(m05_memory_power::SPECS);
    all.extend_from_slice(m06_network::SPECS);
    all.extend_from_slice(m08_etw::SPECS);
    all.extend_from_slice(m09_ntfs_nvme::SPECS);
    all.extend_from_slice(m10_usb_input::SPECS);
    all.extend_from_slice(m11_audio::SPECS);
    all.extend_from_slice(m12_dwm::SPECS);
    all.extend_from_slice(m13_defender::SPECS);
    all.retain(|spec| match tweak_vendor_scope(spec.id) {
        Some(vendor) => vendor == hw.cpu_vendor_kind,
        None => true,
    });
    all
}

pub fn all_modules(hw: &HardwareProfile) -> Vec<ModuleInfo> {
    let tweaks = all_tweaks(hw);
    ModuleId::ALL
        .iter()
        .map(|&id| ModuleInfo {
            id,
            number: id.number(),
            title: id.title_ru(),
            tweaks: tweaks.iter().filter(|t| t.module == id).cloned().collect(),
        })
        .collect()
}

pub fn tweaks_for_tier(max_tier: Tier, hw: &HardwareProfile) -> Vec<String> {
    all_tweaks(hw)
        .into_iter()
        .filter(|t| t.tier <= max_tier)
        .map(|t| t.id.to_string())
        .collect()
}

pub fn inspect_tweak(id: &str, hw: &HardwareProfile) -> TweakState {
    if id.starts_with("m01.") {
        m01_kernel::inspect(id, hw)
    } else if id.starts_with("m02.") {
        m02_interrupts::inspect(id)
    } else if id.starts_with("m03.") {
        m03_services::inspect(id)
    } else if id.starts_with("m04.") {
        m04_nvidia::inspect(id, hw)
    } else if id.starts_with("m05.") {
        m05_memory_power::inspect(id, hw)
    } else if id.starts_with("m06.") {
        m06_network::inspect(id)
    } else if id.starts_with("m08.") {
        m08_etw::inspect(id)
    } else if id.starts_with("m09.") {
        m09_ntfs_nvme::inspect(id)
    } else if id.starts_with("m10.") {
        m10_usb_input::inspect(id)
    } else if id.starts_with("m11.") {
        m11_audio::inspect(id)
    } else if id.starts_with("m12.") {
        m12_dwm::inspect(id)
    } else if id.starts_with("m13.") {
        m13_defender::inspect(id)
    } else {
        TweakState::Unknown
    }
}

pub fn apply_tweak(id: &str, hw: &HardwareProfile, rec: &mut BackupRecorder) -> Result<String> {
    if id.starts_with("m01.") {
        m01_kernel::apply(id, hw, rec)
    } else if id.starts_with("m02.") {
        m02_interrupts::apply(id, hw, rec)
    } else if id.starts_with("m03.") {
        m03_services::apply(id, rec)
    } else if id.starts_with("m04.") {
        m04_nvidia::apply(id, hw, rec)
    } else if id.starts_with("m05.") {
        m05_memory_power::apply(id, hw, rec)
    } else if id.starts_with("m06.") {
        m06_network::apply(id, rec)
    } else if id.starts_with("m08.") {
        m08_etw::apply(id, rec)
    } else if id.starts_with("m09.") {
        m09_ntfs_nvme::apply(id, rec)
    } else if id.starts_with("m10.") {
        m10_usb_input::apply(id, rec)
    } else if id.starts_with("m11.") {
        m11_audio::apply(id, rec)
    } else if id.starts_with("m12.") {
        m12_dwm::apply(id, hw, rec)
    } else if id.starts_with("m13.") {
        m13_defender::apply(id, rec)
    } else {
        Ok(format!("Неизвестный твик: {id}"))
    }
}
