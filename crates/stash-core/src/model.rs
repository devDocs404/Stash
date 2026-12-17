/// A saved stash entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub title: String,
    pub content: String,
    pub pinned: bool,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Which tier of the deterministic ranking produced a search hit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchTier {
    ExactTitle,
    TitlePrefix,
    TitleSubstring,
    Content,
    /// Used only when the query is empty (recent/pinned list).
    Recent,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub entry: Entry,
    pub snippet: String,
    pub tier: MatchTier,
    /// Byte ranges in `entry.title` that match the query, for UI highlighting.
    pub title_highlights: Vec<(usize, usize)>,
    /// Byte ranges in `snippet` that match the query, for UI highlighting.
    pub snippet_highlights: Vec<(usize, usize)>,
}

/// Unsaved editor contents used for crash recovery.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub entry_id: Option<i64>,
    pub title: String,
    pub content: String,
    pub updated_at: i64,
}
