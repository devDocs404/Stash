//! Small Win32 window helpers shared by the app shell.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::{w, BOOL, PCSTR, PCWSTR};
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_BORDER_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
    DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows::Win32::UI::WindowsAndMessaging::{
    BringWindowToTop, GetCursorPos, GetForegroundWindow, GetWindowThreadProcessId, MessageBoxW,
    SetForegroundWindow, SetWindowPos, ShowWindow, HWND_TOPMOST, MB_ICONERROR, MB_OK,
    MB_SETFOREGROUND, MB_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_SHOW,
};

pub fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Blocking native error dialog for failures that happen before the palette
/// can be shown.
pub fn error_box(title: &str, message: &str) {
    let title_w = wide_null(title);
    let message_w = wide_null(message);
    unsafe {
        MessageBoxW(
            None,
            PCWSTR(message_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            MB_OK | MB_ICONERROR | MB_SETFOREGROUND | MB_TOPMOST,
        );
    }
}

/// Top-left position that centers a `width` x `height` palette on the work
/// area of the monitor holding the mouse cursor.
pub fn center_on_cursor_monitor(width: i32, height: i32) -> Option<(i32, i32)> {
    unsafe {
        let mut cursor = POINT::default();
        GetCursorPos(&mut cursor).ok()?;
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if !GetMonitorInfoW(monitor, &mut info).as_bool() {
            return None;
        }
        let work: RECT = info.rcWork;
        let x = work.left + ((work.right - work.left - width) / 2).max(0);
        let y = work.top + ((work.bottom - work.top - height) / 2).max(0);
        Some((x, y))
    }
}

/// Show and foreground the palette, working around the foreground lock.
pub unsafe fn force_foreground(hwnd: HWND, focus: HWND) {
    let fg = GetForegroundWindow();
    let cur_tid = GetCurrentThreadId();
    let fg_tid = if fg.0.is_null() {
        0
    } else {
        GetWindowThreadProcessId(fg, None)
    };
    let attached =
        fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = SetForegroundWindow(hwnd);
    let _ = BringWindowToTop(hwnd);
    let _ = SetWindowPos(
        hwnd,
        Some(HWND_TOPMOST),
        0,
        0,
        0,
        0,
        SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
    );
    if !focus.0.is_null() {
        let _ = SetFocus(Some(focus));
    }
    if attached {
        let _ = AttachThreadInput(cur_tid, fg_tid, false);
    }
}

/// Windows 11 rounded corners, a border color that blends into the palette,
/// and the immersive dark-mode hint for system menus.
pub unsafe fn apply_dwm(hwnd: HWND, dark: bool, bg_colorref: u32) {
    let pref = DWMWCP_ROUND;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_WINDOW_CORNER_PREFERENCE,
        &pref as *const _ as *const c_void,
        size_of::<windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE>() as u32,
    );
    let dark_flag = BOOL::from(dark);
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_USE_IMMERSIVE_DARK_MODE,
        &dark_flag as *const _ as *const c_void,
        size_of::<BOOL>() as u32,
    );
    let border = bg_colorref;
    let _ = DwmSetWindowAttribute(
        hwnd,
        DWMWA_BORDER_COLOR,
        &border as *const _ as *const c_void,
        size_of::<u32>() as u32,
    );
    allow_dark_mode_for_window(hwnd, dark);
}

unsafe fn allow_dark_mode_for_window(hwnd: HWND, allow: bool) {
    if let Ok(module) = LoadLibraryW(w!("uxtheme.dll")) {
        if let Some(proc) = GetProcAddress(module, PCSTR(133 as *const u8)) {
            let allow_window: unsafe extern "system" fn(HWND, BOOL) -> BOOL =
                std::mem::transmute(proc);
            let _ = allow_window(hwnd, BOOL::from(allow));
        }
    }
}

/// Ask uxtheme for dark or light native menus (tray menu, EDIT context menu).
/// These are the widely used undocumented ordinals 135/136; failure is harmless.
pub unsafe fn set_preferred_app_mode(dark: bool) {
    if let Ok(module) = LoadLibraryW(w!("uxtheme.dll")) {
        if let Some(proc) = GetProcAddress(module, PCSTR(135 as *const u8)) {
            let set_mode: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(proc);
            let _ = set_mode(if dark { 2 } else { 3 });
        }
        if let Some(proc) = GetProcAddress(module, PCSTR(136 as *const u8)) {
            let flush: unsafe extern "system" fn() = std::mem::transmute(proc);
            flush();
        }
    }
}
