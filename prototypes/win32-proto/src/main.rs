//! Standalone raw Win32 + GDI prototype for Stash.
//!
//! No egui, no winit, no WebView, no GPU renderer. A hidden borderless window,
//! a global hotkey, a tray icon, CPU-antialiased GDI rendering, and native
//! EDIT controls.

mod memory;
mod paint;

use std::ffi::c_void;
use std::io::Write;
use std::mem::size_of;
use std::ptr::null_mut;
use std::time::{Duration, Instant};

use windows::core::{w, BOOL, PCWSTR};
use windows::Win32::Foundation::{
    GlobalFree, HANDLE, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM,
};
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE,
    DWMWCP_ROUND,
};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateBitmap, CreateCompatibleDC, CreateDIBSection, CreateSolidBrush,
    DeleteDC, DeleteObject, EndPaint, GetDC, GetMonitorInfoW, InvalidateRect, MonitorFromPoint,
    ReleaseDC, SelectObject, SetBkColor, SetTextColor, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER,
    BI_RGB, DIB_RGB_COLORS, HBITMAP, HBRUSH, HDC, HGDIOBJ, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Memory::{
    GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE,
};
use windows::Win32::System::Ole::CF_UNICODETEXT;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::System::Threading::{AttachThreadInput, GetCurrentThreadId};
use windows::Win32::UI::Controls::{EM_SETMARGINS, EM_SETRECTNP, EM_SETSEL};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, RegisterHotKey, SetFocus, TrackMouseEvent, UnregisterHotKey, MOD_CONTROL,
    MOD_NOREPEAT, MOD_SHIFT, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, BringWindowToTop, CallWindowProcW, CreateIconIndirect, CreatePopupMenu,
    CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyMenu, DestroyWindow, DispatchMessageW,
    GetClientRect, GetCursorPos, GetForegroundWindow, GetMessageW, GetWindowTextLengthW,
    GetWindowTextW, GetWindowThreadProcessId, IsWindowVisible, KillTimer, LoadCursorW, PostMessageW,
    PostQuitMessage, RegisterClassExW, SendMessageW, SetCursor, SetForegroundWindow,
    SetWindowLongPtrW, SetWindowPos, SetWindowTextW, SetTimer, ShowWindow, TrackPopupMenu,
    TranslateMessage, WindowFromPoint, CREATESTRUCTW, CS_DROPSHADOW, CS_HREDRAW, CS_VREDRAW,
    EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL, ES_AUTOVSCROLL, ES_LEFT, ES_MULTILINE,
    ES_NOHIDESEL, ES_WANTRETURN, GWLP_WNDPROC, HICON, HMENU, HTCLIENT, HWND_TOPMOST, ICONINFO, IDC_ARROW,
    IDC_HAND, MF_SEPARATOR, MF_STRING, SC_KEYMENU, SC_MOUSEMENU, SW_HIDE, SW_SHOW, SWP_NOACTIVATE,
    SWP_NOMOVE, SWP_NOSIZE, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTBUTTON, WA_ACTIVE, WA_CLICKACTIVE,
    WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE, WM_APP, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_HOTKEY, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NCCREATE, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR,
    WM_SETFONT, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOMMAND, WM_THEMECHANGED, WM_TIMER, WNDCLASSEXW,
    WS_CHILD, WS_VISIBLE,
};

const CLASS_NAME: &str = "StashProtoWindow";
const TITLE: &str = "Stash Prototype";
const HOTKEY_ID: i32 = 0x5101;
const WM_TRAY: u32 = WM_APP + 1;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const WM_APP_EDIT_ACTION: u32 = WM_APP + 2;
const TIMER_ANIM: usize = 1;
const TIMER_SAVE: usize = 2;
const TIMER_REPORT: usize = 4;
const ID_SEARCH_EDIT: i32 = 100;
const ID_EDITOR_EDIT: i32 = 101;
const CMD_OPEN: u32 = 1001;
const CMD_NEW: u32 = 1002;
const CMD_REPORT: u32 = 1003;
const CMD_EXIT: u32 = 1004;

const W: i32 = paint::WINDOW_W;
const H: i32 = paint::WINDOW_H;

static mut APP_PTR: *mut ProtoApp = null_mut();

unsafe fn app_mut<'a>() -> Option<&'a mut ProtoApp> {
    let ptr = APP_PTR;
    if ptr.is_null() {
        None
    } else {
        Some(&mut *ptr)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Search,
    Editor,
}

struct MockEntry {
    title: &'static str,
    preview: &'static str,
    time: &'static str,
    body: &'static str,
}

const ENTRIES: [MockEntry; 5] = [
    MockEntry {
        title: "Design review notes",
        preview: "Keep the palette warm, quiet, and deliberate — less chrome, more focus.",
        time: "2m",
        body: "Design review notes\n\nKeep the palette warm, quiet, and deliberate.\nLess chrome, more focus. Every border earns its place.\n",
    },
    MockEntry {
        title: "SQLite FTS5 ranking",
        preview: "Exact title > prefix > substring > content. Pinned notes come first.",
        time: "1h",
        body: "SQLite FTS5 ranking\n\nExact title > title prefix > title substring > content.\nPinned notes first, then updated_at DESC.\n",
    },
    MockEntry {
        title: "Win32 prototype checklist",
        preview: "Hidden window, Ctrl+Space, GDI double buffer, native EDIT, tray icon.",
        time: "Yesterday",
        body: "Win32 prototype checklist\n\n- Hidden popup window\n- Ctrl+Space global hotkey\n- GDI double-buffered painting\n- Native EDIT controls\n- Tray icon and menu\n- Measure WS, private WS, private bytes\n",
    },
    MockEntry {
        title: "Meeting notes — Thursday",
        preview: "Ship the lightweight shell first. Measure, then migrate.",
        time: "Mon",
        body: "Meeting notes — Thursday\n\nShip the lightweight shell first.\nMeasure real process memory, then migrate Stash.\n",
    },
    MockEntry {
        title: "Release checklist",
        preview: "Build release, measure hidden and shown memory, confirm no GPU DLLs.",
        time: "12 Dec",
        body: "Release checklist\n\nBuild release\nMeasure hidden and shown memory\nConfirm no GPU driver modules\nRun the full Milestone 1 QA pass\n",
    },
];

struct RowItem {
    kind: paint::RowKind,
    title: String,
    preview: String,
    time: String,
    entry_index: Option<usize>,
}

struct ProtoApp {
    hwnd: HWND,
    search_edit: HWND,
    editor_edit: HWND,
    search_old_proc: isize,
    editor_old_proc: isize,
    mem_dc: HDC,
    dib: HBITMAP,
    bits: *mut u32,
    old_bmp: HGDIOBJ,
    fonts: paint::Fonts,
    theme: paint::Theme,
    edit_brush: HBRUSH,
    icon: HICON,
    tray_added: bool,
    nid: NOTIFYICONDATAW,
    hk_registered: bool,
    hotkey_label: &'static str,
    mode: Mode,
    query: String,
    rows: Vec<RowItem>,
    selected: usize,
    sel_t: Vec<f32>,
    hov_t: Vec<f32>,
    hover_index: Option<usize>,
    anim_timer: bool,
    last_tick: Option<Instant>,
    editing_index: Option<usize>,
    editing_title: String,
    editing_new: bool,
    save_status: String,
    save_timer: bool,
    ignore_inactive_until: Instant,
    track_mouse: bool,
    quitting: bool,
}

unsafe impl Send for ProtoApp {}

impl ProtoApp {
    unsafe fn new() -> Result<Self, String> {
        let theme = detect_theme();
        let fonts = paint::Fonts::load();
        let edit_brush = CreateSolidBrush(theme.edit_bg().colorref());
        if edit_brush.0.is_null() {
            fonts.destroy();
            return Err("could not create edit brush".into());
        }
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        ReleaseDC(None, screen_dc);
        if mem_dc.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(edit_brush.0));
            fonts.destroy();
            return Err("could not create memory DC".into());
        }
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: W,
                biHeight: -H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut raw_bits: *mut c_void = null_mut();
        let dib = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut raw_bits, None, 0) {
            Ok(dib) => dib,
            Err(err) => {
                let _ = DeleteDC(mem_dc);
                let _ = DeleteObject(HGDIOBJ(edit_brush.0));
                fonts.destroy();
                return Err(format!("could not create DIB: {err}"));
            }
        };
        let old_bmp = SelectObject(mem_dc, HGDIOBJ(dib.0));
        let icon = create_app_icon(32).unwrap_or_default();
        let now = Instant::now();
        let mut app = Self {
            hwnd: HWND::default(),
            search_edit: HWND::default(),
            editor_edit: HWND::default(),
            search_old_proc: 0,
            editor_old_proc: 0,
            mem_dc,
            dib,
            bits: raw_bits as *mut u32,
            old_bmp,
            fonts,
            theme,
            edit_brush,
            icon,
            tray_added: false,
            nid: NOTIFYICONDATAW::default(),
            hk_registered: false,
            hotkey_label: "",
            mode: Mode::Search,
            query: String::new(),
            rows: Vec::new(),
            selected: 0,
            sel_t: Vec::new(),
            hov_t: Vec::new(),
            hover_index: None,
            anim_timer: false,
            last_tick: None,
            editing_index: None,
            editing_title: String::new(),
            editing_new: true,
            save_status: "Saved".into(),
            save_timer: false,
            ignore_inactive_until: now,
            track_mouse: false,
            quitting: false,
        };
        app.refresh_rows(true);
        Ok(app)
    }

    unsafe fn create_children(&mut self, instance: HINSTANCE) {
        let class = wide_null("EDIT");
        let empty = wide_null("");
        let search_style = WS_CHILD
            | WS_VISIBLE
            | WINDOW_STYLE((ES_AUTOHSCROLL | ES_NOHIDESEL | ES_LEFT) as u32);
        let search = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class.as_ptr()),
            PCWSTR(empty.as_ptr()),
            search_style,
            paint::SEARCH_EDIT.x,
            paint::SEARCH_EDIT.y,
            paint::SEARCH_EDIT.w,
            paint::SEARCH_EDIT.h,
            Some(self.hwnd),
            Some(HMENU(
                ID_SEARCH_EDIT as *mut c_void,
            )),
            Some(instance),
            None,
        );
        if let Ok(hwnd) = search {
            self.search_edit = hwnd;
            SendMessageW(
                hwnd,
                WM_SETFONT,
                Some(WPARAM(self.fonts.search.0 as usize)),
                Some(LPARAM(1)),
            );
            SendMessageW(
                hwnd,
                EM_SETMARGINS,
                Some(WPARAM(3)),
                Some(LPARAM(((8isize) << 16) | 0)),
            );
            let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, edit_subclass as usize as isize);
            self.search_old_proc = old;
        } else {
            log_line("ERROR: could not create search EDIT control");
        }

        let editor_style = WS_CHILD
            | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32);
        let child_rect = paint::editor_child_rect();
        let editor = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class.as_ptr()),
            PCWSTR(empty.as_ptr()),
            editor_style,
            child_rect.x,
            child_rect.y,
            child_rect.w,
            child_rect.h,
            Some(self.hwnd),
            Some(HMENU(
                ID_EDITOR_EDIT as *mut c_void,
            )),
            Some(instance),
            None,
        );
        if let Ok(hwnd) = editor {
            self.editor_edit = hwnd;
            SendMessageW(
                hwnd,
                WM_SETFONT,
                Some(WPARAM(self.fonts.mono.0 as usize)),
                Some(LPARAM(1)),
            );
            let mut text_rect = RECT {
                left: paint::EDITOR_TEXT_PAD_X,
                top: paint::EDITOR_TEXT_PAD_Y,
                right: child_rect.w - paint::EDITOR_TEXT_PAD_X,
                bottom: child_rect.h - paint::EDITOR_TEXT_PAD_Y,
            };
            SendMessageW(
                hwnd,
                EM_SETRECTNP,
                Some(WPARAM(0)),
                Some(LPARAM(&mut text_rect as *mut RECT as isize)),
            );
            let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, edit_subclass as usize as isize);
            self.editor_old_proc = old;
        } else {
            log_line("ERROR: could not create editor EDIT control");
        }
    }

    unsafe fn apply_dwm(&self, hwnd: HWND) {
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            &pref as *const _ as *const c_void,
            size_of::<windows::Win32::Graphics::Dwm::DWM_WINDOW_CORNER_PREFERENCE>() as u32,
        );
        let dark = BOOL::from(self.theme.dark);
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            &dark as *const _ as *const c_void,
            size_of::<BOOL>() as u32,
        );
    }

    unsafe fn register_hotkey(&mut self) {
        let primary = RegisterHotKey(
            Some(self.hwnd),
            HOTKEY_ID,
            MOD_CONTROL | MOD_NOREPEAT,
            windows::Win32::UI::Input::KeyboardAndMouse::VK_SPACE.0 as u32,
        );
        if primary.is_ok() {
            self.hk_registered = true;
            self.hotkey_label = "Ctrl+Space";
            log_line("hotkey registered: Ctrl+Space");
            return;
        }
        let primary_err = primary.err();
        let fallback = RegisterHotKey(
            Some(self.hwnd),
            HOTKEY_ID,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            windows::Win32::UI::Input::KeyboardAndMouse::VK_SPACE.0 as u32,
        );
        if fallback.is_ok() {
            self.hk_registered = true;
            self.hotkey_label = "Ctrl+Shift+Space";
            log_line(&format!(
                "Ctrl+Space unavailable ({primary_err:?}); hotkey registered: Ctrl+Shift+Space"
            ));
        } else {
            log_line(&format!(
                "ERROR: global hotkey unavailable: primary={primary_err:?} fallback={:?}",
                fallback.err()
            ));
        }
    }

    unsafe fn add_tray(&mut self) {
        let mut nid = NOTIFYICONDATAW::default();
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY;
        nid.hIcon = self.icon;
        let tip = if self.hk_registered {
            format!("Stash Prototype — press {} to open", self.hotkey_label)
        } else {
            "Stash Prototype — hotkey unavailable".to_owned()
        };
        write_tip(&mut nid.szTip, &tip);
        if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            self.nid = nid;
            self.tray_added = true;
            log_line("tray icon created");
        } else {
            log_line("ERROR: tray icon could not be created");
        }
    }

    fn refresh_rows(&mut self, reset: bool) {
        let q = self.query.trim().to_lowercase();
        let mut rows = Vec::new();
        for (index, entry) in ENTRIES.iter().enumerate() {
            let matches = q.is_empty()
                || entry.title.to_lowercase().contains(&q)
                || entry.preview.to_lowercase().contains(&q)
                || entry.body.to_lowercase().contains(&q);
            if matches {
                rows.push(RowItem {
                    kind: paint::RowKind::Entry,
                    title: entry.title.to_owned(),
                    preview: entry.preview.to_owned(),
                    time: entry.time.to_owned(),
                    entry_index: Some(index),
                });
            }
        }
        let query = self.query.trim();
        if !query.is_empty() {
            let truncated: String = query.chars().take(46).collect();
            let suffix = if query.chars().count() > 46 { "…" } else { "" };
            rows.push(RowItem {
                kind: paint::RowKind::Create,
                title: format!("Create “{truncated}{suffix}”"),
                preview: "New note — write it, then it saves itself".to_owned(),
                time: String::new(),
                entry_index: None,
            });
        }
        let len = rows.len();
        self.rows = rows;
        if reset {
            self.sel_t = vec![0.0; len];
            self.hov_t = vec![0.0; len];
            self.hover_index = None;
            self.selected = 0;
        } else {
            self.sel_t.resize(len, 0.0);
            self.hov_t.resize(len, 0.0);
        }
        if len == 0 {
            self.selected = 0;
        } else {
            self.selected = self.selected.min(len - 1);
        }
    }

    unsafe fn start_anim(&mut self) {
        if self.mode != Mode::Search || !IsWindowVisible(self.hwnd).as_bool() {
            self.snap_anim();
            InvalidateRect(Some(self.hwnd), None, false);
            return;
        }
        if self.last_tick.is_none() {
            self.last_tick = Some(Instant::now());
        }
        if !self.anim_timer {
            SetTimer(Some(self.hwnd), TIMER_ANIM, 16, None);
            self.anim_timer = true;
        }
        InvalidateRect(Some(self.hwnd), None, false);
    }

    fn snap_anim(&mut self) {
        let len = self.rows.len();
        for i in 0..len {
            self.sel_t[i] = if i == self.selected { 1.0 } else { 0.0 };
            self.hov_t[i] = if Some(i) == self.hover_index { 1.0 } else { 0.0 };
        }
    }

    fn reset_anim_for_show(&mut self) {
        for v in &mut self.sel_t {
            *v = 0.0;
        }
        for v in &mut self.hov_t {
            *v = 0.0;
        }
        self.hover_index = None;
        self.last_tick = Some(Instant::now());
    }

    unsafe fn tick_anim(&mut self) {
        let now = Instant::now();
        let dt = self
            .last_tick
            .map(|t| now.duration_since(t).as_secs_f32().min(0.05))
            .unwrap_or(0.016);
        self.last_tick = Some(now);
        let step = dt / 0.12;
        let mut moving = false;
        let len = self.rows.len();
        for i in 0..len {
            let targets = [
                (i == self.selected, true, i, &mut self.sel_t, 0.0f32),
                (Some(i) == self.hover_index, false, i, &mut self.hov_t, 1.0f32),
            ];
            let _ = &targets;
        }
        for i in 0..len {
            let sel_target = if i == self.selected { 1.0 } else { 0.0 };
            let hov_target = if Some(i) == self.hover_index { 1.0 } else { 0.0 };
            let s = &mut self.sel_t[i];
            if *s < sel_target {
                *s = (*s + step).min(sel_target);
            } else if *s > sel_target {
                *s = (*s - step).max(sel_target);
            }
            if (*s - sel_target).abs() > 0.001 {
                moving = true;
            }
            let h = &mut self.hov_t[i];
            if *h < hov_target {
                *h = (*h + step).min(hov_target);
            } else if *h > hov_target {
                *h = (*h - step).max(hov_target);
            }
            if (*h - hov_target).abs() > 0.001 {
                moving = true;
            }
        }
        if !moving {
            for i in 0..len {
                self.sel_t[i] = if i == self.selected { 1.0 } else { 0.0 };
                self.hov_t[i] = if Some(i) == self.hover_index { 1.0 } else { 0.0 };
            }
            if self.anim_timer {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
                self.anim_timer = false;
            }
            self.last_tick = None;
        }
        InvalidateRect(Some(self.hwnd), None, false);
    }

    fn current_focus_edit(&self) -> HWND {
        match self.mode {
            Mode::Search => self.search_edit,
            Mode::Editor => self.editor_edit,
        }
    }

    unsafe fn force_foreground(&self, hwnd: HWND, focus: HWND) {
        let fg = GetForegroundWindow();
        let cur_tid = GetCurrentThreadId();
        let fg_tid = if fg.0.is_null() {
            0
        } else {
            GetWindowThreadProcessId(fg, None)
        };
        let attached = fg_tid != 0 && fg_tid != cur_tid && AttachThreadInput(cur_tid, fg_tid, true).as_bool();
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

    unsafe fn show_palette(&mut self) {
        let mut cursor = POINT::default();
        let _ = GetCursorPos(&mut cursor);
        let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut x, mut y) = (0, 0);
        if GetMonitorInfoW(monitor, &mut info).as_bool() {
            let work = info.rcWork;
            x = work.left + ((work.right - work.left - W) / 2).max(0);
            y = work.top + ((work.bottom - work.top - H) / 2).max(0);
        }
        self.ignore_inactive_until = Instant::now() + Duration::from_millis(420);
        let _ = SetWindowPos(
            self.hwnd,
            Some(HWND_TOPMOST),
            x,
            y,
            W,
            H,
            SWP_NOACTIVATE,
        );
        let focus = self.current_focus_edit();
        self.force_foreground(self.hwnd, focus);
        if self.mode == Mode::Search {
            self.reset_anim_for_show();
            self.start_anim();
        }
        InvalidateRect(Some(self.hwnd), None, false);
        UpdateWindow(self.hwnd);
        SetTimer(Some(self.hwnd), TIMER_REPORT, 900, None);
        let mode = if self.mode == Mode::Search { "search" } else { "editor" };
        log_line(&format!("palette shown ({mode})"));
    }

    unsafe fn hide_palette(&mut self) {
        let _ = ShowWindow(self.hwnd, SW_HIDE);
        if self.anim_timer {
            let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
            self.anim_timer = false;
        }
        self.last_tick = None;
        self.hover_index = None;
        self.track_mouse = false;
        for v in &mut self.sel_t {
            *v = 0.0;
        }
        for v in &mut self.hov_t {
            *v = 0.0;
        }
        self.ignore_inactive_until = Instant::now() + Duration::from_millis(100);
        SetTimer(Some(self.hwnd), TIMER_REPORT, 700, None);
        log_line("palette hidden");
    }

    unsafe fn toggle(&mut self) {
        if IsWindowVisible(self.hwnd).as_bool() {
            self.hide_palette();
        } else {
            self.show_palette();
        }
    }

    unsafe fn focus_current(&self) {
        let focus = self.current_focus_edit();
        if !focus.0.is_null() && IsWindowVisible(self.hwnd).as_bool() {
            let _ = SetFocus(Some(focus));
        }
    }

    unsafe fn navigate(&mut self, delta: i32) {
        let len = self.rows.len();
        if len == 0 {
            return;
        }
        let cur = self.selected as i32;
        self.selected = (cur + delta).rem_euclid(len as i32) as usize;
        self.start_anim();
    }

    unsafe fn open_selected(&mut self) {
        if let Some(row) = self.rows.get(self.selected) {
            let kind = row.kind;
            let index = row.entry_index;
            match kind {
                paint::RowKind::Entry => {
                    if let Some(i) = index {
                        self.open_entry(i);
                    }
                }
                paint::RowKind::Create => self.new_draft(),
            }
        }
    }

    unsafe fn open_entry(&mut self, index: usize) {
        if index >= ENTRIES.len() {
            return;
        }
        let entry = &ENTRIES[index];
        self.mode = Mode::Editor;
        self.editing_index = Some(index);
        self.editing_new = false;
        if let Some(window) = self.editor_edit.0.is_null().then_some(()).map(|_| ()) {
            let _ = window;
        }
        self.set_editor_text(entry.body);
        self.editing_title = derive_title(entry.body);
        self.save_status = "Saved".into();
        self.show_editor_controls();
        log_line(&format!("opened entry: {}", entry.title));
    }

    unsafe fn new_draft(&mut self) {
        self.mode = Mode::Editor;
        self.editing_index = None;
        self.editing_new = true;
        self.editing_title.clear();
        self.set_editor_text("");
        self.save_status = "Saved".into();
        self.show_editor_controls();
        log_line("new draft");
    }

    unsafe fn set_editor_text(&mut self, text: &str) {
        if self.save_timer {
            let _ = KillTimer(Some(self.hwnd), TIMER_SAVE);
            self.save_timer = false;
        }
        if !self.editor_edit.0.is_null() {
            let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
            let _ = SetWindowTextW(self.editor_edit, PCWSTR(wide.as_ptr()));
            let len = GetWindowTextLengthW(self.editor_edit);
            SendMessageW(
                self.editor_edit,
                EM_SETSEL,
                Some(WPARAM(len as usize)),
                Some(LPARAM(len as isize)),
            );
        }
    }

    unsafe fn show_editor_controls(&mut self) {
        if self.save_timer {
            let _ = KillTimer(Some(self.hwnd), TIMER_SAVE);
            self.save_timer = false;
        }
        let _ = ShowWindow(self.search_edit, SW_HIDE);
        let _ = ShowWindow(self.editor_edit, SW_SHOW);
        let focus = self.current_focus_edit();
        let _ = SetFocus(Some(focus));
        InvalidateRect(Some(self.hwnd), None, false);
        InvalidateRect(Some(self.editor_edit), None, false);
        UpdateWindow(self.hwnd);
    }

    unsafe fn back_to_search(&mut self) {
        if self.save_timer {
            let _ = KillTimer(Some(self.hwnd), TIMER_SAVE);
            self.save_timer = false;
        }
        self.save_status = "Saved".into();
        self.mode = Mode::Search;
        let _ = ShowWindow(self.editor_edit, SW_HIDE);
        let _ = ShowWindow(self.search_edit, SW_SHOW);
        let _ = SetFocus(Some(self.search_edit));
        self.reset_anim_for_show();
        self.start_anim();
        InvalidateRect(Some(self.hwnd), None, false);
        InvalidateRect(Some(self.search_edit), None, false);
        UpdateWindow(self.hwnd);
    }

    unsafe fn copy_and_close(&mut self) {
        let text = window_text(self.editor_edit);
        if !text.is_empty() {
            if let Err(err) = set_clipboard_text(self.hwnd, &text) {
                log_line(&format!("clipboard copy failed: {err}"));
                self.save_status = "Could not copy".into();
                InvalidateRect(Some(self.hwnd), None, false);
                return;
            }
            log_line(&format!("copied {} characters to clipboard", text.chars().count()));
        }
        self.hide_palette();
    }

    unsafe fn show_tray_menu(&mut self) {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_OPEN as usize,
            PCWSTR(wide_null("Open Stash").as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_NEW as usize,
            PCWSTR(wide_null("New entry").as_ptr()),
        );
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_REPORT as usize,
            PCWSTR(wide_null("Report memory").as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(
            menu,
            MF_STRING,
            CMD_EXIT as usize,
            PCWSTR(wide_null("Exit").as_ptr()),
        );
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(self.hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
            pt.x,
            pt.y,
            Some(0),
            self.hwnd,
            None,
        )
        .0 as u32;
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(self.hwnd), windows::Win32::UI::WindowsAndMessaging::WM_NULL, WPARAM(0), LPARAM(0));
        if cmd != 0 {
            self.command(cmd);
        }
    }

    unsafe fn command(&mut self, cmd: u32) {
        match cmd {
            CMD_OPEN => {
                if IsWindowVisible(self.hwnd).as_bool() {
                    let focus = self.current_focus_edit();
                    self.force_foreground(self.hwnd, focus);
                } else {
                    self.show_palette();
                }
            }
            CMD_NEW => {
                self.new_draft();
                if !IsWindowVisible(self.hwnd).as_bool() {
                    self.show_palette();
                } else {
                    let focus = self.current_focus_edit();
                    self.force_foreground(self.hwnd, focus);
                }
            }
            CMD_REPORT => self.report("manual"),
            CMD_EXIT => {
                self.quitting = true;
                let _ = DestroyWindow(self.hwnd);
            }
            _ => {}
        }
    }

    unsafe fn on_command(&mut self, wparam: WPARAM, lparam: LPARAM) {
        let id = (wparam.0 & 0xFFFF) as i32;
        let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
        let control = HWND(lparam.0 as *mut c_void);
        if id == ID_SEARCH_EDIT && code == EN_CHANGE {
            self.query = window_text(self.search_edit);
            self.refresh_rows(true);
            self.start_anim();
        } else if id == ID_EDITOR_EDIT && code == EN_CHANGE {
            let text = window_text(self.editor_edit);
            self.editing_title = derive_title(&text);
            self.save_status = "Saving…".into();
            SetTimer(Some(self.hwnd), TIMER_SAVE, 420, None);
            self.save_timer = true;
            InvalidateRect(Some(self.hwnd), None, false);
            InvalidateRect(Some(self.editor_edit), None, false);
        } else if (id == ID_SEARCH_EDIT || id == ID_EDITOR_EDIT)
            && (code == EN_SETFOCUS || code == EN_KILLFOCUS)
        {
            InvalidateRect(Some(self.hwnd), None, false);
            InvalidateRect(Some(control), None, false);
        }
    }

    unsafe fn finish_autosave(&mut self) {
        self.save_timer = false;
        if self.mode == Mode::Editor {
            self.save_status = "Saved".into();
            InvalidateRect(Some(self.hwnd), None, false);
            log_line(&format!(
                "autosaved mock draft (title: {:?})",
                self.editing_title
            ));
        }
    }

    fn hit_row(&self, x: i32, y: i32) -> Option<usize> {
        for i in 0..self.rows.len() {
            if paint::row_rect(i).contains(x, y) && paint::ROW_X <= x && x < paint::ROW_X + paint::ROW_W {
                return Some(i);
            }
        }
        None
    }

    unsafe fn on_click(&mut self, x: i32, y: i32) {
        match self.mode {
            Mode::Search => {
                if paint::NEW_BUTTON.contains(x, y) {
                    self.new_draft();
                } else if let Some(index) = self.hit_row(x, y) {
                    self.selected = index;
                    self.open_selected();
                }
            }
            Mode::Editor => {
                if paint::BACK_BUTTON.contains(x, y) {
                    self.back_to_search();
                } else if paint::COPY_BUTTON.contains(x, y) {
                    self.copy_and_close();
                }
            }
        }
    }

    unsafe fn on_mouse_move(&mut self, x: i32, y: i32) {
        if self.mode != Mode::Search {
            return;
        }
        if !self.track_mouse {
            let mut tme = TRACKMOUSEEVENT {
                cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                dwFlags: TME_LEAVE,
                hwndTrack: self.hwnd,
                dwHoverTime: 0,
            };
            if TrackMouseEvent(&mut tme).is_ok() {
                self.track_mouse = true;
            }
        }
        let hover = self.hit_row(x, y);
        if hover != self.hover_index {
            self.hover_index = hover;
            self.start_anim();
        }
    }

    unsafe fn on_mouse_leave(&mut self) {
        self.track_mouse = false;
        if self.hover_index.is_some() {
            self.hover_index = None;
            self.start_anim();
        }
    }

    unsafe fn hand_at_cursor(&self) -> bool {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mut client = pt;
        let _ = windows::Win32::Graphics::Gdi::ScreenToClient(self.hwnd, &mut client);
        let hwnd_under = WindowFromPoint(pt);
        if hwnd_under != self.hwnd {
            return false;
        }
        match self.mode {
            Mode::Search => {
                paint::NEW_BUTTON.contains(client.x, client.y)
                    || self.hit_row(client.x, client.y).is_some()
            }
            Mode::Editor => {
                paint::BACK_BUTTON.contains(client.x, client.y)
                    || paint::COPY_BUTTON.contains(client.x, client.y)
            }
        }
    }

    unsafe fn paint_edit_placeholder(&mut self, hwnd: HWND, editing: bool) {
        if GetWindowTextLengthW(hwnd) != 0 {
            return;
        }
        let mut rc = RECT::default();
        if GetClientRect(hwnd, &mut rc).is_err() {
            return;
        }
        let hdc = GetDC(Some(hwnd));
        if hdc.0.is_null() {
            return;
        }
        paint::draw_edit_placeholder(
            hdc,
            &self.fonts,
            &self.theme,
            editing,
            rc.right - rc.left,
            rc.bottom - rc.top,
        );
        ReleaseDC(Some(hwnd), hdc);
    }

    unsafe fn paint_to(&mut self, _hdc: HDC) {
        let hdc = self.mem_dc;
        let bits = std::slice::from_raw_parts_mut(self.bits, (W * H) as usize);
        match self.mode {
            Mode::Search => {
                let rows: Vec<paint::RowVisual> = self
                    .rows
                    .iter()
                    .enumerate()
                    .map(|(i, row)| paint::RowVisual {
                        kind: row.kind,
                        title: row.title.clone(),
                        preview: row.preview.clone(),
                        time: row.time.clone(),
                        selected: self.sel_t.get(i).copied().unwrap_or(0.0),
                        hovered: self.hov_t.get(i).copied().unwrap_or(0.0),
                    })
                    .collect();
                let entry_count = self
                    .rows
                    .iter()
                    .filter(|r| r.kind == paint::RowKind::Entry)
                    .count();
                let footer = if self.query.trim().is_empty() {
                    if entry_count == 0 {
                        "No notes yet".to_owned()
                    } else {
                        format!("{entry_count} note{}", if entry_count == 1 { "" } else { "s" })
                    }
                } else {
                    format!(
                        "{entry_count} match{}",
                        if entry_count == 1 { "" } else { "es" }
                    )
                };
                let focused = GetFocus() == self.search_edit;
                let scene = paint::SearchScene {
                    rows: &rows,
                    selected: self.selected,
                    total_notes: ENTRIES.len(),
                    query: &self.query,
                    focused,
                    footer_left: &footer,
                    status: "",
                };
                paint::paint_search(hdc, bits, &self.fonts, &self.theme, &scene);
            }
            Mode::Editor => {
                let focused = GetFocus() == self.editor_edit;
                let title = self.editing_title.clone();
                let status = self.save_status.clone();
                let scene = paint::EditorScene {
                    title: &title,
                    title_empty: title.is_empty(),
                    is_new: self.editing_new,
                    save_status: &status,
                    focused,
                };
                paint::paint_editor(hdc, bits, &self.fonts, &self.theme, &scene);
            }
        }
    }

    unsafe fn on_paint(&mut self, hwnd: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        if !hdc.0.is_null() {
            self.paint_to(hdc);
            let _ = BitBlt(hdc, 0, 0, W, H, Some(self.mem_dc), 0, 0, SRCCOPY);
        }
        let _ = EndPaint(hwnd, &ps);
    }

    fn report(&self, tag: &str) {
        match memory::mem_stats() {
            Some(stats) => {
                let line = memory::format_report(tag, stats);
                log_line(&line);
                if tag == "startup" || tag == "shown" {
                    let modules = memory::loaded_modules();
                    let gfx = memory::graphics_modules();
                    log_line(&format!(
                        "MODULES tag={tag} count={} graphics_like={:?}",
                        modules.len(),
                        gfx
                    ));
                }
            }
            None => log_line("ERROR: GetProcessMemoryInfo failed"),
        }
    }

    unsafe fn on_setting_change(&mut self) {
        let new_theme = detect_theme();
        if new_theme.dark == self.theme.dark {
            return;
        }
        self.theme = new_theme;
        let new_brush = CreateSolidBrush(self.theme.edit_bg().colorref());
        if !new_brush.0.is_null() {
            let old = self.edit_brush;
            self.edit_brush = new_brush;
            if !old.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(old.0));
            }
        }
        self.apply_dwm(self.hwnd);
        InvalidateRect(Some(self.hwnd), None, false);
        InvalidateRect(Some(self.search_edit), None, false);
        InvalidateRect(Some(self.editor_edit), None, false);
        UpdateWindow(self.hwnd);
        log_line(if self.theme.dark {
            "theme changed: dark"
        } else {
            "theme changed: light"
        });
    }

    unsafe fn cleanup(&mut self) {
        if self.anim_timer {
            let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
        }
        if self.save_timer {
            let _ = KillTimer(Some(self.hwnd), TIMER_SAVE);
        }
        if self.hk_registered {
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_ID);
        }
        if self.tray_added {
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            self.tray_added = false;
        }
        if !self.old_bmp.0.is_null() {
            SelectObject(self.mem_dc, self.old_bmp);
            self.old_bmp = HGDIOBJ::default();
        }
        if !self.dib.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(self.dib.0));
            self.dib = HBITMAP::default();
        }
        if !self.mem_dc.0.is_null() {
            let _ = DeleteDC(self.mem_dc);
            self.mem_dc = HDC::default();
        }
        if !self.edit_brush.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(self.edit_brush.0));
            self.edit_brush = HBRUSH::default();
        }
        if !self.icon.0.is_null() {
            let _ = DestroyIcon(self.icon);
            self.icon = HICON::default();
        }
        self.fonts.destroy();
    }
}

// ---------------------------------------------------------------------------
// Window procedure and EDIT subclass

unsafe fn call_old(
    old: isize,
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if old == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(old);
    CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn edit_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(app) = app_mut() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };
    let is_editor = hwnd == app.editor_edit;
    let old = if is_editor {
        app.editor_old_proc
    } else {
        app.search_old_proc
    };

    if msg == WM_KEYDOWN {
        let vk = wparam.0 as u32;
        let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
        if !is_editor {
            match (vk, ctrl) {
                (0x1B, _) => {
                    app.hide_palette();
                    return LRESULT(0);
                }
                (0x0D, false) => {
                    app.open_selected();
                    return LRESULT(0);
                }
                (0x26, _) => {
                    app.navigate(-1);
                    return LRESULT(0);
                }
                (0x28, _) => {
                    app.navigate(1);
                    return LRESULT(0);
                }
                (0x4E, true) => {
                    app.new_draft();
                    return LRESULT(0);
                }
                _ => {}
            }
        } else {
            match (vk, ctrl) {
                (0x1B, _) => {
                    app.back_to_search();
                    return LRESULT(0);
                }
                (0x0D, true) => {
                    app.copy_and_close();
                    return LRESULT(0);
                }
                (0x4E, true) => {
                    app.new_draft();
                    return LRESULT(0);
                }
                _ => {}
            }
        }
        return call_old(old, hwnd, msg, wparam, lparam);
    }

    if msg == WM_PAINT {
        let result = call_old(old, hwnd, msg, wparam, lparam);
        app.paint_edit_placeholder(hwnd, is_editor);
        return result;
    }

    call_old(old, hwnd, msg, wparam, lparam)
}

unsafe extern "system" fn wndproc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        APP_PTR = cs.lpCreateParams as *mut ProtoApp;
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let Some(app) = app_mut() else {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    };

    match msg {
        WM_ERASEBKGND => LRESULT(1),
        WM_PAINT => {
            app.on_paint(hwnd);
            LRESULT(0)
        }
        WM_SIZE => {
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            // Reject any attempt to resize the fixed-size palette.
            let info = &mut *(lparam.0 as *mut windows::Win32::UI::WindowsAndMessaging::MINMAXINFO);
            info.ptMinTrackSize.x = W;
            info.ptMinTrackSize.y = H;
            info.ptMaxTrackSize.x = W;
            info.ptMaxTrackSize.y = H;
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                app.toggle();
            }
            LRESULT(0)
        }
        WM_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            if event == WM_LBUTTONUP || event == windows::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK {
                if IsWindowVisible(app.hwnd).as_bool() {
                    let focus = app.current_focus_edit();
                    app.force_foreground(app.hwnd, focus);
                } else {
                    app.show_palette();
                }
            } else if event == WM_RBUTTONUP
                || event == windows::Win32::UI::WindowsAndMessaging::WM_CONTEXTMENU
            {
                app.show_tray_menu();
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            app.on_command(wparam, lparam);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            SetTextColor(hdc, app.theme.text.colorref());
            SetBkColor(hdc, app.theme.edit_bg().colorref());
            LRESULT(app.edit_brush.0 as isize)
        }
        WM_TIMER => {
            match wparam.0 {
                TIMER_ANIM => app.tick_anim(),
                TIMER_SAVE => {
                    let _ = KillTimer(Some(hwnd), TIMER_SAVE);
                    app.finish_autosave();
                }
                TIMER_REPORT => {
                    let _ = KillTimer(Some(hwnd), TIMER_REPORT);
                    let tag = if IsWindowVisible(hwnd).as_bool() {
                        "shown"
                    } else {
                        "hidden"
                    };
                    app.report(tag);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            if state == WA_INACTIVE {
                if IsWindowVisible(hwnd).as_bool() && Instant::now() >= app.ignore_inactive_until {
                    app.hide_palette();
                }
            } else if state == WA_ACTIVE || state == WA_CLICKACTIVE {
                app.focus_current();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            app.on_mouse_move(x, y);
            LRESULT(0)
        }
        WM_MOUSELEAVE_MSG => {
            app.on_mouse_leave();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let x = (lparam.0 & 0xFFFF) as i16 as i32;
            let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
            app.on_click(x, y);
            LRESULT(0)
        }
        WM_SETCURSOR => {
            let hit = (lparam.0 & 0xFFFF) as u32;
            if hit == HTCLIENT {
                if app.hand_at_cursor() {
                    if let Ok(cursor) = LoadCursorW(None, IDC_HAND) {
                        SetCursor(Some(cursor));
                    }
                    return LRESULT(1);
                }
                if let Ok(cursor) = LoadCursorW(None, IDC_ARROW) {
                    SetCursor(Some(cursor));
                }
                return LRESULT(1);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            if app.quitting {
                let _ = DestroyWindow(hwnd);
            } else {
                app.hide_palette();
            }
            LRESULT(0)
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            app.on_setting_change();
            LRESULT(0)
        }
        WM_SYSCOMMAND => {
            let cmd = (wparam.0 & 0xFFF0) as u32;
            if cmd == SC_KEYMENU || cmd == SC_MOUSEMENU {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

// ---------------------------------------------------------------------------
// Small helpers

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn write_tip(dest: &mut [u16; 128], text: &str) {
    dest.fill(0);
    for (i, unit) in text.encode_utf16().take(dest.len() - 1).enumerate() {
        dest[i] = unit;
    }
}

unsafe fn window_text(hwnd: HWND) -> String {
    let len = GetWindowTextLengthW(hwnd);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; len as usize + 1];
    let written = GetWindowTextW(hwnd, &mut buf);
    if written <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..written as usize])
    }
}

fn derive_title(text: &str) -> String {
    let line = text
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let mut title: String = line.chars().take(64).collect();
    if line.chars().count() > 64 {
        title.push('…');
    }
    title
}

unsafe fn set_clipboard_text(owner: HWND, text: &str) -> Result<(), String> {
    let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    let bytes = wide.len() * 2;
    OpenClipboard(Some(owner)).map_err(|e| format!("OpenClipboard: {e}"))?;
    let result = (|| -> Result<(), String> {
        EmptyClipboard().map_err(|e| format!("EmptyClipboard: {e}"))?;
        let hmem = GlobalAlloc(GMEM_MOVEABLE, bytes).map_err(|e| format!("GlobalAlloc: {e}"))?;
        let ptr = GlobalLock(hmem);
        if ptr.is_null() {
            let _ = GlobalFree(Some(hmem));
            return Err("GlobalLock failed".into());
        }
        std::ptr::copy_nonoverlapping(wide.as_ptr() as *const u8, ptr as *mut u8, bytes);
        let _ = GlobalUnlock(hmem);
        let handle = HANDLE(hmem.0);
        if SetClipboardData(CF_UNICODETEXT.0 as u32, Some(handle)).is_err() {
            let _ = GlobalFree(Some(hmem));
            return Err("SetClipboardData failed".into());
        }
        Ok(())
    })();
    let _ = CloseClipboard();
    result
}

fn detect_theme() -> paint::Theme {
    let mut light: u32 = 1;
    let mut cb = size_of::<u32>() as u32;
    let res = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            None,
            Some(&mut light as *mut u32 as *mut c_void),
            Some(&mut cb),
        )
    };
    let is_light = res.0 == 0 && light != 0;
    if is_light {
        paint::Theme::light()
    } else {
        paint::Theme::dark()
    }
}

fn log_path() -> std::path::PathBuf {
    std::env::temp_dir().join("stash-win32-proto.log")
}

fn log_line(message: &str) {
    let path = log_path();
    if let Ok(mut file) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(file, "{message}");
    }
}

// ---------------------------------------------------------------------------
// Procedural tray / window icon

fn icon_sdf(px: f32, py: f32, cx: f32, cy: f32, hw: f32, hh: f32, r: f32) -> f32 {
    let qx = (px - cx).abs() - (hw - r);
    let qy = (py - cy).abs() - (hh - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

fn icon_coverage(px: f32, py: f32, x0: f32, y0: f32, x1: f32, y1: f32, r: f32) -> f32 {
    let cx = (x0 + x1) * 0.5;
    let cy = (y0 + y1) * 0.5;
    let hw = (x1 - x0) * 0.5;
    let hh = (y1 - y0) * 0.5;
    let d = icon_sdf(px, py, cx, cy, hw, hh, r);
    (0.5 - d).clamp(0.0, 1.0)
}

unsafe fn create_app_icon(size: u32) -> Option<HICON> {
    // Generate premultiplied BGRA at 32x32, then scale rows if needed.
    let s = size as f32;
    let mut pixels = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let mut color = [0.0f32; 4];
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            // Map into a virtual 32x32 grid.
            let gx = px * 32.0 / s;
            let gy = py * 32.0 / s;
            let uw = 32.0 / s;
            let mut samples = 0.0;
            for sy in 0..3 {
                for sx in 0..3 {
                    let fx = gx + (sx as f32 + 0.5) * uw / 3.0 - 0.5 * uw / 3.0 - 0.0;
                    let fy = gy + (sy as f32 + 0.5) * uw / 3.0 - 0.0;
                    let _ = (fx, fy);
                    samples += 1.0;
                }
            }
            // Analytic pixel-center coverage is enough for a tray icon.
            let tile = icon_coverage(gx, gy, 1.0, 1.0, 31.0, 31.0, 7.5);
            let t = ((gy - 1.0) / 30.0).clamp(0.0, 1.0);
            let top = [0.99, 0.80, 0.43];
            let bottom = [0.92, 0.64, 0.18];
            let amber = [
                top[0] + (bottom[0] - top[0]) * t,
                top[1] + (bottom[1] - top[1]) * t,
                top[2] + (bottom[2] - top[2]) * t,
            ];
            let a = tile;
            color[0] = amber[0] * a;
            color[1] = amber[1] * a;
            color[2] = amber[2] * a;
            color[3] = a;
            let bars = [
                (8.0, 8.5, 24.0, 11.5, 1.5),
                (8.0, 14.5, 20.8, 17.5, 1.5),
                (8.0, 20.5, 17.6, 23.5, 1.5),
            ];
            for (bx0, by0, bx1, by1, br) in bars {
                let ink = icon_coverage(gx, gy, bx0, by0, bx1, by1, br) * tile;
                // Blend dark ink over amber (both premultiplied).
                color[0] = color[0] * (1.0 - ink) + 0.10 * ink;
                color[1] = color[1] * (1.0 - ink) + 0.08 * ink;
                color[2] = color[2] * (1.0 - ink) + 0.03 * ink;
            }
            let _ = samples;
            let idx = ((y * size + x) * 4) as usize;
            pixels[idx] = (color[2].clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[idx + 1] = (color[1].clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[idx + 2] = (color[0].clamp(0.0, 1.0) * 255.0).round() as u8;
            pixels[idx + 3] = (color[3].clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }

    let mem_dc = CreateCompatibleDC(None);
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size as i32,
            biHeight: -(size as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };
    let mut raw: *mut c_void = null_mut();
    let color = CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut raw, None, 0).ok()?;
    if !raw.is_null() {
        std::ptr::copy_nonoverlapping(pixels.as_ptr(), raw as *mut u8, pixels.len());
    }
    let mask = CreateBitmap(size as i32, size as i32, 1, 1, None);
    let info = ICONINFO {
        fIcon: BOOL(1),
        xHotspot: 0,
        yHotspot: 0,
        hbmMask: mask,
        hbmColor: color,
    };
    let icon = CreateIconIndirect(&info).ok();
    let _ = DeleteObject(HGDIOBJ(mask.0));
    let _ = DeleteObject(HGDIOBJ(color.0));
    let _ = DeleteDC(mem_dc);
    icon
}

fn main() {
    let _ = std::fs::write(log_path(), b"");
    log_line("--- win32-proto starting ---");
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        let app = match ProtoApp::new() {
            Ok(app) => app,
            Err(err) => {
                log_line(&format!("FATAL: {err}"));
                return;
            }
        };
        let app_ptr = Box::into_raw(Box::new(app));

        let module = match GetModuleHandleW(None) {
            Ok(m) => m,
            Err(err) => {
                log_line(&format!("FATAL: GetModuleHandleW: {err}"));
                let mut boxed = Box::from_raw(app_ptr);
                boxed.cleanup();
                return;
            }
        };
        let instance = HINSTANCE(module.0);
        let class_w = wide_null(CLASS_NAME);
        let title_w = wide_null(TITLE);
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        let icon = (*app_ptr).icon;
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DROPSHADOW,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: icon,
            hCursor: cursor,
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            hIconSm: icon,
        };
        if RegisterClassExW(&wc) == 0 {
            log_line("FATAL: RegisterClassExW failed");
            let mut boxed = Box::from_raw(app_ptr);
            boxed.cleanup();
            return;
        }

        let ex_style = WINDOW_EX_STYLE(
            windows::Win32::UI::WindowsAndMessaging::WS_EX_TOOLWINDOW.0
                | windows::Win32::UI::WindowsAndMessaging::WS_EX_TOPMOST.0,
        );
        let style = WINDOW_STYLE(
            windows::Win32::UI::WindowsAndMessaging::WS_POPUP.0
                | windows::Win32::UI::WindowsAndMessaging::WS_CLIPCHILDREN.0,
        );
        let created = CreateWindowExW(
            ex_style,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            style,
            0,
            0,
            W,
            H,
            None,
            None,
            Some(instance),
            Some(app_ptr as *const c_void),
        );
        let hwnd = match created {
            Ok(hwnd) => hwnd,
            Err(err) => {
                log_line(&format!("FATAL: CreateWindowExW: {err}"));
                let _ = windows::Win32::UI::WindowsAndMessaging::UnregisterClassW(
                    PCWSTR(class_w.as_ptr()),
                    Some(instance),
                );
                let mut boxed = Box::from_raw(app_ptr);
                boxed.cleanup();
                return;
            }
        };
        let app = &mut *app_ptr;
        app.hwnd = hwnd;
        app.create_children(instance);
        app.apply_dwm(hwnd);
        app.register_hotkey();
        app.add_tray();

        let _ = ShowWindow(hwnd, SW_HIDE);
        InvalidateRect(Some(hwnd), None, false);
        UpdateWindow(hwnd);

        log_line(&format!(
            "window ready (class={CLASS_NAME}, size={W}x{H}); hotkey={}",
            if app.hk_registered {
                app.hotkey_label
            } else {
                "none"
            }
        ));
        SetTimer(Some(hwnd), TIMER_REPORT, 1000, None);

        let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
        loop {
            let ret = GetMessageW(&mut msg, None, 0, 0);
            if ret.0 <= 0 {
                break;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        APP_PTR = null_mut();
        let mut boxed = Box::from_raw(app_ptr);
        boxed.cleanup();
        let _ = windows::Win32::UI::WindowsAndMessaging::UnregisterClassW(
            PCWSTR(class_w.as_ptr()),
            Some(instance),
        );
        log_line("--- win32-proto stopped ---");
    }
}
