//! Shared helpers for the AMD and Intel back ends: CPUID identifier parsing,
//! affinity-mask arithmetic and transactional `powercfg` plumbing.
//!
//! Nothing here is vendor-specific — [`super::amd`] and [`super::intel`] both
//! build on this module.

use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::types::TweakState;
use crate::winutil::{powercfg_ac_index, run_cmd};

/// Family/model/stepping decoded from the registry `Identifier` value
/// (`"AuthenticAMD Family 25 Model 33 Stepping 0"`,
/// `"Intel64 Family 6 Model 151 Stepping 2"`).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct CpuId {
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
    pub ext_family: u32,
    pub ext_model: u32,
}

impl CpuId {
    /// True when the registry string was parsed into something meaningful.
    pub fn is_known(self) -> bool {
        self.family != 0
    }

    /// Intel reports `Family 6` for everything from Pentium Pro to Arrow Lake;
    /// the real generation lives in the model number.
    pub fn model_u32(self) -> u32 {
        self.model
    }
}

/// Parse the `Identifier` registry value into a [`CpuId`].
pub fn parse_identifier(raw: &str) -> CpuId {
    let mut id = CpuId::default();
    let mut words = raw.split_whitespace();
    while let Some(word) = words.next() {
        let key = word.to_ascii_lowercase();
        let value = match words.next() {
            Some(v) => v,
            None => break,
        };
        let parsed = value.parse::<u32>().ok();
        match key.as_str() {
            "family" => id.family = parsed.unwrap_or(0),
            "model" => id.model = parsed.unwrap_or(0),
            "stepping" => id.stepping = parsed.unwrap_or(0),
            _ => {}
        }
    }
    id
}

/// Keep the lowest set bit of a core mask (the primary SMT thread).
pub fn primary_bit(mask: u64) -> u64 {
    if mask == 0 {
        0
    } else {
        1u64 << mask.trailing_zeros()
    }
}

/// Little-endian affinity bytes, trimmed to the shortest valid length — the
/// format Windows expects for `AssignmentSetOverride`.
pub fn mask_bytes(mask: u64) -> Vec<u8> {
    let le = mask.to_le_bytes();
    let mut len = 8usize;
    while len > 1 && le[len - 1] == 0 {
        len -= 1;
    }
    le[..len].to_vec()
}

/// Rotate a list so `slot` picks a different element each call while keeping
/// the relative order inside every group.
pub fn rotate<T: Clone>(items: &[T], slot: usize) -> Vec<T> {
    if items.is_empty() {
        return Vec::new();
    }
    let start = slot % items.len();
    items[start..]
        .iter()
        .chain(items[..start].iter())
        .cloned()
        .collect()
}

/// Interleave per-group lists (CCX/CCD/LLC) so consecutive picks land in
/// different cache domains.
pub fn interleave(groups: &[Vec<u64>]) -> Vec<u64> {
    let mut out = Vec::new();
    let depth = groups.iter().map(Vec::len).max().unwrap_or(0);
    for i in 0..depth {
        for group in groups {
            if let Some(mask) = group.get(i) {
                out.push(*mask);
            }
        }
    }
    out
}

// --- powercfg -------------------------------------------------------------

/// Run `powercfg /setacvalueindex SCHEME_CURRENT <subgroup> <setting> <value>`.
pub fn set_ac_value(subgroup: &str, setting: &str, value: &str) -> Result<()> {
    run_cmd(
        "powercfg",
        &[
            "-setacvalueindex",
            "SCHEME_CURRENT",
            subgroup,
            setting,
            value,
        ],
    )?;
    Ok(())
}

/// Same as [`set_ac_value`] but remembers the previous AC index so the
/// transactional rollback can restore the exact value.
///
/// In dry-run mode nothing is recorded and nothing is executed.
pub fn record_and_set(
    rec: &mut BackupRecorder,
    subgroup: &str,
    setting: &str,
    note: &str,
    value: &str,
) -> Result<()> {
    if rec.dry_run {
        return Ok(());
    }
    if powercfg_ac_index(subgroup, setting).is_none() {
        // Hidden settings are not readable/assignable until unhidden.
        unhide(subgroup, setting);
    }
    rec.record_powercfg_restore(subgroup, setting, note);
    set_ac_value(subgroup, setting, value)
}

/// Remember the active scheme (needed before any edit inside it).
pub fn remember_scheme(rec: &mut BackupRecorder) {
    if !rec.dry_run {
        rec.record_active_power_scheme();
    }
}

/// `powercfg /setactive SCHEME_CURRENT` — makes the edited indices live.
pub fn activate(rec: &mut BackupRecorder) -> Result<()> {
    if rec.dry_run {
        return Ok(());
    }
    run_cmd("powercfg", &["-setactive", "SCHEME_CURRENT"])?;
    Ok(())
}

/// Unhide a power setting (`powercfg -attributes <subgroup> <setting> -ATTRIB_HIDE`).
pub fn unhide(subgroup: &str, setting: &str) {
    let _ = run_cmd(
        "powercfg",
        &["-attributes", subgroup, setting, "-ATTRIB_HIDE"],
    );
}

/// Compare the live AC index of a setting with `expected`.
pub fn state_of(subgroup: &str, setting: &str, expected: u32) -> TweakState {
    match powercfg_ac_index(subgroup, setting) {
        Some(v) if v == expected => TweakState::Applied,
        Some(_) => TweakState::NotApplied,
        None => TweakState::Unknown,
    }
}

/// Fold several per-setting states into one (Applied only if every setting is
/// applied, Unknown only if none could be read).
pub fn fold_states(states: &[TweakState]) -> TweakState {
    if states.is_empty() {
        return TweakState::Unknown;
    }
    if states.iter().all(|s| *s == TweakState::Applied) {
        TweakState::Applied
    } else if states.iter().all(|s| *s == TweakState::Unknown) {
        TweakState::Unknown
    } else if states.iter().any(|s| *s == TweakState::Applied) {
        TweakState::Partial
    } else {
        TweakState::NotApplied
    }
}

/// Extract the leading decimal number of a model string
/// (`"i7-13700K"` -> `Some("13700")`, `"Ryzen 7 5700X" -> Some("5700")`).
pub fn leading_digits(s: &str) -> Option<&str> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let rest = &s[start..];
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    Some(&rest[..end])
}

/// Numeric model suffix after the dash (`"i7-13700K"` -> 13700).
pub fn model_number(s: &str) -> Option<u32> {
    let dash = s.rfind('-')?;
    let tail = &s[dash + 1..];
    let digits = leading_digits(tail)?;
    digits.parse::<u32>().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identifier_parsing_amd_and_intel() {
        let amd = parse_identifier("AuthenticAMD Family 25 Model 33 Stepping 0");
        assert_eq!(amd.family, 25);
        assert_eq!(amd.model, 33);
        let intel = parse_identifier("Intel64 Family 6 Model 151 Stepping 2");
        assert_eq!(intel.family, 6);
        assert_eq!(intel.model, 151);
        assert_eq!(parse_identifier("garbage").family, 0);
    }

    #[test]
    fn mask_helpers_trim_and_primary() {
        assert_eq!(primary_bit(0b1011_0000), 0b1_0000);
        assert_eq!(mask_bytes(0b1_0000), vec![0x10]);
        assert_eq!(mask_bytes(0x1_0000), vec![0x00, 0x00, 0x01]);
        assert_eq!(
            interleave(&[vec![1, 5], vec![2, 6], vec![3, 7]]),
            vec![1, 2, 3, 5, 6, 7]
        );
        assert_eq!(rotate(&[1u64, 2, 3], 1), vec![2, 3, 1]);
    }

    #[test]
    fn fold_states_basics() {
        use TweakState::*;
        assert_eq!(fold_states(&[Applied, Applied]), Applied);
        assert_eq!(fold_states(&[Unknown, Unknown]), Unknown);
        assert_eq!(fold_states(&[Applied, NotApplied]), Partial);
        assert_eq!(fold_states(&[NotApplied, NotApplied]), NotApplied);
    }
}
