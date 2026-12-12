//! Vendor-specific CPU back ends.
//!
//! The public surface ([`CpuProfile`]) is vendor-neutral, but every decision
//! that depends on silicon lives in its own directory:
//!
//! * [`amd`] — Zen/CCX/CCD/V-Cache topology, CPPC, Ryzen power policy.
//! * [`intel`] — P-core/E-core hybrid topology, Xeon LLC/NUMA, Speed Shift and
//!   `PERFBOOSTMODE` power policy.
//!
//! Modules in `crate::modules` never branch on a CPU name by themselves — they
//! ask [`CpuProfile`] and [`CpuTopology`] instead.

pub mod amd;
pub mod common;
pub mod intel;
pub mod topology;

pub use topology::{CacheGroup, CoreSlot, CpuTopology};

use serde::{Deserialize, Serialize};

use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::types::TweakState;
use crate::winutil::Hive;

/// Coarse vendor tag. `Unknown` covers VMs and virtualised CI runners.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CpuVendor {
    Amd,
    Intel,
    Unknown,
}

impl CpuVendor {
    pub fn label_ru(self) -> &'static str {
        match self {
            CpuVendor::Amd => "AMD",
            CpuVendor::Intel => "Intel",
            CpuVendor::Unknown => "неизвестен",
        }
    }

    /// Detect from the `VendorIdentifier` and `ProcessorNameString` registry
    /// values (both are checked because VMs sometimes lie in one of them).
    pub fn detect(vendor_identifier: &str, cpu_name: &str) -> Self {
        let combined = format!("{vendor_identifier} {cpu_name}").to_uppercase();
        if combined.contains("AMD") || combined.contains("AUTHENTICAMD") {
            CpuVendor::Amd
        } else if combined.contains("INTEL") || combined.contains("GENUINEINTEL") {
            CpuVendor::Intel
        } else {
            CpuVendor::Unknown
        }
    }
}

/// Registry override/mask pair that disables speculative-execution mitigations.
///
/// The two vendors do not react to the same bits: Intel has the full matrix
/// (Spectre/Meltdown/MDS/TAA), AMD only cares about the Spectre v2 part.
#[derive(Debug, Clone, Copy)]
pub struct MitigationMatrix {
    pub override_value: u32,
    pub mask_value: u32,
    /// Human-readable explanation shown in the UI / log after applying.
    pub note_ru: &'static str,
}

/// Vendor-neutral CPU profile stored on [`crate::hardware::HardwareProfile`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum CpuProfile {
    Amd(amd::AmdProfile),
    Intel(intel::IntelProfile),
    Generic(GenericProfile),
}

/// Used for VMs and anything the vendor parsers do not recognise.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GenericProfile {
    pub display_name: String,
    pub core_masks: Vec<u64>,
}

impl CpuProfile {
    /// Dispatch detection on the vendor tag.
    pub fn detect(vendor: CpuVendor, cpu_name: &str, identifier: &str, topo: &CpuTopology) -> Self {
        match vendor {
            CpuVendor::Amd => CpuProfile::Amd(amd::detect::detect(cpu_name, identifier, topo)),
            CpuVendor::Intel => {
                CpuProfile::Intel(intel::detect::detect(cpu_name, identifier, topo))
            }
            CpuVendor::Unknown => CpuProfile::Generic(GenericProfile {
                display_name: cpu_name.to_string(),
                core_masks: topo.primary_masks(),
            }),
        }
    }

    pub fn vendor(&self) -> CpuVendor {
        match self {
            CpuProfile::Amd(_) => CpuVendor::Amd,
            CpuProfile::Intel(_) => CpuVendor::Intel,
            CpuProfile::Generic(_) => CpuVendor::Unknown,
        }
    }

    /// Short marketing class: `"Ryzen 7 5700X"`, `"Core i7-13700K"`,
    /// `"Xeon Gold 6338"`.
    pub fn class_ru(&self) -> &str {
        match self {
            CpuProfile::Amd(p) => &p.class_ru,
            CpuProfile::Intel(p) => &p.class_ru,
            CpuProfile::Generic(p) => &p.display_name,
        }
    }

    /// Micro-architecture codename and generation, e.g.
    /// `"Vermeer (Zen 3)"` or `"Raptor Lake (13-е поколение)"`.
    pub fn architecture_ru(&self) -> String {
        match self {
            CpuProfile::Amd(p) => format!("{} ({})", p.codename, p.zen.label_ru()),
            CpuProfile::Intel(p) => p.generation_text_ru(),
            CpuProfile::Generic(_) => "не определена".into(),
        }
    }

    /// Core layout line for the UI: P/E split, CCD/CCX split or plain count.
    pub fn cores_text_ru(&self, topo: &CpuTopology) -> String {
        match self {
            CpuProfile::Amd(p) => p.cores_text_ru(topo),
            CpuProfile::Intel(p) => p.cores_text_ru(topo),
            CpuProfile::Generic(_) => format!("{} физ. ядер", topo.physical_cores()),
        }
    }

    /// Extra topology facts (CCD/CCX count, P/E split, NUMA) as `(label, value)`
    /// pairs for the hardware card.
    pub fn topology_lines(&self, topo: &CpuTopology) -> Vec<(&'static str, String)> {
        match self {
            CpuProfile::Amd(p) => p.topology_lines(topo),
            CpuProfile::Intel(p) => p.topology_lines(topo),
            CpuProfile::Generic(_) => vec![("ядра", format!("{}", topo.physical_cores()))],
        }
    }

    /// `true` when the OS scheduler has to place threads on heterogeneous
    /// cores (Intel P/E) or on CCDs with different cache sizes (AMD X3D).
    pub fn needs_scheduling_care(&self) -> bool {
        match self {
            CpuProfile::Amd(p) => p.is_x3d || p.is_multi_ccd(),
            CpuProfile::Intel(p) => p.is_hybrid,
            CpuProfile::Generic(_) => false,
        }
    }

    /// Game Mode / Game Bar must stay enabled on these parts — the scheduler
    /// and the Xbox Game Bar service are what route games to the right cores.
    pub fn keep_game_mode(&self) -> bool {
        match self {
            CpuProfile::Amd(p) => p.is_x3d,
            CpuProfile::Intel(p) => p.is_hybrid,
            CpuProfile::Generic(_) => false,
        }
    }

    /// Ordered list of primary-thread masks used for interrupts and other
    /// offload work. `slot` shifts the starting point between callers.
    pub fn offload_masks(&self, topo: &CpuTopology, slot: usize) -> Vec<u64> {
        let masks = match self {
            CpuProfile::Amd(p) => amd::affinity::offload_masks(p, topo),
            CpuProfile::Intel(p) => intel::affinity::offload_masks(p, topo),
            CpuProfile::Generic(_) => topo.primary_masks(),
        };
        common::rotate(&masks, slot)
    }

    /// One mask for the requested slot (kept for the single-mask API used by
    /// module 2).
    pub fn offload_mask(&self, topo: &CpuTopology, slot: usize) -> u64 {
        self.offload_masks(topo, slot)
            .first()
            .copied()
            .or_else(|| topo.primary_masks().first().copied())
            .unwrap_or(1)
    }

    /// Explain *why* these masks were chosen (shown in the apply log).
    pub fn affinity_note_ru(&self) -> &'static str {
        match self {
            CpuProfile::Amd(p) => amd::affinity::note_ru(p),
            CpuProfile::Intel(p) => intel::affinity::note_ru(p),
            CpuProfile::Generic(_) => "универсальная раскладка по физическим ядрам",
        }
    }

    pub fn mitigation_matrix(&self, extreme: bool) -> MitigationMatrix {
        match self {
            CpuProfile::Amd(p) => amd::mitigations::matrix(p, extreme),
            CpuProfile::Intel(p) => intel::mitigations::matrix(p, extreme),
            CpuProfile::Generic(_) => generic_mitigation_matrix(extreme),
        }
    }

    /// Vendor-appropriate power policy. Returns a human-readable summary.
    pub fn apply_power_policy(&self, rec: &mut BackupRecorder) -> Result<String> {
        match self {
            CpuProfile::Amd(p) => amd::power::apply(p, rec),
            CpuProfile::Intel(p) => intel::power::apply(p, rec),
            CpuProfile::Generic(_) => {
                Ok("Вендор CPU не определён — схема питания не менялась".into())
            }
        }
    }

    /// Inspect the settings written by [`Self::apply_power_policy`].
    pub fn power_policy_state(&self) -> TweakState {
        match self {
            CpuProfile::Amd(p) => amd::power::state(p),
            CpuProfile::Intel(p) => intel::power::state(p),
            CpuProfile::Generic(_) => TweakState::Unknown,
        }
    }

    /// Registry-only extras that are useful on this exact vendor.
    pub fn apply_vendor_registry_extras(&self, rec: &mut BackupRecorder) -> Result<Vec<String>> {
        match self {
            CpuProfile::Amd(p) => amd::tweaks::apply(p, rec),
            CpuProfile::Intel(p) => intel::tweaks::apply(p, rec),
            CpuProfile::Generic(_) => Ok(Vec::new()),
        }
    }

    /// One-line scheduling verdict for the UI footer.
    pub fn scheduling_verdict_ru(&self) -> &'static str {
        match self {
            CpuProfile::Amd(p) => amd::affinity::scheduling_verdict_ru(p),
            CpuProfile::Intel(p) => intel::affinity::scheduling_verdict_ru(p),
            CpuProfile::Generic(_) => "стандартный планировщик Windows",
        }
    }

    /// True when the profile was built from real kernel data (not fallback).
    pub fn is_detected(&self) -> bool {
        !matches!(self, CpuProfile::Generic(_))
    }
}

fn generic_mitigation_matrix(extreme: bool) -> MitigationMatrix {
    if extreme {
        MitigationMatrix {
            override_value: 0x0200_0003,
            mask_value: 3,
            note_ru: "экстрим-матрица применена без учёта вендора CPU",
        }
    } else {
        MitigationMatrix {
            override_value: 3,
            mask_value: 3,
            note_ru: " Spectre v2-матрица применена без учёта вендора CPU",
        }
    }
}

/// Tweaks that only make sense on one vendor. The UI hides the others.
///
/// Kept in one place so `modules::all_tweaks` stays a pure catalogue.
pub fn tweak_vendor_scope(id: &str) -> Option<CpuVendor> {
    match id {
        "m05.ryzen_power_plan" => Some(CpuVendor::Amd),
        "m05.intel_power_plan" => Some(CpuVendor::Intel),
        _ => None,
    }
}

/// Registry key shared by both vendors for mitigation overrides.
pub const MITIGATION_KEY: &str =
    r"SYSTEM\CurrentControlSet\Control\Session Manager\Memory Management";

/// Hive used for the mitigation override (`HKLM`).
pub const MITIGATION_HIVE: Hive = Hive::Hklm;
