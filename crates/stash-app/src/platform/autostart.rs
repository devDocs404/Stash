//! "Start with Windows" via the current user's Run key. No admin rights,
//! no third-party launcher library.

use anyhow::{Context, Result};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows::Win32::System::Registry::{
    RegCloseKey, RegCreateKeyExW, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_OPTION_NON_VOLATILE, REG_SZ,
    REG_VALUE_TYPE,
};

const RUN_KEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const VALUE_NAME: &str = "Stash";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn expected_command() -> Result<String> {
    let exe = std::env::current_exe().context("resolving current executable path")?;
    Ok(format!("\"{}\"", exe.display()))
}

fn open_run_key(access: windows::Win32::System::Registry::REG_SAM_FLAGS) -> Result<HKEY> {
    let subkey = wide(RUN_KEY);
    let mut key = HKEY::default();
    let result = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            PCWSTR(subkey.as_ptr()),
            Some(0),
            access,
            &mut key,
        )
    };
    if result != ERROR_SUCCESS {
        return Err(anyhow::anyhow!("opening HKCU\\{RUN_KEY}: {}", result.0));
    }
    Ok(key)
}

pub fn is_enabled() -> bool {
    let Ok(key) = open_run_key(KEY_QUERY_VALUE) else {
        return false;
    };
    let value_name = wide(VALUE_NAME);
    let mut kind = REG_VALUE_TYPE::default();
    let mut size = 0u32;
    let first = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut kind),
            None,
            Some(&mut size),
        )
    };
    if first != ERROR_SUCCESS || size == 0 {
        unsafe {
            let _ = RegCloseKey(key);
        }
        return false;
    }
    let mut data = vec![0u8; size as usize];
    let second = unsafe {
        RegQueryValueExW(
            key,
            PCWSTR(value_name.as_ptr()),
            None,
            Some(&mut kind),
            Some(data.as_mut_ptr()),
            Some(&mut size),
        )
    };
    unsafe {
        let _ = RegCloseKey(key);
    }
    if second != ERROR_SUCCESS || kind != REG_SZ {
        return false;
    }
    let units: Vec<u16> = data
        .chunks_exact(2)
        .map(|c| u16::from_le_bytes([c[0], c[1]]))
        .take_while(|&u| u != 0)
        .collect();
    let stored = String::from_utf16_lossy(&units);
    match expected_command() {
        Ok(expected) => stored.eq_ignore_ascii_case(&expected),
        Err(_) => !stored.is_empty(),
    }
}

/// Enables or disables auto start for the current executable under the
/// current user's Run key (no administrator rights required).
pub fn set_enabled(enabled: bool) -> Result<()> {
    if enabled {
        let command = expected_command()?;
        let subkey = wide(RUN_KEY);
        let value_name = wide(VALUE_NAME);
        let mut key = HKEY::default();
        let result = unsafe {
            RegCreateKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                PCWSTR::null(),
                REG_OPTION_NON_VOLATILE,
                KEY_SET_VALUE,
                None,
                &mut key,
                None,
            )
        };
        if result != ERROR_SUCCESS {
            anyhow::bail!("opening HKCU\\{RUN_KEY} for writing: {}", result.0);
        }
        let wide_cmd: Vec<u16> = command.encode_utf16().chain(std::iter::once(0)).collect();
        let bytes: &[u8] = unsafe {
            std::slice::from_raw_parts(wide_cmd.as_ptr() as *const u8, wide_cmd.len() * 2)
        };
        let set = unsafe {
            RegSetValueExW(
                key,
                PCWSTR(value_name.as_ptr()),
                Some(0),
                REG_SZ,
                Some(bytes),
            )
        };
        unsafe {
            let _ = RegCloseKey(key);
        }
        if set != ERROR_SUCCESS {
            anyhow::bail!("writing the Run value: {}", set.0);
        }
        Ok(())
    } else {
        let key = open_run_key(KEY_SET_VALUE)?;
        let value_name = wide(VALUE_NAME);
        let deleted = unsafe { RegDeleteValueW(key, PCWSTR(value_name.as_ptr())) };
        unsafe {
            let _ = RegCloseKey(key);
        }
        if deleted != ERROR_SUCCESS && deleted != ERROR_FILE_NOT_FOUND {
            anyhow::bail!("removing the Run value: {}", deleted.0);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Touches the real `HKCU\...\Run` value, so it is opt-in:
    /// `cargo test -p stash-app autostart_roundtrip -- --ignored`.
    #[test]
    #[ignore = "writes the current user's Run registry key; run explicitly with --ignored"]
    fn autostart_roundtrip() {
        let before = is_enabled();
        set_enabled(true).expect("enable autostart");
        assert!(is_enabled(), "autostart should read back as enabled");
        set_enabled(false).expect("disable autostart");
        assert!(!is_enabled(), "autostart should read back as disabled");
        if before {
            let _ = set_enabled(true);
        }
    }
}
