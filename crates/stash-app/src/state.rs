//! Pure, UI-independent state for the two palette modes (Search and Editor).
//!
//! Keeping timers and persistence rules here makes them easy to test without a
//! window: autosave debounce, draft throttle, flush-on-leave and search ranking.

use std::time::{Duration, Instant};

use stash_core::title::derive_title;
use stash_core::{Entry, MatchTier, SearchHit, Store};

pub const SEARCH_DEBOUNCE: Duration = Duration::from_millis(60);
pub const SEARCH_LIMIT: usize = 60;

pub const AUTOSAVE_DEBOUNCE: Duration = Duration::from_millis(400);
pub const DRAFT_THROTTLE: Duration = Duration::from_millis(200);
/// How long the subtle "Saved" confirmation stays visible.
pub const SAVED_BADGE: Duration = Duration::from_millis(1800);

/// Replace Windows line endings and stray carriage returns with `\n`.
pub fn normalize_newlines(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\r' => {
                if chars.peek() == Some(&'\n') {
                    chars.next();
                }
                out.push('\n');
            }
            other => out.push(other),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SearchRow {
    Entry(i64),
    Create,
}

#[derive(Debug)]
pub struct SearchState {
    pub query: String,
    pub results: Vec<SearchHit>,
    pub selected: usize,
    /// Request keyboard focus for the search field on the next UI pass.
    pub focus_search: bool,
    /// Set while the query changed but the debounced search has not run yet.
    dirty_since: Option<Instant>,
    /// Ask the results list to scroll the selected row into view.
    pub scroll_to_selected: bool,
}

impl SearchState {
    /// Empty query showing recent entries (pinned first, then most recent).
    pub fn fresh(store: &Store) -> Self {
        let mut state = Self {
            query: String::new(),
            results: Vec::new(),
            selected: 0,
            focus_search: true,
            dirty_since: None,
            scroll_to_selected: false,
        };
        state.refresh(store);
        state.scroll_to_selected = false;
        state
    }

    /// Reset the palette to the empty-query recent view when hiding.
    /// Reuses an already-clean recent list instead of re-querying the database
    /// and reallocating results on every show/hide cycle.
    pub fn reset_for_hide(&mut self, store: &Store) {
        let can_reuse = self.query.is_empty()
            && self.dirty_since.is_none()
            && self.results.iter().all(|hit| hit.tier == MatchTier::Recent);
        if !can_reuse {
            *self = Self::fresh(store);
            return;
        }
        self.selected = 0;
        self.focus_search = true;
        self.scroll_to_selected = false;
    }

    pub fn refresh(&mut self, store: &Store) {
        match store.search(&self.query, SEARCH_LIMIT) {
            Ok(hits) => self.results = hits,
            Err(err) => {
                log::error!("search failed: {err}");
                self.results.clear();
            }
        }
        self.dirty_since = None;
        let rows = self.row_count();
        if rows == 0 {
            self.selected = 0;
        } else if self.selected >= rows {
            self.selected = rows - 1;
        }
        self.scroll_to_selected = true;
    }

    /// The Create row is offered whenever there is something to create from.
    pub fn has_create_row(&self) -> bool {
        !self.query.trim().is_empty()
    }

    pub fn row_count(&self) -> usize {
        self.results.len() + usize::from(self.has_create_row())
    }

    pub fn selected_row(&self) -> Option<SearchRow> {
        if let Some(hit) = self.results.get(self.selected) {
            Some(SearchRow::Entry(hit.entry.id))
        } else if self.has_create_row() && self.selected == self.results.len() {
            Some(SearchRow::Create)
        } else {
            None
        }
    }

    pub fn on_query_changed(&mut self, now: Instant) {
        self.selected = 0;
        self.dirty_since = Some(now);
        self.scroll_to_selected = true;
    }

    /// Run the debounced search once its 60 ms window has elapsed.
    /// Returns `true` if the results were refreshed.
    pub fn tick(&mut self, store: &Store, now: Instant) -> bool {
        let Some(since) = self.dirty_since else {
            return false;
        };
        // An empty query simply returns to the recent list; no need to wait.
        if !self.has_create_row() || now.saturating_duration_since(since) >= SEARCH_DEBOUNCE {
            self.refresh(store);
            true
        } else {
            false
        }
    }

    /// Make sure results match the current query before acting on them.
    pub fn ensure_fresh(&mut self, store: &Store) {
        if self.dirty_since.is_some() {
            self.refresh(store);
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        let rows = self.row_count();
        if rows == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected as isize;
        let next = (current + delta).rem_euclid(rows as isize);
        self.selected = next as usize;
        self.scroll_to_selected = true;
    }

    pub fn next_deadline(&self) -> Option<Instant> {
        self.dirty_since.map(|since| since + SEARCH_DEBOUNCE)
    }
}

// ---------------------------------------------------------------------------
// Editor
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditorStatus {
    /// Nothing to show (clean note, or an untouched empty new draft).
    Idle,
    /// Changes are waiting for the 400 ms debounce.
    Dirty,
    /// A save just completed; the badge fades after a moment.
    Saved,
    /// The last save attempt failed; the text is still safely in the editor.
    Error,
}

#[derive(Debug)]
pub struct EditorState {
    pub entry_id: Option<i64>,
    pub content: String,
    /// Bumped on every user edit. Compared against `saved_revision` and
    /// `draft_revision` to know what is still pending.
    revision: u64,
    saved_revision: u64,
    draft_revision: u64,
    /// Whether an `editor_draft` row may exist on disk for this session.
    draft_may_exist: bool,
    last_draft_write: Option<Instant>,
    draft_due_at: Option<Instant>,
    auto_save_at: Option<Instant>,
    saved_at: Option<Instant>,
    pub error: Option<String>,
    /// Request keyboard focus for the content field on the next UI pass.
    pub focus_content: bool,
    /// True when this editor session was restored from a crash-recovery draft.
    pub recovered: bool,
}

impl EditorState {
    /// Open an existing saved entry (clean state).
    pub fn from_entry(entry: &Entry) -> Self {
        Self {
            entry_id: Some(entry.id),
            content: entry.content.clone(),
            revision: 1,
            saved_revision: 1,
            draft_revision: 1,
            draft_may_exist: false,
            last_draft_write: None,
            draft_due_at: None,
            auto_save_at: None,
            saved_at: None,
            error: None,
            focus_content: true,
            recovered: false,
        }
    }

    /// Start a brand new, unsaved entry. Non-empty content (from a Create row
    /// or a multiline paste) is treated as an edit so it autosaves promptly.
    pub fn new_draft(content: String, now: Instant) -> Self {
        let content = normalize_newlines(&content);
        let dirty = !content.trim().is_empty();
        Self {
            entry_id: None,
            content,
            revision: u64::from(dirty),
            saved_revision: 0,
            draft_revision: 0,
            draft_may_exist: false,
            last_draft_write: None,
            draft_due_at: dirty.then_some(now),
            auto_save_at: dirty.then(|| now + AUTOSAVE_DEBOUNCE),
            saved_at: None,
            error: None,
            focus_content: true,
            recovered: false,
        }
    }

    /// Restore an unsaved draft recovered at startup. It starts dirty and is
    /// flushed on the first tick after launch.
    pub fn from_recovery(entry_id: Option<i64>, content: String, now: Instant) -> Self {
        Self {
            entry_id,
            content: normalize_newlines(&content),
            revision: 1,
            saved_revision: 0,
            draft_revision: 1,
            draft_may_exist: true,
            last_draft_write: Some(now),
            draft_due_at: None,
            auto_save_at: Some(now),
            saved_at: None,
            error: None,
            focus_content: true,
            recovered: true,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.revision != self.saved_revision
    }

    pub fn status(&self, now: Instant) -> EditorStatus {
        if self.error.is_some() {
            return EditorStatus::Error;
        }
        if self.is_dirty() {
            if self.entry_id.is_none() && self.content.trim().is_empty() {
                EditorStatus::Idle
            } else {
                EditorStatus::Dirty
            }
        } else if self
            .saved_at
            .is_some_and(|at| now.saturating_duration_since(at) < SAVED_BADGE)
        {
            EditorStatus::Saved
        } else {
            EditorStatus::Idle
        }
    }

    pub fn derived_title(&self) -> String {
        derive_title(&self.content)
    }

    pub fn is_blank_new(&self) -> bool {
        self.entry_id.is_none() && self.content.trim().is_empty()
    }

    /// Record a user edit at `now`: schedules autosave and the throttled draft.
    pub fn on_edit(&mut self, now: Instant) {
        self.revision = self.revision.wrapping_add(1);
        self.error = None;
        self.saved_at = None;
        self.auto_save_at = Some(now + AUTOSAVE_DEBOUNCE);

        let earliest_draft = match self.last_draft_write {
            Some(last) => (last + DRAFT_THROTTLE).max(now),
            None => now,
        };
        self.draft_due_at = Some(earliest_draft);
    }

    /// Advance timers: write the recovery draft (at most every 200 ms) and
    /// autosave the entry once 400 ms have passed since the last edit.
    pub fn tick(&mut self, store: &mut Store, now: Instant) {
        if self.revision != self.draft_revision {
            let due = self.draft_due_at.is_none_or(|at| now >= at);
            if due {
                if self.content.trim().is_empty() {
                    // Empty text has nothing worth recovering; don't keep a
                    // stale draft around either.
                    if self.draft_may_exist {
                        match store.clear_draft() {
                            Ok(()) => {
                                self.draft_may_exist = false;
                                self.draft_revision = self.revision;
                                self.draft_due_at = None;
                                self.last_draft_write = Some(now);
                            }
                            Err(err) => {
                                log::error!("clearing draft failed: {err}");
                                self.draft_due_at = Some(now + DRAFT_THROTTLE);
                            }
                        }
                    } else {
                        self.draft_revision = self.revision;
                        self.draft_due_at = None;
                        self.last_draft_write = Some(now);
                    }
                } else {
                    let title = self.derived_title();
                    match store.save_draft(self.entry_id, &title, &self.content) {
                        Ok(()) => {
                            self.draft_may_exist = true;
                            self.draft_revision = self.revision;
                            self.draft_due_at = None;
                            self.last_draft_write = Some(now);
                        }
                        Err(err) => {
                            log::error!("saving draft failed: {err}");
                            self.draft_due_at = Some(now + DRAFT_THROTTLE);
                        }
                    }
                }
            }
        }

        if self.revision != self.saved_revision {
            if self.auto_save_at.is_some_and(|at| now >= at) {
                self.save_now(store, now);
            }
        } else {
            self.auto_save_at = None;
        }
    }

    /// Save pending changes immediately. Returns `true` when the entry on disk
    /// matches the editor (or the editor holds an empty new draft, which is
    /// intentionally discarded). On failure the text stays in the editor and
    /// `error` explains why.
    pub fn flush(&mut self, store: &mut Store, now: Instant) -> bool {
        if self.is_dirty() {
            self.save_now(store, now)
        } else {
            if self.draft_may_exist {
                if let Err(err) = store.clear_draft() {
                    log::warn!("clearing leftover draft failed: {err}");
                }
                self.draft_may_exist = false;
            }
            true
        }
    }

    fn save_now(&mut self, store: &mut Store, now: Instant) -> bool {
        self.auto_save_at = None;
        if !self.is_dirty() {
            return true;
        }

        if self.content.trim().is_empty() {
            if self.entry_id.is_none() {
                // Empty new drafts are discarded rather than saved.
                self.saved_revision = self.revision;
                self.saved_at = None;
                self.error = None;
                self.auto_save_at = None;
                self.clear_draft_best_effort(store);
                return true;
            }
            self.saved_at = None;
            self.error = Some("Add some text before saving".to_string());
            return false;
        }

        let result = match self.entry_id {
            Some(id) => store.update_entry(id, "", &self.content).map(|_| ()),
            None => store.create_entry(&self.content, None).map(|entry| {
                self.entry_id = Some(entry.id);
            }),
        };

        match result {
            Ok(()) => {
                self.saved_revision = self.revision;
                self.error = None;
                self.saved_at = Some(now);
                self.auto_save_at = None;
                self.draft_revision = self.revision;
                self.draft_due_at = None;
                self.recovered = false;
                self.clear_draft_best_effort(store);
                true
            }
            Err(err) => {
                log::error!("saving entry failed: {err}");
                self.saved_at = None;
                self.error = Some(format!("Couldn't save: {err}"));
                false
            }
        }
    }

    fn clear_draft_best_effort(&mut self, store: &Store) {
        if self.draft_may_exist {
            if let Err(err) = store.clear_draft() {
                log::warn!("clearing draft after save failed: {err}");
            }
        }
        self.draft_may_exist = false;
        self.last_draft_write = None;
    }

    /// Next instant at which `tick` has something to do, so the app knows when
    /// to wake up while idling.
    pub fn next_deadline(&self, now: Instant) -> Option<Instant> {
        let mut next: Option<Instant> = None;
        let mut consider = |at: Instant| {
            next = Some(match next {
                Some(existing) => existing.min(at),
                None => at,
            });
        };

        if self.revision != self.saved_revision {
            if let Some(at) = self.auto_save_at {
                consider(at);
            }
        }
        if self.revision != self.draft_revision {
            consider(self.draft_due_at.unwrap_or(now));
        }
        if let Some(saved_at) = self.saved_at {
            let expiry = saved_at + SAVED_BADGE;
            if now < expiry {
                consider(expiry);
            }
        }
        next
    }
}

/// Decide what to do with a crash-recovery draft found at startup.
///
/// * empty drafts are discarded and cleared,
/// * drafts that match what is already saved are stale and cleared,
/// * drafts referring to a deleted entry come back as a new note,
/// * any other non-empty draft is restored into a dirty editor that saves
///   itself on the first tick.
pub fn recover_editor(store: &Store, now: Instant) -> Option<EditorState> {
    let draft = match store.load_draft() {
        Ok(Some(draft)) => draft,
        Ok(None) => return None,
        Err(err) => {
            log::warn!("could not read recovery draft: {err}");
            return None;
        }
    };

    if draft.content.trim().is_empty() {
        clear_draft_logged(store);
        return None;
    }

    match draft.entry_id {
        Some(id) => match store.get_entry(id) {
            Ok(Some(entry)) => {
                if normalize_newlines(&entry.content) == normalize_newlines(&draft.content) {
                    // Nothing was lost; the draft is just stale.
                    clear_draft_logged(store);
                    None
                } else {
                    Some(EditorState::from_recovery(Some(id), draft.content, now))
                }
            }
            Ok(None) => {
                log::info!("recovery draft pointed at missing entry {id}; restoring it as new");
                Some(EditorState::from_recovery(None, draft.content, now))
            }
            Err(err) => {
                log::warn!("could not check entry {id} for a recovery draft: {err}");
                Some(EditorState::from_recovery(Some(id), draft.content, now))
            }
        },
        None => Some(EditorState::from_recovery(None, draft.content, now)),
    }
}

fn clear_draft_logged(store: &Store) {
    if let Err(err) = store.clear_draft() {
        log::warn!("could not clear recovery draft: {err}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t0() -> Instant {
        Instant::now()
    }

    fn ms(base: Instant, ms: u64) -> Instant {
        base + Duration::from_millis(ms)
    }

    #[test]
    fn new_draft_discards_when_empty() {
        let mut store = Store::open_in_memory().unwrap();
        let now = t0();
        let mut ed = EditorState::new_draft(String::new(), now);
        assert!(!ed.is_dirty());
        assert_eq!(ed.status(now), EditorStatus::Idle);
        ed.tick(&mut store, ms(now, 1000));
        assert!(ed.flush(&mut store, ms(now, 1000)));
        assert_eq!(store.count_entries().unwrap(), 0);
        assert!(store.load_draft().unwrap().is_none());
    }

    #[test]
    fn new_draft_writes_draft_then_autosaves() {
        let mut store = Store::open_in_memory().unwrap();
        let now = t0();
        let mut ed = EditorState::new_draft("hello".into(), now);
        assert!(ed.is_dirty());

        // First tick writes the recovery draft immediately.
        ed.tick(&mut store, now);
        let draft = store.load_draft().unwrap().expect("draft written");
        assert_eq!(draft.content, "hello");
        assert_eq!(draft.entry_id, None);
        assert_eq!(store.count_entries().unwrap(), 0);

        // At 399 ms it is still not saved to entries.
        ed.tick(&mut store, ms(now, 399));
        assert_eq!(store.count_entries().unwrap(), 0);

        // At 400 ms the entry is created and the draft cleared.
        ed.tick(&mut store, ms(now, 400));
        assert_eq!(store.count_entries().unwrap(), 1);
        assert!(ed.entry_id.is_some());
        assert!(!ed.is_dirty());
        assert!(store.load_draft().unwrap().is_none());
        assert_eq!(ed.status(ms(now, 400)), EditorStatus::Saved);

        let entry = store.recent_entries(10).unwrap().remove(0);
        assert_eq!(entry.content, "hello");
        assert_eq!(entry.title, "hello");
    }

    #[test]
    fn draft_writes_are_throttled_to_200ms() {
        let mut store = Store::open_in_memory().unwrap();
        let now = t0();
        let mut ed = EditorState::new_draft("a".into(), now);
        ed.tick(&mut store, now);
        assert_eq!(store.load_draft().unwrap().unwrap().content, "a");

        // Edit 50 ms later; draft must not be rewritten before 200 ms.
        ed.content.push('b');
        ed.on_edit(ms(now, 50));
        ed.tick(&mut store, ms(now, 100));
        assert_eq!(store.load_draft().unwrap().unwrap().content, "a");

        // At the 200 ms boundary the latest text is flushed to the draft.
        ed.tick(&mut store, ms(now, 200));
        assert_eq!(store.load_draft().unwrap().unwrap().content, "ab");

        // Autosave uses the last edit time (450 ms).
        ed.tick(&mut store, ms(now, 449));
        assert_eq!(store.count_entries().unwrap(), 0);
        ed.tick(&mut store, ms(now, 450));
        assert_eq!(store.count_entries().unwrap(), 1);
    }

    #[test]
    fn flush_saves_immediately_and_clears_draft() {
        let mut store = Store::open_in_memory().unwrap();
        let now = t0();
        let mut ed = EditorState::new_draft("quick note".into(), now);
        ed.tick(&mut store, now);
        assert!(store.load_draft().unwrap().is_some());
        assert!(ed.flush(&mut store, ms(now, 10)));
        assert_eq!(store.count_entries().unwrap(), 1);
        assert!(store.load_draft().unwrap().is_none());
        assert!(ed.entry_id.is_some());
    }

    #[test]
    fn existing_entry_updates_and_keeps_auto_title() {
        let mut store = Store::open_in_memory().unwrap();
        let entry = store.create_entry("first line\nbody", None).unwrap();
        let now = t0();
        let mut ed = EditorState::from_entry(&entry);
        assert!(!ed.is_dirty());
        ed.content = "renamed title\nbody".into();
        ed.on_edit(now);
        ed.tick(&mut store, ms(now, 400));
        let saved = store.get_entry(entry.id).unwrap().unwrap();
        assert_eq!(saved.title, "renamed title");
        assert_eq!(saved.content, "renamed title\nbody");
        assert_eq!(saved.id, entry.id);
        assert_eq!(store.count_entries().unwrap(), 1);
    }

    #[test]
    fn emptying_existing_entry_fails_flush_and_retyping_recovers() {
        let mut store = Store::open_in_memory().unwrap();
        let entry = store.create_entry("keep me", None).unwrap();
        let now = t0();
        let mut ed = EditorState::from_entry(&entry);
        ed.content.clear();
        ed.on_edit(now);
        ed.tick(&mut store, ms(now, 400));
        assert_eq!(ed.status(ms(now, 400)), EditorStatus::Error);
        assert!(ed.is_dirty());
        assert!(!ed.flush(&mut store, ms(now, 500)));
        // Saved entry is untouched.
        assert_eq!(
            store.get_entry(entry.id).unwrap().unwrap().content,
            "keep me"
        );

        ed.content.push_str("restored");
        ed.on_edit(ms(now, 600));
        assert_eq!(ed.status(ms(now, 600)), EditorStatus::Dirty);
        assert!(ed.flush(&mut store, ms(now, 700)));
        assert_eq!(
            store.get_entry(entry.id).unwrap().unwrap().content,
            "restored"
        );
    }

    #[test]
    fn recovery_draft_is_dirty_and_flushes_on_tick() {
        let mut store = Store::open_in_memory().unwrap();
        store.save_draft(None, "t", "recovered text").unwrap();
        let now = t0();
        let mut ed = EditorState::from_recovery(None, "recovered text".into(), now);
        assert!(ed.is_dirty());
        assert_eq!(ed.status(now), EditorStatus::Dirty);
        ed.tick(&mut store, now);
        assert!(!ed.is_dirty());
        assert_eq!(store.count_entries().unwrap(), 1);
        assert!(store.load_draft().unwrap().is_none());
        assert!(ed.entry_id.is_some());
    }

    #[test]
    fn recovery_with_missing_entry_becomes_new() {
        let mut store = Store::open_in_memory().unwrap();
        let now = t0();
        let mut ed = EditorState::from_recovery(None, "draft".into(), now);
        ed.tick(&mut store, now);
        assert_eq!(store.count_entries().unwrap(), 1);
    }

    #[test]
    fn next_deadline_mentions_draft_save_and_badge() {
        let mut store = Store::open_in_memory().unwrap();
        let now = t0();
        let mut ed = EditorState::new_draft("x".into(), now);
        assert_eq!(ed.next_deadline(now), Some(now));
        ed.tick(&mut store, now);
        assert_eq!(ed.next_deadline(now), Some(now + AUTOSAVE_DEBOUNCE));

        ed.tick(&mut store, now + AUTOSAVE_DEBOUNCE);
        // Now clean with a "Saved" badge that will fade at +1800 ms.
        assert_eq!(
            ed.next_deadline(now + AUTOSAVE_DEBOUNCE),
            Some(now + AUTOSAVE_DEBOUNCE + SAVED_BADGE)
        );
        assert_eq!(
            ed.next_deadline(now + AUTOSAVE_DEBOUNCE + SAVED_BADGE),
            None
        );
    }

    #[test]
    fn search_debounces_and_offers_create_row() {
        let mut store = Store::open_in_memory().unwrap();
        store.create_entry("alpha beta", None).unwrap();
        store.create_entry("gamma delta", None).unwrap();
        let now = t0();
        let mut search = SearchState::fresh(&store);
        assert_eq!(search.results.len(), 2);
        assert!(!search.has_create_row());
        assert_eq!(
            search.selected_row(),
            Some(SearchRow::Entry(search.results[0].entry.id))
        );

        search.query = "gam".into();
        search.on_query_changed(now);
        assert_eq!(search.row_count(), 3); // stale results + create row
        assert!(!search.tick(&store, ms(now, 59)));
        assert!(search.tick(&store, ms(now, 60)));
        assert_eq!(search.results.len(), 1);
        assert_eq!(search.results[0].entry.content, "gamma delta");

        // Navigate down to the Create row.
        search.move_selection(1);
        assert_eq!(search.selected_row(), Some(SearchRow::Create));
        search.move_selection(1);
        assert_eq!(search.selected, 0);

        // Clearing the query triggers an immediate refresh to recent entries.
        search.query.clear();
        search.on_query_changed(ms(now, 70));
        assert!(search.tick(&store, ms(now, 70)));
        assert_eq!(search.results.len(), 2);
        assert!(!search.has_create_row());
    }

    #[test]
    fn search_navigation_handles_large_result_sets() {
        let mut store = Store::open_in_memory().unwrap();
        for index in 0..70 {
            store
                .create_entry(
                    &format!("common token body {index}"),
                    Some(&format!("Note {index}")),
                )
                .unwrap();
        }
        let now = t0();
        let mut search = SearchState::fresh(&store);
        search.query = "common token".into();
        search.on_query_changed(now);
        assert!(search.tick(&store, ms(now, 60)));
        assert_eq!(search.results.len(), SEARCH_LIMIT);
        assert_eq!(search.row_count(), SEARCH_LIMIT + 1);
        assert_eq!(search.selected, 0);

        // Walk down through every result to the Create row, then wrap.
        for _ in 0..SEARCH_LIMIT {
            search.move_selection(1);
        }
        assert_eq!(search.selected_row(), Some(SearchRow::Create));
        search.move_selection(1);
        assert_eq!(search.selected, 0);
        search.move_selection(-1);
        assert_eq!(search.selected_row(), Some(SearchRow::Create));
        search.move_selection(-1);
        assert_eq!(search.selected, SEARCH_LIMIT - 1);
        assert!(matches!(search.selected_row(), Some(SearchRow::Entry(_))));
    }

    #[test]
    fn reset_for_hide_reuses_clean_recent_list_and_rebuilds_otherwise() {
        let mut store = Store::open_in_memory().unwrap();
        store.create_entry("alpha", Some("Alpha")).unwrap();
        store.create_entry("beta", Some("Beta")).unwrap();
        let mut search = SearchState::fresh(&store);
        let ptr_before = search.results.as_ptr();
        search.selected = 1;
        search.scroll_to_selected = true;
        search.reset_for_hide(&store);
        assert_eq!(search.selected, 0);
        assert!(!search.scroll_to_selected);
        assert_eq!(search.results.as_ptr(), ptr_before, "recent list reused");
        assert_eq!(search.results.len(), 2);

        search.query = "alpha".into();
        search.on_query_changed(t0());
        search.refresh(&store);
        assert_eq!(search.results.len(), 1);
        search.reset_for_hide(&store);
        assert!(search.query.is_empty());
        assert_eq!(search.results.len(), 2);
        assert!(search
            .results
            .iter()
            .all(|hit| hit.tier == MatchTier::Recent));
    }

    #[test]
    fn search_ensure_fresh_respects_debounce_skip() {
        let mut store = Store::open_in_memory().unwrap();
        store.create_entry("needle in haystack", None).unwrap();
        let now = t0();
        let mut search = SearchState::fresh(&store);
        search.query = "needle".into();
        search.on_query_changed(now);
        search.ensure_fresh(&store);
        assert_eq!(search.results.len(), 1);
        assert_eq!(search.results[0].entry.title, "needle in haystack");
    }

    #[test]
    fn normalize_newlines_handles_crlf_and_cr() {
        assert_eq!(normalize_newlines("a\r\nb\rc\n"), "a\nb\nc\n");
    }

    #[test]
    fn recovery_discards_empty_draft() {
        let store = Store::open_in_memory().unwrap();
        store.save_draft(None, "", "  \r\n ").unwrap();
        assert!(recover_editor(&store, t0()).is_none());
        assert!(store.load_draft().unwrap().is_none());
    }

    #[test]
    fn recovery_clears_stale_draft_matching_entry() {
        let mut store = Store::open_in_memory().unwrap();
        let entry = store.create_entry("line one\nline two", None).unwrap();
        store
            .save_draft(Some(entry.id), "line one", "line one\nline two")
            .unwrap();
        assert!(recover_editor(&store, t0()).is_none());
        assert!(store.load_draft().unwrap().is_none());

        // CRLF in the draft is still recognized as the same content.
        store
            .save_draft(Some(entry.id), "line one", "line one\r\nline two")
            .unwrap();
        assert!(recover_editor(&store, t0()).is_none());
        assert!(store.load_draft().unwrap().is_none());
    }

    #[test]
    fn recovery_restores_changed_entry_draft() {
        let mut store = Store::open_in_memory().unwrap();
        let entry = store.create_entry("saved text", None).unwrap();
        store
            .save_draft(Some(entry.id), "saved text + more", "saved text + more")
            .unwrap();
        let now = t0();
        let mut ed = recover_editor(&store, now).expect("draft restored");
        assert_eq!(ed.entry_id, Some(entry.id));
        assert_eq!(ed.content, "saved text + more");
        assert!(ed.recovered);
        assert!(ed.is_dirty());
        ed.tick(&mut store, now);
        let updated = store.get_entry(entry.id).unwrap().unwrap();
        assert_eq!(updated.content, "saved text + more");
        assert!(store.load_draft().unwrap().is_none());
        assert_eq!(store.count_entries().unwrap(), 1);
    }

    #[test]
    fn recovery_after_deleting_referenced_entry_becomes_new() {
        let mut store = Store::open_in_memory().unwrap();
        let entry = store.create_entry("old", None).unwrap();
        store
            .save_draft(Some(entry.id), "changed", "changed text")
            .unwrap();
        // `editor_draft.entry_id` is ON DELETE SET NULL, so removing the entry
        // leaves the draft pointing at nothing.
        store.delete_entry(entry.id).unwrap();
        let now = t0();
        let mut ed = recover_editor(&store, now).expect("draft restored");
        assert_eq!(ed.entry_id, None);
        assert_eq!(ed.content, "changed text");
        ed.tick(&mut store, now);
        assert_eq!(store.count_entries().unwrap(), 1);
        assert_eq!(store.recent_entries(5).unwrap()[0].content, "changed text");
        assert!(store.load_draft().unwrap().is_none());
    }

    #[test]
    fn recovery_restores_new_note_draft() {
        let mut store = Store::open_in_memory().unwrap();
        store.save_draft(None, "title", "first line\nbody").unwrap();
        let now = t0();
        let mut ed = recover_editor(&store, now).expect("draft restored");
        assert_eq!(ed.entry_id, None);
        assert!(!ed.is_blank_new());
        ed.tick(&mut store, now);
        let entry = store.recent_entries(5).unwrap().remove(0);
        assert_eq!(entry.title, "first line");
        assert_eq!(entry.content, "first line\nbody");
    }
}
