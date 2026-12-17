use stash_core::{Error, MatchTier, Store};

#[test]
fn creates_database_file_and_reopens_with_entries() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("stash.db");

    let id = {
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.count_entries().unwrap(), 0);
        let entry = store
            .create_entry("hello from the first run", None)
            .unwrap();
        assert_eq!(entry.title, "hello from the first run");
        assert!(!entry.pinned);
        assert!(entry.created_at > 0);
        assert_eq!(entry.created_at, entry.updated_at);
        entry.id
    };

    assert!(path.exists());

    let store = Store::open(&path).unwrap();
    assert_eq!(store.count_entries().unwrap(), 1);
    let entry = store.get_entry(id).unwrap().expect("entry persisted");
    assert_eq!(entry.content, "hello from the first run");

    let version: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 2);
}

#[test]
fn rejects_database_from_a_newer_schema() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("future.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("PRAGMA user_version = 99;").unwrap();
    }

    let err = match Store::open(&path) {
        Ok(_) => panic!("expected schema version error"),
        Err(err) => err,
    };
    assert!(matches!(
        err,
        Error::SchemaTooNew {
            found: 99,
            supported: 2
        }
    ));
}

#[test]
fn crud_update_delete_and_duplicate_detection() {
    let mut store = Store::open_in_memory().unwrap();

    let entry = store
        .create_entry("git status\ngit log --oneline", None)
        .unwrap();
    assert_eq!(entry.title, "git status");
    let id = entry.id;

    let updated = store
        .update_entry(id, "Repo status", "git status -sb\ngit log --oneline -5")
        .unwrap();
    assert_eq!(updated.title, "Repo status");
    assert_eq!(updated.content, "git status -sb\ngit log --oneline -5");
    assert!(updated.updated_at >= entry.updated_at);

    // Whitespace/line-ending-normalised duplicate is detected.
    let dup = store
        .find_duplicate("  git status -sb\r\ngit log --oneline -5 \r\n", None)
        .unwrap()
        .expect("normalised duplicate");
    assert_eq!(dup.id, id);

    // Excluding the entry itself yields no duplicate.
    assert!(store
        .find_duplicate(&updated.content, Some(id))
        .unwrap()
        .is_none());

    // Saving duplicate content again is allowed and still flagged.
    let second = store
        .create_entry(&updated.content, Some("Second copy"))
        .unwrap();
    let dup = store
        .find_duplicate(&updated.content, None)
        .unwrap()
        .unwrap();
    assert!(dup.id == id || dup.id == second.id);
    assert_eq!(store.count_entries().unwrap(), 2);

    // Empty entries are rejected.
    assert!(matches!(
        store.create_entry("   \n", None),
        Err(Error::InvalidInput(_))
    ));

    store.delete_entry(second.id).unwrap();
    assert!(store.get_entry(second.id).unwrap().is_none());
    assert!(matches!(
        store.delete_entry(second.id),
        Err(Error::NotFound(_))
    ));
    assert!(matches!(
        store.update_entry(9999, "x", "y"),
        Err(Error::NotFound(9999))
    ));

    store.set_pinned(id, true).unwrap();
    assert!(store.get_entry(id).unwrap().unwrap().pinned);
}

#[test]
fn recent_entries_put_pinned_first_then_newest() {
    let mut store = Store::open_in_memory().unwrap();
    let a = store.create_entry("first", Some("First")).unwrap();
    let b = store.create_entry("second", Some("Second")).unwrap();
    let c = store.create_entry("third", Some("Third")).unwrap();

    store.set_pinned(a.id, true).unwrap();
    let recent = store.recent_entries(10).unwrap();
    assert_eq!(
        recent.iter().map(|e| e.id).collect::<Vec<_>>(),
        vec![a.id, c.id, b.id]
    );
}

#[test]
fn search_ranks_title_tiers_then_content() {
    let mut store = Store::open_in_memory().unwrap();

    let workflow = store
        .create_entry(
            "git checkout main\ngit pull --rebase\ngit tag -a v1.2.0 -m release",
            Some("Git release workflow"),
        )
        .unwrap();
    let docker = store
        .create_entry("docker system prune -af", Some("Docker cleanup"))
        .unwrap();
    let rebase = store
        .create_entry("git rebase --onto main release", Some("Rebase helper"))
        .unwrap();
    let origin = store
        .create_entry("git push origin/main --force", Some("Origin push"))
        .unwrap();

    // Exact title match.
    let hits = store.search("Git release workflow", 10).unwrap();
    assert_eq!(hits[0].entry.id, workflow.id);
    assert_eq!(hits[0].tier, MatchTier::ExactTitle);

    // Title prefix beats content matches.
    let hits = store.search("git release", 10).unwrap();
    assert_eq!(hits[0].entry.id, workflow.id);
    assert_eq!(hits[0].tier, MatchTier::TitlePrefix);

    // Title substring.
    let hits = store.search("release work", 10).unwrap();
    assert_eq!(hits[0].entry.id, workflow.id);
    assert_eq!(hits[0].tier, MatchTier::TitleSubstring);

    // "git" matches the title of the workflow entry and the contents of the
    // others. Title prefix must be first, content hits follow.
    let hits = store.search("git", 10).unwrap();
    assert_eq!(hits[0].entry.id, workflow.id);
    assert_eq!(hits[0].tier, MatchTier::TitlePrefix);
    let content_ids: Vec<i64> = hits
        .iter()
        .filter(|hit| hit.tier == MatchTier::Content)
        .map(|hit| hit.entry.id)
        .collect();
    assert!(content_ids.contains(&rebase.id));
    assert!(content_ids.contains(&origin.id));
    assert!(!content_ids.contains(&docker.id));

    // Pinned content match sorts before unpinned content matches.
    store.set_pinned(origin.id, true).unwrap();
    let hits = store.search("git", 10).unwrap();
    let content_ids: Vec<i64> = hits
        .iter()
        .filter(|hit| hit.tier == MatchTier::Content)
        .map(|hit| hit.entry.id)
        .collect();
    assert_eq!(content_ids.first(), Some(&origin.id));

    // Empty query returns recent entries.
    let hits = store.search("   ", 10).unwrap();
    assert!(hits.iter().all(|hit| hit.tier == MatchTier::Recent));
    assert_eq!(hits.len(), 4);
    assert_eq!(hits[0].entry.id, origin.id, "pinned first");
}

#[test]
fn search_handles_commands_and_punctuation() {
    let mut store = Store::open_in_memory().unwrap();

    let tag = store
        .create_entry(
            "git tag -a v1.2.0 -m \"release\"\ngit push origin/main",
            Some("Release commands"),
        )
        .unwrap();
    let rebase = store
        .create_entry(
            "git rebase --onto main release\ngit push --force-with-lease",
            Some("Rebase notes"),
        )
        .unwrap();
    let compose = store
        .create_entry(
            "docker compose -f docker-compose.yml up -d",
            Some("Compose up"),
        )
        .unwrap();
    let and_note = store
        .create_entry("alpha and beta gamma", Some("Conjunction"))
        .unwrap();

    let ids = |q: &str| -> Vec<i64> {
        store
            .search(q, 10)
            .unwrap()
            .into_iter()
            .map(|hit| hit.entry.id)
            .collect()
    };

    assert!(ids("--onto").contains(&rebase.id));
    assert!(ids("--force-with-lease").contains(&rebase.id));
    assert!(ids("origin/main").contains(&tag.id));
    assert!(ids("v1.2.0").contains(&tag.id));
    assert!(ids("docker-compose.yml").contains(&compose.id));
    assert!(ids("COMPOSE -f").contains(&compose.id));

    // Punctuation-only queries must not produce FTS syntax errors.
    let dash_hits = store.search("--", 10).unwrap();
    assert!(dash_hits.iter().any(|hit| hit.entry.id == rebase.id));

    // Unknown punctuation-only query returns empty, not an error.
    assert!(store.search(":::", 10).unwrap().is_empty());

    // FTS operator keywords are treated as literal tokens, not syntax.
    assert!(ids("alpha AND beta").contains(&and_note.id));
    assert!(ids("alpha OR beta").is_empty());
}

#[test]
fn search_index_stays_in_sync_on_update_and_delete() {
    let mut store = Store::open_in_memory().unwrap();
    let entry = store.create_entry("alpha unique", Some("First")).unwrap();

    assert_eq!(store.search("alpha", 10).unwrap().len(), 1);

    store
        .update_entry(entry.id, "Renamed", "beta unique")
        .unwrap();
    assert!(store.search("alpha", 10).unwrap().is_empty());
    assert_eq!(store.search("beta", 10).unwrap().len(), 1);
    // Old title should no longer match.
    assert!(store.search("First", 10).unwrap().is_empty());

    store.delete_entry(entry.id).unwrap();
    assert!(store.search("beta", 10).unwrap().is_empty());
}

#[test]
fn tag_filters_work_with_and_without_text() {
    let mut store = Store::open_in_memory().unwrap();
    let git = store
        .create_entry("git push origin/main", Some("Push"))
        .unwrap();
    let docker = store
        .create_entry("docker system prune", Some("Prune"))
        .unwrap();

    store.add_tag(git.id, "#Git").unwrap();
    store.add_tag(git.id, "release").unwrap();
    store.add_tag(docker.id, "docker").unwrap();
    assert_eq!(store.tags_for(git.id).unwrap(), vec!["git", "release"]);

    let git_hits = store.search("tag:git", 10).unwrap();
    assert_eq!(
        git_hits.iter().map(|h| h.entry.id).collect::<Vec<_>>(),
        vec![git.id]
    );

    assert!(store.search("tag:git docker", 10).unwrap().is_empty());
    assert_eq!(
        store.search("tag:git push", 10).unwrap()[0].entry.id,
        git.id
    );

    store.remove_tag(git.id, "git").unwrap();
    assert_eq!(store.tags_for(git.id).unwrap(), vec!["release"]);
    assert!(store.search("tag:git", 10).unwrap().is_empty());
}

#[test]
fn settings_and_draft_roundtrip() {
    let mut store = Store::open_in_memory().unwrap();

    assert!(store.get_setting("hotkey").unwrap().is_none());
    store.set_setting("hotkey", "Ctrl+Space").unwrap();
    assert_eq!(
        store.get_setting("hotkey").unwrap().as_deref(),
        Some("Ctrl+Space")
    );
    store.set_setting("hotkey", "Ctrl+Shift+Space").unwrap();
    assert_eq!(
        store.get_setting("hotkey").unwrap().as_deref(),
        Some("Ctrl+Shift+Space")
    );

    let entry = store.create_entry("body", Some("Title")).unwrap();
    assert!(store.load_draft().unwrap().is_none());
    store
        .save_draft(Some(entry.id), "Title", "partial body")
        .unwrap();
    let draft = store.load_draft().unwrap().unwrap();
    assert_eq!(draft.entry_id, Some(entry.id));
    assert_eq!(draft.content, "partial body");

    // Removing the entry nulls the draft's entry_id but keeps the draft.
    store.delete_entry(entry.id).unwrap();
    let draft = store.load_draft().unwrap().unwrap();
    assert_eq!(draft.entry_id, None);
    assert_eq!(draft.content, "partial body");

    store.clear_draft().unwrap();
    assert!(store.load_draft().unwrap().is_none());
}
