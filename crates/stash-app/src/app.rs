//! Native Win32 application shell: hidden popup window, global hotkey, tray
//! icon, GDI double-buffered rendering and native EDIT controls.

use std::borrow::Cow;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr::null_mut;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use stash_core::Store;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleDC, CreateDIBSection, CreateSolidBrush, DeleteDC,
    DeleteObject, EndPaint, GetDC, InvalidateRect, ReleaseDC, ScreenToClient, SelectObject,
    SetBkColor, SetTextColor, UpdateWindow, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, DIB_RGB_COLORS,
    HBITMAP, HBRUSH, HDC, HGDIOBJ, PAINTSTRUCT, SRCCOPY,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{EM_SETLIMITTEXT, EM_SETMARGINS, EM_SETRECTNP, EM_SETSEL};
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, RegisterHotKey, SetFocus, TrackMouseEvent, UnregisterHotKey,
    MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, TME_LEAVE, TRACKMOUSEEVENT, VK_CONTROL, VK_SHIFT,
    VK_SPACE,
};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CallWindowProcW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyIcon,
    DestroyMenu, DestroyWindow, DispatchMessageW, FindWindowW, GetClientRect, GetCursorPos,
    GetForegroundWindow, GetMessageW, GetWindowTextLengthW, GetWindowTextW, IsWindowVisible,
    KillTimer, LoadCursorW, PostMessageW, PostQuitMessage, RegisterClassExW, SendMessageW,
    SetCursor, SetForegroundWindow, SetTimer, SetWindowLongPtrW, SetWindowPos, SetWindowTextW,
    ShowWindow, TrackPopupMenu, TranslateMessage, WindowFromPoint, CREATESTRUCTW, CS_DROPSHADOW,
    CS_HREDRAW, CS_VREDRAW, EN_CHANGE, EN_KILLFOCUS, EN_SETFOCUS, ES_AUTOHSCROLL, ES_AUTOVSCROLL,
    ES_LEFT, ES_MULTILINE, ES_NOHIDESEL, ES_WANTRETURN, GWLP_WNDPROC, HICON, HMENU, HTCLIENT,
    HWND_TOPMOST, IDC_ARROW, IDC_HAND, MF_CHECKED, MF_SEPARATOR, MF_STRING, MF_UNCHECKED,
    SC_KEYMENU, SC_MOUSEMENU, SWP_NOACTIVATE, SW_HIDE, SW_SHOW, TPM_NONOTIFY, TPM_RETURNCMD,
    TPM_RIGHTBUTTON, WA_ACTIVE, WA_CLICKACTIVE, WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE,
    WM_ACTIVATE, WM_APP, WM_CHAR, WM_CLOSE, WM_COMMAND, WM_CONTEXTMENU, WM_CTLCOLOREDIT,
    WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONDBLCLK,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCCREATE, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SETFONT, WM_SETTINGCHANGE, WM_SIZE, WM_SYSCOMMAND, WM_THEMECHANGED, WM_TIMER,
    WNDCLASSEXW, WS_CHILD, WS_CLIPCHILDREN, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_VISIBLE,
};

use crate::platform::{autostart, clipboard, icon, window};
use crate::state::{normalize_newlines, EditorState, EditorStatus, SearchRow, SearchState};
use crate::ui::{
    self, draw_edit_placeholder, paint_editor, paint_search, EditorScene, EmptyState, Fonts,
    RowKind, RowVisual, SaveStatus, SearchScene, Theme, BACK_BUTTON, COPY_BUTTON,
    EDITOR_TEXT_PAD_X, EDITOR_TEXT_PAD_Y, NEW_BUTTON, NO_MATCH_ROWS_TOP, ROW_TOP, ROW_W, ROW_X,
    SEARCH_EDIT, VISIBLE_ROWS, WINDOW_H, WINDOW_W,
};

const CLASS_NAME: &str = "StashWindow";
const TITLE: &str = "Stash";
const HOTKEY_ID: i32 = 0x5101;
const WM_TRAY: u32 = WM_APP + 1;
const WM_APP_QUIT: u32 = WM_APP + 2;
const WM_MOUSELEAVE_MSG: u32 = 0x02A3;
const TIMER_ANIM: usize = 1;
const TIMER_SEARCH: usize = 2;
const TIMER_EDITOR: usize = 3;
const TIMER_FOCUS: usize = 4;
const ID_SEARCH_EDIT: i32 = 100;
const ID_EDITOR_EDIT: i32 = 101;
const CMD_OPEN: u32 = 1001;
const CMD_NEW: u32 = 1002;
const CMD_AUTOSTART: u32 = 1003;
const CMD_QUIT: u32 = 1004;
const BTN_NEW: usize = 0;
const BTN_BACK: usize = 1;
const BTN_COPY: usize = 2;
const PASTE_AS_DRAFT_CHARS: usize = 200;
const FOCUS_GRACE: Duration = Duration::from_millis(350);

const W: i32 = WINDOW_W;
const H: i32 = WINDOW_H;

static mut APP_PTR: *mut StashApp = null_mut();

unsafe fn app_mut<'a>() -> Option<&'a mut StashApp> {
    let ptr = APP_PTR;
    if ptr.is_null() {
        None
    } else {
        Some(&mut *ptr)
    }
}

enum Mode {
    Search(SearchState),
    Editor(EditorState),
}

pub struct StashApp {
    store: Store,
    hwnd: HWND,
    /// Hidden top-level owner of the palette. Owned windows are excluded from
    /// the taskbar and Alt+Tab by the shell, which is more reliable than
    /// WS_EX_TOOLWINDOW alone on some Windows configurations.
    owner: HWND,
    search_edit: HWND,
    editor_edit: HWND,
    search_old_proc: isize,
    editor_old_proc: isize,
    mem_dc: HDC,
    dib: HBITMAP,
    bits: *mut u32,
    old_bmp: HGDIOBJ,
    fonts: Fonts,
    theme: Theme,
    edit_brush: HBRUSH,
    search_brush: HBRUSH,
    icon: HICON,
    icon_sm: HICON,
    tray_icon: HICON,
    tray_added: bool,
    nid: NOTIFYICONDATAW,
    hk_registered: bool,
    hotkey_label: &'static str,
    mode: Mode,
    total_entries: i64,
    scroll_top: usize,
    sel_t: Vec<f32>,
    hov_t: Vec<f32>,
    hover_index: Option<usize>,
    btn_hover: Option<usize>,
    btn_hover_t: [f32; 3],
    anim_timer: bool,
    last_tick: Option<Instant>,
    track_mouse: bool,
    syncing_search: bool,
    syncing_editor: bool,
    ignore_inactive_until: Instant,
    menu_open: bool,
    quitting: bool,
}

unsafe impl Send for StashApp {}

impl StashApp {
    unsafe fn new(store: Store, recovered: Option<EditorState>) -> Result<Self, String> {
        let theme = ui::detect_theme();
        let fonts = Fonts::load();
        let edit_brush = CreateSolidBrush(theme.edit_bg().colorref());
        if edit_brush.0.is_null() {
            fonts.destroy();
            return Err("could not create edit brush".into());
        }
        let search_brush = CreateSolidBrush(theme.surface.colorref());
        if search_brush.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(edit_brush.0));
            fonts.destroy();
            return Err("could not create search brush".into());
        }
        let screen_dc = GetDC(None);
        let mem_dc = CreateCompatibleDC(Some(screen_dc));
        ReleaseDC(None, screen_dc);
        if mem_dc.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(edit_brush.0));
            let _ = DeleteObject(HGDIOBJ(search_brush.0));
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
        let dib = match CreateDIBSection(Some(mem_dc), &bmi, DIB_RGB_COLORS, &mut raw_bits, None, 0)
        {
            Ok(dib) => dib,
            Err(err) => {
                let _ = DeleteDC(mem_dc);
                let _ = DeleteObject(HGDIOBJ(edit_brush.0));
                let _ = DeleteObject(HGDIOBJ(search_brush.0));
                fonts.destroy();
                return Err(format!("could not create DIB: {err}"));
            }
        };
        let old_bmp = SelectObject(mem_dc, HGDIOBJ(dib.0));
        // Resource icons are loaded in `run()` once the module instance is
        // known; these start empty and are replaced there.
        let icon = HICON::default();
        let icon_sm = HICON::default();
        let tray_icon = HICON::default();
        let total_entries = store.count_entries().unwrap_or(0);
        let (mode, sel_t, hov_t) = match recovered {
            Some(editor) => (Mode::Editor(editor), Vec::new(), Vec::new()),
            None => {
                let search = SearchState::fresh(&store);
                let rows = search.row_count();
                (Mode::Search(search), vec![0.0; rows], vec![0.0; rows])
            }
        };
        Ok(Self {
            store,
            hwnd: HWND::default(),
            owner: HWND::default(),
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
            search_brush,
            icon,
            icon_sm,
            tray_icon,
            tray_added: false,
            nid: NOTIFYICONDATAW::default(),
            hk_registered: false,
            hotkey_label: "",
            mode,
            total_entries,
            scroll_top: 0,
            sel_t,
            hov_t,
            hover_index: None,
            btn_hover: None,
            btn_hover_t: [0.0; 3],
            anim_timer: false,
            last_tick: None,
            track_mouse: false,
            syncing_search: false,
            syncing_editor: false,
            ignore_inactive_until: Instant::now(),
            menu_open: false,
            quitting: false,
        })
    }

    unsafe fn create_children(&mut self, instance: HINSTANCE) {
        let class = window::wide_null("EDIT");
        let empty = window::wide_null("");
        let search_style =
            WS_CHILD | WS_VISIBLE | WINDOW_STYLE((ES_AUTOHSCROLL | ES_NOHIDESEL | ES_LEFT) as u32);
        let search = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            PCWSTR(class.as_ptr()),
            PCWSTR(empty.as_ptr()),
            search_style,
            SEARCH_EDIT.x,
            SEARCH_EDIT.y,
            SEARCH_EDIT.w,
            SEARCH_EDIT.h,
            Some(self.hwnd),
            Some(HMENU(ID_SEARCH_EDIT as *mut c_void)),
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
                Some(LPARAM((8isize) << 16)),
            );
            SendMessageW(hwnd, EM_SETLIMITTEXT, Some(WPARAM(4096)), Some(LPARAM(0)));
            let subclass: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                edit_subclass;
            let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, subclass as usize as isize);
            self.search_old_proc = old;
        } else {
            log::error!("could not create the search edit control");
        }

        let editor_style = WS_CHILD
            | WINDOW_STYLE((ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN | ES_NOHIDESEL) as u32);
        let child_rect = ui::editor_child_rect();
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
            Some(HMENU(ID_EDITOR_EDIT as *mut c_void)),
            Some(instance),
            None,
        );
        if let Ok(hwnd) = editor {
            self.editor_edit = hwnd;
            SendMessageW(
                hwnd,
                WM_SETFONT,
                Some(WPARAM(self.fonts.editor.0 as usize)),
                Some(LPARAM(1)),
            );
            let mut text_rect = RECT {
                left: EDITOR_TEXT_PAD_X,
                top: EDITOR_TEXT_PAD_Y,
                right: child_rect.w - EDITOR_TEXT_PAD_X,
                bottom: child_rect.h - EDITOR_TEXT_PAD_Y,
            };
            SendMessageW(
                hwnd,
                EM_SETRECTNP,
                Some(WPARAM(0)),
                Some(LPARAM(&mut text_rect as *mut RECT as isize)),
            );
            SendMessageW(
                hwnd,
                EM_SETLIMITTEXT,
                Some(WPARAM(16 * 1024 * 1024)),
                Some(LPARAM(0)),
            );
            let subclass: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
                edit_subclass;
            let old = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, subclass as usize as isize);
            self.editor_old_proc = old;
        } else {
            log::error!("could not create the editor edit control");
        }
    }

    unsafe fn register_hotkey(&mut self) {
        let primary = RegisterHotKey(
            Some(self.hwnd),
            HOTKEY_ID,
            MOD_CONTROL | MOD_NOREPEAT,
            VK_SPACE.0 as u32,
        );
        if primary.is_ok() {
            self.hk_registered = true;
            self.hotkey_label = "Ctrl+Space";
            log::info!("global hotkey registered: Ctrl+Space");
            return;
        }
        let primary_err = primary.err();
        let fallback = RegisterHotKey(
            Some(self.hwnd),
            HOTKEY_ID,
            MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT,
            VK_SPACE.0 as u32,
        );
        if fallback.is_ok() {
            self.hk_registered = true;
            self.hotkey_label = "Ctrl+Shift+Space";
            log::warn!(
                "Ctrl+Space could not be registered ({primary_err:?}); trying Ctrl+Shift+Space"
            );
            log::info!("global hotkey registered: Ctrl+Shift+Space");
        } else {
            log::error!(
                "global hotkey unavailable: primary={primary_err:?} fallback={:?}",
                fallback.err()
            );
        }
    }

    unsafe fn add_tray(&mut self) {
        let mut nid = NOTIFYICONDATAW {
            cbSize: size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: self.hwnd,
            uID: 1,
            uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
            uCallbackMessage: WM_TRAY,
            hIcon: if self.tray_icon.0.is_null() {
                self.icon
            } else {
                self.tray_icon
            },
            ..Default::default()
        };
        let tip = if self.hk_registered {
            format!("Stash — press {} to open", self.hotkey_label)
        } else {
            "Stash — global hotkey unavailable; click to open".to_owned()
        };
        write_tip(&mut nid.szTip, &tip);
        if Shell_NotifyIconW(NIM_ADD, &nid).as_bool() {
            self.nid = nid;
            self.tray_added = true;
            log::info!("tray icon created");
        } else {
            log::error!("tray icon unavailable: Shell_NotifyIconW failed");
        }
    }

    // ------------------------------------------------------------------
    // Mode and control synchronization
    // ------------------------------------------------------------------

    fn current_focus_edit(&self) -> HWND {
        match self.mode {
            Mode::Search(_) => self.search_edit,
            Mode::Editor(_) => self.editor_edit,
        }
    }

    fn invalidate(&self) {
        unsafe {
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    unsafe fn invalidate_edits(&self) {
        let _ = InvalidateRect(Some(self.search_edit), None, false);
        let _ = InvalidateRect(Some(self.editor_edit), None, false);
    }

    unsafe fn set_search_text(&mut self, text: &str) {
        if self.search_edit.0.is_null() {
            return;
        }
        if text.is_empty() && GetWindowTextLengthW(self.search_edit) == 0 {
            return;
        }
        self.syncing_search = true;
        let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = SetWindowTextW(self.search_edit, PCWSTR(wide.as_ptr()));
        let len = GetWindowTextLengthW(self.search_edit);
        SendMessageW(
            self.search_edit,
            EM_SETSEL,
            Some(WPARAM(len as usize)),
            Some(LPARAM(len as isize)),
        );
        self.syncing_search = false;
    }

    unsafe fn set_editor_text(&mut self, text: &str) {
        if self.editor_edit.0.is_null() {
            return;
        }
        self.syncing_editor = true;
        // Native multiline EDIT controls need CRLF line endings; the stored
        // content is always normalized to LF.
        let crlf = normalize_newlines(text).replace('\n', "\r\n");
        let wide: Vec<u16> = crlf.encode_utf16().chain(std::iter::once(0)).collect();
        let _ = SetWindowTextW(self.editor_edit, PCWSTR(wide.as_ptr()));
        let len = GetWindowTextLengthW(self.editor_edit);
        SendMessageW(
            self.editor_edit,
            EM_SETSEL,
            Some(WPARAM(len as usize)),
            Some(LPARAM(len as isize)),
        );
        self.syncing_editor = false;
    }

    unsafe fn show_search_controls(&self, focus: bool) {
        let _ = ShowWindow(self.editor_edit, SW_HIDE);
        let _ = ShowWindow(self.search_edit, SW_SHOW);
        if focus {
            let _ = SetFocus(Some(self.search_edit));
        }
        self.invalidate();
        let _ = InvalidateRect(Some(self.search_edit), None, false);
        let _ = UpdateWindow(self.hwnd);
        let _ = UpdateWindow(self.search_edit);
    }

    unsafe fn show_editor_controls(&self) {
        let _ = ShowWindow(self.search_edit, SW_HIDE);
        let _ = ShowWindow(self.editor_edit, SW_SHOW);
        let _ = SetFocus(Some(self.editor_edit));
        self.invalidate();
        let _ = InvalidateRect(Some(self.editor_edit), None, false);
        let _ = UpdateWindow(self.hwnd);
        let _ = UpdateWindow(self.editor_edit);
    }

    unsafe fn sync_controls_to_mode(&mut self, focus: bool) {
        let want_focus = focus
            || match &self.mode {
                Mode::Search(search) => search.focus_search,
                Mode::Editor(editor) => editor.focus_content,
            };
        match &mut self.mode {
            Mode::Search(search) => {
                search.focus_search = false;
                let query = search.query.clone();
                self.set_search_text(&query);
                let _ = ShowWindow(self.editor_edit, SW_HIDE);
                let _ = ShowWindow(self.search_edit, SW_SHOW);
                if want_focus {
                    let _ = SetFocus(Some(self.search_edit));
                }
            }
            Mode::Editor(editor) => {
                editor.focus_content = false;
                let content = editor.content.clone();
                self.set_editor_text(&content);
                let _ = ShowWindow(self.search_edit, SW_HIDE);
                let _ = ShowWindow(self.editor_edit, SW_SHOW);
                if want_focus {
                    let _ = SetFocus(Some(self.editor_edit));
                }
            }
        }
        self.invalidate();
        self.invalidate_edits();
        let _ = UpdateWindow(self.hwnd);
    }

    // ------------------------------------------------------------------
    // Timers
    // ------------------------------------------------------------------

    unsafe fn arm_timer_at(&self, id: usize, at: Instant, now: Instant) {
        let _ = KillTimer(Some(self.hwnd), id);
        let delay = at
            .saturating_duration_since(now)
            .as_millis()
            .clamp(1, 60_000) as u32;
        let _ = SetTimer(Some(self.hwnd), id, delay, None);
    }

    unsafe fn arm_timer_ms(&self, id: usize, ms: u32) {
        let _ = KillTimer(Some(self.hwnd), id);
        let _ = SetTimer(Some(self.hwnd), id, ms.max(1), None);
    }

    unsafe fn kill_timer(&self, id: usize) {
        let _ = KillTimer(Some(self.hwnd), id);
    }

    unsafe fn arm_search_timer(&self, now: Instant) {
        let deadline = match &self.mode {
            Mode::Search(search) => search.next_deadline(),
            Mode::Editor(_) => None,
        };
        match deadline {
            Some(at) => self.arm_timer_at(TIMER_SEARCH, at, now),
            None => self.kill_timer(TIMER_SEARCH),
        }
    }

    unsafe fn arm_editor_timer(&self, now: Instant) {
        let deadline = match &self.mode {
            Mode::Editor(editor) => editor.next_deadline(now),
            Mode::Search(_) => None,
        };
        match deadline {
            Some(at) => self.arm_timer_at(TIMER_EDITOR, at, now),
            None => self.kill_timer(TIMER_EDITOR),
        }
    }

    // ------------------------------------------------------------------
    // Search
    // ------------------------------------------------------------------

    fn rows_top(&self) -> i32 {
        if let Mode::Search(search) = &self.mode {
            if search.results.is_empty() && search.has_create_row() {
                return NO_MATCH_ROWS_TOP;
            }
        }
        ROW_TOP
    }

    fn row_count(&self) -> usize {
        match &self.mode {
            Mode::Search(search) => search.row_count(),
            Mode::Editor(_) => 0,
        }
    }

    fn sync_anim_len(&mut self) {
        let rows = self.row_count();
        self.sel_t.resize(rows, 0.0);
        self.hov_t.resize(rows, 0.0);
        if self.sel_t.len() > rows {
            self.sel_t.truncate(rows);
            self.hov_t.truncate(rows);
        }
    }

    fn ensure_visible(&mut self) {
        let (selected, rows) = match &self.mode {
            Mode::Search(search) => (search.selected, search.row_count()),
            Mode::Editor(_) => return,
        };
        if rows == 0 {
            self.scroll_top = 0;
            return;
        }
        if selected < self.scroll_top {
            self.scroll_top = selected;
        } else if selected >= self.scroll_top + VISIBLE_ROWS {
            self.scroll_top = selected + 1 - VISIBLE_ROWS;
        }
        let max_scroll = rows.saturating_sub(VISIBLE_ROWS);
        if self.scroll_top > max_scroll {
            self.scroll_top = max_scroll;
        }
    }

    unsafe fn after_search_refresh(&mut self) {
        if !matches!(self.mode, Mode::Search(_)) {
            return;
        }
        self.sync_anim_len();
        if let Mode::Search(search) = &mut self.mode {
            let rows = search.row_count();
            if rows == 0 {
                search.selected = 0;
            } else if search.selected >= rows {
                search.selected = rows - 1;
            }
        }
        self.hover_index = None;
        self.ensure_visible();
        self.start_anim();
    }

    unsafe fn tick_search(&mut self, now: Instant) {
        let refreshed = match &mut self.mode {
            Mode::Search(search) => search.tick(&self.store, now),
            Mode::Editor(_) => false,
        };
        if refreshed {
            self.after_search_refresh();
        }
        self.arm_search_timer(now);
    }

    unsafe fn ensure_search_fresh(&mut self) {
        let refreshed = match &mut self.mode {
            Mode::Search(search) => {
                let dirty = search.next_deadline().is_some();
                if dirty {
                    search.ensure_fresh(&self.store);
                }
                dirty
            }
            Mode::Editor(_) => false,
        };
        if refreshed {
            self.after_search_refresh();
        }
    }

    unsafe fn on_search_change(&mut self, now: Instant) {
        if self.syncing_search {
            return;
        }
        let text = window_text(self.search_edit);
        let mut changed = false;
        if let Mode::Search(search) = &mut self.mode {
            if search.query != text {
                search.query = text;
                search.on_query_changed(now);
                changed = true;
            }
        }
        if changed {
            let rows = self.row_count();
            self.sel_t.clear();
            self.sel_t.resize(rows, 0.0);
            self.hov_t.clear();
            self.hov_t.resize(rows, 0.0);
            self.hover_index = None;
            self.scroll_top = 0;
            self.arm_search_timer(now);
            self.start_anim();
        }
    }

    unsafe fn search_move(&mut self, delta: isize) {
        if let Mode::Search(search) = &mut self.mode {
            search.move_selection(delta);
        }
        self.ensure_visible();
        self.start_anim();
    }

    unsafe fn search_enter(&mut self, now: Instant) {
        let action = match &mut self.mode {
            Mode::Search(search) => {
                search.ensure_fresh(&self.store);
                match search.selected_row() {
                    Some(SearchRow::Entry(id)) => Some(SearchAction::Open(id)),
                    Some(SearchRow::Create) => {
                        Some(SearchAction::Create(search.query.trim().to_string()))
                    }
                    None => None,
                }
            }
            Mode::Editor(_) => None,
        };
        self.after_search_refresh();
        match action {
            Some(SearchAction::Open(id)) => self.open_entry(id, now),
            Some(SearchAction::Create(query)) => self.new_draft_from(query, now),
            None => {}
        }
    }

    unsafe fn scroll_rows(&mut self, delta: i32) {
        if !matches!(self.mode, Mode::Search(_)) {
            return;
        }
        let rows = self.row_count();
        if rows <= VISIBLE_ROWS {
            return;
        }
        let step = if delta > 0 { -2isize } else { 2isize };
        let max_scroll = (rows - VISIBLE_ROWS) as isize;
        let next = (self.scroll_top as isize + step).clamp(0, max_scroll) as usize;
        if next != self.scroll_top {
            self.scroll_top = next;
            self.hover_index = None;
            self.invalidate();
        }
    }

    fn hit_row(&self, x: i32, y: i32) -> Option<usize> {
        if !matches!(self.mode, Mode::Search(_)) {
            return None;
        }
        if !(ROW_X..ROW_X + ROW_W).contains(&x) {
            return None;
        }
        let top = self.rows_top();
        let rows = self.row_count();
        let visible = rows.saturating_sub(self.scroll_top).min(VISIBLE_ROWS);
        for visual in 0..visible {
            if ui::row_rect_at(visual, top).contains(x, y) {
                return Some(self.scroll_top + visual);
            }
        }
        None
    }

    fn hit_button(&self, x: i32, y: i32) -> Option<usize> {
        match &self.mode {
            Mode::Search(_) => NEW_BUTTON.contains(x, y).then_some(BTN_NEW),
            Mode::Editor(_) => {
                if BACK_BUTTON.contains(x, y) {
                    Some(BTN_BACK)
                } else if COPY_BUTTON.contains(x, y) {
                    Some(BTN_COPY)
                } else {
                    None
                }
            }
        }
    }

    // ------------------------------------------------------------------
    // Editor
    // ------------------------------------------------------------------

    unsafe fn open_entry(&mut self, id: i64, now: Instant) {
        match self.store.get_entry(id) {
            Ok(Some(entry)) => {
                self.mode = Mode::Editor(EditorState::from_entry(&entry));
                self.enter_editor_mode(now);
                log::debug!("opened entry {id}");
            }
            Ok(None) => {
                log::warn!("entry {id} no longer exists; refreshing results");
                self.refresh_search();
            }
            Err(err) => {
                log::error!("loading entry {id} failed: {err}");
                self.refresh_search();
            }
        }
    }

    unsafe fn refresh_search(&mut self) {
        if let Mode::Search(search) = &mut self.mode {
            search.refresh(&self.store);
        }
        self.after_search_refresh();
    }

    unsafe fn new_draft_from(&mut self, content: String, now: Instant) {
        self.mode = Mode::Editor(EditorState::new_draft(content, now));
        self.enter_editor_mode(now);
        log::debug!("new draft");
    }

    unsafe fn new_blank_draft(&mut self, now: Instant) {
        self.new_draft_from(String::new(), now);
    }

    unsafe fn enter_editor_mode(&mut self, now: Instant) {
        let content = match &self.mode {
            Mode::Editor(editor) => editor.content.clone(),
            Mode::Search(_) => return,
        };
        self.kill_timer(TIMER_SEARCH);
        self.hover_index = None;
        self.btn_hover = None;
        self.btn_hover_t = [0.0; 3];
        self.sel_t.clear();
        self.hov_t.clear();
        self.set_editor_text(&content);
        self.show_editor_controls();
        self.tick_editor(now);
    }

    unsafe fn editor_new_draft(&mut self, now: Instant) {
        if !self.flush_editor(now) {
            self.invalidate();
            return;
        }
        self.new_blank_draft(now);
    }

    unsafe fn on_editor_change(&mut self, now: Instant) {
        if self.syncing_editor {
            return;
        }
        let raw = window_text(self.editor_edit);
        let normalized = normalize_newlines(&raw);
        let mut changed = false;
        if let Mode::Editor(editor) = &mut self.mode {
            if editor.content != normalized {
                editor.content = normalized;
                editor.on_edit(now);
                changed = true;
            }
        }
        if changed {
            self.arm_editor_timer(now);
            self.invalidate();
            let _ = InvalidateRect(Some(self.editor_edit), None, false);
        }
    }

    unsafe fn tick_editor(&mut self, now: Instant) {
        let mut is_editor = false;
        let mut before_id = None;
        let mut after_id = None;
        if let Mode::Editor(editor) = &mut self.mode {
            is_editor = true;
            before_id = editor.entry_id;
            editor.tick(&mut self.store, now);
            after_id = editor.entry_id;
        }
        if is_editor {
            if before_id.is_none() && after_id.is_some() {
                self.total_entries = self
                    .store
                    .count_entries()
                    .unwrap_or(self.total_entries.saturating_add(1));
                log::debug!("autosaved new entry {:?}", after_id);
            }
            self.arm_editor_timer(now);
            self.invalidate();
        }
    }

    unsafe fn flush_editor(&mut self, now: Instant) -> bool {
        let ok = match &mut self.mode {
            Mode::Editor(editor) => editor.flush(&mut self.store, now),
            Mode::Search(_) => true,
        };
        if !ok {
            log::warn!("editor has unsaved changes; staying open");
        }
        ok
    }

    unsafe fn back_to_search(&mut self, now: Instant) {
        if !self.flush_editor(now) {
            self.invalidate();
            return;
        }
        self.reset_to_search_visible();
    }

    unsafe fn reset_to_search_visible(&mut self) {
        self.mode = Mode::Search(SearchState::fresh(&self.store));
        self.scroll_top = 0;
        self.hover_index = None;
        let rows = self.row_count();
        self.sel_t.clear();
        self.sel_t.resize(rows, 0.0);
        self.hov_t.clear();
        self.hov_t.resize(rows, 0.0);
        self.set_search_text("");
        self.kill_timer(TIMER_EDITOR);
        self.show_search_controls(true);
        self.reset_anim_for_show();
        self.start_anim();
        self.invalidate();
        let _ = InvalidateRect(Some(self.search_edit), None, false);
        let _ = UpdateWindow(self.hwnd);
        log::debug!("back to search");
    }

    unsafe fn copy_and_close(&mut self, now: Instant) {
        let mut to_copy: Option<String> = None;
        if let Mode::Editor(editor) = &mut self.mode {
            if !editor.flush(&mut self.store, now) {
                self.invalidate();
                return;
            }
            if !editor.is_blank_new() {
                to_copy = Some(editor.content.clone());
            }
        }
        if let Some(text) = to_copy {
            if let Err(err) = clipboard::set_text(self.hwnd, &text) {
                log::error!("copying to clipboard failed: {err}");
                if let Mode::Editor(editor) = &mut self.mode {
                    editor.error = Some("Couldn't copy to clipboard".to_string());
                }
                self.invalidate();
                return;
            }
            log::debug!("copied {} characters to clipboard", text.chars().count());
        }
        self.hide_palette(now);
    }

    // ------------------------------------------------------------------
    // Show / hide / focus
    // ------------------------------------------------------------------

    unsafe fn show_palette(&mut self, now: Instant) {
        if self.quitting {
            return;
        }
        if IsWindowVisible(self.hwnd).as_bool() {
            self.focus_current();
            return;
        }
        let (x, y) = window::center_on_cursor_monitor(W, H).unwrap_or((0, 0));
        self.ignore_inactive_until = now + FOCUS_GRACE;
        let _ = SetWindowPos(self.hwnd, Some(HWND_TOPMOST), x, y, W, H, SWP_NOACTIVATE);
        let focus = self.current_focus_edit();
        window::force_foreground(self.hwnd, focus);
        self.reset_anim_for_show();
        self.start_anim();
        self.invalidate();
        let _ = UpdateWindow(self.hwnd);
        self.arm_timer_ms(TIMER_FOCUS, 380);
        log::debug!("palette shown");
    }

    unsafe fn hide_palette(&mut self, now: Instant) -> bool {
        if !self.flush_editor(now) {
            self.invalidate();
            return false;
        }
        let _ = ShowWindow(self.hwnd, SW_HIDE);
        if let Mode::Search(search) = &mut self.mode {
            search.reset_for_hide(&self.store);
        } else {
            self.mode = Mode::Search(SearchState::fresh(&self.store));
        }
        self.scroll_top = 0;
        self.hover_index = None;
        self.btn_hover = None;
        self.btn_hover_t = [0.0; 3];
        let rows = self.row_count();
        self.sel_t.clear();
        self.sel_t.resize(rows, 0.0);
        self.hov_t.clear();
        self.hov_t.resize(rows, 0.0);
        self.set_search_text("");
        let _ = ShowWindow(self.editor_edit, SW_HIDE);
        let _ = ShowWindow(self.search_edit, SW_SHOW);
        self.kill_timer(TIMER_ANIM);
        self.kill_timer(TIMER_SEARCH);
        self.kill_timer(TIMER_EDITOR);
        self.kill_timer(TIMER_FOCUS);
        self.anim_timer = false;
        self.last_tick = None;
        self.track_mouse = false;
        self.ignore_inactive_until = now + Duration::from_millis(120);
        log::debug!("palette hidden");
        true
    }

    unsafe fn toggle(&mut self, now: Instant) {
        if IsWindowVisible(self.hwnd).as_bool() {
            self.hide_palette(now);
        } else {
            self.show_palette(now);
        }
    }

    unsafe fn focus_current(&self) {
        let focus = self.current_focus_edit();
        if !focus.0.is_null() && IsWindowVisible(self.hwnd).as_bool() {
            let _ = SetFocus(Some(focus));
        }
    }

    unsafe fn on_activate_inactive(&mut self, now: Instant) {
        if self.menu_open || !IsWindowVisible(self.hwnd).as_bool() {
            return;
        }
        if now >= self.ignore_inactive_until {
            self.hide_palette(now);
        } else {
            self.arm_timer_at(
                TIMER_FOCUS,
                self.ignore_inactive_until + Duration::from_millis(30),
                now,
            );
        }
    }

    unsafe fn on_focus_timer(&mut self, now: Instant) {
        if self.menu_open || !IsWindowVisible(self.hwnd).as_bool() {
            return;
        }
        if GetForegroundWindow() != self.hwnd {
            self.hide_palette(now);
        } else {
            self.focus_current();
        }
    }

    // ------------------------------------------------------------------
    // Tray
    // ------------------------------------------------------------------

    unsafe fn show_tray_menu(&mut self, now: Instant) {
        let Ok(menu) = CreatePopupMenu() else {
            return;
        };
        let open_label = if self.hk_registered {
            format!("Open Stash ({})", self.hotkey_label)
        } else {
            "Open Stash".to_owned()
        };
        let open_w = window::wide_null(&open_label);
        let new_w = window::wide_null("New entry");
        let auto_w = window::wide_null("Start with Windows");
        let quit_w = window::wide_null("Quit Stash");
        let _ = AppendMenuW(menu, MF_STRING, CMD_OPEN as usize, PCWSTR(open_w.as_ptr()));
        let _ = AppendMenuW(menu, MF_STRING, CMD_NEW as usize, PCWSTR(new_w.as_ptr()));
        let auto_flags = MF_STRING
            | if autostart::is_enabled() {
                MF_CHECKED
            } else {
                MF_UNCHECKED
            };
        let _ = AppendMenuW(
            menu,
            auto_flags,
            CMD_AUTOSTART as usize,
            PCWSTR(auto_w.as_ptr()),
        );
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
        let _ = AppendMenuW(menu, MF_STRING, CMD_QUIT as usize, PCWSTR(quit_w.as_ptr()));
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let _ = SetForegroundWindow(self.hwnd);
        self.menu_open = true;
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
        self.menu_open = false;
        let _ = DestroyMenu(menu);
        let _ = PostMessageW(Some(self.hwnd), 0, WPARAM(0), LPARAM(0));
        if cmd != 0 {
            self.command(cmd, now);
        }
        if !self.quitting && IsWindowVisible(self.hwnd).as_bool() {
            if GetForegroundWindow() != self.hwnd {
                self.hide_palette(now);
            } else {
                self.focus_current();
            }
        }
    }

    unsafe fn command(&mut self, cmd: u32, now: Instant) {
        match cmd {
            CMD_OPEN => {
                if IsWindowVisible(self.hwnd).as_bool() {
                    self.focus_current();
                } else {
                    self.show_palette(now);
                }
            }
            CMD_NEW => {
                if !self.flush_editor(now) {
                    self.show_palette(now);
                    self.invalidate();
                    return;
                }
                self.new_blank_draft(now);
                self.show_palette(now);
            }
            CMD_AUTOSTART => {
                let target = !autostart::is_enabled();
                match autostart::set_enabled(target) {
                    Ok(()) => {
                        log::info!(
                            "Start with Windows {}",
                            if target { "enabled" } else { "disabled" }
                        );
                    }
                    Err(err) => {
                        log::error!("could not change Start with Windows: {err:#}");
                        window::error_box(
                            "Stash",
                            &format!("Stash could not change 'Start with Windows':\n\n{err:#}"),
                        );
                    }
                }
            }
            CMD_QUIT => {
                if !self.flush_editor(now) {
                    self.show_palette(now);
                    self.invalidate();
                    return;
                }
                log::info!("quitting");
                self.quitting = true;
                let _ = DestroyWindow(self.hwnd);
            }
            _ => {}
        }
    }

    // ------------------------------------------------------------------
    // Input
    // ------------------------------------------------------------------

    unsafe fn on_command(&mut self, wparam: WPARAM, lparam: LPARAM, now: Instant) {
        let id = (wparam.0 & 0xFFFF) as i32;
        let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
        let control = HWND(lparam.0 as *mut c_void);
        if id == ID_SEARCH_EDIT && code == EN_CHANGE {
            self.on_search_change(now);
        } else if id == ID_EDITOR_EDIT && code == EN_CHANGE {
            self.on_editor_change(now);
        } else if (id == ID_SEARCH_EDIT || id == ID_EDITOR_EDIT)
            && (code == EN_SETFOCUS || code == EN_KILLFOCUS)
        {
            self.invalidate();
            let _ = InvalidateRect(Some(control), None, false);
        }
    }

    unsafe fn on_click(&mut self, x: i32, y: i32, now: Instant) {
        match &self.mode {
            Mode::Search(_) => {
                if NEW_BUTTON.contains(x, y) {
                    self.new_blank_draft(now);
                    return;
                }
                self.ensure_search_fresh();
                if let Some(index) = self.hit_row(x, y) {
                    if let Mode::Search(search) = &mut self.mode {
                        search.selected = index;
                    }
                    self.search_enter(now);
                }
            }
            Mode::Editor(_) => {
                if BACK_BUTTON.contains(x, y) {
                    self.back_to_search(now);
                } else if COPY_BUTTON.contains(x, y) {
                    self.copy_and_close(now);
                }
            }
        }
    }

    unsafe fn on_mouse_move(&mut self, x: i32, y: i32) {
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
        let button = self.hit_button(x, y);
        if hover != self.hover_index || button != self.btn_hover {
            self.hover_index = hover;
            self.btn_hover = button;
            self.start_anim();
        }
    }

    unsafe fn on_mouse_leave(&mut self) {
        self.track_mouse = false;
        if self.hover_index.is_some() || self.btn_hover.is_some() {
            self.hover_index = None;
            self.btn_hover = None;
            self.start_anim();
        }
    }

    unsafe fn hand_at_cursor(&self) -> bool {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let mut client = pt;
        let _ = ScreenToClient(self.hwnd, &mut client);
        if WindowFromPoint(pt) != self.hwnd {
            return false;
        }
        match &self.mode {
            Mode::Search(_) => {
                NEW_BUTTON.contains(client.x, client.y)
                    || self.hit_row(client.x, client.y).is_some()
            }
            Mode::Editor(_) => {
                BACK_BUTTON.contains(client.x, client.y) || COPY_BUTTON.contains(client.x, client.y)
            }
        }
    }

    // ------------------------------------------------------------------
    // Animation
    // ------------------------------------------------------------------

    unsafe fn start_anim(&mut self) {
        if !IsWindowVisible(self.hwnd).as_bool() {
            self.snap_anim();
            self.invalidate();
            return;
        }
        if self.last_tick.is_none() {
            self.last_tick = Some(Instant::now());
        }
        if !self.anim_timer {
            let _ = SetTimer(Some(self.hwnd), TIMER_ANIM, 16, None);
            self.anim_timer = true;
        }
        self.invalidate();
    }

    fn snap_anim(&mut self) {
        let selected = match &self.mode {
            Mode::Search(search) => Some(search.selected),
            Mode::Editor(_) => None,
        };
        for i in 0..self.sel_t.len() {
            self.sel_t[i] = if selected == Some(i) { 1.0 } else { 0.0 };
            self.hov_t[i] = if Some(i) == self.hover_index {
                1.0
            } else {
                0.0
            };
        }
        for i in 0..self.btn_hover_t.len() {
            self.btn_hover_t[i] = if Some(i) == self.btn_hover { 1.0 } else { 0.0 };
        }
    }

    fn reset_anim_for_show(&mut self) {
        self.sel_t.fill(0.0);
        self.hov_t.fill(0.0);
        self.btn_hover_t.fill(0.0);
        self.hover_index = None;
        self.btn_hover = None;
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
        let selected = match &self.mode {
            Mode::Search(search) => Some(search.selected),
            Mode::Editor(_) => None,
        };
        let mut moving = false;
        let len = self.sel_t.len();
        for i in 0..len {
            let sel_target = if selected == Some(i) { 1.0 } else { 0.0 };
            let hov_target = if Some(i) == self.hover_index {
                1.0
            } else {
                0.0
            };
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
        for i in 0..self.btn_hover_t.len() {
            let target = if Some(i) == self.btn_hover { 1.0 } else { 0.0 };
            let b = &mut self.btn_hover_t[i];
            if *b < target {
                *b = (*b + step).min(target);
            } else if *b > target {
                *b = (*b - step).max(target);
            }
            if (*b - target).abs() > 0.001 {
                moving = true;
            }
        }
        if !moving {
            for i in 0..len {
                self.sel_t[i] = if selected == Some(i) { 1.0 } else { 0.0 };
                self.hov_t[i] = if Some(i) == self.hover_index {
                    1.0
                } else {
                    0.0
                };
            }
            for i in 0..self.btn_hover_t.len() {
                self.btn_hover_t[i] = if Some(i) == self.btn_hover { 1.0 } else { 0.0 };
            }
            if self.anim_timer {
                let _ = KillTimer(Some(self.hwnd), TIMER_ANIM);
                self.anim_timer = false;
            }
            self.last_tick = None;
        }
        self.invalidate();
    }

    // ------------------------------------------------------------------
    // Theme
    // ------------------------------------------------------------------

    unsafe fn on_setting_change(&mut self) {
        let new_theme = ui::detect_theme();
        if new_theme.dark == self.theme.dark {
            return;
        }
        self.theme = new_theme;
        window::set_preferred_app_mode(self.theme.dark);
        let new_edit = CreateSolidBrush(self.theme.edit_bg().colorref());
        let new_search = CreateSolidBrush(self.theme.surface.colorref());
        if !new_edit.0.is_null() && !new_search.0.is_null() {
            let old_edit = self.edit_brush;
            let old_search = self.search_brush;
            self.edit_brush = new_edit;
            self.search_brush = new_search;
            if !old_edit.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(old_edit.0));
            }
            if !old_search.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(old_search.0));
            }
        } else {
            if !new_edit.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(new_edit.0));
            }
            if !new_search.0.is_null() {
                let _ = DeleteObject(HGDIOBJ(new_search.0));
            }
        }
        window::apply_dwm(self.hwnd, self.theme.dark, self.theme.bg.colorref().0);
        self.invalidate();
        self.invalidate_edits();
        let _ = UpdateWindow(self.hwnd);
        log::info!(
            "theme changed: {}",
            if self.theme.dark { "dark" } else { "light" }
        );
    }

    // ------------------------------------------------------------------
    // Painting
    // ------------------------------------------------------------------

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
        draw_edit_placeholder(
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
        match &self.mode {
            Mode::Search(search) => {
                let rows_top = self.rows_top();
                let total_rows = search.row_count();
                let visible = total_rows.saturating_sub(self.scroll_top).min(VISIBLE_ROWS);
                let now_ms = now_ms();
                let mut visuals: [Option<RowVisual>; VISIBLE_ROWS] = std::array::from_fn(|_| None);
                for (visual, slot) in visuals.iter_mut().enumerate().take(visible) {
                    let index = self.scroll_top + visual;
                    if let Some(hit) = search.results.get(index) {
                        *slot = Some(RowVisual {
                            kind: RowKind::Entry,
                            title: Cow::Borrowed(hit.entry.title.as_str()),
                            preview: Cow::Borrowed(hit.snippet.as_str()),
                            title_highlights: Cow::Borrowed(hit.title_highlights.as_slice()),
                            preview_highlights: Cow::Borrowed(hit.snippet_highlights.as_slice()),
                            time: format_relative_time(hit.entry.updated_at, now_ms),
                            selected: self.sel_t.get(index).copied().unwrap_or(0.0),
                            hovered: self.hov_t.get(index).copied().unwrap_or(0.0),
                        });
                    } else if search.has_create_row() && index == search.results.len() {
                        let query = search.query.trim();
                        let truncated = truncate_chars(query, 46);
                        *slot = Some(RowVisual {
                            kind: RowKind::Create,
                            title: Cow::Owned(format!("Create new note “{truncated}”")),
                            preview: Cow::Borrowed("New note — saved automatically when you type"),
                            title_highlights: Cow::Borrowed(&[]),
                            preview_highlights: Cow::Borrowed(&[]),
                            time: Cow::Borrowed(""),
                            selected: self.sel_t.get(index).copied().unwrap_or(0.0),
                            hovered: self.hov_t.get(index).copied().unwrap_or(0.0),
                        });
                    }
                }
                let empty = if search.results.is_empty() {
                    if search.query.trim().is_empty() {
                        EmptyState::NoNotes
                    } else {
                        EmptyState::NoMatches
                    }
                } else {
                    EmptyState::None
                };
                let footer_left = if search.query.trim().is_empty() {
                    if self.total_entries == 0 {
                        "No notes yet".to_owned()
                    } else {
                        format!(
                            "{} note{}",
                            self.total_entries,
                            if self.total_entries == 1 { "" } else { "s" }
                        )
                    }
                } else if search.results.is_empty() {
                    "No matches".to_owned()
                } else {
                    let count = search.results.len();
                    format!("{count} match{}", if count == 1 { "" } else { "es" })
                };
                let focused = GetFocus() == self.search_edit;
                let scene = SearchScene {
                    rows: &visuals[..visible],
                    query: &search.query,
                    focused,
                    new_hover: self.btn_hover_t[BTN_NEW],
                    footer_left: &footer_left,
                    empty,
                    rows_top,
                    scroll_top: self.scroll_top,
                    total_rows,
                    visible_rows: VISIBLE_ROWS,
                };
                paint_search(hdc, bits, &self.fonts, &self.theme, &scene);
            }
            Mode::Editor(editor) => {
                let title = editor.derived_title();
                let title_empty = editor.content.trim().is_empty();
                let is_new = editor.entry_id.is_none();
                let status = match editor.status(Instant::now()) {
                    EditorStatus::Idle => SaveStatus::Idle,
                    EditorStatus::Dirty => SaveStatus::Saving,
                    EditorStatus::Saved => SaveStatus::Saved,
                    EditorStatus::Error => SaveStatus::Error(
                        editor
                            .error
                            .clone()
                            .unwrap_or_else(|| "Couldn't save".to_string()),
                    ),
                };
                let focused = GetFocus() == self.editor_edit;
                let scene = EditorScene {
                    title: &title,
                    title_empty,
                    is_new,
                    status,
                    focused,
                    back_hover: self.btn_hover_t[BTN_BACK],
                    copy_hover: self.btn_hover_t[BTN_COPY],
                };
                paint_editor(hdc, bits, &self.fonts, &self.theme, &scene);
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

    unsafe fn cleanup(&mut self) {
        if self.hk_registered {
            let _ = UnregisterHotKey(Some(self.hwnd), HOTKEY_ID);
            self.hk_registered = false;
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
        if !self.search_brush.0.is_null() {
            let _ = DeleteObject(HGDIOBJ(self.search_brush.0));
            self.search_brush = HBRUSH::default();
        }
        if !self.icon.0.is_null() {
            let _ = DestroyIcon(self.icon);
            self.icon = HICON::default();
        }
        if !self.icon_sm.0.is_null() {
            let _ = DestroyIcon(self.icon_sm);
            self.icon_sm = HICON::default();
        }
        if !self.tray_icon.0.is_null() {
            let _ = DestroyIcon(self.tray_icon);
            self.tray_icon = HICON::default();
        }
        if !self.owner.0.is_null() {
            let _ = DestroyWindow(self.owner);
            self.owner = HWND::default();
        }
        self.fonts.destroy();
    }
}

enum SearchAction {
    Open(i64),
    Create(String),
}

// ---------------------------------------------------------------------------
// Window procedure and EDIT subclass
// ---------------------------------------------------------------------------

unsafe fn call_old(old: isize, hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if old == 0 {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let proc: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT =
        std::mem::transmute(old);
    CallWindowProcW(Some(proc), hwnd, msg, wparam, lparam)
}

fn is_long_paste(text: &str) -> bool {
    text.contains(['\n', '\r']) || text.chars().count() > PASTE_AS_DRAFT_CHARS
}

/// True when the `WM_CHAR` posted by `TranslateMessage` belongs to a key press
/// the EDIT subclass already handled in `WM_KEYDOWN`. These characters must not
/// reach the default EDIT procedure, which beeps on them (Escape in particular).
fn edit_char_handled_on_keydown(is_editor: bool, ch: u32, scan: u32) -> bool {
    match ch {
        0x1B => true,                      // Escape
        0x01 | 0x0E => true,               // Ctrl+A, Ctrl+N
        0x0D | 0x0A if !is_editor => true, // Enter variants in Search
        0x0A => scan == 0x1C,              // Ctrl+Enter (not Ctrl+J) in Editor
        _ => false,
    }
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

    // TranslateMessage posts a WM_CHAR after every handled WM_KEYDOWN. Letting
    // those control characters reach the default EDIT proc makes it beep (most
    // noticeably when Escape closes the palette), so swallow the ones whose
    // keydown we already handled. Ctrl+V/Shift+Insert must still reach the EDIT
    // proc, which is what turns them into WM_PASTE.
    if msg == WM_CHAR {
        let ch = wparam.0 as u32;
        let scan = ((lparam.0 >> 16) & 0xFF) as u32;
        if edit_char_handled_on_keydown(is_editor, ch, scan) {
            return LRESULT(0);
        }
    }

    if msg == WM_KEYDOWN {
        let vk = wparam.0 as u32;
        let repeat = (lparam.0 & (1 << 30)) != 0;
        let ctrl = (GetKeyState(VK_CONTROL.0 as i32) as u16 & 0x8000) != 0;
        let shift = (GetKeyState(VK_SHIFT.0 as i32) as u16 & 0x8000) != 0;
        let now = Instant::now();
        if ctrl && vk == 0x41 {
            SendMessageW(hwnd, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
            return LRESULT(0);
        }
        if !is_editor {
            match vk {
                0x1B => {
                    if !repeat {
                        app.hide_palette(now);
                    }
                    return LRESULT(0);
                }
                0x0D if !ctrl => {
                    if !repeat {
                        app.search_enter(now);
                    }
                    return LRESULT(0);
                }
                0x26 => {
                    app.search_move(-1);
                    return LRESULT(0);
                }
                0x28 => {
                    app.search_move(1);
                    return LRESULT(0);
                }
                0x4E if ctrl => {
                    if !repeat {
                        app.new_blank_draft(now);
                    }
                    return LRESULT(0);
                }
                0x56 if ctrl => {
                    if !repeat {
                        if let Some(text) = clipboard::get_text() {
                            if is_long_paste(&text) {
                                log::debug!("long paste in Search opened a new draft");
                                app.new_draft_from(text, now);
                                return LRESULT(0);
                            }
                        }
                    }
                }
                0x2D if shift && !repeat => {
                    if let Some(text) = clipboard::get_text() {
                        if is_long_paste(&text) {
                            log::debug!("long paste in Search opened a new draft");
                            app.new_draft_from(text, now);
                            return LRESULT(0);
                        }
                    }
                }
                _ => {}
            }
        } else {
            match vk {
                0x1B => {
                    if !repeat {
                        app.back_to_search(now);
                    }
                    return LRESULT(0);
                }
                0x0D if ctrl => {
                    if !repeat {
                        app.copy_and_close(now);
                    }
                    return LRESULT(0);
                }
                0x4E if ctrl => {
                    if !repeat {
                        app.editor_new_draft(now);
                    }
                    return LRESULT(0);
                }
                _ => {}
            }
        }
        return call_old(old, hwnd, msg, wparam, lparam);
    }

    if msg == windows::Win32::UI::WindowsAndMessaging::WM_PASTE {
        if !is_editor {
            if let Some(text) = clipboard::get_text() {
                if is_long_paste(&text) {
                    log::debug!("long paste in Search opened a new draft");
                    app.new_draft_from(text, Instant::now());
                    return LRESULT(0);
                }
            }
        }
        return call_old(old, hwnd, msg, wparam, lparam);
    }

    if msg == WM_MOUSEWHEEL {
        if !is_editor {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            app.scroll_rows(delta);
            return LRESULT(0);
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

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = &*(lparam.0 as *const CREATESTRUCTW);
        APP_PTR = cs.lpCreateParams as *mut StashApp;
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
        WM_SIZE => LRESULT(0),
        WM_GETMINMAXINFO => {
            let info = &mut *(lparam.0 as *mut windows::Win32::UI::WindowsAndMessaging::MINMAXINFO);
            info.ptMinTrackSize.x = W;
            info.ptMinTrackSize.y = H;
            info.ptMaxTrackSize.x = W;
            info.ptMaxTrackSize.y = H;
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                app.toggle(Instant::now());
            }
            LRESULT(0)
        }
        WM_TRAY => {
            let event = (lparam.0 & 0xFFFF) as u32;
            let now = Instant::now();
            if event == WM_LBUTTONUP || event == WM_LBUTTONDBLCLK {
                if IsWindowVisible(app.hwnd).as_bool() {
                    app.focus_current();
                } else {
                    app.show_palette(now);
                }
            } else if event == WM_RBUTTONUP || event == WM_CONTEXTMENU {
                app.show_tray_menu(now);
            }
            LRESULT(0)
        }
        WM_COMMAND => {
            app.on_command(wparam, lparam, Instant::now());
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut c_void);
            let control = HWND(lparam.0 as *mut c_void);
            let is_search = control == app.search_edit;
            let bg = if is_search {
                app.theme.surface
            } else {
                app.theme.edit_bg()
            };
            SetTextColor(hdc, app.theme.text.colorref());
            SetBkColor(hdc, bg.colorref());
            let brush = if is_search {
                app.search_brush
            } else {
                app.edit_brush
            };
            LRESULT(brush.0 as isize)
        }
        WM_TIMER => {
            let now = Instant::now();
            match wparam.0 {
                TIMER_ANIM => app.tick_anim(),
                TIMER_SEARCH => {
                    let _ = KillTimer(Some(hwnd), TIMER_SEARCH);
                    app.tick_search(now);
                }
                TIMER_EDITOR => {
                    let _ = KillTimer(Some(hwnd), TIMER_EDITOR);
                    app.tick_editor(now);
                }
                TIMER_FOCUS => {
                    let _ = KillTimer(Some(hwnd), TIMER_FOCUS);
                    app.on_focus_timer(now);
                }
                _ => {}
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            let state = (wparam.0 & 0xFFFF) as u32;
            let now = Instant::now();
            if state == WA_INACTIVE {
                app.on_activate_inactive(now);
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
            app.on_click(x, y, Instant::now());
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16 as i32;
            app.scroll_rows(delta);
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
                app.hide_palette(Instant::now());
            }
            LRESULT(0)
        }
        WM_APP_QUIT => {
            log::info!("quit requested");
            if app.flush_editor(Instant::now()) {
                app.quitting = true;
                let _ = DestroyWindow(app.hwnd);
            } else {
                app.show_palette(Instant::now());
                app.invalidate();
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
// Helpers
// ---------------------------------------------------------------------------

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

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn truncate_chars(text: &str, max: usize) -> String {
    let count = text.chars().count();
    if count <= max {
        return text.to_string();
    }
    let mut out: String = text.chars().take(max).collect();
    out.push('…');
    out
}

fn civil_from_days(z: i64) -> (i64, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (if m <= 2 { y + 1 } else { y }, m, d)
}

fn format_relative_time(updated_ms: i64, now_ms: i64) -> Cow<'static, str> {
    let diff = (now_ms - updated_ms).max(0);
    let secs = diff / 1000;
    if secs < 60 {
        Cow::Borrowed("now")
    } else if secs < 3600 {
        Cow::Owned(format!("{}m", secs / 60))
    } else if secs < 86_400 {
        Cow::Owned(format!("{}h", secs / 3600))
    } else if secs < 172_800 {
        Cow::Borrowed("Yesterday")
    } else if secs < 7 * 86_400 {
        Cow::Owned(format!("{}d", secs / 86_400))
    } else {
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        let (year, month, day) = civil_from_days(updated_ms.div_euclid(86_400_000));
        let (now_year, _, _) = civil_from_days(now_ms.div_euclid(86_400_000));
        let name = MONTHS[(month as usize).saturating_sub(1).min(11)];
        if year == now_year {
            Cow::Owned(format!("{day} {name}"))
        } else {
            Cow::Owned(format!("{day} {name} {year}"))
        }
    }
}

// ---------------------------------------------------------------------------
// Entry point
// ---------------------------------------------------------------------------

unsafe extern "system" fn def_window_proc_noop(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

/// Ask a running Stash instance to exit cleanly and wait for its window to
/// disappear. Used by the installer and uninstaller so upgrades and removals
/// do not leave a locked executable.
pub fn request_quit() {
    unsafe {
        let class_w = window::wide_null(CLASS_NAME);
        let title_w = window::wide_null(TITLE);
        let find = || FindWindowW(PCWSTR(class_w.as_ptr()), PCWSTR(title_w.as_ptr()));
        if let Ok(hwnd) = find() {
            if !hwnd.0.is_null() {
                let _ = PostMessageW(Some(hwnd), WM_APP_QUIT, WPARAM(0), LPARAM(0));
                for _ in 0..120 {
                    if find().is_err() {
                        // Give the main thread a moment to release the exe file.
                        std::thread::sleep(Duration::from_millis(100));
                        return;
                    }
                    std::thread::sleep(Duration::from_millis(25));
                }
            }
        }
    }
}

pub fn run(store: Store, recovered: Option<EditorState>) -> anyhow::Result<()> {
    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let theme = ui::detect_theme();
        window::set_preferred_app_mode(theme.dark);
        log::info!(
            "palette ready ({})",
            if theme.dark { "dark" } else { "light" }
        );

        let app = StashApp::new(store, recovered).map_err(anyhow::Error::msg)?;
        let app_ptr = Box::into_raw(Box::new(app));

        let module =
            GetModuleHandleW(None).map_err(|err| anyhow::anyhow!("GetModuleHandleW: {err}"))?;
        let instance = HINSTANCE(module.0);
        let class_w = window::wide_null(CLASS_NAME);
        let title_w = window::wide_null(TITLE);
        let cursor = LoadCursorW(None, IDC_ARROW).unwrap_or_default();
        (*app_ptr).icon = icon::load_app_icon(instance, false);
        (*app_ptr).icon_sm = icon::load_app_icon(instance, true);
        (*app_ptr).tray_icon = icon::load_tray_icon(instance);
        let app_icon = (*app_ptr).icon;
        let app_icon_sm = (*app_ptr).icon_sm;

        // Hidden top-level owner. Owned windows are excluded from the taskbar
        // and Alt+Tab by the shell, which is more reliable than
        // WS_EX_TOOLWINDOW alone on some Windows configurations.
        let owner_class = window::wide_null("StashOwnerWindow");
        let owner_title = window::wide_null("StashOwner");
        let owner_wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: windows::Win32::UI::WindowsAndMessaging::WNDCLASS_STYLES(0),
            lpfnWndProc: Some(def_window_proc_noop),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: HICON::default(),
            hCursor: cursor,
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(owner_class.as_ptr()),
            hIconSm: HICON::default(),
        };
        if RegisterClassExW(&owner_wc) == 0 {
            let mut boxed = Box::from_raw(app_ptr);
            boxed.cleanup();
            anyhow::bail!("RegisterClassExW(StashOwnerWindow) failed");
        }
        let owner = match CreateWindowExW(
            WS_EX_TOOLWINDOW,
            PCWSTR(owner_class.as_ptr()),
            PCWSTR(owner_title.as_ptr()),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        ) {
            Ok(owner) => owner,
            Err(err) => {
                let _ = windows::Win32::UI::WindowsAndMessaging::UnregisterClassW(
                    PCWSTR(owner_class.as_ptr()),
                    Some(instance),
                );
                let mut boxed = Box::from_raw(app_ptr);
                boxed.cleanup();
                return Err(anyhow::anyhow!("CreateWindowExW(owner): {err}"));
            }
        };
        (*app_ptr).owner = owner;

        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW | CS_DROPSHADOW,
            lpfnWndProc: Some(wndproc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: app_icon,
            hCursor: cursor,
            hbrBackground: HBRUSH::default(),
            lpszMenuName: PCWSTR::null(),
            lpszClassName: PCWSTR(class_w.as_ptr()),
            hIconSm: app_icon_sm,
        };
        if RegisterClassExW(&wc) == 0 {
            let mut boxed = Box::from_raw(app_ptr);
            boxed.cleanup();
            anyhow::bail!("RegisterClassExW failed");
        }

        let ex_style = WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0 | WS_EX_TOPMOST.0);
        let style = WINDOW_STYLE(WS_POPUP.0 | WS_CLIPCHILDREN.0);
        let created = CreateWindowExW(
            ex_style,
            PCWSTR(class_w.as_ptr()),
            PCWSTR(title_w.as_ptr()),
            style,
            0,
            0,
            W,
            H,
            Some(owner),
            None,
            Some(instance),
            Some(app_ptr as *const c_void),
        );
        let hwnd = match created {
            Ok(hwnd) => hwnd,
            Err(err) => {
                let _ = windows::Win32::UI::WindowsAndMessaging::UnregisterClassW(
                    PCWSTR(class_w.as_ptr()),
                    Some(instance),
                );
                let mut boxed = Box::from_raw(app_ptr);
                boxed.cleanup();
                return Err(anyhow::anyhow!("CreateWindowExW: {err}"));
            }
        };
        let app = &mut *app_ptr;
        app.hwnd = hwnd;
        app.create_children(instance);
        window::apply_dwm(hwnd, app.theme.dark, app.theme.bg.colorref().0);
        app.register_hotkey();
        app.add_tray();

        if !app.hk_registered && !app.tray_added {
            let _ = DestroyWindow(hwnd);
            APP_PTR = null_mut();
            let mut boxed = Box::from_raw(app_ptr);
            boxed.cleanup();
            let _ = windows::Win32::UI::WindowsAndMessaging::UnregisterClassW(
                PCWSTR(class_w.as_ptr()),
                Some(instance),
            );
            anyhow::bail!(
                "Stash could not register its global hotkey (Ctrl+Space or Ctrl+Shift+Space) \
                 or create its tray icon. Another app may be using the shortcut, or the \
                 system tray is unavailable."
            );
        }

        app.sync_controls_to_mode(false);
        if matches!(app.mode, Mode::Editor(_)) {
            app.tick_editor(Instant::now());
        }
        let _ = ShowWindow(hwnd, SW_HIDE);
        app.invalidate();
        let _ = UpdateWindow(hwnd);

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
        log::info!("event loop exited cleanly");
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::edit_char_handled_on_keydown;

    const SCAN_ESCAPE: u32 = 0x01;
    const SCAN_ENTER: u32 = 0x1C;
    const SCAN_J: u32 = 0x24;

    #[test]
    fn escape_char_is_swallowed_in_both_controls() {
        assert!(edit_char_handled_on_keydown(false, 0x1B, SCAN_ESCAPE));
        assert!(edit_char_handled_on_keydown(true, 0x1B, SCAN_ESCAPE));
    }

    #[test]
    fn handled_shortcut_chars_are_swallowed() {
        // Ctrl+A and Ctrl+N
        assert!(edit_char_handled_on_keydown(false, 0x01, 0x1E));
        assert!(edit_char_handled_on_keydown(true, 0x01, 0x1E));
        assert!(edit_char_handled_on_keydown(false, 0x0E, 0x31));
        assert!(edit_char_handled_on_keydown(true, 0x0E, 0x31));
    }

    #[test]
    fn enter_is_swallowed_in_search_only() {
        assert!(edit_char_handled_on_keydown(false, 0x0D, SCAN_ENTER));
        assert!(edit_char_handled_on_keydown(false, 0x0A, SCAN_ENTER));
        // Plain Enter in the editor must still insert a newline.
        assert!(!edit_char_handled_on_keydown(true, 0x0D, SCAN_ENTER));
    }

    #[test]
    fn ctrl_enter_is_swallowed_but_ctrl_j_is_not() {
        assert!(edit_char_handled_on_keydown(true, 0x0A, SCAN_ENTER));
        assert!(!edit_char_handled_on_keydown(true, 0x0A, SCAN_J));
    }

    #[test]
    fn text_and_paste_chars_pass_through() {
        assert!(!edit_char_handled_on_keydown(false, 'a' as u32, 0x1E));
        assert!(!edit_char_handled_on_keydown(true, 'a' as u32, 0x1E));
        assert!(!edit_char_handled_on_keydown(false, ' ' as u32, 0x39));
        // Ctrl+V must still reach the EDIT proc so it becomes WM_PASTE.
        assert!(!edit_char_handled_on_keydown(false, 0x16, 0x2F));
        assert!(!edit_char_handled_on_keydown(true, 0x16, 0x2F));
    }
}
