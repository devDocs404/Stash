//! Pixel-precise, CPU-antialiased rendering into a 32-bit DIB, with GDI
//! ClearType text on top. No GPU, no extra graphics library.

use std::ffi::c_void;
use std::mem::size_of;

use windows::core::PCWSTR;
use windows::Win32::Foundation::{COLORREF, RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    CreateFontW, DeleteObject, DrawTextW, GetTextExtentPoint32W, SelectObject, SetBkMode,
    SetTextCharacterExtra, SetTextColor, ANTIALIASED_QUALITY, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    DEFAULT_CHARSET, DEFAULT_PITCH, DRAW_TEXT_FORMAT, FF_DONTCARE, FONT_OUTPUT_PRECISION,
    FONT_QUALITY, HDC, HFONT, HGDIOBJ, OUT_DEFAULT_PRECIS, TRANSPARENT, VARIABLE_PITCH,
};

pub const WINDOW_W: i32 = 760;
pub const WINDOW_H: i32 = 520;

#[derive(Debug, Clone, Copy)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    pub const fn new(x: i32, y: i32, w: i32, h: i32) -> Self {
        Self { x, y, w, h }
    }
    pub fn right(self) -> i32 {
        self.x + self.w
    }
    pub fn bottom(self) -> i32 {
        self.y + self.h
    }
    pub const fn inset(self, d: i32) -> Self {
        Self::new(self.x + d, self.y + d, self.w - d * 2, self.h - d * 2)
    }
    pub const fn expand(self, d: i32) -> Self {
        Self::new(self.x - d, self.y - d, self.w + d * 2, self.h + d * 2)
    }
    pub fn contains(self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }
}

pub const SEARCH_FIELD: Rect = Rect::new(12, 12, 654, 46);
pub const NEW_BUTTON: Rect = Rect::new(674, 12, 74, 46);
pub const SEARCH_EDIT: Rect = Rect::new(50, 19, 606, 32);
pub const ROW_TOP: i32 = 76;
pub const ROW_H: i32 = 58;
pub const ROW_GAP: i32 = 6;
pub const ROW_X: i32 = 12;
pub const ROW_W: i32 = 736;
pub const FOOTER_Y: i32 = 478;

pub const BACK_BUTTON: Rect = Rect::new(12, 15, 74, 34);
pub const COPY_BUTTON: Rect = Rect::new(612, 15, 136, 34);
pub const EDITOR_CARD: Rect = Rect::new(12, 78, 736, 386);

pub fn row_rect(index: usize) -> Rect {
    Rect::new(
        ROW_X,
        ROW_TOP + index as i32 * (ROW_H + ROW_GAP),
        ROW_W,
        ROW_H,
    )
}

/// Editor child-window rectangle (inset so the rounded card border stays visible).
pub const fn editor_child_rect() -> Rect {
    EDITOR_CARD.inset(8)
}

/// Padding inside the multiline EDIT control, in its client coordinates.
pub const EDITOR_TEXT_PAD_X: i32 = 16;
pub const EDITOR_TEXT_PAD_Y: i32 = 14;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Entry,
    Create,
}

pub struct RowVisual {
    pub kind: RowKind,
    pub title: String,
    pub preview: String,
    pub time: String,
    pub selected: f32,
    pub hovered: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgb(pub u8, pub u8, pub u8);

impl Rgb {
    pub const fn hex(v: u32) -> Self {
        Self(((v >> 16) & 0xFF) as u8, ((v >> 8) & 0xFF) as u8, (v & 0xFF) as u8)
    }
    pub fn mix(self, other: Rgb, t: f32) -> Rgb {
        let t = t.clamp(0.0, 1.0);
        Rgb(
            (self.0 as f32 + (other.0 as f32 - self.0 as f32) * t).round() as u8,
            (self.1 as f32 + (other.1 as f32 - self.1 as f32) * t).round() as u8,
            (self.2 as f32 + (other.2 as f32 - self.2 as f32) * t).round() as u8,
        )
    }
    pub fn lighten(self, amount: f32) -> Rgb {
        self.mix(Rgb(255, 255, 255), amount)
    }
    pub fn darken(self, amount: f32) -> Rgb {
        self.mix(Rgb(0, 0, 0), amount)
    }
    pub fn colorref(self) -> COLORREF {
        COLORREF(self.0 as u32 | ((self.1 as u32) << 8) | ((self.2 as u32) << 16))
    }
    pub fn packed(self) -> u32 {
        ((self.0 as u32) << 16) | ((self.1 as u32) << 8) | self.2 as u32
    }
}

#[derive(Clone)]
pub struct Theme {
    pub dark: bool,
    pub bg: Rgb,
    pub panel: Rgb,
    pub surface: Rgb,
    pub surface_hover: Rgb,
    pub selected: Rgb,
    pub border: Rgb,
    pub border_strong: Rgb,
    pub text: Rgb,
    pub text_muted: Rgb,
    pub text_faint: Rgb,
    pub accent: Rgb,
    pub accent_top: Rgb,
    pub accent_bottom: Rgb,
    pub accent_soft: Rgb,
    pub accent_border: Rgb,
    pub on_accent: Rgb,
    pub error: Rgb,
    pub success: Rgb,
    pub track: Rgb,
}

impl Theme {
    pub fn dark() -> Self {
        Self {
            dark: true,
            bg: Rgb::hex(0x14161B),
            panel: Rgb::hex(0x191C23),
            surface: Rgb::hex(0x1F242D),
            surface_hover: Rgb::hex(0x272D38),
            selected: Rgb::hex(0x2B2A27),
            border: Rgb::hex(0x2B313C),
            border_strong: Rgb::hex(0x3D4553),
            text: Rgb::hex(0xF1F3F7),
            text_muted: Rgb::hex(0xA8B0BE),
            text_faint: Rgb::hex(0x727B8B),
            accent: Rgb::hex(0xF4B648),
            accent_top: Rgb::hex(0xFBCC6C),
            accent_bottom: Rgb::hex(0xEBA22E),
            accent_soft: Rgb::hex(0x3A301D),
            accent_border: Rgb::hex(0x7C5E26),
            on_accent: Rgb::hex(0x1B1405),
            error: Rgb::hex(0xFF8A80),
            success: Rgb::hex(0x77D696),
            track: Rgb::hex(0x363C49),
        }
    }

    pub fn light() -> Self {
        Self {
            dark: false,
            bg: Rgb::hex(0xF5F3EE),
            panel: Rgb::hex(0xFBFAF7),
            surface: Rgb::hex(0xFFFFFF),
            surface_hover: Rgb::hex(0xF0EEE7),
            selected: Rgb::hex(0xFFF6E3),
            border: Rgb::hex(0xE2DED4),
            border_strong: Rgb::hex(0xCBC5B8),
            text: Rgb::hex(0x22252A),
            text_muted: Rgb::hex(0x646A75),
            text_faint: Rgb::hex(0x9398A2),
            accent: Rgb::hex(0xB86E0B),
            accent_top: Rgb::hex(0xD58A22),
            accent_bottom: Rgb::hex(0xB36A09),
            accent_soft: Rgb::hex(0xFCEDD2),
            accent_border: Rgb::hex(0xE3B76A),
            on_accent: Rgb::hex(0xFFFFFF),
            error: Rgb::hex(0xC0392B),
            success: Rgb::hex(0x1D8A4A),
            track: Rgb::hex(0xC9C4B9),
        }
    }

    pub fn editor_bg(&self) -> Rgb {
        self.panel
    }

    /// Background brush color for the native EDIT controls.
    pub fn edit_bg(&self) -> Rgb {
        self.panel
    }
}

pub struct Fonts {
    pub body: HFONT,
    pub body_semi: HFONT,
    pub title: HFONT,
    pub display: HFONT,
    pub small: HFONT,
    pub small_semi: HFONT,
    pub search: HFONT,
    pub mono: HFONT,
    pub icon16: HFONT,
    pub icon14: HFONT,
    pub icon12: HFONT,
    pub eyebrow: HFONT,
    pub button: HFONT,
}

unsafe fn make_font(face: &str, px: f32, weight: i32, quality: FONT_QUALITY) -> HFONT {
    let wide: Vec<u16> = face.encode_utf16().chain(std::iter::once(0)).collect();
    CreateFontW(
        -(px.round() as i32),
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        OUT_DEFAULT_PRECIS,
        CLIP_DEFAULT_PRECIS,
        quality,
        (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
        PCWSTR(wide.as_ptr()),
    )
}

impl Fonts {
    pub fn load() -> Self {
        let ui = "Segoe UI Variable Text";
        let semi = "Segoe UI Semibold";
        let display = "Segoe UI Variable Display";
        let smallf = "Segoe UI Variable Small";
        let mono = "Cascadia Mono";
        let icons = "Segoe Fluent Icons";
        unsafe {
            Self {
                body: make_font(ui, 14.0, 400, CLEARTYPE_QUALITY),
                body_semi: make_font(semi, 14.5, 600, CLEARTYPE_QUALITY),
                title: make_font(display, 17.0, 600, CLEARTYPE_QUALITY),
                display: make_font(display, 20.0, 600, CLEARTYPE_QUALITY),
                small: make_font(smallf, 12.0, 400, CLEARTYPE_QUALITY),
                small_semi: make_font(semi, 10.5, 600, CLEARTYPE_QUALITY),
                search: make_font(ui, 18.0, 400, CLEARTYPE_QUALITY),
                mono: make_font(mono, 14.5, 400, CLEARTYPE_QUALITY),
                icon16: make_font(icons, 16.0, 400, ANTIALIASED_QUALITY),
                icon14: make_font(icons, 14.0, 400, ANTIALIASED_QUALITY),
                icon12: make_font(icons, 12.0, 400, ANTIALIASED_QUALITY),
                eyebrow: make_font(semi, 10.5, 600, CLEARTYPE_QUALITY),
                button: make_font(semi, 13.5, 600, CLEARTYPE_QUALITY),
            }
        }
    }

    pub fn destroy(&self) {
        let all = [
            self.body,
            self.body_semi,
            self.title,
            self.display,
            self.small,
            self.small_semi,
            self.search,
            self.mono,
            self.icon16,
            self.icon14,
            self.icon12,
            self.eyebrow,
            self.button,
        ];
        unsafe {
            for font in all {
                let _ = DeleteObject(HGDIOBJ(font.0));
            }
        }
    }
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

#[inline]
fn sdf_round(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> f32 {
    let hx = w * 0.5;
    let hy = h * 0.5;
    let r = r.min(hx).min(hy).max(0.0);
    let qx = (px - (x + hx)).abs() - (hx - r);
    let qy = (py - (y + hy)).abs() - (hy - r);
    let ox = qx.max(0.0);
    let oy = qy.max(0.0);
    (ox * ox + oy * oy).sqrt() + qx.max(qy).min(0.0) - r
}

#[inline]
fn blend_px(buf: &mut [u32], idx: usize, color: Rgb, alpha: f32) {
    let a = alpha.clamp(0.0, 1.0);
    if a <= 0.0005 {
        return;
    }
    let dst = buf[idx];
    let dr = ((dst >> 16) & 0xFF) as f32;
    let dg = ((dst >> 8) & 0xFF) as f32;
    let db = (dst & 0xFF) as f32;
    let r = (dr + (color.0 as f32 - dr) * a).round() as u32;
    let g = (dg + (color.1 as f32 - dg) * a).round() as u32;
    let b = (db + (color.2 as f32 - db) * a).round() as u32;
    buf[idx] = (r << 16) | (g << 8) | b;
}

pub fn fill_round(
    buf: &mut [u32],
    width: i32,
    height: i32,
    rect: Rect,
    radius: f32,
    color: Rgb,
    opacity: f32,
) {
    if rect.w <= 0 || rect.h <= 0 || opacity <= 0.0 {
        return;
    }
    let x0 = rect.x.max(0);
    let y0 = rect.y.max(0);
    let x1 = rect.right().min(width);
    let y1 = rect.bottom().min(height);
    let (fx, fy, fw, fh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    for y in y0..y1 {
        for x in x0..x1 {
            let d = sdf_round(x as f32 + 0.5, y as f32 + 0.5, fx, fy, fw, fh, radius);
            let cov = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if cov > 0.001 {
                blend_px(buf, (y * width + x) as usize, color, cov);
            }
        }
    }
}

pub fn fill_round_vgrad(
    buf: &mut [u32],
    width: i32,
    height: i32,
    rect: Rect,
    radius: f32,
    top: Rgb,
    bottom: Rgb,
    opacity: f32,
) {
    if rect.w <= 0 || rect.h <= 0 || opacity <= 0.0 {
        return;
    }
    let x0 = rect.x.max(0);
    let y0 = rect.y.max(0);
    let x1 = rect.right().min(width);
    let y1 = rect.bottom().min(height);
    let (fx, fy, fw, fh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    for y in y0..y1 {
        let ty = ((y as f32 + 0.5 - fy) / fh).clamp(0.0, 1.0);
        let color = top.mix(bottom, ty);
        for x in x0..x1 {
            let d = sdf_round(x as f32 + 0.5, y as f32 + 0.5, fx, fy, fw, fh, radius);
            let cov = (0.5 - d).clamp(0.0, 1.0) * opacity;
            if cov > 0.001 {
                blend_px(buf, (y * width + x) as usize, color, cov);
            }
        }
    }
}

pub fn stroke_round(
    buf: &mut [u32],
    width: i32,
    height: i32,
    rect: Rect,
    radius: f32,
    thickness: f32,
    color: Rgb,
    opacity: f32,
) {
    if rect.w <= 0 || rect.h <= 0 || opacity <= 0.0 {
        return;
    }
    let pad = thickness.ceil() as i32 + 1;
    let x0 = (rect.x - pad).max(0);
    let y0 = (rect.y - pad).max(0);
    let x1 = (rect.right() + pad).min(width);
    let y1 = (rect.bottom() + pad).min(height);
    let (fx, fy, fw, fh) = (rect.x as f32, rect.y as f32, rect.w as f32, rect.h as f32);
    let ix = fx + thickness;
    let iy = fy + thickness;
    let iw = fw - thickness * 2.0;
    let ih = fh - thickness * 2.0;
    let ir = (radius - thickness).max(0.0);
    for y in y0..y1 {
        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let py = y as f32 + 0.5;
            let outer = (0.5 - sdf_round(px, py, fx, fy, fw, fh, radius)).clamp(0.0, 1.0);
            let inner = (0.5 - sdf_round(px, py, ix, iy, iw, ih, ir)).clamp(0.0, 1.0);
            let cov = (outer - inner).max(0.0) * opacity;
            if cov > 0.001 {
                blend_px(buf, (y * width + x) as usize, color, cov);
            }
        }
    }
}

pub fn fill_rect(buf: &mut [u32], width: i32, height: i32, rect: Rect, color: Rgb, opacity: f32) {
    let x0 = rect.x.max(0);
    let y0 = rect.y.max(0);
    let x1 = rect.right().min(width);
    let y1 = rect.bottom().min(height);
    for y in y0..y1 {
        for x in x0..x1 {
            blend_px(buf, (y * width + x) as usize, color, opacity);
        }
    }
}

pub fn fill_bg(buf: &mut [u32], color: Rgb) {
    let packed = color.packed();
    for px in buf.iter_mut() {
        *px = packed;
    }
}

// ---------------------------------------------------------------------------
// GDI text helpers

pub const DT_LEFT: u32 = 0;
pub const DT_TOP: u32 = 0;
pub const DT_CENTER: u32 = 1;
pub const DT_RIGHT: u32 = 2;
pub const DT_VCENTER: u32 = 4;
pub const DT_SINGLELINE: u32 = 0x20;
pub const DT_NOPREFIX: u32 = 0x800;
pub const DT_END_ELLIPSIS: u32 = 0x8000;

pub unsafe fn draw_text(
    dc: HDC,
    font: HFONT,
    text: &str,
    color: Rgb,
    rect: Rect,
    flags: u32,
    tracking_px: f32,
) -> i32 {
    if rect.w <= 0 || rect.h <= 0 {
        return 0;
    }
    let mut wide: Vec<u16> = text.encode_utf16().collect();
    let mut r = RECT {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    };
    SelectObject(dc, HGDIOBJ(font.0));
    SetTextColor(dc, color.colorref());
    SetBkMode(dc, TRANSPARENT);
    SetTextCharacterExtra(dc, tracking_px.round() as i32);
    let out = DrawTextW(
        dc,
        &mut wide,
        &mut r,
        DRAW_TEXT_FORMAT(flags | DT_NOPREFIX),
    );
    SetTextCharacterExtra(dc, 0);
    out
}

pub unsafe fn text_width(dc: HDC, font: HFONT, text: &str) -> i32 {
    let wide: Vec<u16> = text.encode_utf16().collect();
    let mut size = SIZE::default();
    SelectObject(dc, HGDIOBJ(font.0));
    SetTextCharacterExtra(dc, 0);
    let _ = GetTextExtentPoint32W(dc, &wide, &mut size);
    size.cx
}

pub unsafe fn draw_glyph(
    dc: HDC,
    font: HFONT,
    code: u32,
    color: Rgb,
    rect: Rect,
) -> i32 {
    let text = char::from_u32(code).map(|c| c.to_string()).unwrap_or_default();
    draw_text(
        dc,
        font,
        &text,
        color,
        rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        0.0,
    )
}

// Icon codepoints (Segoe Fluent Icons / Segoe MDL2 Assets).
pub const ICON_SEARCH: u32 = 0xE721;
pub const ICON_ADD: u32 = 0xE710;
pub const ICON_BACK: u32 = 0xE72B;
pub const ICON_COPY: u32 = 0xE8C8;
pub const ICON_CHECK: u32 = 0xE73E;
pub const ICON_PAGE: u32 = 0xE7C3;

// ---------------------------------------------------------------------------
// Screen painting

struct Canvas<'a> {
    buf: &'a mut [u32],
    w: i32,
    h: i32,
    dc: HDC,
    fonts: &'a Fonts,
    theme: &'a Theme,
}

impl<'a> Canvas<'a> {
    fn keycap(&mut self, rect: Rect, text: &str, text_color: Rgb) {
        fill_round(self.buf, self.w, self.h, rect, 5.5, self.theme.surface, 1.0);
        stroke_round(self.buf, self.w, self.h, rect, 5.5, 1.0, self.theme.border, 1.0);
        unsafe {
            draw_text(
                self.dc,
                self.fonts.small_semi,
                text,
                text_color,
                Rect::new(rect.x, rect.y - 0, rect.w, rect.h),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                0.0,
            );
        }
    }

    /// Draws a keycap-plus-label hint ending at `right`; returns the left edge.
    fn hint_right(
        &mut self,
        caps: &[&str],
        label: &str,
        right: i32,
        cy: i32,
        label_color: Rgb,
    ) -> i32 {
        unsafe {
            let mut caps_w = 0;
            let mut cap_ws = [0i32; 2];
            for (i, cap) in caps.iter().enumerate().take(2) {
                let w = (text_width(self.dc, self.fonts.small_semi, cap) + 12).max(22);
                cap_ws[i] = w;
                caps_w += w;
            }
            let caps_gap = 3 * (caps.len().saturating_sub(1) as i32);
            let label_w = text_width(self.dc, self.fonts.small, label);
            let total = caps_w + caps_gap + 6 + label_w;
            let left = right - total;
            let cy0 = cy - 10;
            let mut cx = left;
            for (i, cap) in caps.iter().enumerate().take(2) {
                let w = cap_ws[i];
                self.keycap(Rect::new(cx, cy0, w, 20), cap, self.theme.text_muted);
                cx += w + 3;
            }
            draw_text(
                self.dc,
                self.fonts.small,
                label,
                label_color,
                Rect::new(left + caps_w + caps_gap + 6, cy0, label_w + 6, 20),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                0.0,
            );
            left
        }
    }

    fn footer(&mut self, left_label: &str, editing: bool) {
        fill_rect(
            self.buf,
            self.w,
            self.h,
            Rect::new(0, FOOTER_Y, self.w, 1),
            self.theme.border,
            0.9,
        );
        let cy = 500;
        unsafe {
            if editing {
                let (status, color, icon) = match left_label {
                    "Saved" => ("Saved", self.theme.success, Some(ICON_CHECK)),
                    "Saving…" => ("Saving…", self.theme.text_muted, None),
                    other => (other, self.theme.error, None),
                };
                let mut x = 18;
                if let Some(code) = icon {
                    draw_glyph(
                        self.dc,
                        self.fonts.icon12,
                        code,
                        color,
                        Rect::new(14, cy - 10, 18, 20),
                    );
                    x = 36;
                }
                draw_text(
                    self.dc,
                    self.fonts.small,
                    status,
                    color,
                    Rect::new(x, cy - 10, 200, 20),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    0.0,
                );
                let mut r = self.h - 16;
                r = self.hint_right(
                    &["Ctrl+Enter"],
                    "Copy & close",
                    r,
                    cy,
                    self.theme.text_muted,
                ) - 18;
                let _ = self.hint_right(&["Esc"], "Back", r, cy, self.theme.text_muted);
            } else {
                draw_text(
                    self.dc,
                    self.fonts.small,
                    left_label,
                    self.theme.text_faint,
                    Rect::new(18, cy - 10, 280, 20),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    0.0,
                );
                let mut r = self.h - 16;
                r = self.hint_right(
                    &["Esc"],
                    "Close",
                    r,
                    cy,
                    self.theme.text_muted,
                ) - 18;
                r = self.hint_right(&["Ctrl N"], "New", r, cy, self.theme.text_muted) - 18;
                r = self.hint_right(&["Enter"], "Open", r, cy, self.theme.text_muted) - 18;
                let _ = self.hint_right(&["↑", "↓"], "Navigate", r, cy, self.theme.text_muted);
            }
        }
    }
}

pub struct SearchScene<'a> {
    pub rows: &'a [RowVisual],
    pub selected: usize,
    pub total_notes: usize,
    pub query: &'a str,
    pub focused: bool,
    pub footer_left: &'a str,
    pub status: &'a str,
}

pub fn paint_search(
    dc: HDC,
    buf: &mut [u32],
    fonts: &Fonts,
    theme: &Theme,
    scene: &SearchScene,
) {
    let w = WINDOW_W;
    let h = WINDOW_H;
    fill_bg(buf, theme.bg);
    let mut canvas = Canvas {
        buf,
        w,
        h,
        dc,
        fonts,
        theme,
    };

    // Search field with a soft accent focus ring.
    if scene.focused {
        stroke_round(
            canvas.buf,
            w,
            h,
            SEARCH_FIELD.expand(1),
            13.0,
            2.0,
            theme.accent,
            0.14,
        );
    }
    fill_round(canvas.buf, w, h, SEARCH_FIELD, 12.0, theme.surface, 1.0);
    stroke_round(
        canvas.buf,
        w,
        h,
        SEARCH_FIELD,
        12.0,
        1.0,
        if scene.focused {
            theme.accent.mix(theme.accent_border, 0.45)
        } else {
            theme.border
        },
        1.0,
    );
    unsafe {
        draw_glyph(
            dc,
            fonts.icon16,
            ICON_SEARCH,
            if scene.focused { theme.text } else { theme.text_muted },
            Rect::new(19, 22, 26, 26),
        );
    }

    // New button.
    fill_round(canvas.buf, w, h, NEW_BUTTON, 11.0, theme.surface, 1.0);
    stroke_round(
        canvas.buf,
        w,
        h,
        NEW_BUTTON,
        11.0,
        1.0,
        theme.border,
        1.0,
    );
    unsafe {
        draw_glyph(
            dc,
            fonts.icon14,
            ICON_ADD,
            theme.text,
            Rect::new(686, 22, 16, 26),
        );
        draw_text(
            dc,
            fonts.body_semi,
            "New",
            theme.text,
            Rect::new(704, 22, 40, 26),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            0.0,
        );
    }

    if scene.rows.is_empty() {
        // Empty state.
        let cx = w / 2;
        let circle = Rect::new(cx - 27, 190, 54, 54);
        fill_round(canvas.buf, w, h, circle, 27.0, theme.panel, 1.0);
        stroke_round(canvas.buf, w, h, circle, 27.0, 1.0, theme.border, 1.0);
        unsafe {
            draw_glyph(
                dc,
                fonts.icon16,
                ICON_PAGE,
                theme.text_muted,
                Rect::new(cx - 15, 203, 30, 28),
            );
            draw_text(
                dc,
                fonts.display,
                "Nothing stashed yet",
                theme.text,
                Rect::new(80, 254, w - 160, 32),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                0.0,
            );
            draw_text(
                dc,
                fonts.small,
                "Press Ctrl+N to write a note, or paste text to start one.",
                theme.text_muted,
                Rect::new(60, 288, w - 120, 24),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                0.0,
            );
        }
    }

    for (index, row) in scene.rows.iter().enumerate() {
        let rect = row_rect(index);
        let sel = smooth(row.selected);
        let hov = smooth(row.hovered);
        if hov > 0.001 {
            fill_round(canvas.buf, w, h, rect, 12.0, theme.surface_hover, hov * 0.75);
        }
        if sel > 0.001 {
            fill_round(canvas.buf, w, h, rect, 12.0, theme.selected, sel);
        }
        if sel > 0.001 {
            stroke_round(
                canvas.buf,
                w,
                h,
                rect,
                12.0,
                1.0,
                theme.accent_border,
                sel * 0.95,
            );
        } else if hov > 0.001 {
            stroke_round(
                canvas.buf,
                w,
                h,
                rect,
                12.0,
                1.0,
                theme.border_strong,
                hov * 0.7,
            );
        }

        unsafe {
            match row.kind {
                RowKind::Entry => {
                    if sel > 0.001 {
                        fill_round(
                            canvas.buf,
                            w,
                            h,
                            Rect::new(rect.x + 3, rect.y + 9, 3, rect.h - 18),
                            1.5,
                            theme.accent,
                            sel,
                        );
                    }
                    let text_x = rect.x + 18;
                    let time_w = 66;
                    let title_w = rect.w - 18 - time_w - 10;
                    draw_text(
                        dc,
                        fonts.body_semi,
                        &row.title,
                        theme.text,
                        Rect::new(text_x, rect.y + 8, title_w, 22),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        0.0,
                    );
                    draw_text(
                        dc,
                        fonts.small,
                        &row.preview,
                        theme.text_muted,
                        Rect::new(text_x, rect.y + 29, title_w, 20),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        0.0,
                    );
                    draw_text(
                        dc,
                        fonts.small,
                        &row.time,
                        theme.text_faint,
                        Rect::new(rect.right() - time_w - 14, rect.y + 10, time_w, 20),
                        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                        0.0,
                    );
                }
                RowKind::Create => {
                    let tile = Rect::new(rect.x + 11, rect.y + 12, 34, 34);
                    fill_round(canvas.buf, w, h, tile, 10.0, theme.accent_soft, 1.0);
                    stroke_round(
                        canvas.buf,
                        w,
                        h,
                        tile,
                        10.0,
                        1.0,
                        theme.accent_border,
                        1.0,
                    );
                    draw_glyph(
                        dc,
                        fonts.icon14,
                        ICON_ADD,
                        theme.accent,
                        Rect::new(tile.x, tile.y, tile.w, tile.h),
                    );
                    let text_x = rect.x + 56;
                    let cap = Rect::new(rect.right() - 62, rect.y + 19, 48, 20);
                    let title_w = cap.x - text_x - 10;
                    draw_text(
                        dc,
                        fonts.body_semi,
                        &row.title,
                        theme.text,
                        Rect::new(text_x, rect.y + 8, title_w, 22),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        0.0,
                    );
                    draw_text(
                        dc,
                        fonts.small,
                        &row.preview,
                        theme.text_muted,
                        Rect::new(text_x, rect.y + 29, title_w, 20),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        0.0,
                    );
                    canvas.keycap(cap, "Enter", theme.text_muted);
                }
            }
        }
    }

    canvas.footer(scene.footer_left, false);
}

pub struct EditorScene<'a> {
    pub title: &'a str,
    pub title_empty: bool,
    pub is_new: bool,
    pub save_status: &'a str,
    pub focused: bool,
}

pub fn paint_editor(dc: HDC, buf: &mut [u32], fonts: &Fonts, theme: &Theme, scene: &EditorScene) {
    let w = WINDOW_W;
    let h = WINDOW_H;
    fill_bg(buf, theme.bg);
    let mut canvas = Canvas {
        buf,
        w,
        h,
        dc,
        fonts,
        theme,
    };

    // Header separator.
    fill_rect(
        canvas.buf,
        w,
        h,
        Rect::new(0, 68, w, 1),
        theme.border,
        0.9,
    );

    // Back button.
    fill_round(canvas.buf, w, h, BACK_BUTTON, 10.0, theme.surface, 1.0);
    stroke_round(
        canvas.buf,
        w,
        h,
        BACK_BUTTON,
        10.0,
        1.0,
        theme.border,
        1.0,
    );
    unsafe {
        draw_glyph(
            dc,
            fonts.icon14,
            ICON_BACK,
            theme.text_muted,
            Rect::new(22, 20, 16, 24),
        );
        draw_text(
            dc,
            fonts.body,
            "Back",
            theme.text_muted,
            Rect::new(40, 20, 42, 24),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            0.0,
        );
    }

    // Eyebrow + derived title.
    unsafe {
        draw_text(
            dc,
            fonts.eyebrow,
            if scene.is_new { "NEW NOTE" } else { "EDITING" },
            theme.accent,
            Rect::new(104, 14, 220, 16),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            1.0,
        );
        draw_text(
            dc,
            fonts.title,
            if scene.title_empty {
                "Untitled note"
            } else {
                scene.title
            },
            if scene.title_empty {
                theme.text_faint
            } else {
                theme.text
            },
            Rect::new(104, 32, COPY_BUTTON.x - 104 - 14, 24),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            0.0,
        );
    }

    // Primary action button.
    fill_round_vgrad(
        canvas.buf,
        w,
        h,
        COPY_BUTTON,
        10.0,
        theme.accent_top,
        theme.accent_bottom,
        1.0,
    );
    stroke_round(
        canvas.buf,
        w,
        h,
        COPY_BUTTON.inset(0),
        10.0,
        1.0,
        theme.accent_top.lighten(0.18),
        0.55,
    );
    unsafe {
        let label = "Copy & close";
        let text_w = text_width(dc, fonts.button, label);
        let total = 14 + 6 + text_w;
        let start = COPY_BUTTON.x + (COPY_BUTTON.w - total) / 2;
        draw_glyph(
            dc,
            fonts.icon14,
            ICON_COPY,
            theme.on_accent,
            Rect::new(start - 1, 20, 16, 24),
        );
        draw_text(
            dc,
            fonts.button,
            label,
            theme.on_accent,
            Rect::new(start + 20, 20, text_w + 4, 24),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            0.0,
        );
    }

    // Editor card.
    if scene.focused {
        stroke_round(
            canvas.buf,
            w,
            h,
            EDITOR_CARD.expand(1),
            13.0,
            2.0,
            theme.accent,
            0.13,
        );
    }
    fill_round(
        canvas.buf,
        w,
        h,
        EDITOR_CARD,
        12.0,
        theme.editor_bg(),
        1.0,
    );
    stroke_round(
        canvas.buf,
        w,
        h,
        EDITOR_CARD,
        12.0,
        1.0,
        if scene.focused {
            theme.accent.mix(theme.accent_border, 0.35)
        } else {
            theme.border
        },
        1.0,
    );

    canvas.footer(scene.save_status, true);
}

/// Draws the placeholder inside an empty native EDIT's client area.
pub unsafe fn draw_edit_placeholder(
    dc: HDC,
    fonts: &Fonts,
    theme: &Theme,
    editing: bool,
    client_w: i32,
    client_h: i32,
) {
    if editing {
        let rect = Rect::new(
            EDITOR_TEXT_PAD_X,
            EDITOR_TEXT_PAD_Y,
            (client_w - EDITOR_TEXT_PAD_X * 2).max(10),
            24,
        );
        draw_text(
            dc,
            fonts.mono,
            "Start writing…",
            theme.text_faint,
            rect,
            DT_LEFT | DT_TOP | DT_SINGLELINE,
            0.0,
        );
    } else {
        draw_text(
            dc,
            fonts.search,
            "Search notes…",
            theme.text_faint,
            Rect::new(0, 0, (client_w - 6).max(10), client_h),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            0.0,
        );
    }
}

// Silence unused warnings for helper functions kept for the pixel pipeline.
#[allow(dead_code)]
fn _keep(_: *mut c_void, _: FONT_OUTPUT_PRECISION, _: FONT_QUALITY) {
    let _ = size_of::<c_void>();
    let _ = (VARIABLE_PITCH, TRANSPARENT);
}
