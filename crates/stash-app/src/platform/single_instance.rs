use anyhow::{Context, Result};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE};
use windows::Win32::System::Threading::CreateMutexW;

const MUTEX_NAME: &str = "Local\\StashLauncherSingleInstance";

/// A named kernel mutex held for the lifetime of the process. The second
/// launch sees `ERROR_ALREADY_EXISTS` and exits quietly.
pub struct SingleInstance {
    handle: HANDLE,
    is_single: bool,
}

impl SingleInstance {
    pub fn acquire() -> Result<Self> {
        let name: Vec<u16> = MUTEX_NAME
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let handle = unsafe { CreateMutexW(None, false, PCWSTR(name.as_ptr())) }
            .context("creating the single-instance mutex")?;
        let already_exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
        Ok(Self {
            handle,
            is_single: !already_exists,
        })
    }

    pub fn is_single(&self) -> bool {
        self.is_single
    }
}

impl Drop for SingleInstance {
    fn drop(&mut self) {
        if !self.handle.0.is_null() {
            unsafe {
                let _ = CloseHandle(self.handle);
            }
        }
    }
}
