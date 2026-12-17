//! Native Windows clipboard access (no extra crate).

use std::ptr;
use std::thread;
use std::time::Duration;

use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    SetClipboardData,
};
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;

const RETRIES: usize = 6;
const RETRY_DELAY: Duration = Duration::from_millis(12);

fn open_with_retry(owner: Option<HWND>) -> Result<(), String> {
    let mut last = String::new();
    for attempt in 0..RETRIES {
        match unsafe { OpenClipboard(owner) } {
            Ok(()) => return Ok(()),
            Err(err) => {
                last = err.to_string();
                if attempt + 1 < RETRIES {
                    thread::sleep(RETRY_DELAY);
                }
            }
        }
    }
    Err(format!("OpenClipboard failed: {last}"))
}

/// Read Unicode text from the clipboard, if present.
pub fn get_text() -> Option<String> {
    open_with_retry(None).ok()?;
    let result = (|| -> Option<String> {
        unsafe {
            IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).ok()?;
            let handle = GetClipboardData(CF_UNICODETEXT.0 as u32).ok()?;
            let hglobal = HGLOBAL(handle.0);
            let ptr = GlobalLock(hglobal) as *const u16;
            if ptr.is_null() {
                return None;
            }
            let bytes = GlobalSize(hglobal);
            let units = bytes / 2;
            let mut len = 0usize;
            while len < units {
                let unit = ptr::read(ptr.add(len));
                if unit == 0 {
                    break;
                }
                len += 1;
            }
            let text = String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len));
            let _ = GlobalUnlock(hglobal);
            Some(text)
        }
    })();
    unsafe {
        let _ = CloseClipboard();
    }
    result
}

/// Replace the clipboard contents with `text`.
pub fn set_text(owner: HWND, text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    open_with_retry(Some(owner))?;
    let result = (|| -> Result<(), String> {
        unsafe {
            EmptyClipboard().map_err(|e| format!("EmptyClipboard failed: {e}"))?;
            let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes)
                .map_err(|e| format!("GlobalAlloc failed: {e}"))?;
            let dst = GlobalLock(hmem);
            if dst.is_null() {
                let _ = GlobalFree(Some(hmem));
                return Err("GlobalLock failed".into());
            }
            ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, dst as *mut u8, bytes);
            let _ = GlobalUnlock(hmem);
            let handle = HANDLE(hmem.0);
            if SetClipboardData(CF_UNICODETEXT.0 as u32, Some(handle)).is_err() {
                let _ = GlobalFree(Some(hmem));
                return Err("SetClipboardData failed".into());
            }
            Ok(())
        }
    })();
    unsafe {
        let _ = CloseClipboard();
    }
    result
}
