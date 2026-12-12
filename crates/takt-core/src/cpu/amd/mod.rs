//! AMD back end: Zen generations, CCX/CCD split, 3D V-Cache routing, CPPC.
//!
//! Detection is name + `Identifier` + measured L3 topology. The codename is a
//! heuristic (Windows does not expose it), everything topology-related is
//! measured.

pub mod affinity;
pub mod detect;
pub mod mitigations;
pub mod power;
pub mod tweaks;

pub use detect::{AmdProfile, AmdSegment, ZenGen};
