//! Native GDI views for the palette and the editor.

use std::borrow::Cow;

pub mod canvas;
pub mod theme;
pub mod views;

pub use theme::{detect_theme, Fonts, Theme};
pub use views::{draw_edit_placeholder, paint_editor, paint_search};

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
    pub const fn right(self) -> i32 {
        self.x + self.w
    }
    pub const fn bottom(self) -> i32 {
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
pub const VISIBLE_ROWS: usize = 6;
/// When a query has no matches, the Create row sits below a centered hint.
pub const NO_MATCH_ROWS_TOP: i32 = 186;

pub const BACK_BUTTON: Rect = Rect::new(8, 14, 72, 36);
pub const COPY_BUTTON: Rect = Rect::new(612, 14, 136, 36);
pub const EDITOR_CARD: Rect = Rect::new(12, 78, 736, 386);

pub fn row_rect_at(index: usize, top: i32) -> Rect {
    Rect::new(ROW_X, top + index as i32 * (ROW_H + ROW_GAP), ROW_W, ROW_H)
}

/// Editor child-window rectangle (inset so the rounded card border stays visible).
pub const fn editor_child_rect() -> Rect {
    EDITOR_CARD.inset(8)
}

/// Padding inside the multiline EDIT control, in its client coordinates.
pub const EDITOR_TEXT_PAD_X: i32 = 18;
pub const EDITOR_TEXT_PAD_Y: i32 = 16;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowKind {
    Entry,
    Create,
}

pub struct RowVisual<'a> {
    pub kind: RowKind,
    pub title: Cow<'a, str>,
    pub preview: Cow<'a, str>,
    pub title_highlights: Cow<'a, [(usize, usize)]>,
    pub preview_highlights: Cow<'a, [(usize, usize)]>,
    pub time: Cow<'a, str>,
    pub selected: f32,
    pub hovered: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmptyState {
    None,
    NoNotes,
    NoMatches,
}

pub enum SaveStatus {
    Idle,
    Saving,
    Saved,
    Error(String),
}

pub struct SearchScene<'a> {
    pub rows: &'a [Option<RowVisual<'a>>],
    pub query: &'a str,
    pub focused: bool,
    pub new_hover: f32,
    pub footer_left: &'a str,
    pub empty: EmptyState,
    pub rows_top: i32,
    pub scroll_top: usize,
    pub total_rows: usize,
    pub visible_rows: usize,
}

pub struct EditorScene<'a> {
    pub title: &'a str,
    pub title_empty: bool,
    pub is_new: bool,
    pub status: SaveStatus,
    pub focused: bool,
    pub back_hover: f32,
    pub copy_hover: f32,
}
