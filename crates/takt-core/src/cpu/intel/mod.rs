//! Intel back end: P/E-core hybrid layout, Xeon LLC/NUMA, Speed Shift and
//! `PERFBOOSTMODE` power policy.
//!
//! Hybrid detection does not trust a single source: the efficiency classes
//! reported by `GetLogicalProcessorInformationEx` are cross-checked against SMT
//! siblings and shared L2 slices, because Windows reports the classes
//! differently on different hybrid generations.

pub mod affinity;
pub mod detect;
pub mod mitigations;
pub mod power;
pub mod tweaks;

pub use detect::{IntelProfile, IntelSegment};
