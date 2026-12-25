//! Intel detection: segment, generation, P/E split, LLC/NUMA topology.
//!
//! Generation is resolved from CPUID model (registry `Identifier`) first and
//! only then from the marketing name, because the name is localized on some
//! OEM images while `Identifier` never is.

use serde::{Deserialize, Serialize};

use crate::cpu::common::{model_number, parse_identifier, CpuId};
use crate::cpu::CpuTopology;

/// Intel product line.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntelSegment {
    CoreI3,
    CoreI5,
    CoreI7,
    CoreI9,
    CoreUltra5,
    CoreUltra7,
    CoreUltra9,
    Xeon,
    Pentium,
    Celeron,
    Unknown,
}

impl IntelSegment {
    pub fn label_ru(self) -> &'static str {
        match self {
            IntelSegment::CoreI3 => "Core i3",
            IntelSegment::CoreI5 => "Core i5",
            IntelSegment::CoreI7 => "Core i7",
            IntelSegment::CoreI9 => "Core i9",
            IntelSegment::CoreUltra5 => "Core Ultra 5",
            IntelSegment::CoreUltra7 => "Core Ultra 7",
            IntelSegment::CoreUltra9 => "Core Ultra 9",
            IntelSegment::Xeon => "Xeon",
            IntelSegment::Pentium => "Pentium",
            IntelSegment::Celeron => "Celeron",
            IntelSegment::Unknown => "Intel CPU",
        }
    }

    pub fn is_core(self) -> bool {
        matches!(
            self,
            IntelSegment::CoreI3
                | IntelSegment::CoreI5
                | IntelSegment::CoreI7
                | IntelSegment::CoreI9
        )
    }
}

/// Everything the rest of the program needs to know about an Intel CPU.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntelProfile {
    /// Marketing class without the OEM noise: `Core i7-13700K`, `Xeon Gold 6338`.
    pub class_ru: String,
    pub segment: IntelSegment,
    /// Micro-architecture name (`Alder Lake`, `Sapphire Rapids`, …).
    pub family_name: String,
    /// Core generation (12, 13, 14) or Xeon Scalable generation (2..6).
    pub generation: Option<u8>,
    /// Heterogeneous P/E layout.
    pub is_hybrid: bool,
    pub p_cores: usize,
    pub e_cores: usize,
    /// Primary-thread masks of performance cores, in kernel order.
    pub p_masks: Vec<u64>,
    /// Primary-thread masks of efficiency cores.
    pub e_masks: Vec<u64>,
    /// Number of L3/LLC instances (one per cluster on hybrid parts).
    pub llc_count: usize,
    pub numa_nodes: u32,
    pub is_xeon: bool,
    /// HEDT / X-series / Xeon-W style part (no hybrid, many LLCs).
    pub is_hedt: bool,
    /// TSX was still enabled in microcode on some HEDT/Xeon SKUs.
    pub has_tsx: bool,
    /// AVX-512 exists on Xeon / HEDT and 11th-gen Core, fused off on Alder
    /// Lake and later consumer parts.
    pub has_avx512: bool,
    pub cpuid: CpuId,
}

impl IntelProfile {
    /// `"8P + 4E · 12 ядер / 20 потоков"` or `"8 / 16 · 1 LLC"`.
    pub fn cores_text_ru(&self, topo: &CpuTopology) -> String {
        let threads = topo.logical_cores.max(topo.physical_cores());
        if self.is_hybrid {
            format!(
                "{}P + {}E · {} / {}",
                self.p_cores,
                self.e_cores,
                topo.physical_cores(),
                threads
            )
        } else {
            format!(
                "{} / {} · {} LLC",
                topo.physical_cores(),
                threads,
                self.llc_count
            )
        }
    }

    pub fn topology_lines(&self, topo: &CpuTopology) -> Vec<(&'static str, String)> {
        let mut lines = if self.is_hybrid {
            vec![
                ("P / E ядра", format!("{} / {}", self.p_cores, self.e_cores)),
                ("LLC / кластеры", self.llc_count.to_string()),
            ]
        } else {
            vec![("LLC / кластеры", self.llc_count.to_string())]
        };
        let l3_mb = topo.l3_total_mb();
        if l3_mb > 0 {
            lines.push(("L3", format!("{l3_mb} МБ")));
        }
        if self.numa_nodes > 1 {
            lines.push(("NUMA", self.numa_nodes.to_string()));
        }
        lines
    }

    /// `"Raptor Lake · 13-е поколение"`, `"Sapphire Rapids · Xeon Scalable 4-го поколения"`.
    pub fn generation_text_ru(&self) -> String {
        let gen = match (self.segment, self.generation) {
            (IntelSegment::Xeon, Some(g)) => format!("Xeon Scalable {g}-го поколения"),
            (
                IntelSegment::CoreUltra5 | IntelSegment::CoreUltra7 | IntelSegment::CoreUltra9,
                Some(g),
            ) => {
                format!("Core Ultra {g}-е поколение")
            }
            (_, Some(g)) => format!("{g}-е поколение"),
            (_, None) => "поколение не определено".to_string(),
        };
        if self.family_name.is_empty() {
            gen
        } else {
            format!("{} · {}", self.family_name, gen)
        }
    }

    pub fn is_mobile(&self) -> bool {
        // Mobile SKUs end in H / HX / U / P / V and have no -K/-F/-T suffix.
        let upper = self.class_ru.to_uppercase();
        let tail = upper.rsplit(' ').next().unwrap_or("");
        tail.ends_with('H')
            || tail.ends_with("HX")
            || tail.ends_with('U')
            || tail.ends_with('P')
            || tail.ends_with('V')
    }
}

/// Detect an Intel profile.
pub fn detect(name: &str, identifier: &str, topo: &CpuTopology) -> IntelProfile {
    let upper = name.to_uppercase();
    let cpuid = parse_identifier(identifier);
    let (family_name, table_gen) = architecture_from_model(cpuid.model);

    let segment = segment_from_name(&upper);
    let is_xeon = segment == IntelSegment::Xeon || upper.contains("XEON");
    let gen_from_name = generation_from_name(&upper, segment);
    // The model table is authoritative for server parts (Xeon Scalable
    // numbering changed across generations), while consumer names encode the
    // generation directly and are more reliable than the shared CPUID model
    // (e.g. model 158 covers both Kaby Lake and Coffee Lake).
    let generation = match segment {
        IntelSegment::Xeon
        | IntelSegment::CoreUltra5
        | IntelSegment::CoreUltra7
        | IntelSegment::CoreUltra9 => table_gen.or(gen_from_name),
        _ if segment.is_core() => gen_from_name.or(table_gen),
        _ => table_gen.or(gen_from_name),
    };

    let is_hedt = is_xeon
        || upper.contains("XEON W")
        || name_has_hedt_suffix(&upper)
        || matches!(family_name, "Skylake-X" | "Cascade Lake-X");

    let (p_masks, e_masks, is_hybrid) = if is_xeon || is_hedt {
        // Xeon (and X-series HEDT) is a homogeneous design: every core is a
        // performance core, so P/E routing does not apply even if the kernel
        // reports mixed efficiency classes on virtualised hosts.
        (topo.primary_masks(), Vec::new(), false)
    } else {
        split_p_cores(topo)
    };
    let p_cores = p_masks.len();
    let e_cores = e_masks.len();

    let has_avx512 = is_xeon
        || is_hedt
        || matches!(generation, Some(11))
        || matches!(
            family_name,
            "Skylake-X" | "Ice Lake" | "Ice Lake-SP" | "Tiger Lake"
        );
    let has_tsx = is_hedt && !is_hybrid;

    IntelProfile {
        class_ru: clean_name(name),
        segment,
        family_name: family_name.to_string(),
        generation,
        is_hybrid,
        p_cores,
        e_cores,
        p_masks,
        e_masks,
        llc_count: topo.l3.len().max(1),
        numa_nodes: topo.numa_nodes,
        is_xeon,
        is_hedt,
        has_tsx,
        has_avx512,
        cpuid,
    }
}

/// Split physical cores into P and E sets.
///
/// Returns `(p_masks, e_masks, is_hybrid)`. `is_hybrid` is only true when both
/// sets are non-empty — a homogeneous CPU always lands in `p_masks`.
fn split_p_cores(topo: &CpuTopology) -> (Vec<u64>, Vec<u64>, bool) {
    let classes = topo.efficiency_classes();
    if classes.len() <= 1 || topo.cores.is_empty() {
        return (topo.primary_masks(), Vec::new(), false);
    }

    // 1) P-cores are the ones with SMT siblings.
    let mut p = topo.smt_primary_masks();

    // 2) Hyper-Threading disabled in BIOS: P-cores have a dedicated L2 slice,
    //    E-cores share one L2 between four cores.
    if p.is_empty() {
        p = topo
            .cores
            .iter()
            .filter(|c| !c.l2_shared)
            .map(|c| c.primary_mask)
            .collect();
    }

    // 3) Last resort: E-cores carry the larger efficiency class.
    if p.is_empty() {
        let max_class = *classes.last().unwrap_or(&0);
        p = topo
            .cores
            .iter()
            .filter(|c| c.efficiency_class < max_class)
            .map(|c| c.primary_mask)
            .collect();
    }

    let all = topo.primary_masks();
    let e: Vec<u64> = all.iter().copied().filter(|m| !p.contains(m)).collect();
    if p.is_empty() || e.is_empty() {
        (all, Vec::new(), false)
    } else {
        (p, e, true)
    }
}

fn segment_from_name(upper: &str) -> IntelSegment {
    if upper.contains("XEON") {
        return IntelSegment::Xeon;
    }
    if upper.contains("CORE ULTRA 9") || upper.contains("ULTRA 9") {
        return IntelSegment::CoreUltra9;
    }
    if upper.contains("CORE ULTRA 7") || upper.contains("ULTRA 7") {
        return IntelSegment::CoreUltra7;
    }
    if upper.contains("CORE ULTRA 5") || upper.contains("ULTRA 5") {
        return IntelSegment::CoreUltra5;
    }
    for (needle, segment) in [
        (["CORE I9", "CORE(TM) I9", "I9-"], IntelSegment::CoreI9),
        (["CORE I7", "CORE(TM) I7", "I7-"], IntelSegment::CoreI7),
        (["CORE I5", "CORE(TM) I5", "I5-"], IntelSegment::CoreI5),
        (["CORE I3", "CORE(TM) I3", "I3-"], IntelSegment::CoreI3),
    ] {
        if needle.iter().any(|n| upper.contains(n)) {
            return segment;
        }
    }
    // Bare "i7-..." names appear after the (R)/(TM) cleanup on some images.
    if upper.contains("PENTIUM") {
        return IntelSegment::Pentium;
    }
    if upper.contains("CELERON") {
        return IntelSegment::Celeron;
    }
    IntelSegment::Unknown
}

fn name_has_hedt_suffix(upper: &str) -> bool {
    // i9-10980XE, i7-7820X, i9-9960X
    upper.contains("XE ") || (upper.ends_with('X') && upper.contains("I9-"))
}

/// Micro-architecture table keyed by CPUID model (Intel Family 6).
///
/// Returns `(codename, generation)`. Generation is the Core generation for
/// consumer parts and the Xeon Scalable generation for server parts.
fn architecture_from_model(model: u32) -> (&'static str, Option<u8>) {
    match model {
        0x1A | 0x1E | 0x1F | 0x2E => ("Nehalem", Some(1)),
        0x25 | 0x2C | 0x2F => ("Westmere", Some(1)),
        0x2A | 0x2D => ("Sandy Bridge", Some(2)),
        0x3A | 0x3E => ("Ivy Bridge", Some(3)),
        0x3C | 0x3F | 0x45 | 0x46 => ("Haswell", Some(4)),
        0x3D | 0x47 | 0x4F | 0x56 => ("Broadwell", Some(5)),
        0x4E | 0x5E => ("Skylake", Some(6)),
        0x55 => ("Skylake-X", Some(6)),
        0x8E | 0x9E => ("Kaby Lake / Coffee Lake", Some(7)),
        0x66 => ("Cannon Lake / Comet Lake", Some(10)),
        0xA5 | 0xA6 => ("Comet Lake", Some(10)),
        0x7D | 0x7E => ("Ice Lake", Some(10)),
        0x6A | 0x6C => ("Ice Lake-SP", Some(3)),
        0x8C | 0x8D => ("Tiger Lake", Some(11)),
        0x97 | 0x9A => ("Alder Lake", Some(12)),
        0xB7 => ("Raptor Lake", Some(13)),
        0xBA => ("Raptor Lake-P", Some(13)),
        0xAA => ("Meteor Lake", Some(1)),
        0xBD => ("Lunar Lake", Some(2)),
        0x8F => ("Sapphire Rapids", Some(4)),
        0xCF => ("Emerald Rapids", Some(5)),
        0xAD => ("Granite Rapids", Some(6)),
        0xAF => ("Sierra Forest", Some(6)),
        0x9C => ("Jasper Lake", None),
        0x86 | 0x96 => ("Tremont / Gracemont", None),
        _ => ("", None),
    }
}

/// Generation from the marketing name — only used when the CPUID table missed.
fn generation_from_name(upper: &str, segment: IntelSegment) -> Option<u8> {
    match segment {
        IntelSegment::CoreUltra5 | IntelSegment::CoreUltra7 | IntelSegment::CoreUltra9 => {
            // "Core Ultra 7 155H" -> 1st gen; "Core Ultra 7 258V" -> 2nd gen.
            let model = model_number(upper)?;
            Some(if model / 100 >= 2 { 2 } else { 1 })
        }
        IntelSegment::Xeon => {
            // "Xeon Gold 6338" -> 3rd gen Scalable; "E5-2680 v4" -> v4.
            if let Some(pos) = upper.find(" V") {
                if let Ok(v) = upper[pos + 2..].split_whitespace().next()?.parse::<u8>() {
                    return Some(v + 1);
                }
            }
            let model = model_number(upper)?;
            if (5000..10000).contains(&model) {
                // 6xxx/5xxx/8xxx/9xxx: the second digit is the generation.
                let second = (model / 100) % 10;
                Some(second.clamp(1, 6) as u8)
            } else {
                None
            }
        }
        _ if segment.is_core() => {
            // "12th Gen ... i7-12700K" or "i7-12700K".
            if let Some(gen) = generation_from_name_prefix(upper) {
                return Some(gen);
            }
            // i7-12700 -> 12, i7-10700 -> 10, i7-9900 -> 9, i7-970 -> 1.
            let model = model_number(upper)?;
            let digits = model.to_string();
            match digits.len() {
                5 => digits[..2].parse::<u8>().ok(),
                4 => digits[..1].parse::<u8>().ok(),
                3 => Some(1),
                _ => None,
            }
        }
        _ => None,
    }
}

fn generation_from_name_prefix(upper: &str) -> Option<u8> {
    // "12TH GEN INTEL(R) CORE(TM)" -> 12
    let marker = upper.find("TH GEN ").or_else(|| upper.find("ST GEN "))?;
    let before = &upper[..marker];
    let digits: String = before
        .chars()
        .rev()
        .take_while(|c| c.is_ascii_digit())
        .collect::<String>()
        .chars()
        .rev()
        .collect();
    digits.parse().ok()
}

/// Strip `(R)/(TM)`, `Nth Gen`, `Intel`, `CPU @ 2.00GHz` noise from the name.
fn clean_name(name: &str) -> String {
    let mut s = name
        .replace("(R)", "")
        .replace("(TM)", "")
        .replace("(C)", "")
        .replace("Intel ", "")
        .replace("Intel", "");
    // Cut the clock-speed tail.
    if let Some(pos) = s.find('@') {
        s.truncate(pos);
    }
    // Drop a leading "12th Gen " / "1st Gen " / "2nd Gen " / "3rd Gen " prefix.
    if let Some(pos) = s.find(" Gen ") {
        let prefix = s[..pos].trim_start();
        let digits_len = prefix.chars().take_while(|c| c.is_ascii_digit()).count();
        let suffix = prefix[digits_len..].to_ascii_lowercase();
        if digits_len > 0 && matches!(suffix.as_str(), "" | "st" | "nd" | "rd" | "th") {
            s = s[pos + 5..].to_string();
        }
    }
    let s = s.replace(" CPU", " ");
    let s = s.split_whitespace().collect::<Vec<_>>().join(" ");
    s.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpu::{CacheGroup, CoreSlot, CpuTopology};

    fn hybrid_topo() -> CpuTopology {
        // 8 P-cores (2 threads each, dedicated L2) + 4 E-cores (1 thread,
        // shared L2 per 4 cores), two L3 clusters of 8+8 MB.
        let mut cores = Vec::new();
        let mut bit = 0u64;
        for _ in 0..8 {
            let primary = 1u64 << bit;
            cores.push(CoreSlot {
                full_mask: primary | (primary << 1),
                primary_mask: primary,
                efficiency_class: 0,
                l3_index: 0,
                l2_index: 0,
                l2_shared: false,
            });
            bit += 2;
        }
        for _ in 0..4 {
            let primary = 1u64 << bit;
            cores.push(CoreSlot {
                full_mask: primary,
                primary_mask: primary,
                efficiency_class: 1,
                l3_index: 1,
                l2_index: 1,
                l2_shared: true,
            });
            bit += 1;
        }
        CpuTopology {
            logical_cores: bit as usize,
            cores,
            l2: vec![
                CacheGroup {
                    level: 2,
                    size_kb: 1280,
                    mask: 0x00FF_FFFF,
                },
                CacheGroup {
                    level: 2,
                    size_kb: 2048,
                    mask: 0x0F00_0000,
                },
            ],
            l3: vec![
                CacheGroup {
                    level: 3,
                    size_kb: 30 * 1024,
                    mask: 0x00FF_FFFF,
                },
                CacheGroup {
                    level: 3,
                    size_kb: 8 * 1024,
                    mask: 0x0F00_0000,
                },
            ],
            numa_nodes: 1,
            measured: true,
        }
    }

    #[test]
    fn detects_alder_lake_hybrid() {
        let topo = hybrid_topo();
        let p = detect(
            "12th Gen Intel(R) Core(TM) i7-12700K",
            "Intel64 Family 6 Model 151 Stepping 2",
            &topo,
        );
        assert_eq!(p.segment, IntelSegment::CoreI7);
        assert_eq!(p.family_name, "Alder Lake");
        assert_eq!(p.generation, Some(12));
        assert!(p.is_hybrid);
        assert_eq!(p.p_cores, 8);
        assert_eq!(p.e_cores, 4);
        assert!(!p.e_masks.contains(&1), "core 0 must be a P-core");
    }

    #[test]
    fn detects_xeon_sapphire_rapids() {
        let topo = hybrid_topo();
        let p = detect(
            "Intel(R) Xeon(R) Gold 6438Y+",
            "Intel64 Family 6 Model 143 Stepping 8",
            &topo,
        );
        assert_eq!(p.segment, IntelSegment::Xeon);
        assert_eq!(p.family_name, "Sapphire Rapids");
        assert_eq!(p.generation, Some(4));
        assert!(p.is_xeon && p.is_hedt);
        assert!(!p.is_hybrid, "Xeon is homogeneous even if classes differ");
    }

    #[test]
    fn detects_13700k_generation_from_name() {
        let topo = hybrid_topo();
        let p = detect(
            "13th Gen Intel(R) Core(TM) i5-13600K",
            "Intel64 Family 6 Model 183 Stepping 1",
            &topo,
        );
        assert_eq!(p.segment, IntelSegment::CoreI5);
        assert_eq!(p.generation, Some(13));
        assert_eq!(p.class_ru, "Core i5-13600K");
    }

    #[test]
    fn name_cleanup_strips_clock_and_vendor() {
        assert_eq!(
            clean_name("Intel(R) Core(TM) i9-9900K CPU @ 3.60GHz"),
            "Core i9-9900K"
        );
        assert_eq!(
            clean_name("Intel(R) Xeon(R) Gold 6338 CPU @ 2.00GHz"),
            "Xeon Gold 6338"
        );
    }
}
