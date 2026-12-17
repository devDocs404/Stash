use std::collections::HashSet;

use stash_core::search::match_ranges;
use stash_core::{MatchTier, Store};

fn ids(store: &Store, query: &str, limit: usize) -> Vec<i64> {
    store
        .search(query, limit)
        .unwrap()
        .into_iter()
        .map(|hit| hit.entry.id)
        .collect()
}

#[test]
fn title_tiers_rank_exact_prefix_substring_then_content() {
    let mut store = Store::open_in_memory().unwrap();
    let exact = store.create_entry("body one", Some("Release")).unwrap();
    let prefix = store
        .create_entry("body two", Some("Release notes"))
        .unwrap();
    let substring = store
        .create_entry("body three", Some("Weekly release review"))
        .unwrap();
    let content = store
        .create_entry("release in body", Some("Changelog"))
        .unwrap();

    let hits = store.search("release", 10).unwrap();
    let ranked: Vec<(i64, MatchTier)> = hits.iter().map(|hit| (hit.entry.id, hit.tier)).collect();
    assert_eq!(
        ranked,
        vec![
            (exact.id, MatchTier::ExactTitle),
            (prefix.id, MatchTier::TitlePrefix),
            (substring.id, MatchTier::TitleSubstring),
            (content.id, MatchTier::Content),
        ]
    );

    // Case-insensitive search produces the same order.
    let upper = store.search("RELEASE", 10).unwrap();
    assert_eq!(
        upper.iter().map(|hit| hit.entry.id).collect::<Vec<_>>(),
        vec![exact.id, prefix.id, substring.id, content.id]
    );
}

#[test]
fn title_prefix_boundaries_are_exact() {
    let mut store = Store::open_in_memory().unwrap();
    let cat = store.create_entry("x", Some("Cat")).unwrap();
    let catalog = store.create_entry("x", Some("Catalog")).unwrap();
    let bobcat = store.create_entry("x", Some("Bobcat")).unwrap();

    let hits = store.search("cat", 10).unwrap();
    let ranked: Vec<(i64, MatchTier)> = hits.iter().map(|hit| (hit.entry.id, hit.tier)).collect();
    assert_eq!(
        ranked,
        vec![
            (cat.id, MatchTier::ExactTitle),
            (catalog.id, MatchTier::TitlePrefix),
            (bobcat.id, MatchTier::TitleSubstring),
        ]
    );
}

#[test]
fn unicode_case_insensitive_titles_and_content() {
    let mut store = Store::open_in_memory().unwrap();
    let cafe = store
        .create_entry("planning body", Some("Café planning notes"))
        .unwrap();
    let uber = store
        .create_entry("Über den Wolken", Some("German note"))
        .unwrap();

    let hits = store.search("CAFÉ", 10).unwrap();
    assert_eq!(hits[0].entry.id, cafe.id);
    assert_eq!(hits[0].tier, MatchTier::TitlePrefix);

    let hits = store.search("café planning notes", 10).unwrap();
    assert_eq!(hits[0].entry.id, cafe.id);
    assert_eq!(hits[0].tier, MatchTier::ExactTitle);

    let hits = store.search("PLANNING", 10).unwrap();
    assert_eq!(hits[0].entry.id, cafe.id);
    assert_eq!(hits[0].tier, MatchTier::TitleSubstring);

    let hits = store.search("ÜBER", 10).unwrap();
    assert_eq!(hits[0].entry.id, uber.id);
    assert_eq!(hits[0].tier, MatchTier::Content);
}

#[test]
fn multi_word_queries_require_all_terms_and_rank_phrase_first() {
    let mut store = Store::open_in_memory().unwrap();
    let phrase = store
        .create_entry("git release workflow steps", Some("Alpha"))
        .unwrap();
    let scattered = store
        .create_entry("git notes then release then workflow", Some("Beta"))
        .unwrap();
    let missing = store
        .create_entry("git release only", Some("Gamma"))
        .unwrap();

    let hits = store.search("git release workflow", 10).unwrap();
    let ranked: Vec<i64> = hits.iter().map(|hit| hit.entry.id).collect();
    assert!(ranked.contains(&phrase.id));
    assert!(ranked.contains(&scattered.id));
    assert!(!ranked.contains(&missing.id));
    let phrase_pos = ranked.iter().position(|&id| id == phrase.id).unwrap();
    let scattered_pos = ranked.iter().position(|&id| id == scattered.id).unwrap();
    assert!(
        phrase_pos < scattered_pos,
        "literal phrase match must outrank scattered token matches"
    );
}

#[test]
fn punctuation_heavy_queries_rank_literal_phrase_first() {
    let mut store = Store::open_in_memory().unwrap();
    let literal = store
        .create_entry("git push --force-with-lease origin/main", Some("Commands"))
        .unwrap();
    let scattered = store
        .create_entry(
            "force the lease with a push to origin and main",
            Some("Scattered"),
        )
        .unwrap();

    let hits = store.search("--force-with-lease", 10).unwrap();
    assert_eq!(hits[0].entry.id, literal.id);
    assert_eq!(hits[0].tier, MatchTier::Content);
    assert!(hits.iter().any(|hit| hit.entry.id == scattered.id));
    let literal_pos = hits
        .iter()
        .position(|hit| hit.entry.id == literal.id)
        .unwrap();
    let scattered_pos = hits
        .iter()
        .position(|hit| hit.entry.id == scattered.id)
        .unwrap();
    assert!(literal_pos < scattered_pos);

    let hits = store.search("origin/main", 10).unwrap();
    assert_eq!(hits[0].entry.id, literal.id);

    let version_literal = store
        .create_entry("release v1.2.0 is out", Some("Version"))
        .unwrap();
    let version_spaced = store
        .create_entry("release v1 2 0 is out", Some("Spaced"))
        .unwrap();
    let hits = store.search("v1.2.0", 10).unwrap();
    assert_eq!(hits[0].entry.id, version_literal.id);
    assert!(hits.iter().any(|hit| hit.entry.id == version_spaced.id));

    let compose = store
        .create_entry(
            "docker compose -f docker-compose.yml up -d",
            Some("Compose"),
        )
        .unwrap();
    let compose_scattered = store
        .create_entry("docker and compose and yml", Some("Compose scattered"))
        .unwrap();
    let hits = store.search("docker-compose.yml", 10).unwrap();
    assert_eq!(hits[0].entry.id, compose.id);
    assert!(hits.iter().any(|hit| hit.entry.id == compose_scattered.id));

    let cpp = store
        .create_entry("compile with g++ and C++20", Some("Build"))
        .unwrap();
    let c_only = store
        .create_entry("letter C appears here", Some("Letter"))
        .unwrap();
    let hits = store.search("C++", 10).unwrap();
    assert_eq!(
        hits[0].entry.id,
        cpp.id,
        "hits: {:?}",
        hits.iter()
            .map(|hit| (&hit.entry.title, hit.tier, &hit.snippet))
            .collect::<Vec<_>>()
    );
    assert!(hits.iter().any(|hit| hit.entry.id == c_only.id));

    let snake = store
        .create_entry("set foo_bar to true", Some("Config"))
        .unwrap();
    let snake_scattered = store
        .create_entry("foo and bar separately", Some("Separate"))
        .unwrap();
    let hits = store.search("foo_bar", 10).unwrap();
    assert_eq!(hits[0].entry.id, snake.id);
    assert!(hits.iter().any(|hit| hit.entry.id == snake_scattered.id));
}

#[test]
fn pinned_entries_rank_first_within_their_tier() {
    let mut store = Store::open_in_memory().unwrap();
    let pinned = store
        .create_entry("needle in a long note with filler words", Some("Pinned"))
        .unwrap();
    let recent = store
        .create_entry("needle needle needle", Some("Recent"))
        .unwrap();
    store.set_pinned(pinned.id, true).unwrap();

    let hits = store.search("needle", 10).unwrap();
    assert_eq!(hits[0].entry.id, pinned.id);
    assert_eq!(hits[0].tier, MatchTier::Content);
    assert_eq!(hits[1].entry.id, recent.id);

    // A pinned title match still outranks content matches.
    let pinned_title = store.create_entry("x", Some("Needle notes")).unwrap();
    store.set_pinned(pinned_title.id, true).unwrap();
    let hits = store.search("needle", 10).unwrap();
    assert_eq!(hits[0].entry.id, pinned_title.id);
    assert_eq!(hits[0].tier, MatchTier::TitlePrefix);
}

#[test]
fn ordering_is_deterministic_with_recency_and_id_tiebreaks() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("order.db");
    let mut store = Store::open(&path).unwrap();
    let a = store
        .create_entry("shared token alpha", Some("Note A"))
        .unwrap();
    let b = store
        .create_entry("shared token beta", Some("Note B"))
        .unwrap();
    let c = store
        .create_entry("shared token gamma", Some("Note C"))
        .unwrap();
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute("UPDATE entries SET updated_at = 100 WHERE id = ?1", [a.id])
            .unwrap();
        conn.execute("UPDATE entries SET updated_at = 300 WHERE id = ?1", [b.id])
            .unwrap();
        conn.execute("UPDATE entries SET updated_at = 300 WHERE id = ?1", [c.id])
            .unwrap();
    }

    let expected = vec![c.id, b.id, a.id];
    assert_eq!(ids(&store, "shared token", 10), expected);
    for _ in 0..5 {
        assert_eq!(ids(&store, "shared token", 10), expected);
    }
}

#[test]
fn results_are_never_duplicated() {
    let mut store = Store::open_in_memory().unwrap();
    let both = store
        .create_entry("needle in content", Some("Needle title"))
        .unwrap();
    store.add_tag(both.id, "work").unwrap();
    store.add_tag(both.id, "ideas").unwrap();

    let hits = store.search("needle", 10).unwrap();
    assert_eq!(hits.iter().filter(|hit| hit.entry.id == both.id).count(), 1);
    assert_eq!(hits[0].tier, MatchTier::TitlePrefix);

    let hits = store.search("tag:work tag:ideas needle", 10).unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].entry.id, both.id);
}

#[test]
fn empty_invalid_and_operator_queries_are_safe() {
    let mut store = Store::open_in_memory().unwrap();
    let conjunction = store
        .create_entry("alpha and beta gamma", Some("Conjunction"))
        .unwrap();
    let commands = store
        .create_entry("git push --force-with-lease origin/main", Some("Commands"))
        .unwrap();
    let plain = store.create_entry("plain note", Some("Plain")).unwrap();
    store.set_pinned(plain.id, true).unwrap();
    store.add_tag(commands.id, "work").unwrap();

    // Empty, whitespace and a bare `tag:` filter behave like an empty query.
    for query in ["", "   ", "\t\n", "tag:"] {
        let hits = store.search(query, 10).unwrap();
        assert_eq!(hits.len(), 3, "query {query:?}");
        assert!(
            hits.iter().all(|hit| hit.tier == MatchTier::Recent),
            "query {query:?}"
        );
        assert_eq!(hits[0].entry.id, plain.id, "query {query:?}");
    }

    assert!(store.search("alpha", 0).unwrap().is_empty());
    assert!(store.search("tag:missing", 10).unwrap().is_empty());
    assert!(store.search(":::", 10).unwrap().is_empty());
    assert_eq!(ids(&store, "--", 10), vec![commands.id]);

    // FTS operator keywords are treated as literal tokens.
    assert_eq!(ids(&store, "alpha AND beta", 10), vec![conjunction.id]);
    assert!(ids(&store, "alpha OR beta", 10).is_empty());
    assert!(ids(&store, "NOT alpha", 10).is_empty());

    // Quotes, parentheses, asterisks and NEAR must never cause syntax errors.
    for query in [
        "\"alpha\"",
        "(alpha)",
        "alpha*",
        "NEAR(alpha beta)",
        "tag:work --force-with-lease",
        "tag:WORK origin/main",
        "\"\"\"",
        "a\"b",
        "foo\"bar",
        "...",
        "---",
        "***",
        "()",
        "tag:\"work\"",
        "   tag:work   ",
    ] {
        store.search(query, 10).unwrap();
    }
    assert_eq!(
        ids(&store, "tag:work --force-with-lease", 10),
        vec![commands.id]
    );
    assert_eq!(ids(&store, "tag:WORK origin/main", 10), vec![commands.id]);

    // Very long queries are handled without panicking.
    let long = "alpha ".repeat(1000);
    store.search(&long, 10).unwrap();
}

#[test]
fn tag_filters_combine_with_text_and_ranking() {
    let mut store = Store::open_in_memory().unwrap();
    let tagged = store
        .create_entry("git release workflow", Some("Git release"))
        .unwrap();
    let untagged = store
        .create_entry("git release workflow", Some("Other release"))
        .unwrap();
    store.add_tag(tagged.id, "work").unwrap();

    let hits = store.search("tag:work git release", 10).unwrap();
    assert_eq!(
        hits.iter().map(|hit| hit.entry.id).collect::<Vec<_>>(),
        vec![tagged.id]
    );
    assert_eq!(hits[0].tier, MatchTier::ExactTitle);
    assert!(!ids(&store, "tag:work git release", 10).contains(&untagged.id));
}

#[test]
fn relevance_prefers_higher_bm25_content_matches() {
    let mut store = Store::open_in_memory().unwrap();
    let focused = store
        .create_entry("needle needle needle", Some("Focused"))
        .unwrap();
    let long = store
        .create_entry(&format!("needle {}", "filler ".repeat(80)), Some("Long"))
        .unwrap();

    let hits = store.search("needle", 10).unwrap();
    assert_eq!(hits[0].entry.id, focused.id);
    assert_eq!(hits[1].entry.id, long.id);
}

#[test]
fn single_character_queries_are_deterministic() {
    let mut store = Store::open_in_memory().unwrap();
    let alpha = store.create_entry("alpha", Some("One")).unwrap();
    let apple = store.create_entry("apple", Some("Two")).unwrap();
    let beta = store.create_entry("beta", Some("Three")).unwrap();

    // Prefix matching: "a" matches tokens starting with "a", not "beta".
    let hits = store.search("a", 10).unwrap();
    assert!(hits.iter().any(|hit| hit.entry.id == alpha.id));
    assert!(hits.iter().any(|hit| hit.entry.id == apple.id));
    assert!(!hits.iter().any(|hit| hit.entry.id == beta.id));
    assert_eq!(ids(&store, "a", 10), ids(&store, "a", 10));
}

#[test]
fn large_result_sets_respect_limit_and_stay_deterministic() {
    let mut store = Store::open_in_memory().unwrap();
    for index in 0..80 {
        store
            .create_entry(
                &format!("common token body {index}"),
                Some(&format!("Note {index}")),
            )
            .unwrap();
    }

    let hits = store.search("common token", 60).unwrap();
    assert_eq!(hits.len(), 60);
    let unique: HashSet<i64> = hits.iter().map(|hit| hit.entry.id).collect();
    assert_eq!(unique.len(), 60);

    let first: Vec<i64> = hits.iter().map(|hit| hit.entry.id).collect();
    for _ in 0..3 {
        assert_eq!(ids(&store, "common token", 60), first);
    }
    assert_eq!(store.search("common token", 10).unwrap().len(), 10);
}

#[test]
fn highlight_ranges_cover_phrases_tokens_and_unicode() {
    assert_eq!(
        match_ranges("Git release workflow", "release work"),
        vec![(4, 16)]
    );
    assert_eq!(
        match_ranges("Git release workflow", "git workflow"),
        vec![(0, 3), (12, 20)]
    );
    assert_eq!(match_ranges("Café planning", "CAFÉ"), vec![(0, 5)]);
    assert_eq!(
        match_ranges("git push --force-with-lease", "--force-with-lease"),
        vec![(9, 27)]
    );
    assert_eq!(match_ranges("v1.2.0 release", "v1.2.0"), vec![(0, 6)]);
    assert!(match_ranges("abc", "zzz").is_empty());
    assert!(match_ranges("abc", "").is_empty());
}

#[test]
fn search_hits_include_highlights_and_center_snippets_on_matches() {
    let mut store = Store::open_in_memory().unwrap();
    let titled = store.create_entry("body", Some("Needle in title")).unwrap();
    let hits = store.search("needle", 10).unwrap();
    assert_eq!(hits[0].entry.id, titled.id);
    assert_eq!(hits[0].tier, MatchTier::TitlePrefix);
    assert_eq!(hits[0].title_highlights, vec![(0, 6)]);

    let prefix = "filler ".repeat(40);
    let content = format!("{prefix}needle appears here {}", "tail ".repeat(40));
    let long = store.create_entry(&content, Some("Long note")).unwrap();
    let hits = store.search("needle", 10).unwrap();
    let hit = hits.iter().find(|hit| hit.entry.id == long.id).unwrap();
    assert!(hit.snippet.contains("needle"));
    assert!(hit.snippet.starts_with('…'));
    assert!(!hit.snippet_highlights.is_empty());
    for &(start, end) in &hit.snippet_highlights {
        assert!(hit.snippet.is_char_boundary(start));
        assert!(hit.snippet.is_char_boundary(end));
        assert_eq!(&hit.snippet[start..end], "needle");
    }
}

#[test]
fn migration_from_v1_backfills_and_keeps_search_indexes_in_sync() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("legacy.db");
    {
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch(include_str!("../migrations/0001_init.sql"))
            .unwrap();
        conn.execute_batch("PRAGMA user_version = 1;").unwrap();
        conn.execute(
            "INSERT INTO entries (title, content, pinned, created_at, updated_at)
             VALUES (?1, ?2, 0, 1, 1)",
            rusqlite::params![
                "Legacy release workflow",
                "git push --force-with-lease origin/main"
            ],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO entries (title, content, pinned, created_at, updated_at)
             VALUES (?1, ?2, 0, 2, 2)",
            rusqlite::params!["Café planning notes", "old body"],
        )
        .unwrap();
    }

    let mut store = Store::open(&path).unwrap();
    let version: i64 = rusqlite::Connection::open(&path)
        .unwrap()
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .unwrap();
    assert_eq!(version, 2);

    assert_eq!(
        store.search("Legacy release workflow", 10).unwrap()[0].tier,
        MatchTier::ExactTitle
    );
    assert_eq!(
        store.search("legacy release", 10).unwrap()[0].tier,
        MatchTier::TitlePrefix
    );
    assert_eq!(
        store.search("release work", 10).unwrap()[0].tier,
        MatchTier::TitleSubstring
    );
    assert_eq!(
        store.search("CAFÉ", 10).unwrap()[0].tier,
        MatchTier::TitlePrefix
    );
    assert_eq!(
        store.search("--force-with-lease", 10).unwrap()[0].tier,
        MatchTier::Content
    );

    // Updates keep title_fold, the trigram index and FTS in sync.
    let id = store.search("Legacy release workflow", 10).unwrap()[0]
        .entry
        .id;
    store
        .update_entry(id, "Renamed roadmap", "fresh body")
        .unwrap();
    assert!(store
        .search("Legacy release workflow", 10)
        .unwrap()
        .is_empty());
    assert_eq!(
        store.search("renamed road", 10).unwrap()[0].tier,
        MatchTier::TitlePrefix
    );
    assert_eq!(
        store.search("roadmap", 10).unwrap()[0].tier,
        MatchTier::TitleSubstring
    );

    // Deletes remove the entry from every index.
    store.delete_entry(id).unwrap();
    assert!(store.search("roadmap", 10).unwrap().is_empty());
    drop(store);

    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute(
        "INSERT INTO entries_fts(entries_fts) VALUES('integrity-check')",
        [],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO entries_title_trgm(entries_title_trgm) VALUES('integrity-check')",
        [],
    )
    .unwrap();
}
