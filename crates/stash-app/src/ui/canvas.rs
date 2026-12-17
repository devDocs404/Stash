//! Pixel-precise, CPU-antialiased primitives into a 32-bit DIB, with GDI
//! ClearType text on top. No GPU, no extra graphics library.

use windows::Win32::Foundation::{RECT, SIZE};
use windows::Win32::Graphics::Gdi::{
    DrawTextW, GetTextExtentPoint32W, SelectObject, SetBkMode, SetTextCharacterExtra, SetTextColor,
    DRAW_TEXT_FORMAT, HDC, HFONT, HGDIOBJ, TRANSPARENT,
};

use super::theme::Rgb;
use super::Rect;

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

#[allow(clippy::too_many_arguments)]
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

#[allow(clippy::too_many_arguments)]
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

/// UTF-16 strings up to this length are encoded on the stack, avoiding a heap
/// allocation for every text draw and measurement.
const WIDE_STACK: usize = 256;

fn encode_wide_mut<'a>(
    text: &str,
    stack: &'a mut [u16; WIDE_STACK],
    heap: &'a mut Vec<u16>,
) -> &'a mut [u16] {
    let mut len = 0usize;
    for unit in text.encode_utf16() {
        if len < WIDE_STACK {
            stack[len] = unit;
            len += 1;
        } else {
            *heap = text.encode_utf16().collect();
            return heap.as_mut_slice();
        }
    }
    &mut stack[..len]
}

unsafe fn draw_wide(
    dc: HDC,
    font: HFONT,
    wide: &mut [u16],
    color: Rgb,
    rect: Rect,
    flags: u32,
    tracking_px: f32,
) -> i32 {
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
    let out = DrawTextW(dc, wide, &mut r, DRAW_TEXT_FORMAT(flags | DT_NOPREFIX));
    SetTextCharacterExtra(dc, 0);
    out
}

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
    let mut stack = [0u16; WIDE_STACK];
    let mut heap: Vec<u16> = Vec::new();
    let wide = encode_wide_mut(text, &mut stack, &mut heap);
    draw_wide(dc, font, wide, color, rect, flags, tracking_px)
}

pub unsafe fn text_width(dc: HDC, font: HFONT, text: &str) -> i32 {
    let mut stack = [0u16; WIDE_STACK];
    let mut heap: Vec<u16> = Vec::new();
    let wide = encode_wide_mut(text, &mut stack, &mut heap);
    let mut size = SIZE::default();
    SelectObject(dc, HGDIOBJ(font.0));
    SetTextCharacterExtra(dc, 0);
    let _ = GetTextExtentPoint32W(dc, &*wide, &mut size);
    size.cx
}

unsafe fn measure_text(dc: HDC, font: HFONT, text: &str, tracking_px: f32) -> i32 {
    let mut stack = [0u16; WIDE_STACK];
    let mut heap: Vec<u16> = Vec::new();
    let wide = encode_wide_mut(text, &mut stack, &mut heap);
    let mut size = SIZE::default();
    SelectObject(dc, HGDIOBJ(font.0));
    SetTextCharacterExtra(dc, tracking_px.round() as i32);
    let _ = GetTextExtentPoint32W(dc, &*wide, &mut size);
    SetTextCharacterExtra(dc, 0);
    size.cx
}

/// Returns `(kept_bytes, truncated)` for `text` fitted to `max_width`. When
/// truncated, the caller appends an ellipsis after `text[..kept_bytes]`.
unsafe fn fit_text_with_ellipsis(
    dc: HDC,
    font: HFONT,
    text: &str,
    max_width: i32,
    tracking_px: f32,
) -> (usize, bool) {
    if measure_text(dc, font, text, tracking_px) <= max_width {
        return (text.len(), false);
    }
    let ellipsis_width = measure_text(dc, font, "…", tracking_px);
    let char_count = text.chars().count();
    let mut lo = 0usize;
    let mut hi = char_count;
    let mut best = 0usize;
    while lo < hi {
        let mid = (lo + hi).div_ceil(2);
        let end = text
            .char_indices()
            .nth(mid)
            .map(|(index, _)| index)
            .unwrap_or(text.len());
        let width = measure_text(dc, font, &text[..end], tracking_px) + ellipsis_width;
        if width <= max_width {
            best = mid;
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let end = text
        .char_indices()
        .nth(best)
        .map(|(index, _)| index)
        .unwrap_or(text.len());
    (end, true)
}

/// Draws single-line text with the given byte ranges in `highlight_color`.
/// Text that does not fit is truncated with an ellipsis before runs are drawn.
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_text_highlighted(
    dc: HDC,
    font: HFONT,
    text: &str,
    base_color: Rgb,
    highlight_color: Rgb,
    rect: Rect,
    flags: u32,
    tracking_px: f32,
    ranges: &[(usize, usize)],
) -> i32 {
    if rect.w <= 0 || rect.h <= 0 {
        return 0;
    }
    if ranges.is_empty() {
        return draw_text(dc, font, text, base_color, rect, flags, tracking_px);
    }

    let (kept_bytes, truncated) = fit_text_with_ellipsis(dc, font, text, rect.w, tracking_px);
    let draw_flags = (flags & !DT_END_ELLIPSIS) | DT_SINGLELINE;
    let mut x = rect.x;
    let mut cursor = 0usize;
    let draw_run = |run: &str, color: Rgb, x: &mut i32| {
        if run.is_empty() {
            return;
        }
        let width = measure_text(dc, font, run, tracking_px);
        let run_rect = Rect::new(*x, rect.y, (rect.right() - *x).max(1), rect.h);
        unsafe {
            draw_text(dc, font, run, color, run_rect, draw_flags, tracking_px);
        }
        *x += width;
    };

    // Ranges are sorted and non-overlapping; clip them to the kept prefix.
    for &(start, end) in ranges {
        let start = start.min(kept_bytes);
        let end = end.min(kept_bytes);
        if end <= start || start < cursor {
            continue;
        }
        if start > cursor {
            draw_run(&text[cursor..start], base_color, &mut x);
        }
        draw_run(&text[start..end], highlight_color, &mut x);
        cursor = end;
    }
    if cursor < kept_bytes {
        draw_run(&text[cursor..kept_bytes], base_color, &mut x);
    }
    if truncated {
        draw_run("…", base_color, &mut x);
    }
    0
}

pub unsafe fn draw_glyph(dc: HDC, font: HFONT, code: u32, color: Rgb, rect: Rect) -> i32 {
    if rect.w <= 0 || rect.h <= 0 {
        return 0;
    }
    let Some(ch) = char::from_u32(code) else {
        return 0;
    };
    let mut buf = [0u16; 2];
    let wide = ch.encode_utf16(&mut buf);
    draw_wide(
        dc,
        font,
        wide,
        color,
        rect,
        DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        0.0,
    )
}

// Icon codepoints (Segoe Fluent Icons / Segoe MDL2 Assets).
pub const ICON_SEARCH: u32 = 0xE721;
pub const ICON_ADD: u32 = 0xE710;
pub const ICON_BACK: u32 = 0xE76B;
pub const ICON_COPY: u32 = 0xE8C8;
pub const ICON_CHECK: u32 = 0xE73E;
pub const ICON_PAGE: u32 = 0xE7C3;
