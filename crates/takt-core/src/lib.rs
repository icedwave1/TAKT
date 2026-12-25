pub mod backup;
pub mod booster;
pub mod cpu;
pub mod elevation;
pub mod error;
pub mod hardware;
pub mod modules;
pub mod types;
pub mod winutil;

pub use backup::{rollback_snapshot, BackupRecorder, BackupSnapshot};
pub use booster::{
    purge_standby_list, set_game_ifeo_priority, set_timer_resolution, BoosterConfig, BoosterStatus,
    GameBooster,
};
pub use cpu::{CpuProfile, CpuTopology, CpuVendor};
pub use elevation::{check_elevation, impersonate_trusted_installer, ElevationStatus};
pub use error::{Error, Result};
pub type TaktError = Error;
pub use hardware::HardwareProfile;
pub use types::*;

use std::path::PathBuf;

/// High-level facade for `takt-app` UI to inspect, apply, backup, and rollback tweaks.
pub struct TaktEngine {
    pub hardware: HardwareProfile,
    pub elevation: ElevationStatus,
    pub backup_dir: PathBuf,
}

impl TaktEngine {
    pub fn new() -> Self {
        Self {
            hardware: HardwareProfile::detect(),
            elevation: check_elevation(),
            backup_dir: BackupSnapshot::default_dir(),
        }
    }

    pub fn modules(&self) -> Vec<ModuleInfo> {
        modules::all_modules(&self.hardware)
    }

    pub fn inspect(&self, tweak_id: &str) -> TweakState {
        modules::inspect_tweak(tweak_id, &self.hardware)
    }

    pub fn tweaks_for_tier(&self, tier: Tier) -> Vec<String> {
        modules::tweaks_for_tier(tier, &self.hardware)
    }

    /// Create backup (Restore Point + BCD export + pre-change registry/services/tasks),
    /// then apply selected tweaks. Returns `(ApplyReport, Option<PathBuf>)` where `PathBuf`
    /// is the saved JSON snapshot path for 1-click rollback.
    pub fn apply_tweaks(
        &self,
        tweak_ids: &[String],
        label: &str,
        create_restore_point: bool,
        dry_run: bool,
    ) -> (ApplyReport, Option<PathBuf>) {
        let mut rec = BackupRecorder::new(label, dry_run);

        if create_restore_point && !dry_run {
            let _ = rec.create_system_restore_point();
        }
        if !dry_run {
            let _ = rec.backup_bcd(&self.backup_dir);
        }

        // Impersonate TrustedInstaller if possible so protected keys succeed
        let ti_guard = if !dry_run && self.elevation.is_admin {
            impersonate_trusted_installer().ok()
        } else {
            None
        };

        let all_specs = modules::all_tweaks(&self.hardware);
        let mut report = ApplyReport {
            dry_run,
            ..Default::default()
        };

        for id in tweak_ids {
            let spec = all_specs.iter().find(|s| s.id == id);
            match modules::apply_tweak(id, &self.hardware, &mut rec) {
                Ok(msg) => {
                    if spec.is_some_and(|s| s.requires_reboot) {
                        report.requires_reboot = true;
                    }
                    report.outcomes.push(TweakOutcome {
                        tweak_id: id.clone(),
                        success: true,
                        skipped: false,
                        message: msg,
                    });
                }
                Err(e) => {
                    report.outcomes.push(TweakOutcome {
                        tweak_id: id.clone(),
                        success: false,
                        skipped: false,
                        message: e.to_string(),
                    });
                }
            }
        }

        // Drop impersonation before saving the snapshot JSON so the backup file
        // is not owned by TrustedInstaller.
        drop(ti_guard);

        let saved_path = if !dry_run {
            rec.snapshot.save_to_disk(&self.backup_dir).ok()
        } else {
            None
        };

        (report, saved_path)
    }

    pub fn list_backups(&self) -> Vec<PathBuf> {
        BackupSnapshot::list_snapshots(&self.backup_dir)
    }

    /// Apply a single tweak without going through the GUI selection. Used by
    /// the "apply only this one" action and by the CLI.
    pub fn apply_one(&self, tweak_id: &str) -> (ApplyReport, Option<PathBuf>) {
        self.apply_tweaks(
            &[tweak_id.to_string()],
            &format!("Твик {tweak_id}"),
            true,
            false,
        )
    }

    /// Saved Game Booster config (per user).
    pub fn booster_config(&self) -> BoosterConfig {
        BoosterConfig::load()
    }

    pub fn save_booster_config(&self, config: &BoosterConfig) -> Result<()> {
        config.save()
    }

    pub fn rollback_latest(&self) -> Result<RollbackReport> {
        let backups = self.list_backups();
        let latest = backups
            .first()
            .ok_or_else(|| Error::msg("Сохранённые бэкапы не найдены"))?;
        let snap = BackupSnapshot::load_from_disk(latest)?;
        Ok(rollback_snapshot(&snap))
    }
}

impl Default for TaktEngine {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hardware_detection_populates_cores_and_os() {
        let hw = HardwareProfile::detect();
        assert!(hw.physical_cores >= 1);
        assert!(hw.logical_cores >= hw.physical_cores);
        assert!(!hw.physical_core_masks.is_empty());
        assert!(!hw.cpu_name.is_empty());
    }

    #[test]
    fn catalog_covers_all_modules() {
        let engine = TaktEngine::new();
        let mods = engine.modules();
        assert_eq!(mods.len(), 13);
        let base = engine.tweaks_for_tier(Tier::Base);
        let aggr = engine.tweaks_for_tier(Tier::Aggressive);
        let extr = engine.tweaks_for_tier(Tier::Extreme);
        assert!(!base.is_empty());
        assert!(aggr.len() >= base.len());
        assert!(extr.len() >= aggr.len());
    }

    #[test]
    fn dry_run_apply_all_tweaks_succeeds() {
        let engine = TaktEngine::new();
        let all_ids = engine.tweaks_for_tier(Tier::Extreme);
        let (report, snap_path) = engine.apply_tweaks(&all_ids, "test_dry_run", false, true);
        assert!(report.dry_run);
        assert!(snap_path.is_none());
        assert_eq!(report.failed_count(), 0);
        assert_eq!(report.succeeded_count(), all_ids.len());
    }

    #[test]
    fn vendor_specific_tweaks_are_filtered() {
        let engine = TaktEngine::new();
        let ids: Vec<String> = engine
            .modules()
            .iter()
            .flat_map(|m| m.tweaks.iter().map(|t| t.id.to_string()))
            .collect();
        if engine.hardware.is_amd {
            assert!(ids.iter().any(|id| id == "m05.ryzen_power_plan"));
            assert!(!ids.iter().any(|id| id == "m05.intel_power_plan"));
        } else if engine.hardware.is_intel {
            assert!(ids.iter().any(|id| id == "m05.intel_power_plan"));
            assert!(!ids.iter().any(|id| id == "m05.ryzen_power_plan"));
        }
        // The CPU profile must at least agree with the vendor tag.
        assert_eq!(
            engine.hardware.cpu.vendor(),
            engine.hardware.cpu_vendor_kind
        );
    }

    #[test]
    fn backup_snapshot_json_roundtrip() {
        let mut snap = BackupSnapshot::new("unit_test");
        snap.previous_power_scheme = Some("381b4222-f694-41f0-9685-ff5bb260df2e".into());
        let json = serde_json::to_string(&snap).unwrap();
        let decoded: BackupSnapshot = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded.label, "unit_test");
        assert_eq!(decoded.previous_power_scheme, snap.previous_power_scheme);
    }
}
