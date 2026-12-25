use std::collections::HashSet;
use std::path::{Path, PathBuf};

use chrono::Local;
use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::types::RollbackReport;
use crate::winutil::{
    reg_delete_value, reg_read_dword, reg_read_raw, reg_write_dword, reg_write_saved, run_cmd,
    run_powershell, Hive, SavedRegValue,
};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RegBackupEntry {
    pub hive: Hive,
    pub subkey: String,
    pub name: String,
    /// `None` means the value did not exist prior to optimization and should be deleted on rollback.
    pub previous: Option<SavedRegValue>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServiceBackupEntry {
    pub service_name: String,
    pub previous_start: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TaskBackupEntry {
    pub task_path: String,
    pub was_enabled: bool,
}

/// A shell command that restores a setting the registry snapshot cannot cover
/// (`powercfg`, `netsh`, `fsutil`, NIC power management).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RestoreCommand {
    pub program: String,
    pub args: Vec<String>,
    pub note: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSnapshot {
    pub id: String,
    pub created_at: String,
    pub label: String,
    pub restore_point_created: bool,
    pub bcd_backup_path: Option<String>,
    pub previous_power_scheme: Option<String>,
    pub registry_entries: Vec<RegBackupEntry>,
    pub services: Vec<ServiceBackupEntry>,
    pub tasks: Vec<TaskBackupEntry>,
    /// Replayed in reverse order on rollback; added in 0.1.1, so old snapshots
    /// load with an empty list.
    #[serde(default)]
    pub custom_restores: Vec<RestoreCommand>,
    /// Defender exclusion paths added by the tool, removed again on rollback.
    #[serde(default)]
    pub defender_exclusions: Vec<String>,
}

impl BackupSnapshot {
    pub fn new(label: impl Into<String>) -> Self {
        let now = Local::now();
        Self {
            id: now.format("%Y%m%d_%H%M%S_%3f").to_string(),
            created_at: now.to_rfc3339(),
            label: label.into(),
            restore_point_created: false,
            bcd_backup_path: None,
            previous_power_scheme: None,
            registry_entries: Vec::new(),
            services: Vec::new(),
            tasks: Vec::new(),
            custom_restores: Vec::new(),
            defender_exclusions: Vec::new(),
        }
    }

    pub fn default_dir() -> PathBuf {
        let base = std::env::var("PROGRAMDATA").unwrap_or_else(|_| r"C:\ProgramData".into());
        PathBuf::from(base).join("TaktOptimizer").join("backups")
    }

    pub fn save_to_disk(&self, dir: &Path) -> Result<PathBuf> {
        std::fs::create_dir_all(dir)?;
        let path = dir.join(format!("snapshot_{}.json", self.id));
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(&path, json)?;
        Ok(path)
    }

    pub fn load_from_disk(path: &Path) -> Result<Self> {
        let data = std::fs::read_to_string(path)?;
        Ok(serde_json::from_str(&data)?)
    }

    pub fn list_snapshots(dir: &Path) -> Vec<PathBuf> {
        let Ok(rd) = std::fs::read_dir(dir) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = rd
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| {
                p.extension().and_then(|e| e.to_str()) == Some("json")
                    && p.file_name()
                        .and_then(|n| n.to_str())
                        .is_some_and(|n| n.starts_with("snapshot_"))
            })
            .collect();
        files.sort();
        files.reverse();
        files
    }
}

/// Records prior state before any modification so 1-click rollback is exact.
pub struct BackupRecorder {
    pub snapshot: BackupSnapshot,
    pub dry_run: bool,
    seen_reg: HashSet<(u8, String, String)>,
    seen_svc: HashSet<String>,
    seen_task: HashSet<String>,
}

impl BackupRecorder {
    pub fn new(label: impl Into<String>, dry_run: bool) -> Self {
        Self {
            snapshot: BackupSnapshot::new(label),
            dry_run,
            seen_reg: HashSet::new(),
            seen_svc: HashSet::new(),
            seen_task: HashSet::new(),
        }
    }

    pub fn create_system_restore_point(&mut self) -> Result<()> {
        if self.dry_run {
            return Ok(());
        }
        let desc = format!("TaktOptimizer_{}", self.snapshot.id);
        let script = format!(
            "Enable-ComputerRestore -Drive 'C:\\' -ErrorAction SilentlyContinue; \
             Checkpoint-Computer -Description '{desc}' -RestorePointType 'MODIFY_SETTINGS' -ErrorAction Stop"
        );
        match run_powershell(&script) {
            Ok(_) => {
                self.snapshot.restore_point_created = true;
                Ok(())
            }
            Err(e) => Err(Error::msg(format!("Restore Point: {e}"))),
        }
    }

    pub fn backup_bcd(&mut self, dir: &Path) -> Result<()> {
        if self.dry_run {
            return Ok(());
        }
        std::fs::create_dir_all(dir)?;
        let bcd_path = dir.join(format!("bcd_{}.bcd", self.snapshot.id));
        let path_str = bcd_path.to_string_lossy().to_string();
        run_cmd("bcdedit", &["/export", &path_str])?;
        self.snapshot.bcd_backup_path = Some(path_str);
        Ok(())
    }

    pub fn record_active_power_scheme(&mut self) {
        if self.snapshot.previous_power_scheme.is_some() {
            return;
        }
        if let Ok(out) = run_cmd("powercfg", &["/getactivescheme"]) {
            // Output: "Power Scheme GUID: xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx  (Name)"
            if let Some(guid) = out
                .split_whitespace()
                .find(|tok| tok.len() == 36 && tok.chars().filter(|&c| c == '-').count() == 4)
            {
                self.snapshot.previous_power_scheme = Some(guid.to_string());
            }
        }
    }

    pub fn record_reg(&mut self, hive: Hive, subkey: &str, name: &str) {
        let hive_id = match hive {
            Hive::Hklm => 0,
            Hive::Hkcu => 1,
        };
        let key = (
            hive_id,
            subkey.to_ascii_lowercase(),
            name.to_ascii_lowercase(),
        );
        if !self.seen_reg.insert(key) {
            return;
        }
        let previous = reg_read_raw(hive, subkey, name);
        self.snapshot.registry_entries.push(RegBackupEntry {
            hive,
            subkey: subkey.to_string(),
            name: name.to_string(),
            previous,
        });
    }

    pub fn set_dword(&mut self, hive: Hive, subkey: &str, name: &str, value: u32) -> Result<()> {
        self.record_reg(hive, subkey, name);
        if self.dry_run {
            return Ok(());
        }
        crate::winutil::reg_write_dword(hive, subkey, name, value)
    }

    pub fn set_sz(&mut self, hive: Hive, subkey: &str, name: &str, value: &str) -> Result<()> {
        self.record_reg(hive, subkey, name);
        if self.dry_run {
            return Ok(());
        }
        crate::winutil::reg_write_sz(hive, subkey, name, value)
    }

    pub fn set_binary(&mut self, hive: Hive, subkey: &str, name: &str, bytes: &[u8]) -> Result<()> {
        self.record_reg(hive, subkey, name);
        if self.dry_run {
            return Ok(());
        }
        crate::winutil::reg_write_binary(hive, subkey, name, bytes)
    }

    pub fn set_service_start(&mut self, service_name: &str, start_type: u32) -> Result<()> {
        let subkey = format!(r"SYSTEM\CurrentControlSet\Services\{service_name}");
        if self.seen_svc.insert(service_name.to_ascii_lowercase()) {
            if let Some(prev) = reg_read_dword(Hive::Hklm, &subkey, "Start") {
                self.snapshot.services.push(ServiceBackupEntry {
                    service_name: service_name.to_string(),
                    previous_start: prev,
                });
            }
        }
        if self.dry_run {
            return Ok(());
        }
        reg_write_dword(Hive::Hklm, &subkey, "Start", start_type)
    }

    pub fn disable_task(&mut self, task_path: &str) -> Result<()> {
        if self.dry_run {
            return Ok(());
        }
        if self.seen_task.insert(task_path.to_ascii_lowercase()) {
            // Record the *real* previous state: blindly enabling on rollback
            // would switch on tasks the user had disabled himself or that do not exist.
            let Some(was_enabled) = crate::winutil::task_is_enabled(task_path) else {
                return Err(Error::msg(format!("Задача не найдена: {task_path}")));
            };
            self.snapshot.tasks.push(TaskBackupEntry {
                task_path: task_path.to_string(),
                was_enabled,
            });
            if !was_enabled {
                return Ok(());
            }
        }
        run_cmd("schtasks", &["/Change", "/TN", task_path, "/Disable"])?;
        Ok(())
    }

    /// Remember a shell command that will restore a setting on rollback.
    pub fn record_restore(&mut self, program: &str, args: &[&str], note: &str) {
        if self.dry_run {
            return;
        }
        self.snapshot.custom_restores.push(RestoreCommand {
            program: program.to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
            note: note.to_string(),
        });
    }

    /// Remember a `powercfg -setacvalueindex` inverse when the old index could
    /// be read; silently skips when the scheme does not expose the setting.
    pub fn record_powercfg_restore(&mut self, subgroup: &str, setting: &str, note: &str) {
        if let Some(old) = crate::winutil::powercfg_ac_index(subgroup, setting) {
            let value = old.to_string();
            self.record_restore(
                "powercfg",
                &[
                    "-setacvalueindex",
                    "SCHEME_CURRENT",
                    subgroup,
                    setting,
                    &value,
                ],
                note,
            );
            self.record_restore("powercfg", &["-setactive", "SCHEME_CURRENT"], note);
        }
    }

    /// Remember a PowerShell snippet that undoes a non-registry change.
    pub fn record_powershell_restore(&mut self, script: &str, note: &str) {
        self.record_restore(
            "powershell.exe",
            &[
                "-NoProfile",
                "-NonInteractive",
                "-ExecutionPolicy",
                "Bypass",
                "-Command",
                script,
            ],
            note,
        );
    }

    /// Becomes a Defender exclusion and is removed again on rollback.
    pub fn add_defender_exclusion(&mut self, path: &str) -> Result<()> {
        if self.dry_run {
            return Ok(());
        }
        let escaped = path.replace('\'', "''");
        run_powershell(&format!(
            "Add-MpPreference -ExclusionPath '{escaped}' -ErrorAction Stop"
        ))?;
        self.snapshot.defender_exclusions.push(path.to_string());
        Ok(())
    }
}

/// Restore all recorded registry values, services, tasks, BCD, and power scheme.
pub fn rollback_snapshot(snapshot: &BackupSnapshot) -> RollbackReport {
    let mut report = RollbackReport::default();

    // Impersonate TrustedInstaller when running elevated so protected keys
    // (Autologger, MMDevices, Defender, Driver Class) can be restored cleanly.
    let _ti_guard = if crate::elevation::check_elevation().is_admin {
        crate::elevation::impersonate_trusted_installer().ok()
    } else {
        None
    };

    // Reverse order of registry edits so earlier state wins
    for entry in snapshot.registry_entries.iter().rev() {
        let res = match &entry.previous {
            Some(val) => reg_write_saved(entry.hive, &entry.subkey, &entry.name, val),
            None => reg_delete_value(entry.hive, &entry.subkey, &entry.name),
        };
        match res {
            Ok(()) => report.restored_registry_entries += 1,
            Err(e) => report.errors.push(format!(
                "Reg {:?}\\{}\\{}: {e}",
                entry.hive, entry.subkey, entry.name
            )),
        }
    }

    for svc in &snapshot.services {
        let subkey = format!(r"SYSTEM\CurrentControlSet\Services\{}", svc.service_name);
        match reg_write_dword(Hive::Hklm, &subkey, "Start", svc.previous_start) {
            Ok(()) => report.restored_services += 1,
            Err(e) => report
                .errors
                .push(format!("Service {}: {e}", svc.service_name)),
        }
    }

    for task in &snapshot.tasks {
        if task.was_enabled {
            match run_cmd("schtasks", &["/Change", "/TN", &task.task_path, "/Enable"]) {
                Ok(_) => report.restored_tasks += 1,
                Err(e) => report.errors.push(format!("Task {}: {e}", task.task_path)),
            }
        }
    }

    // Replay shell restores newest-first, mirroring the apply order.
    for restore in snapshot.custom_restores.iter().rev() {
        let args: Vec<&str> = restore.args.iter().map(|s| s.as_str()).collect();
        if let Err(e) = run_cmd(&restore.program, &args) {
            report.errors.push(format!("{}: {e}", restore.note));
        }
    }

    if !snapshot.defender_exclusions.is_empty() {
        let mut script = String::from("$ErrorActionPreference='SilentlyContinue';");
        for path in &snapshot.defender_exclusions {
            let escaped = path.replace('\'', "''");
            script.push_str(&format!("Remove-MpPreference -ExclusionPath '{escaped}';"));
        }
        if let Err(e) = run_powershell(&script) {
            report.errors.push(format!("Defender exclusions: {e}"));
        }
    }

    if let Some(bcd_path) = &snapshot.bcd_backup_path {
        if Path::new(bcd_path).exists() {
            match run_cmd("bcdedit", &["/import", bcd_path]) {
                Ok(_) => report.restored_bcd = true,
                Err(e) => report.errors.push(format!("BCD import: {e}")),
            }
        }
    }

    if let Some(guid) = &snapshot.previous_power_scheme {
        match run_cmd("powercfg", &["/setactive", guid]) {
            Ok(_) => report.restored_power_scheme = true,
            Err(e) => report.errors.push(format!("Power scheme {guid}: {e}")),
        }
    }

    report
}
