//! AMD CPU detection: Zen generation, CCD/CCX layout, V-Cache CCD routing.
//!
//! Windows exposes no "this is Zen 4" flag, so the generation is derived from
//! the model number in `ProcessorNameString` (always present) and cross-checked
//! against the CPUID family/model from the registry `Identifier` value. The
//! CCD/CCX split is *measured* from the L3 instances reported by the kernel.

use serde::{Deserialize, Serialize};

use crate::cpu::common::{parse_identifier, CpuId};
use crate::cpu::CpuTopology;

/// Ryzen product line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AmdSegment {
    Ryzen3,
    Ryzen5,
    Ryzen7,
    Ryzen9,
    Threadripper,
    ThreadripperPro,
    Epyc,
    Athlon,
    Unknown,
}

impl AmdSegment {
    pub fn label_ru(self) -> &'static str {
        match self {
            AmdSegment::Ryzen3 => "Ryzen 3",
            AmdSegment::Ryzen5 => "Ryzen 5",
            AmdSegment::Ryzen7 => "Ryzen 7",
            AmdSegment::Ryzen9 => "Ryzen 9",
            AmdSegment::Threadripper => "Threadripper",
            AmdSegment::ThreadripperPro => "Threadripper PRO",
            AmdSegment::Epyc => "EPYC",
            AmdSegment::Athlon => "Athlon",
            AmdSegment::Unknown => "AMD CPU",
        }
    }
}

/// Zen micro-architecture generation.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ZenGen {
    Zen1,
    ZenPlus,
    Zen2,
    Zen3,
    Zen3Plus,
    Zen4,
    Zen5,
    Unknown,
}

impl ZenGen {
    pub fn label_ru(self) -> &'static str {
        match self {
            ZenGen::Zen1 => "Zen 1",
            ZenGen::ZenPlus => "Zen+",
            ZenGen::Zen2 => "Zen 2",
            ZenGen::Zen3 => "Zen 3",
            ZenGen::Zen3Plus => "Zen 3+",
            ZenGen::Zen4 => "Zen 4",
            ZenGen::Zen5 => "Zen 5",
            ZenGen::Unknown => "Zen (поколение не определено)",
        }
    }

    /// Zen 1/2 package two 4–8 core CCX per CCD (two L3 slices per CCD);
    /// Zen 3+ ships one CCX per CCD.
    pub fn two_ccx_per_ccd(self) -> bool {
        matches!(self, ZenGen::Zen1 | ZenGen::ZenPlus | ZenGen::Zen2)
    }

    /// CPPC / preferred-core support arrived with Zen 2 and became reliable on
    /// desktop with Zen 3.
    pub fn supports_cppc(self) -> bool {
        self >= ZenGen::Zen2 && self != ZenGen::Unknown
    }

    pub fn supports_cppc_preferred(self) -> bool {
        matches!(
            self,
            ZenGen::Zen3 | ZenGen::Zen3Plus | ZenGen::Zen4 | ZenGen::Zen5
        )
    }
}

/// Everything the rest of the program needs to know about an AMD CPU.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AmdProfile {
    /// Marketing name without the trailing "N-Core Processor" noise.
    pub class_ru: String,
    pub segment: AmdSegment,
    pub zen: ZenGen,
    /// Codename heuristic (`Vermeer`, `Raphael`, `Genoa`, …).
    pub codename: String,
    /// Model series digit (5xxx -> 5). `None` for unparsable names.
    pub series: Option<u8>,
    /// 3D V-Cache part (5800X3D, 7800X3D, 7950X3D, …).
    pub is_x3d: bool,
    /// Dual-CCD X3D (7900X3D / 7950X3D / 9900X3D / 9950X3D) — the scheduler
    /// must be left alone so Windows routes games to the cache CCD.
    pub x3d_dual_ccd: bool,
    pub is_threadripper: bool,
    pub is_epyc: bool,
    /// Measured L3 instances / CCD estimate.
    pub ccx_count: usize,
    pub ccd_count: usize,
    /// Physical cores per CCX, in kernel order.
    pub cores_by_ccx: Vec<usize>,
    /// Heuristic CPPC-preferred cores (first core of every CCX).
    pub preferred_masks: Vec<u64>,
    /// Cores living on the 3D V-Cache CCD (empty for non-X3D parts).
    pub vcache_masks: Vec<u64>,
    /// Cores living on the frequency-optimised CCD (dual-CCD X3D only).
    pub freq_masks: Vec<u64>,
    pub numa_nodes: u32,
    pub cpuid: CpuId,
}

impl AmdProfile {
    pub fn is_multi_ccd(&self) -> bool {
        self.ccd_count > 1
    }

    pub fn is_hedt(&self) -> bool {
        self.is_threadripper || self.is_epyc
    }

    /// `"8 ядер / 16 потоков · 1 CCD · 1 CCX"`.
    pub fn cores_text_ru(&self, topo: &CpuTopology) -> String {
        let threads = topo.logical_cores.max(topo.physical_cores());
        format!(
            "{} / {} · {} CCD · {} CCX",
            topo.physical_cores(),
            threads,
            self.ccd_count,
            self.ccx_count
        )
    }

    pub fn topology_lines(&self, topo: &CpuTopology) -> Vec<(&'static str, String)> {
        let mut lines = vec![
            (
                "CCD / CCX",
                format!("{} / {}", self.ccd_count, self.ccx_count),
            ),
            (
                "3D V-Cache",
                if self.is_x3d {
                    if self.x3d_dual_ccd {
                        "да · CCD0".to_string()
                    } else if topo.l3_total_mb() > 0 {
                        format!("да · {} МБ", topo.l3_total_mb())
                    } else {
                        "да".to_string()
                    }
                } else {
                    "нет".to_string()
                },
            ),
        ];
        if self.numa_nodes > 1 {
            lines.push(("NUMA", self.numa_nodes.to_string()));
        }
        let l3_mb = topo.l3_total_mb();
        if l3_mb > 0 && !self.is_x3d {
            lines.push(("L3", format!("{l3_mb} МБ")));
        }
        lines
    }

    /// Suggested Windows power plan family for this SKU.
    pub fn preferred_plan_ru(&self) -> &'static str {
        if self.is_hedt() {
            "High Performance / Ryzen Balanced (серверный CPPC-профиль)"
        } else if self.is_x3d {
            "Ryzen Balanced (Game Mode обязателен)"
        } else if self.zen >= ZenGen::Zen3 {
            "Ryzen Balanced"
        } else {
            "Balanced (с отключённой парковкой ядер)"
        }
    }
}

/// Detect an AMD profile. `name` is `ProcessorNameString`, `identifier` is the
/// registry `Identifier` value, `topo` the measured topology.
pub fn detect(name: &str, identifier: &str, topo: &CpuTopology) -> AmdProfile {
    let upper = name.to_uppercase();
    let cpuid = parse_identifier(identifier);

    let is_threadripper = upper.contains("THREADRIPPER");
    let is_threadripper_pro = upper.contains("THREADRIPPER PRO");
    let is_epyc = upper.contains("EPYC");
    let is_athlon = upper.contains("ATHLON");
    let segment = if is_epyc {
        AmdSegment::Epyc
    } else if is_threadripper_pro {
        AmdSegment::ThreadripperPro
    } else if is_threadripper {
        AmdSegment::Threadripper
    } else if upper.contains("RYZEN 9") {
        AmdSegment::Ryzen9
    } else if upper.contains("RYZEN 7") {
        AmdSegment::Ryzen7
    } else if upper.contains("RYZEN 5") {
        AmdSegment::Ryzen5
    } else if upper.contains("RYZEN 3") {
        AmdSegment::Ryzen3
    } else if is_athlon {
        AmdSegment::Athlon
    } else {
        AmdSegment::Unknown
    };

    let model_number = parse_model_number(&upper);
    let series = model_number.map(|n| (n / 1000) as u8);
    let zen = detect_zen(segment, model_number, cpuid);
    let codename = codename_for(segment, zen, model_number, &upper);

    let is_x3d = upper.contains("X3D");
    let x3d_dual_ccd = is_x3d
        && (upper.contains("7900X3D")
            || upper.contains("7950X3D")
            || upper.contains("9900X3D")
            || upper.contains("9950X3D"));

    let groups = topo.masks_by_l3();
    let ccx_count = groups.len().max(1);
    let ccd_count = if zen.two_ccx_per_ccd() && ccx_count > 2 {
        ccx_count.div_ceil(2)
    } else {
        ccx_count
    };
    let cores_by_ccx: Vec<usize> = groups.iter().map(Vec::len).collect();

    // CPPC preferred cores cannot be read from user mode; the first physical
    // core of each CCX is the highest-boost one by AMD convention.
    let preferred_masks: Vec<u64> = groups.iter().filter_map(|g| g.first().copied()).collect();

    // Dual-CCD X3D: CCD0 carries the stacked cache, CCD1 runs higher clocks.
    // Single-CCD X3D: the whole CPU is cache-optimised.
    let vcache_groups = if is_x3d {
        if x3d_dual_ccd {
            &groups[..ccd_groups(zen, ccx_count, 0)]
        } else {
            &groups[..]
        }
    } else {
        &groups[..0]
    };
    let vcache_masks: Vec<u64> = vcache_groups.iter().flatten().copied().collect();
    let freq_masks: Vec<u64> = if x3d_dual_ccd {
        groups[ccd_groups(zen, ccx_count, 0)..]
            .iter()
            .flatten()
            .copied()
            .collect()
    } else {
        Vec::new()
    };

    AmdProfile {
        class_ru: clean_name(name),
        segment,
        zen,
        codename,
        series,
        is_x3d,
        x3d_dual_ccd,
        is_threadripper,
        is_epyc,
        ccx_count,
        ccd_count,
        cores_by_ccx,
        preferred_masks,
        vcache_masks,
        freq_masks,
        numa_nodes: topo.numa_nodes,
        cpuid,
    }
}

/// Number of L3 groups that belong to the first `ccd` CCDs.
fn ccd_groups(zen: ZenGen, _ccx_count: usize, ccd: usize) -> usize {
    if zen.two_ccx_per_ccd() {
        (ccd + 1) * 2
    } else {
        ccd + 1
    }
}

/// Parse the model number out of the marketing name.
///
/// `"AMD Ryzen 7 5700X 8-Core Processor"` -> `5700`,
/// `"AMD EPYC 7763 64-Core Processor"` -> `7763`,
/// `"AMD Ryzen Threadripper PRO 3995WX"` -> `3995`.
fn parse_model_number(upper: &str) -> Option<u32> {
    for token in upper.split_whitespace() {
        let digits: String = token.chars().take_while(|c| c.is_ascii_digit()).collect();
        if (3..=4).contains(&digits.len()) {
            return digits.parse().ok();
        }
    }
    None
}

fn detect_zen(segment: AmdSegment, model_number: Option<u32>, cpuid: CpuId) -> ZenGen {
    // Threadripper / EPYC numbers encode the generation directly.
    match segment {
        AmdSegment::Epyc => {
            if let Some(model) = model_number {
                return match model / 1000 {
                    7 => match model % 10 {
                        1 => ZenGen::Zen1,
                        2 => ZenGen::Zen2,
                        3 => ZenGen::Zen3,
                        _ => ZenGen::Zen2,
                    },
                    9 => match model % 10 {
                        4 => ZenGen::Zen4,
                        5 => ZenGen::Zen5,
                        _ => ZenGen::Zen4,
                    },
                    _ => ZenGen::Unknown,
                };
            }
        }
        AmdSegment::Threadripper | AmdSegment::ThreadripperPro => {
            if let Some(model) = model_number {
                return match model / 1000 {
                    1 => ZenGen::Zen1,
                    2 => ZenGen::ZenPlus,
                    3 => ZenGen::Zen2,
                    5 => ZenGen::Zen3,
                    7 => ZenGen::Zen4,
                    9 => ZenGen::Zen5,
                    _ => ZenGen::Unknown,
                };
            }
        }
        AmdSegment::Athlon => {
            // 200GE/220GE/240GE are Zen 1 (Raven Ridge), 3000G is Zen+.
            if let Some(model) = model_number {
                return if model >= 300 {
                    ZenGen::ZenPlus
                } else {
                    ZenGen::Zen1
                };
            }
        }
        _ => {
            if let Some(model) = model_number {
                return match model / 1000 {
                    1 => ZenGen::Zen1,
                    2 => ZenGen::ZenPlus,
                    3 | 4 => ZenGen::Zen2,
                    5 => ZenGen::Zen3,
                    6 => ZenGen::Zen3Plus,
                    7 | 8 => ZenGen::Zen4,
                    9 => ZenGen::Zen5,
                    _ => ZenGen::Unknown,
                };
            }
        }
    }

    // Fallback: CPUID family. Family 0x17 = Zen 1..Zen 2, 0x19 = Zen 3..4,
    // 0x1A = Zen 5. Ambiguous cases stay at the newest safe label.
    match cpuid.family {
        0x17 => ZenGen::Zen2,
        0x19 => {
            if cpuid.model >= 0x60 {
                ZenGen::Zen4
            } else {
                ZenGen::Zen3
            }
        }
        0x1A => ZenGen::Zen5,
        _ => ZenGen::Unknown,
    }
}

fn codename_for(
    segment: AmdSegment,
    zen: ZenGen,
    model_number: Option<u32>,
    upper: &str,
) -> String {
    let mobile = segment == AmdSegment::Ryzen3
        || segment == AmdSegment::Ryzen5
        || segment == AmdSegment::Ryzen7
        || segment == AmdSegment::Ryzen9;
    let mobile_suffix = ["H", "HS", "U", "HX"].iter().any(|s| upper.ends_with(s));

    if let Some(model) = model_number {
        let series = model / 1000;
        if mobile && (mobile_suffix || matches!(series, 4 | 6 | 8)) {
            let name = match series {
                4 => "Renoir",
                5 => "Cezanne / Lucienne",
                6 => "Rembrandt",
                7 => "Dragon Range / Phoenix",
                8 => "Hawk Point",
                9 => "Strix Point",
                _ => "",
            };
            if !name.is_empty() {
                return name.into();
            }
        }
    }

    let name = match (segment, zen) {
        (AmdSegment::Threadripper | AmdSegment::ThreadripperPro, ZenGen::Zen1) => "Whitehaven",
        (AmdSegment::Threadripper | AmdSegment::ThreadripperPro, ZenGen::ZenPlus) => "Colfax",
        (AmdSegment::Threadripper | AmdSegment::ThreadripperPro, ZenGen::Zen2) => "Castle Peak",
        (AmdSegment::Threadripper | AmdSegment::ThreadripperPro, ZenGen::Zen3) => "Chagall",
        (AmdSegment::Threadripper | AmdSegment::ThreadripperPro, ZenGen::Zen4) => "Storm Peak",
        (AmdSegment::Threadripper | AmdSegment::ThreadripperPro, ZenGen::Zen5) => "Shimada Peak",
        (AmdSegment::Epyc, ZenGen::Zen1) => "Naples",
        (AmdSegment::Epyc, ZenGen::ZenPlus) => "Naples",
        (AmdSegment::Epyc, ZenGen::Zen2) => "Rome",
        (AmdSegment::Epyc, ZenGen::Zen3) => "Milan",
        (AmdSegment::Epyc, ZenGen::Zen4) => "Genoa / Bergamo",
        (AmdSegment::Epyc, ZenGen::Zen5) => "Turin",
        (_, ZenGen::Zen1) => "Summit Ridge",
        (_, ZenGen::ZenPlus) => "Pinnacle Ridge",
        (_, ZenGen::Zen2) => "Matisse",
        (_, ZenGen::Zen3) => "Vermeer",
        (_, ZenGen::Zen3Plus) => "Warhol",
        (_, ZenGen::Zen4) => "Raphael",
        (_, ZenGen::Zen5) => "Granite Ridge",
        (_, ZenGen::Unknown) => "AMD Zen",
    };
    name.into()
}

/// Strip the noisy vendor / core-count tail from a marketing name.
fn clean_name(name: &str) -> String {
    let mut s = name.trim();
    for prefix in ["AMD ", "AuthenticAMD "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
        }
    }
    for suffix in [
        " 64-Core Processor",
        " 32-Core Processor",
        " 24-Core Processor",
        " 16-Core Processor",
        " 12-Core Processor",
        " 8-Core Processor",
        " 6-Core Processor",
        " 4-Core Processor",
        " 2-Core Processor",
        " Processor",
    ] {
        if let Some(rest) = s.strip_suffix(suffix) {
            s = rest;
            break;
        }
    }
    s.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_topo(l3_groups: usize, cores_per_group: usize) -> CpuTopology {
        let mut cores = Vec::new();
        let mut l3 = Vec::new();
        let mut bit = 0u64;
        for g in 0..l3_groups {
            let mut mask = 0u64;
            for _ in 0..cores_per_group {
                let primary = 1u64 << (bit % 64);
                mask |= primary;
                cores.push(crate::cpu::CoreSlot {
                    full_mask: if bit + 1 < 64 {
                        primary | (primary << 1)
                    } else {
                        primary
                    },
                    primary_mask: primary,
                    efficiency_class: 0,
                    l3_index: g,
                    l2_index: 0,
                    l2_shared: false,
                });
                bit += 2;
            }
            l3.push(crate::cpu::CacheGroup {
                level: 3,
                size_kb: 32 * 1024,
                mask,
            });
        }
        CpuTopology {
            logical_cores: cores.len() * 2,
            cores,
            l2: Vec::new(),
            l3,
            numa_nodes: 1,
            measured: true,
        }
    }

    #[test]
    fn detects_5700x_as_zen3_single_ccd() {
        let topo = fake_topo(1, 8);
        let p = detect(
            "AMD Ryzen 7 5700X 8-Core Processor",
            "AuthenticAMD Family 25 Model 33 Stepping 0",
            &topo,
        );
        assert_eq!(p.segment, AmdSegment::Ryzen7);
        assert_eq!(p.zen, ZenGen::Zen3);
        assert_eq!(p.ccd_count, 1);
        assert_eq!(p.ccx_count, 1);
        assert!(!p.is_x3d);
        assert!(!p.x3d_dual_ccd);
    }

    #[test]
    fn detects_7950x3d_as_dual_ccd_vcache() {
        let topo = fake_topo(2, 8);
        let p = detect(
            "AMD Ryzen 9 7950X3D 16-Core Processor",
            "AuthenticAMD Family 25 Model 97 Stepping 2",
            &topo,
        );
        assert_eq!(p.segment, AmdSegment::Ryzen9);
        assert_eq!(p.zen, ZenGen::Zen4);
        assert_eq!(p.ccd_count, 2);
        assert!(p.is_x3d && p.x3d_dual_ccd);
        assert_eq!(p.vcache_masks.len(), 8);
        assert_eq!(p.freq_masks.len(), 8);
    }

    #[test]
    fn detects_epyc_genoa_zen4() {
        let topo = fake_topo(12, 8);
        let p = detect(
            "AMD EPYC 9654 96-Core Processor",
            "AuthenticAMD Family 25 Model 17 Stepping 1",
            &topo,
        );
        assert_eq!(p.segment, AmdSegment::Epyc);
        assert_eq!(p.zen, ZenGen::Zen4);
        assert_eq!(p.ccd_count, 12);
        assert!(p.is_hedt());
    }
}
