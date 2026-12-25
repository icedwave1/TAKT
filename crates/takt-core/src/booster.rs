use std::ffi::c_void;
use std::mem::size_of;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::CloseHandle;
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    OpenProcess, SetPriorityClass, IDLE_PRIORITY_CLASS, NORMAL_PRIORITY_CLASS,
    PROCESS_SET_INFORMATION,
};

use crate::backup::BackupRecorder;
use crate::error::Result;
use crate::winutil::Hive;

// Undocumented ntdll functions for 0.5 ms timer & Standby List purge
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSetTimerResolution(
        desired_resolution: u32,
        set_resolution: u8,
        current_resolution: *mut u32,
    ) -> i32;

    fn NtSetSystemInformation(
        system_information_class: i32,
        system_information: *mut c_void,
        system_information_length: u32,
    ) -> i32;
}

const SYSTEM_MEMORY_LIST_INFORMATION: i32 = 80;
const MEMORY_PURGE_STANDBY_LIST: i32 = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BoosterConfig {
    /// Target timer resolution in 100-ns units (5000 = 0.5 ms).
    pub timer_resolution_100ns: u32,
    /// Purge Standby List when free physical RAM drops below this percentage (e.g. 20%).
    pub purge_below_free_pct: u32,
    /// Game executable names to watch (lowercase, e.g. "cs2.exe", "valorant.exe").
    pub watched_games: Vec<String>,
    /// Background process names to lower to Idle priority while a game is active.
    pub throttle_background: Vec<String>,
    pub poll_interval_ms: u64,
}

impl Default for BoosterConfig {
    fn default() -> Self {
        Self {
            timer_resolution_100ns: 5000, // 0.5 ms
            purge_below_free_pct: 20,
            watched_games: vec![
                "cs2.exe".into(),
                "valorant-win64-shipping.exe".into(),
                "dota2.exe".into(),
                "r5apex.exe".into(),
                "fortniteclient-win64-shipping.exe".into(),
                "pubg.exe".into(),
                "cyberpunk2077.exe".into(),
            ],
            throttle_background: vec![
                "chrome.exe".into(),
                "msedge.exe".into(),
                "firefox.exe".into(),
                "discord.exe".into(),
                "steamwebhelper.exe".into(),
                "epicwebhelper.exe".into(),
            ],
            poll_interval_ms: 2000,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct BoosterStatus {
    pub running: bool,
    pub active_game: Option<String>,
    pub timer_05ms_active: bool,
    pub standby_purges: u64,
    pub free_ram_pct: u32,
}

/// Set Windows IFEO PerfOptions (CpuPriorityClass=3 High, IoPriority=3 High) for a game exe.
/// Bypasses anticheat runtime OpenProcess blocks cleanly.
pub fn set_game_ifeo_priority(exe_name: &str, rec: &mut BackupRecorder) -> Result<()> {
    let sub = format!(
        r"SOFTWARE\Microsoft\Windows NT\CurrentVersion\Image File Execution Options\{exe_name}\PerfOptions"
    );
    rec.set_dword(Hive::Hklm, &sub, "CpuPriorityClass", 3)?;
    rec.set_dword(Hive::Hklm, &sub, "IoPriority", 3)?;
    Ok(())
}

/// Immediately purge the Windows Standby List (analog of ISLC).
pub fn purge_standby_list() -> bool {
    let _ = crate::elevation::enable_privilege("SeProfileSingleProcessPrivilege");
    unsafe {
        let mut cmd: i32 = MEMORY_PURGE_STANDBY_LIST;
        let status = NtSetSystemInformation(
            SYSTEM_MEMORY_LIST_INFORMATION,
            (&raw mut cmd).cast::<c_void>(),
            size_of::<i32>() as u32,
        );
        status == 0
    }
}

/// Set or release 0.5 ms system timer resolution.
pub fn set_timer_resolution(desired_100ns: u32, enable: bool) -> Option<u32> {
    unsafe {
        let mut current: u32 = 0;
        let status = NtSetTimerResolution(desired_100ns, u8::from(enable), &mut current);
        if status == 0 {
            Some(current)
        } else {
            None
        }
    }
}

pub struct GameBooster {
    stop_flag: Arc<AtomicBool>,
    status: Arc<Mutex<BoosterStatus>>,
    handle: Option<JoinHandle<()>>,
}

impl GameBooster {
    pub fn start(config: BoosterConfig) -> Self {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let status = Arc::new(Mutex::new(BoosterStatus {
            running: true,
            ..Default::default()
        }));

        let flag_clone = Arc::clone(&stop_flag);
        let status_clone = Arc::clone(&status);

        let handle = std::thread::spawn(move || {
            let mut timer_active = false;
            let mut purges = 0u64;
            let mut throttled_once = false;
            let mut last_purge: Option<std::time::Instant> = None;
            const PURGE_COOLDOWN: Duration = Duration::from_secs(30);

            while !flag_clone.load(Ordering::Relaxed) {
                let procs = list_processes();
                let active_game = procs.iter().find_map(|(name, _pid)| {
                    if config
                        .watched_games
                        .iter()
                        .any(|g| g.eq_ignore_ascii_case(name))
                    {
                        Some(name.clone())
                    } else {
                        None
                    }
                });

                let free_pct = free_ram_percent();

                if active_game.is_some() {
                    if !timer_active {
                        timer_active =
                            set_timer_resolution(config.timer_resolution_100ns, true).is_some();
                    }
                    let cooldown_ok = last_purge.is_none_or(|t| t.elapsed() >= PURGE_COOLDOWN);
                    if free_pct <= config.purge_below_free_pct
                        && cooldown_ok
                        && purge_standby_list()
                    {
                        purges += 1;
                        last_purge = Some(std::time::Instant::now());
                    }
                    if !throttled_once {
                        set_processes_priority(
                            &procs,
                            &config.throttle_background,
                            IDLE_PRIORITY_CLASS,
                        );
                        throttled_once = true;
                    }
                } else {
                    if timer_active {
                        set_timer_resolution(config.timer_resolution_100ns, false);
                        timer_active = false;
                    }
                    if throttled_once {
                        set_processes_priority(
                            &procs,
                            &config.throttle_background,
                            NORMAL_PRIORITY_CLASS,
                        );
                        throttled_once = false;
                    }
                }

                if let Ok(mut st) = status_clone.lock() {
                    st.running = true;
                    st.active_game = active_game;
                    st.timer_05ms_active = timer_active;
                    st.standby_purges = purges;
                    st.free_ram_pct = free_pct;
                }

                std::thread::sleep(Duration::from_millis(config.poll_interval_ms));
            }

            if timer_active {
                set_timer_resolution(config.timer_resolution_100ns, false);
            }
            if throttled_once {
                let procs = list_processes();
                set_processes_priority(&procs, &config.throttle_background, NORMAL_PRIORITY_CLASS);
            }
            if let Ok(mut st) = status_clone.lock() {
                st.running = false;
                st.timer_05ms_active = false;
            }
        });

        Self {
            stop_flag,
            status,
            handle: Some(handle),
        }
    }

    pub fn status(&self) -> BoosterStatus {
        self.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    pub fn stop(&mut self) {
        self.stop_flag.store(true, Ordering::Relaxed);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for GameBooster {
    fn drop(&mut self) {
        self.stop();
    }
}

fn free_ram_percent() -> u32 {
    unsafe {
        let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
        mem.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if GlobalMemoryStatusEx(&mut mem) != 0 && mem.ullTotalPhys > 0 {
            ((mem.ullAvailPhys * 100) / mem.ullTotalPhys) as u32
        } else {
            100
        }
    }
}

fn list_processes() -> Vec<(String, u32)> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
            return out;
        }
        let mut entry: PROCESSENTRY32W = std::mem::zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        if Process32FirstW(snap, &mut entry) != 0 {
            loop {
                let len = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
                out.push((name, entry.th32ProcessID));
                if Process32NextW(snap, &mut entry) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out
}

fn set_processes_priority(procs: &[(String, u32)], targets: &[String], priority_class: u32) {
    for (name, pid) in procs {
        if targets.iter().any(|t| t.eq_ignore_ascii_case(name)) {
            unsafe {
                let handle = OpenProcess(PROCESS_SET_INFORMATION, 0, *pid);
                if !handle.is_null() {
                    SetPriorityClass(handle, priority_class);
                    CloseHandle(handle);
                }
            }
        }
    }
}

impl BoosterConfig {
    /// %LOCALAPPDATA%\Takt\booster.json — per-user so the GUI can edit it
    /// without elevation.
    pub fn config_path() -> Option<PathBuf> {
        let base = std::env::var("LOCALAPPDATA").ok()?;
        Some(PathBuf::from(base).join("Takt").join("booster.json"))
    }

    /// Load the saved config, falling back to defaults on first run.
    pub fn load() -> Self {
        let Some(path) = Self::config_path() else {
            return Self::default();
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return Self::default();
        };
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let Some(path) = Self::config_path() else {
            return Err(crate::error::Error::msg("LOCALAPPDATA не определён"));
        };
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_string_pretty(self)?;
        std::fs::write(path, json)?;
        Ok(())
    }
}
