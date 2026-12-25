use std::os::windows::process::CommandExt;
use std::process::Command;

use serde::{Deserialize, Serialize};
use winreg::enums::*;
use winreg::types::ToRegValue;
use winreg::{RegKey, RegValue};

use windows_sys::Win32::Globalization::{GetOEMCP, MultiByteToWideChar};

use crate::error::Error as TaktError;
use crate::error::Result;

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Hive {
    Hklm,
    Hkcu,
}

impl Hive {
    pub fn open_predef(self) -> RegKey {
        match self {
            Hive::Hklm => RegKey::predef(HKEY_LOCAL_MACHINE),
            Hive::Hkcu => RegKey::predef(HKEY_CURRENT_USER),
        }
    }

    pub fn prefix(self) -> &'static str {
        match self {
            Hive::Hklm => "HKLM",
            Hive::Hkcu => "HKCU",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SavedRegValue {
    Dword(u32),
    Qword(u64),
    Sz(String),
    ExpandSz(String),
    Binary(Vec<u8>),
    MultiSz(Vec<String>),
}

impl SavedRegValue {
    pub fn from_reg_value(val: &RegValue) -> Option<Self> {
        match val.vtype {
            REG_DWORD => {
                if val.bytes.len() >= 4 {
                    Some(Self::Dword(u32::from_le_bytes([
                        val.bytes[0],
                        val.bytes[1],
                        val.bytes[2],
                        val.bytes[3],
                    ])))
                } else {
                    None
                }
            }
            REG_QWORD => {
                if val.bytes.len() >= 8 {
                    let mut buf = [0u8; 8];
                    buf.copy_from_slice(&val.bytes[..8]);
                    Some(Self::Qword(u64::from_le_bytes(buf)))
                } else {
                    None
                }
            }
            REG_SZ => {
                let s = decode_utf16_bytes(&val.bytes);
                Some(Self::Sz(s))
            }
            REG_EXPAND_SZ => {
                let s = decode_utf16_bytes(&val.bytes);
                Some(Self::ExpandSz(s))
            }
            REG_BINARY => Some(Self::Binary(val.bytes.to_vec())),
            REG_MULTI_SZ => {
                let words: Vec<u16> = val
                    .bytes
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                let list = words
                    .split(|&w| w == 0)
                    .filter(|s| !s.is_empty())
                    .map(String::from_utf16_lossy)
                    .collect();
                Some(Self::MultiSz(list))
            }
            _ => Some(Self::Binary(val.bytes.to_vec())),
        }
    }
}

fn decode_utf16_bytes(bytes: &[u8]) -> String {
    let words: Vec<u16> = bytes
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .collect();
    let trimmed = match words.iter().position(|&w| w == 0) {
        Some(pos) => &words[..pos],
        None => &words[..],
    };
    String::from_utf16_lossy(trimmed)
}

pub fn reg_read_raw(hive: Hive, subkey: &str, name: &str) -> Option<SavedRegValue> {
    let root = hive.open_predef();
    let key = root.open_subkey_with_flags(subkey, KEY_READ).ok()?;
    let raw = key.get_raw_value(name).ok()?;
    SavedRegValue::from_reg_value(&raw)
}

pub fn reg_read_dword(hive: Hive, subkey: &str, name: &str) -> Option<u32> {
    let root = hive.open_predef();
    let key = root.open_subkey_with_flags(subkey, KEY_READ).ok()?;
    key.get_value::<u32, _>(name).ok()
}

pub fn reg_read_string(hive: Hive, subkey: &str, name: &str) -> Option<String> {
    let root = hive.open_predef();
    let key = root.open_subkey_with_flags(subkey, KEY_READ).ok()?;
    key.get_value::<String, _>(name).ok()
}

pub fn reg_write_dword(hive: Hive, subkey: &str, name: &str, value: u32) -> Result<()> {
    let root = hive.open_predef();
    let (key, _) = root
        .create_subkey_with_flags(subkey, KEY_WRITE | KEY_READ)
        .map_err(|e| TaktError::Registry {
            path: format!("{}\\{}", hive.prefix(), subkey),
            source: e,
        })?;
    key.set_value(name, &value)
        .map_err(|e| TaktError::Registry {
            path: format!("{}\\{}\\{}", hive.prefix(), subkey, name),
            source: e,
        })
}

pub fn reg_write_sz(hive: Hive, subkey: &str, name: &str, value: &str) -> Result<()> {
    let root = hive.open_predef();
    let (key, _) = root
        .create_subkey_with_flags(subkey, KEY_WRITE | KEY_READ)
        .map_err(|e| TaktError::Registry {
            path: format!("{}\\{}", hive.prefix(), subkey),
            source: e,
        })?;
    key.set_value(name, &value)
        .map_err(|e| TaktError::Registry {
            path: format!("{}\\{}\\{}", hive.prefix(), subkey, name),
            source: e,
        })
}

pub fn reg_write_binary(hive: Hive, subkey: &str, name: &str, bytes: &[u8]) -> Result<()> {
    let root = hive.open_predef();
    let (key, _) = root
        .create_subkey_with_flags(subkey, KEY_WRITE | KEY_READ)
        .map_err(|e| TaktError::Registry {
            path: format!("{}\\{}", hive.prefix(), subkey),
            source: e,
        })?;
    let rv = RegValue {
        bytes: bytes.to_vec().into(),
        vtype: REG_BINARY,
    };
    key.set_raw_value(name, &rv)
        .map_err(|e| TaktError::Registry {
            path: format!("{}\\{}\\{}", hive.prefix(), subkey, name),
            source: e,
        })
}

pub fn reg_write_saved(hive: Hive, subkey: &str, name: &str, val: &SavedRegValue) -> Result<()> {
    match val {
        SavedRegValue::Dword(v) => reg_write_dword(hive, subkey, name, *v),
        SavedRegValue::Qword(v) => {
            let root = hive.open_predef();
            let (key, _) = root
                .create_subkey_with_flags(subkey, KEY_WRITE | KEY_READ)
                .map_err(|e| TaktError::Registry {
                    path: format!("{}\\{}", hive.prefix(), subkey),
                    source: e,
                })?;
            key.set_value(name, v).map_err(|e| TaktError::Registry {
                path: format!("{}\\{}\\{}", hive.prefix(), subkey, name),
                source: e,
            })
        }
        SavedRegValue::Sz(s) => reg_write_sz(hive, subkey, name, s),
        SavedRegValue::ExpandSz(s) => {
            let root = hive.open_predef();
            let (key, _) = root
                .create_subkey_with_flags(subkey, KEY_WRITE | KEY_READ)
                .map_err(|e| TaktError::Registry {
                    path: format!("{}\\{}", hive.prefix(), subkey),
                    source: e,
                })?;
            let rv = RegValue {
                bytes: s
                    .encode_utf16()
                    .chain(std::iter::once(0))
                    .flat_map(|w| w.to_le_bytes())
                    .collect(),
                vtype: REG_EXPAND_SZ,
            };
            key.set_raw_value(name, &rv)
                .map_err(|e| TaktError::Registry {
                    path: format!("{}\\{}\\{}", hive.prefix(), subkey, name),
                    source: e,
                })
        }
        SavedRegValue::Binary(b) => reg_write_binary(hive, subkey, name, b),
        SavedRegValue::MultiSz(list) => {
            let root = hive.open_predef();
            let (key, _) = root
                .create_subkey_with_flags(subkey, KEY_WRITE | KEY_READ)
                .map_err(|e| TaktError::Registry {
                    path: format!("{}\\{}", hive.prefix(), subkey),
                    source: e,
                })?;
            let rv = list.to_reg_value();
            key.set_raw_value(name, &rv)
                .map_err(|e| TaktError::Registry {
                    path: format!("{}\\{}\\{}", hive.prefix(), subkey, name),
                    source: e,
                })
        }
    }
}

pub fn reg_delete_value(hive: Hive, subkey: &str, name: &str) -> Result<()> {
    let root = hive.open_predef();
    let Ok(key) = root.open_subkey_with_flags(subkey, KEY_WRITE) else {
        return Ok(());
    };
    match key.delete_value(name) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(TaktError::Registry {
            path: format!("{}\\{}\\{}", hive.prefix(), subkey, name),
            source: e,
        }),
    }
}

pub fn reg_enum_subkeys(hive: Hive, subkey: &str) -> Vec<String> {
    let root = hive.open_predef();
    let Ok(key) = root.open_subkey_with_flags(subkey, KEY_READ) else {
        return Vec::new();
    };
    key.enum_keys().filter_map(|k| k.ok()).collect()
}

pub fn reg_enum_values(hive: Hive, subkey: &str) -> Vec<(String, SavedRegValue)> {
    let root = hive.open_predef();
    let Ok(key) = root.open_subkey_with_flags(subkey, KEY_READ) else {
        return Vec::new();
    };
    key.enum_values()
        .filter_map(|res| {
            let (name, val) = res.ok()?;
            let saved = SavedRegValue::from_reg_value(&val)?;
            Some((name, saved))
        })
        .collect()
}

/// Console programs on a Russian Windows write OEM-codepage bytes (cp866), not
/// UTF-8. Decoding them as UTF-8 turns every `powercfg`/`schtasks`/`fsutil`
/// message into mojibake, so try UTF-8 first and fall back to the active OEM
/// code page.
fn decode_console(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Ok(text) = std::str::from_utf8(bytes) {
        return text.to_string();
    }
    unsafe {
        let cp = GetOEMCP();
        let needed = MultiByteToWideChar(
            cp,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            std::ptr::null_mut(),
            0,
        );
        if needed <= 0 {
            return String::from_utf8_lossy(bytes).to_string();
        }
        let mut wide: Vec<u16> = vec![0; needed as usize];
        let written = MultiByteToWideChar(
            cp,
            0,
            bytes.as_ptr(),
            bytes.len() as i32,
            wide.as_mut_ptr(),
            needed,
        );
        if written <= 0 {
            return String::from_utf8_lossy(bytes).to_string();
        }
        String::from_utf16_lossy(&wide[..written as usize])
    }
}

/// `\Microsoft\Windows\Foo\Bar` -> (`\Microsoft\Windows\Foo\`, `Bar`).
fn split_task_path(full: &str) -> (String, String) {
    match full.rfind('\\') {
        Some(i) => (full[..=i].to_string(), full[i + 1..].to_string()),
        None => ("\\".to_string(), full.to_string()),
    }
}

/// Current enabled state of a scheduled task. `None` when the task is absent or
/// PowerShell is unavailable. Uses `Get-ScheduledTask`, whose state names are
/// locale-independent, unlike `schtasks` output.
pub fn task_is_enabled(task_path: &str) -> Option<bool> {
    let (folder, name) = split_task_path(task_path);
    let script = format!(
        "$t = Get-ScheduledTask -TaskPath '{}' -TaskName '{}' -ErrorAction SilentlyContinue; \
         if ($t) {{ $t.State }}",
        folder.replace('\'', "''"),
        name.replace('\'', "''")
    );
    let out = run_powershell(&script).ok()?;
    let state = out.trim();
    if state.is_empty() {
        None
    } else {
        Some(!state.eq_ignore_ascii_case("Disabled"))
    }
}

/// Active AC index of a power setting, read without parsing localized labels.
///
/// `powercfg /query` prints min/max/increment or possible indices first and
/// ALWAYS finishes with the two lines:
///   Current AC Power Setting Index: 0x...
///   Current DC Power Setting Index: 0x...
/// Taking the second-to-last `0x...` line reads the real AC value regardless
/// of OS display language.
pub fn powercfg_ac_index(subgroup: &str, setting: &str) -> Option<u32> {
    let out = run_cmd("powercfg", &["/query", "SCHEME_CURRENT", subgroup, setting]).ok()?;
    parse_powercfg_ac_index(&out)
}

fn parse_powercfg_ac_index(out: &str) -> Option<u32> {
    let values: Vec<u32> = out
        .lines()
        .filter_map(|line| {
            let lower = line.to_ascii_lowercase();
            let pos = lower.find("0x")?;
            let hex: String = lower[pos + 2..]
                .chars()
                .take_while(|c| c.is_ascii_hexdigit())
                .collect();
            if hex.is_empty() {
                None
            } else {
                u32::from_str_radix(&hex, 16).ok()
            }
        })
        .collect();
    if values.len() >= 2 {
        Some(values[values.len() - 2])
    } else {
        None
    }
}

/// Run an external command with CREATE_NO_WINDOW and return stdout on success.
pub fn run_cmd(program: &str, args: &[&str]) -> Result<String> {
    let output = Command::new(program)
        .args(args)
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .map_err(|e| TaktError::Command {
            program: format!("{} {}", program, args.join(" ")),
            code: -1,
            stderr: e.to_string(),
        })?;

    if output.status.success() {
        Ok(decode_console(&output.stdout).trim().to_string())
    } else {
        let stderr = decode_console(&output.stderr).trim().to_string();
        let stdout = decode_console(&output.stdout).trim().to_string();
        Err(TaktError::Command {
            program: format!("{} {}", program, args.join(" ")),
            code: output.status.code().unwrap_or(-1),
            stderr: if stderr.is_empty() { stdout } else { stderr },
        })
    }
}

/// Run a PowerShell one-liner with CREATE_NO_WINDOW.
pub fn run_powershell(script: &str) -> Result<String> {
    run_cmd(
        "powershell.exe",
        &[
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            script,
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_real_ac_index_from_localized_powercfg() {
        let sample = "\
GUID схемы питания: 4f6cdaac-e1f7-4563-8551-5f3f8d1bdc4d  (Максимальная производительность)
  GUID подгруппы: 54533251-82be-4824-96c1-47b60b740d00  (Управление питанием процессора)
    Минимальная возможная настройка: 0x00000000
    Максимальная возможная настройка: 0x00000064
    Инкремент возможных настроек: 0x00000001
  Текущий индекс настройки питания от сети: 0x00000064
  Текущий индекс настройки питания от батарей: 0x00000005
";
        assert_eq!(parse_powercfg_ac_index(sample), Some(0x64));
        assert_eq!(parse_powercfg_ac_index("no hex values here"), None);
    }
}
