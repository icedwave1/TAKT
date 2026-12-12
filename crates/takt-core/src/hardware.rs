use std::mem::size_of;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

use crate::cpu::topology::CpuTopology;
use crate::cpu::{CpuProfile, CpuVendor};
use crate::winutil::{reg_enum_subkeys, reg_read_string, Hive};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HardwareProfile {
    pub cpu_name: String,
    pub cpu_vendor: String,
    /// Vendor tag used to dispatch the CPU back end.
    pub cpu_vendor_kind: CpuVendor,
    /// Vendor-specific CPU profile (AMD / Intel / generic).
    pub cpu: CpuProfile,
    /// Measured logical-processor layout (cores, SMT, L2/L3, NUMA).
    pub topology: CpuTopology,
    pub is_amd: bool,
    pub is_intel: bool,
    pub is_ryzen_x3d: bool,
    pub is_dual_ccd_x3d: bool,
    pub physical_cores: usize,
    pub logical_cores: usize,
    pub ccd_count: usize,
    /// Bitmasks for the primary (non-SMT) logical thread of each physical core (group 0).
    pub physical_core_masks: Vec<u64>,
    pub gpu_name: String,
    pub is_nvidia: bool,
    pub nvidia_driver_version: Option<String>,
    pub nvidia_class_subkey: Option<String>,
    pub ram_total_mb: u64,
    pub os_build: u32,
    pub os_display_version: String,
    pub is_win11: bool,
}

impl HardwareProfile {
    pub fn detect() -> Self {
        let cpu_name = reg_read_string(
            Hive::Hklm,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "ProcessorNameString",
        )
        .unwrap_or_else(|| "Unknown CPU".into())
        .trim()
        .to_string();

        let cpu_vendor = reg_read_string(
            Hive::Hklm,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "VendorIdentifier",
        )
        .unwrap_or_default()
        .trim()
        .to_string();

        let identifier = reg_read_string(
            Hive::Hklm,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
            "Identifier",
        )
        .unwrap_or_default();

        let cpu_vendor_kind = CpuVendor::detect(&cpu_vendor, &cpu_name);
        let topology = CpuTopology::detect();
        let cpu = CpuProfile::detect(cpu_vendor_kind, &cpu_name, &identifier, &topology);

        let physical_cores = topology.physical_cores().max(1);
        let logical_cores = topology.logical_cores.max(physical_cores);
        let physical_core_masks = topology.primary_masks();
        let ccd_count = match &cpu {
            CpuProfile::Amd(p) => p.ccd_count,
            CpuProfile::Intel(p) => p.llc_count,
            CpuProfile::Generic(_) => 1,
        }
        .max(1);

        let (gpu_name, is_nvidia, nvidia_driver_version, nvidia_class_subkey) = detect_nvidia_gpu();
        let ram_total_mb = detect_ram_mb();

        let os_build = reg_read_string(
            Hive::Hklm,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "CurrentBuildNumber",
        )
        .and_then(|s| s.parse::<u32>().ok())
        .unwrap_or(0);

        let os_display_version = reg_read_string(
            Hive::Hklm,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
            "DisplayVersion",
        )
        .unwrap_or_else(|| "Unknown".into());

        let is_win11 = os_build >= 22000;
        let is_ryzen_x3d = matches!(&cpu, CpuProfile::Amd(p) if p.is_x3d);
        let is_dual_ccd_x3d = matches!(&cpu, CpuProfile::Amd(p) if p.x3d_dual_ccd);

        Self {
            cpu_name,
            cpu_vendor,
            cpu_vendor_kind,
            cpu,
            topology,
            is_amd: cpu_vendor_kind == CpuVendor::Amd,
            is_intel: cpu_vendor_kind == CpuVendor::Intel,
            is_ryzen_x3d,
            is_dual_ccd_x3d,
            physical_cores,
            logical_cores,
            ccd_count,
            physical_core_masks,
            gpu_name,
            is_nvidia,
            nvidia_driver_version,
            nvidia_class_subkey,
            ram_total_mb,
            os_build,
            os_display_version,
            is_win11,
        }
    }

    /// Pick a physical core's primary-thread bitmask (avoiding Core 0 when possible).
    ///
    /// The choice itself is vendor-specific; this is only the façade used by the
    /// modules.
    pub fn pick_offload_core_mask(&self, slot: usize) -> u64 {
        self.cpu.offload_mask(&self.topology, slot)
    }

    /// Class string for the UI: `Ryzen 7 5700X`, `Core i7-13700K`, `Xeon Gold 6338`.
    pub fn cpu_class(&self) -> &str {
        self.cpu.class_ru()
    }
}

fn detect_ram_mb() -> u64 {
    unsafe {
        let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
        mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut mem) != 0 {
            mem.ullTotalPhys / (1024 * 1024)
        } else {
            0
        }
    }
}

fn detect_nvidia_gpu() -> (String, bool, Option<String>, Option<String>) {
    let base = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}";
    let mut fallback_name = "Unknown GPU".to_string();

    for sub in reg_enum_subkeys(Hive::Hklm, base) {
        if sub.len() != 4 || !sub.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let full_sub = format!(r"{base}\{sub}");
        let provider = reg_read_string(Hive::Hklm, &full_sub, "ProviderName").unwrap_or_default();
        let desc = reg_read_string(Hive::Hklm, &full_sub, "DriverDesc").unwrap_or_default();
        if !desc.is_empty() && fallback_name == "Unknown GPU" {
            fallback_name = desc.clone();
        }
        if provider.to_uppercase().contains("NVIDIA") || desc.to_uppercase().contains("NVIDIA") {
            let ver = reg_read_string(Hive::Hklm, &full_sub, "DriverVersion");
            return (
                if desc.is_empty() {
                    "NVIDIA GPU".into()
                } else {
                    desc
                },
                true,
                ver,
                Some(full_sub),
            );
        }
    }

    (fallback_name, false, None, None)
}
