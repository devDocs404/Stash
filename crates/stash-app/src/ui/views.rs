use windows::Win32::Graphics::Gdi::HDC;

use super::canvas::{
    draw_glyph, draw_text, draw_text_highlighted, fill_bg, fill_rect, fill_round, stroke_round,
    text_width, DT_CENTER, DT_END_ELLIPSIS, DT_LEFT, DT_RIGHT, DT_SINGLELINE, DT_TOP, DT_VCENTER,
    ICON_ADD, ICON_BACK, ICON_CHECK, ICON_COPY, ICON_PAGE, ICON_SEARCH,
};
use super::theme::{Fonts, Rgb, Theme};
use super::{
    row_rect_at, EditorScene, EmptyState, RowKind, SaveStatus, SearchScene, BACK_BUTTON,
    COPY_BUTTON, EDITOR_CARD, EDITOR_TEXT_PAD_X, EDITOR_TEXT_PAD_Y, FOOTER_Y, NEW_BUTTON, ROW_TOP,
    SEARCH_FIELD, WINDOW_H, WINDOW_W,
};

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

struct Canvas<'a> {
    buf: &'a mut [u32],
    w: i32,
    h: i32,
    dc: HDC,
    fonts: &'a Fonts,
    theme: &'a Theme,
}

impl<'a> Canvas<'a> {
    fn keycap(&mut self, rect: super::Rect, text: &str, text_color: Rgb) {
        fill_round(
            self.buf,
            self.w,
            self.h,
            rect,
            5.0,
            self.theme.surface,
            0.72,
        );
        stroke_round(
            self.buf,
            self.w,
            self.h,
            rect,
            5.0,
            1.0,
            self.theme.divider,
            0.95,
        );
        unsafe {
            draw_text(
                self.dc,
                self.fonts.small_semi,
                text,
                text_color,
                rect,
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
                let w = (text_width(self.dc, self.fonts.small_semi, cap) + 10).max(20);
                cap_ws[i] = w;
                caps_w += w;
            }
            let caps_gap = 3 * (caps.len().saturating_sub(1) as i32);
            let label_w = text_width(self.dc, self.fonts.small, label);
            let total = caps_w + caps_gap + 6 + label_w;
            let left = right - total;
            let cy0 = cy - 9;
            let mut cx = left;
            for (i, cap) in caps.iter().enumerate().take(2) {
                let w = cap_ws[i];
                self.keycap(super::Rect::new(cx, cy0, w, 18), cap, self.theme.text_muted);
                cx += w + 3;
            }
            draw_text(
                self.dc,
                self.fonts.small,
                label,
                label_color,
                super::Rect::new(left + caps_w + caps_gap + 6, cy0, label_w + 6, 18),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                0.0,
            );
            left
        }
    }

    fn footer_search(&mut self, left_label: &str) {
        fill_rect(
            self.buf,
            self.w,
            self.h,
            super::Rect::new(0, FOOTER_Y, self.w, 1),
            self.theme.divider,
            0.85,
        );
        let cy = 500;
        unsafe {
            draw_text(
                self.dc,
                self.fonts.small,
                left_label,
                self.theme.text_faint,
                super::Rect::new(20, cy - 10, 280, 20),
                DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                0.0,
            );
        }
        let mut r = self.w - 20;
        r = self.hint_right(&["Esc"], "Close", r, cy, self.theme.text_faint) - 16;
        r = self.hint_right(&["Enter"], "Open", r, cy, self.theme.text_faint) - 16;
        let _ = self.hint_right(&["↑", "↓"], "Navigate", r, cy, self.theme.text_faint);
    }

    fn footer_editor(&mut self, status: &SaveStatus) {
        fill_rect(
            self.buf,
            self.w,
            self.h,
            super::Rect::new(0, FOOTER_Y, self.w, 1),
            self.theme.divider,
            0.85,
        );
        let cy = 500;
        unsafe {
            match status {
                SaveStatus::Idle => {
                    draw_text(
                        self.dc,
                        self.fonts.small,
                        "Auto-titled from the first line",
                        self.theme.text_faint,
                        super::Rect::new(20, cy - 10, 320, 20),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        0.0,
                    );
                }
                SaveStatus::Saving => {
                    fill_round(
                        self.buf,
                        self.w,
                        self.h,
                        super::Rect::new(19, cy - 3, 6, 6),
                        3.0,
                        self.theme.accent,
                        1.0,
                    );
                    draw_text(
                        self.dc,
                        self.fonts.small,
                        "Saving…",
                        self.theme.text_muted,
                        super::Rect::new(32, cy - 10, 200, 20),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        0.0,
                    );
                }
                SaveStatus::Saved => {
                    draw_glyph(
                        self.dc,
                        self.fonts.icon12,
                        ICON_CHECK,
                        self.theme.success,
                        super::Rect::new(16, cy - 10, 18, 20),
                    );
                    draw_text(
                        self.dc,
                        self.fonts.small,
                        "Saved",
                        self.theme.success,
                        super::Rect::new(38, cy - 10, 200, 20),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                        0.0,
                    );
                }
                SaveStatus::Error(message) => {
                    fill_round(
                        self.buf,
                        self.w,
                        self.h,
                        super::Rect::new(19, cy - 3, 6, 6),
                        3.0,
                        self.theme.error,
                        1.0,
                    );
                    draw_text(
                        self.dc,
                        self.fonts.small,
                        message,
                        self.theme.error,
                        super::Rect::new(32, cy - 10, 420, 20),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        0.0,
                    );
                }
            }
        }
        let mut r = self.w - 20;
        r = self.hint_right(
            &["Ctrl+Enter"],
            "Copy & close",
            r,
            cy,
            self.theme.text_faint,
        ) - 16;
        let _ = self.hint_right(&["Esc"], "Back", r, cy, self.theme.text_faint);
    }
}

pub fn paint_search(dc: HDC, buf: &mut [u32], fonts: &Fonts, theme: &Theme, scene: &SearchScene) {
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

    // Search field: a soft halo outside, one crisp accent border inside.
    if scene.focused {
        stroke_round(
            canvas.buf,
            w,
            h,
            SEARCH_FIELD.expand(2),
            14.0,
            3.0,
            theme.accent,
            0.10,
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
            theme.accent.mix(theme.accent_border, 0.35)
        } else {
            theme.border
        },
        if scene.focused { 0.85 } else { 1.0 },
    );
    unsafe {
        draw_glyph(
            dc,
            fonts.icon16,
            ICON_SEARCH,
            if scene.focused {
                theme.text
            } else {
                theme.text_muted
            },
            super::Rect::new(19, 22, 26, 26),
        );
    }

    // New button.
    let new_h = smooth(scene.new_hover);
    fill_round(
        canvas.buf,
        w,
        h,
        NEW_BUTTON,
        11.0,
        theme.surface.mix(theme.surface_hover, new_h),
        1.0,
    );
    stroke_round(
        canvas.buf,
        w,
        h,
        NEW_BUTTON,
        11.0,
        1.0,
        theme.border.mix(theme.border_strong, new_h),
        1.0,
    );
    unsafe {
        draw_glyph(
            dc,
            fonts.icon14,
            ICON_ADD,
            theme.text_muted.mix(theme.text, new_h),
            super::Rect::new(686, 22, 16, 26),
        );
        draw_text(
            dc,
            fonts.body_semi,
            "New",
            theme.text,
            super::Rect::new(704, 22, 40, 26),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            0.0,
        );
    }

    match scene.empty {
        EmptyState::NoNotes => {
            let cx = w / 2;
            let circle = super::Rect::new(cx - 28, 188, 56, 56);
            fill_round(canvas.buf, w, h, circle, 28.0, theme.panel, 1.0);
            stroke_round(canvas.buf, w, h, circle, 28.0, 1.0, theme.border, 0.9);
            unsafe {
                draw_glyph(
                    dc,
                    fonts.icon16,
                    ICON_PAGE,
                    theme.text_muted,
                    super::Rect::new(cx - 16, 202, 32, 28),
                );
                draw_text(
                    dc,
                    fonts.display,
                    "Nothing stashed yet",
                    theme.text,
                    super::Rect::new(80, 254, w - 160, 32),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    0.0,
                );
                draw_text(
                    dc,
                    fonts.body,
                    "Press Ctrl+N to write a note, or paste text to start one.",
                    theme.text_muted,
                    super::Rect::new(60, 292, w - 120, 24),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    0.0,
                );
            }
        }
        EmptyState::NoMatches => {
            let heading = format!("No matches for “{}”", scene.query.trim());
            unsafe {
                draw_text(
                    dc,
                    fonts.title,
                    &heading,
                    theme.text,
                    super::Rect::new(60, 100, w - 120, 28),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                    0.0,
                );
                draw_text(
                    dc,
                    fonts.body,
                    "Press Enter to keep it as a new note.",
                    theme.text_muted,
                    super::Rect::new(60, 132, w - 120, 22),
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                    0.0,
                );
            }
        }
        EmptyState::None => {}
    }

    for (index, row) in scene.rows.iter().enumerate() {
        let Some(row) = row else {
            continue;
        };
        let rect = row_rect_at(index, scene.rows_top);
        let sel = smooth(row.selected);
        let hov = smooth(row.hovered);
        if hov > 0.001 {
            fill_round(canvas.buf, w, h, rect, 12.0, theme.surface_hover, hov * 0.8);
        }
        if sel > 0.001 {
            fill_round(canvas.buf, w, h, rect, 12.0, theme.selected, sel);
            if hov > 0.001 {
                fill_round(
                    canvas.buf,
                    w,
                    h,
                    rect,
                    12.0,
                    theme.surface_hover,
                    sel * hov * 0.22,
                );
            }
        }

        unsafe {
            match row.kind {
                RowKind::Entry => {
                    if sel > 0.001 {
                        fill_round(
                            canvas.buf,
                            w,
                            h,
                            super::Rect::new(rect.x + 4, rect.y + 12, 3, rect.h - 24),
                            1.5,
                            theme.accent,
                            sel,
                        );
                    }
                    let text_x = rect.x + 20;
                    let time_w = 72;
                    let title_w = rect.w - 20 - time_w - 12;
                    draw_text_highlighted(
                        dc,
                        fonts.body_semi,
                        &row.title,
                        theme.text,
                        theme.accent,
                        super::Rect::new(text_x, rect.y + 8, title_w, 22),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        0.0,
                        &row.title_highlights,
                    );
                    draw_text_highlighted(
                        dc,
                        fonts.small,
                        &row.preview,
                        theme.text_muted,
                        theme.accent,
                        super::Rect::new(text_x, rect.y + 29, title_w, 20),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        0.0,
                        &row.preview_highlights,
                    );
                    draw_text(
                        dc,
                        fonts.small,
                        &row.time,
                        theme.text_faint,
                        super::Rect::new(rect.right() - time_w - 16, rect.y + 10, time_w, 20),
                        DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                        0.0,
                    );
                }
                RowKind::Create => {
                    let tile = super::Rect::new(rect.x + 14, rect.y + 13, 32, 32);
                    fill_round(canvas.buf, w, h, tile, 9.0, theme.accent_soft, 1.0);
                    draw_glyph(
                        dc,
                        fonts.icon14,
                        ICON_ADD,
                        theme.accent,
                        super::Rect::new(tile.x, tile.y, tile.w, tile.h),
                    );
                    let text_x = rect.x + 58;
                    let cap = super::Rect::new(rect.right() - 60, rect.y + 20, 46, 18);
                    let title_w = cap.x - text_x - 10;
                    draw_text(
                        dc,
                        fonts.body_semi,
                        &row.title,
                        theme.text,
                        super::Rect::new(text_x, rect.y + 8, title_w, 22),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        0.0,
                    );
                    draw_text(
                        dc,
                        fonts.small,
                        &row.preview,
                        theme.text_muted,
                        super::Rect::new(text_x, rect.y + 29, title_w, 20),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                        0.0,
                    );
                    canvas.keycap(cap, "Enter", theme.text_muted);
                }
            }
        }
    }

    // Slim scroll indicator when the list overflows the six visible rows.
    if scene.visible_rows > 0 && scene.total_rows > scene.visible_rows {
        let track_y = ROW_TOP;
        let track_h = 378;
        let max_scroll = (scene.total_rows - scene.visible_rows) as i32;
        let thumb_h = ((track_h * scene.visible_rows as i32) / scene.total_rows as i32).max(28);
        let thumb_y = track_y
            + ((track_h - thumb_h) * scene.scroll_top.min(max_scroll as usize) as i32)
                / max_scroll.max(1);
        fill_round(
            canvas.buf,
            w,
            h,
            super::Rect::new(752, track_y, 3, track_h),
            1.5,
            theme.border,
            0.45,
        );
        fill_round(
            canvas.buf,
            w,
            h,
            super::Rect::new(752, thumb_y, 3, thumb_h),
            1.5,
            theme.border_strong,
            0.9,
        );
    }

    canvas.footer_search(scene.footer_left);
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
        super::Rect::new(0, 68, w, 1),
        theme.divider,
        0.85,
    );

    // Ghost back button.
    let back_h = smooth(scene.back_hover);
    if back_h > 0.001 {
        fill_round(
            canvas.buf,
            w,
            h,
            BACK_BUTTON,
            10.0,
            theme.surface_hover,
            back_h * 0.9,
        );
    }
    unsafe {
        draw_glyph(
            dc,
            fonts.icon14,
            ICON_BACK,
            theme.text_muted.mix(theme.text, back_h),
            super::Rect::new(18, 20, 16, 24),
        );
        draw_text(
            dc,
            fonts.body,
            "Back",
            theme.text_muted.mix(theme.text, back_h),
            super::Rect::new(36, 20, 40, 24),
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
            theme.text_faint,
            super::Rect::new(96, 13, 220, 14),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            0.9,
        );
        draw_text(
            dc,
            fonts.title,
            if scene.title_empty {
                "Untitled"
            } else {
                scene.title
            },
            if scene.title_empty {
                theme.text_faint
            } else {
                theme.text
            },
            super::Rect::new(96, 28, COPY_BUTTON.x - 96 - 16, 24),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            0.0,
        );
    }

    // Primary action button: solid accent, no gloss.
    let copy_h = smooth(scene.copy_hover);
    fill_round(
        canvas.buf,
        w,
        h,
        COPY_BUTTON,
        10.0,
        theme.accent.mix(theme.accent_hover, copy_h),
        1.0,
    );
    stroke_round(
        canvas.buf,
        w,
        h,
        COPY_BUTTON,
        10.0,
        1.0,
        theme.accent_top,
        0.35,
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
            super::Rect::new(start - 1, 20, 16, 24),
        );
        draw_text(
            dc,
            fonts.button,
            label,
            theme.on_accent,
            super::Rect::new(start + 20, 20, text_w + 4, 24),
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
            EDITOR_CARD.expand(2),
            14.0,
            3.0,
            theme.accent,
            0.08,
        );
    }
    fill_round(canvas.buf, w, h, EDITOR_CARD, 12.0, theme.edit_bg(), 1.0);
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
        if scene.focused { 0.85 } else { 1.0 },
    );

    canvas.footer_editor(&scene.status);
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
        let width = (client_w - EDITOR_TEXT_PAD_X * 2).max(10);
        draw_text(
            dc,
            fonts.editor,
            "Start typing or paste anything…",
            theme.text_faint,
            super::Rect::new(EDITOR_TEXT_PAD_X, EDITOR_TEXT_PAD_Y, width, 20),
            DT_LEFT | DT_TOP | DT_SINGLELINE,
            0.0,
        );
        draw_text(
            dc,
            fonts.editor,
            "It saves automatically.",
            theme.text_faint,
            super::Rect::new(EDITOR_TEXT_PAD_X, EDITOR_TEXT_PAD_Y + 20, width, 20),
            DT_LEFT | DT_TOP | DT_SINGLELINE,
            0.0,
        );
    } else {
        draw_text(
            dc,
            fonts.search,
            "Search notes…",
            theme.text_faint,
            super::Rect::new(0, 0, (client_w - 6).max(10), client_h),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
            0.0,
        );
    }
}
