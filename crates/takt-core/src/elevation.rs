use std::ffi::c_void;
use std::ptr::{null, null_mut};

use serde::{Deserialize, Serialize};
use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, ERROR_NOT_ALL_ASSIGNED, HANDLE, LUID,
};
use windows_sys::Win32::Security::{
    AdjustTokenPrivileges, DuplicateTokenEx, GetTokenInformation, ImpersonateLoggedOnUser,
    LookupPrivilegeValueW, RevertToSelf, SecurityImpersonation, TokenElevation, TokenPrimary,
    TokenUser, LUID_AND_ATTRIBUTES, SE_PRIVILEGE_ENABLED, TOKEN_ADJUST_PRIVILEGES, TOKEN_DUPLICATE,
    TOKEN_ELEVATION, TOKEN_IMPERSONATE, TOKEN_PRIVILEGES, TOKEN_QUERY, TOKEN_USER,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Services::{
    CloseServiceHandle, OpenSCManagerW, OpenServiceW, QueryServiceStatusEx, StartServiceW,
    SC_MANAGER_CONNECT, SC_STATUS_PROCESS_INFO, SERVICE_QUERY_STATUS, SERVICE_RUNNING,
    SERVICE_START, SERVICE_STATUS_PROCESS,
};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};

use crate::error::{Error, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct ElevationStatus {
    pub is_admin: bool,
    pub is_system: bool,
    pub is_trusted_installer: bool,
}

impl ElevationStatus {
    pub fn is_sufficient_for_all(self) -> bool {
        self.is_trusted_installer || self.is_system
    }
}

/// Inspect current process elevation status.
pub fn check_elevation() -> ElevationStatus {
    let mut status = ElevationStatus {
        is_admin: false,
        is_system: false,
        is_trusted_installer: false,
    };

    unsafe {
        let mut token: HANDLE = null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return status;
        }

        let mut elevation = TOKEN_ELEVATION { TokenIsElevated: 0 };
        let mut ret_len: u32 = 0;
        if GetTokenInformation(
            token,
            TokenElevation,
            (&raw mut elevation).cast::<c_void>(),
            std::mem::size_of::<TOKEN_ELEVATION>() as u32,
            &mut ret_len,
        ) != 0
        {
            status.is_admin = elevation.TokenIsElevated != 0;
        }

        // Check if running as SYSTEM (S-1-5-18)
        let mut buf = [0u8; 256];
        if GetTokenInformation(
            token,
            TokenUser,
            buf.as_mut_ptr().cast::<c_void>(),
            buf.len() as u32,
            &mut ret_len,
        ) != 0
            && (ret_len as usize) >= std::mem::size_of::<TOKEN_USER>() + 12
        {
            let tu = &*(buf.as_ptr().cast::<TOKEN_USER>());
            let sid_ptr = tu.User.Sid.cast::<u8>();
            let base = buf.as_ptr() as usize;
            let end = base + (ret_len as usize).min(buf.len());
            if !sid_ptr.is_null() && (sid_ptr as usize) >= base && (sid_ptr as usize) + 12 <= end {
                // S-1-5-18 has Revision=1, SubAuthorityCount=1, Value=5, SubAuthority[0]=18
                let sid_bytes = std::slice::from_raw_parts(sid_ptr, 12);
                if sid_bytes[0] == 1 && sid_bytes[1] == 1 && sid_bytes[7] == 5 && sid_bytes[8] == 18
                {
                    status.is_system = true;
                }
            }
        }

        CloseHandle(token);
    }

    status
}

/// RAII guard that reverts thread impersonation on drop.
pub struct TrustedInstallerGuard {
    active: bool,
}

impl Drop for TrustedInstallerGuard {
    fn drop(&mut self) {
        if self.active {
            unsafe {
                RevertToSelf();
            }
        }
    }
}

/// Impersonate TrustedInstaller on the current thread so protected registry keys
/// (e.g., Defender, Autologger, Driver Class, WinSxS) can be modified cleanly.
/// Requires Administrator privileges.
pub fn impersonate_trusted_installer() -> Result<TrustedInstallerGuard> {
    let elev = check_elevation();
    if !elev.is_admin {
        return Err(Error::msg(
            "Требуются права Администратора для получения токена TrustedInstaller",
        ));
    }

    unsafe {
        enable_privilege("SeDebugPrivilege")?;
        let _ = enable_privilege("SeImpersonatePrivilege");

        // 1. Impersonate winlogon.exe (SYSTEM) so we have permission to open TrustedInstaller.exe.
        // Hold the guard immediately so any subsequent failure reverts cleanly instead of
        // leaking SYSTEM impersonation on the calling thread.
        let winlogon_pid =
            find_process_pid("winlogon.exe").ok_or_else(|| Error::msg("winlogon.exe не найден"))?;
        impersonate_pid(winlogon_pid)?;
        let guard = TrustedInstallerGuard { active: true };

        // 2. Ensure TrustedInstaller service is running and get its PID
        let ti_pid = start_and_get_ti_pid()?;

        // 3. Impersonate TrustedInstaller.exe token
        impersonate_pid(ti_pid)?;

        Ok(guard)
    }
}

/// Enable a named token privilege on the current process token.
pub fn enable_privilege(name: &str) -> Result<()> {
    unsafe { enable_privilege_inner(name) }
}

unsafe fn enable_privilege_inner(name: &str) -> Result<()> {
    let mut token: HANDLE = null_mut();
    if OpenProcessToken(
        GetCurrentProcess(),
        TOKEN_ADJUST_PRIVILEGES | TOKEN_QUERY,
        &mut token,
    ) == 0
    {
        return Err(Error::msg(format!(
            "OpenProcessToken: {}",
            std::io::Error::last_os_error()
        )));
    }

    let wide: Vec<u16> = name.encode_utf16().chain(std::iter::once(0)).collect();
    let mut luid = LUID {
        LowPart: 0,
        HighPart: 0,
    };
    if LookupPrivilegeValueW(null(), wide.as_ptr(), &mut luid) == 0 {
        CloseHandle(token);
        return Err(Error::msg(format!(
            "LookupPrivilegeValueW: {}",
            std::io::Error::last_os_error()
        )));
    }

    let mut tp = TOKEN_PRIVILEGES {
        PrivilegeCount: 1,
        Privileges: [LUID_AND_ATTRIBUTES {
            Luid: luid,
            Attributes: SE_PRIVILEGE_ENABLED,
        }],
    };
    let ok = AdjustTokenPrivileges(token, 0, &mut tp, 0, null_mut(), null_mut());
    let last_err = GetLastError();
    CloseHandle(token);
    if ok == 0 {
        return Err(Error::msg(format!(
            "AdjustTokenPrivileges({name}): {}",
            std::io::Error::from_raw_os_error(last_err as i32)
        )));
    }
    if last_err == ERROR_NOT_ALL_ASSIGNED {
        return Err(Error::msg(format!("Привилегия {name} не назначена токену")));
    }
    Ok(())
}

unsafe fn find_process_pid(exe_name: &str) -> Option<u32> {
    let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
    if snap == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        return None;
    }

    let mut entry: PROCESSENTRY32W = std::mem::zeroed();
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;

    let mut found = None;
    if Process32FirstW(snap, &mut entry) != 0 {
        loop {
            let len = entry
                .szExeFile
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(entry.szExeFile.len());
            let name = String::from_utf16_lossy(&entry.szExeFile[..len]);
            if name.eq_ignore_ascii_case(exe_name) {
                found = Some(entry.th32ProcessID);
                break;
            }
            if Process32NextW(snap, &mut entry) == 0 {
                break;
            }
        }
    }

    CloseHandle(snap);
    found
}

unsafe fn impersonate_pid(pid: u32) -> Result<()> {
    let proc_handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if proc_handle.is_null() {
        return Err(Error::msg(format!(
            "OpenProcess(pid={pid}): {}",
            std::io::Error::last_os_error()
        )));
    }

    let mut token: HANDLE = null_mut();
    if OpenProcessToken(proc_handle, TOKEN_DUPLICATE | TOKEN_QUERY, &mut token) == 0 {
        CloseHandle(proc_handle);
        return Err(Error::msg(format!(
            "OpenProcessToken: {}",
            std::io::Error::last_os_error()
        )));
    }

    let mut dup_token: HANDLE = null_mut();
    let dup_ok = DuplicateTokenEx(
        token,
        TOKEN_IMPERSONATE | TOKEN_QUERY | TOKEN_DUPLICATE,
        null(),
        SecurityImpersonation,
        TokenPrimary,
        &mut dup_token,
    );
    CloseHandle(token);
    CloseHandle(proc_handle);

    if dup_ok == 0 {
        return Err(Error::msg(format!(
            "DuplicateTokenEx: {}",
            std::io::Error::last_os_error()
        )));
    }

    let imp_ok = ImpersonateLoggedOnUser(dup_token);
    CloseHandle(dup_token);
    if imp_ok == 0 {
        return Err(Error::msg(format!(
            "ImpersonateLoggedOnUser: {}",
            std::io::Error::last_os_error()
        )));
    }
    Ok(())
}

unsafe fn start_and_get_ti_pid() -> Result<u32> {
    let scm = OpenSCManagerW(null(), null(), SC_MANAGER_CONNECT);
    if scm.is_null() {
        return Err(Error::msg(format!(
            "OpenSCManagerW: {}",
            std::io::Error::last_os_error()
        )));
    }

    let svc_name: Vec<u16> = "TrustedInstaller\0".encode_utf16().collect();
    let svc = OpenServiceW(scm, svc_name.as_ptr(), SERVICE_QUERY_STATUS | SERVICE_START);
    if svc.is_null() {
        CloseServiceHandle(scm);
        return Err(Error::msg(format!(
            "OpenServiceW(TrustedInstaller): {}",
            std::io::Error::last_os_error()
        )));
    }

    let mut ssp: SERVICE_STATUS_PROCESS = std::mem::zeroed();
    let mut bytes_needed = 0u32;

    for attempt in 0..10 {
        if QueryServiceStatusEx(
            svc,
            SC_STATUS_PROCESS_INFO,
            (&raw mut ssp).cast::<u8>(),
            std::mem::size_of::<SERVICE_STATUS_PROCESS>() as u32,
            &mut bytes_needed,
        ) == 0
        {
            break;
        }
        if ssp.dwCurrentState == SERVICE_RUNNING && ssp.dwProcessId != 0 {
            CloseServiceHandle(svc);
            CloseServiceHandle(scm);
            return Ok(ssp.dwProcessId);
        }
        if attempt == 0 {
            StartServiceW(svc, 0, null());
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }

    CloseServiceHandle(svc);
    CloseServiceHandle(scm);
    Err(Error::msg("Не удалось запустить службу TrustedInstaller"))
}
