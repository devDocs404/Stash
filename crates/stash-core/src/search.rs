use std::collections::{HashMap, HashSet};

use rusqlite::{params, params_from_iter, Row};

use crate::db::Store;
use crate::entries::{entry_from_row, ENTRY_COLUMNS};
use crate::error::Result;
use crate::model::{Entry, MatchTier, SearchHit};
use crate::title::fold_title;

const SNIPPET_CHARS: usize = 120;
/// How many top-bm25 content candidates are considered before final ordering.
const CONTENT_CANDIDATE_LIMIT: usize = 240;
/// How many phrase matches are added on top of the bm25 candidates.
const PHRASE_CANDIDATE_LIMIT: usize = 120;
/// Pinned entries are few in practice; scanning them guarantees they are never
/// pushed out of the content candidate window by bm25.
const PINNED_SCAN_LIMIT: usize = 5_000;
/// Maximum highlight ranges produced for one string.
const MAX_HIGHLIGHTS: usize = 32;

struct RankedHit {
    hit: SearchHit,
    literal: bool,
    phrase: bool,
    relevance: f64,
}

struct ContentCandidate {
    entry: Entry,
    relevance: f64,
    literal: bool,
    phrase: bool,
}

impl Store {
    /// Search entries using deterministic tiers:
    /// exact title > title prefix > title substring > content match.
    ///
    /// Within a tier: pinned first, then literal phrase matches, then
    /// relevance (bm25 for content, a small deterministic score for pinned
    /// entries), then most recently updated, then highest id.
    ///
    /// Supports `tag:name` filters anywhere in the query. Text queries use
    /// FTS5 prefix matching; punctuation-only queries fall back to a literal
    /// substring scan. Results are always de-duplicated by entry id.
    pub fn search(&self, query: &str, limit: usize) -> Result<Vec<SearchHit>> {
        if limit == 0 {
            return Ok(Vec::new());
        }

        let raw = query.trim();
        if raw.is_empty() {
            return self.recent_hits(limit);
        }

        let (tags, text) = parse_filters(raw);
        if text.is_empty() {
            if tags.is_empty() {
                return self.recent_hits(limit);
            }
            return self.entries_with_tags(&tags, limit);
        }

        let terms = highlight_terms(raw);
        let folded = fold_title(&text);
        let tokens = fts_tokens(&text);
        let tokens_lower: Vec<String> = tokens.iter().map(|t| t.to_lowercase()).collect();
        let fts_query = build_fts_query(&tokens);

        // --- Title tiers that can be answered from an index ------------------
        let exact = self.title_tier_hits(&folded, TitleTier::Exact, &tags, limit)?;
        if exact.len() >= limit {
            return Ok(exact
                .into_iter()
                .map(|entry| make_hit(entry, MatchTier::ExactTitle, &terms))
                .collect());
        }
        let prefix = self.title_tier_hits(&folded, TitleTier::Prefix, &tags, limit)?;
        if exact.len() + prefix.len() >= limit {
            let mut hits: Vec<SearchHit> = Vec::with_capacity(limit);
            hits.extend(
                exact
                    .into_iter()
                    .map(|entry| make_hit(entry, MatchTier::ExactTitle, &terms)),
            );
            hits.extend(
                prefix
                    .into_iter()
                    .map(|entry| make_hit(entry, MatchTier::TitlePrefix, &terms)),
            );
            hits.truncate(limit);
            return Ok(hits);
        }

        let mut results: HashMap<i64, RankedHit> = HashMap::new();
        for entry in exact {
            let hit = make_hit(entry, MatchTier::ExactTitle, &terms);
            results.insert(
                hit.entry.id,
                RankedHit {
                    hit,
                    literal: false,
                    phrase: false,
                    relevance: 0.0,
                },
            );
        }
        for entry in prefix {
            let hit = make_hit(entry, MatchTier::TitlePrefix, &terms);
            results.insert(
                hit.entry.id,
                RankedHit {
                    hit,
                    literal: false,
                    phrase: false,
                    relevance: 0.0,
                },
            );
        }

        // --- Content matches -------------------------------------------------
        // If a token query has no FTS matches at all, no title can match either
        // (titles are indexed in the same FTS table), so the substring scan can
        // be skipped entirely.
        let mut fts_has_any = true;
        if let Some(fts_query) = &fts_query {
            if tags.is_empty() {
                let (candidates, has_any) =
                    self.content_candidates(fts_query, &tokens, &tokens_lower, &folded, limit)?;
                fts_has_any = has_any;
                for candidate in candidates {
                    let hit = make_hit(candidate.entry, MatchTier::Content, &terms);
                    results.entry(hit.entry.id).or_insert(RankedHit {
                        hit,
                        literal: candidate.literal,
                        phrase: candidate.phrase,
                        relevance: candidate.relevance,
                    });
                }
            } else {
                fts_has_any = self.fts_has_match(fts_query)?;
                if fts_has_any {
                    for (entry, score) in self.tagged_content_hits(fts_query, &tags, limit)? {
                        let literal = contains_phrase(&entry, &folded);
                        let phrase = tokens.len() == 1 || literal;
                        let hit = make_hit(entry, MatchTier::Content, &terms);
                        results.entry(hit.entry.id).or_insert(RankedHit {
                            hit,
                            literal,
                            phrase,
                            relevance: score,
                        });
                    }
                }
            }
        } else {
            // Punctuation-only query: no FTS tokens exist, so scan literally.
            // Case folding is unnecessary because the query has no letters.
            for entry in self.tokenless_content_hits(&text, &tags, limit)? {
                let hit = make_hit(entry, MatchTier::Content, &terms);
                results.entry(hit.entry.id).or_insert(RankedHit {
                    hit,
                    literal: true,
                    phrase: true,
                    relevance: 0.0,
                });
            }
        }

        // --- Partial title matches -------------------------------------------
        // ASCII tokenization matches FTS5 exactly, so a zero-match FTS query
        // guarantees zero title matches. For non-ASCII text, keep the title
        // checks to stay safe across tokenizer edge cases.
        if fts_has_any || !text.is_ascii() {
            for entry in self.title_tier_hits(&folded, TitleTier::Substring, &tags, limit)? {
                let hit = make_hit(entry, MatchTier::TitleSubstring, &terms);
                results.insert(
                    hit.entry.id,
                    RankedHit {
                        hit,
                        literal: false,
                        phrase: false,
                        relevance: 0.0,
                    },
                );
            }
        }

        let mut hits: Vec<RankedHit> = results.into_values().collect();
        hits.sort_by(|a, b| {
            a.hit
                .tier
                .cmp(&b.hit.tier)
                .then_with(|| b.hit.entry.pinned.cmp(&a.hit.entry.pinned))
                .then_with(|| b.literal.cmp(&a.literal))
                .then_with(|| b.phrase.cmp(&a.phrase))
                .then_with(|| a.relevance.total_cmp(&b.relevance))
                .then_with(|| b.hit.entry.updated_at.cmp(&a.hit.entry.updated_at))
                .then_with(|| b.hit.entry.id.cmp(&a.hit.entry.id))
        });
        hits.truncate(limit);
        Ok(hits.into_iter().map(|ranked| ranked.hit).collect())
    }

    fn recent_hits(&self, limit: usize) -> Result<Vec<SearchHit>> {
        let entries = self.recent_entries(limit)?;
        Ok(entries
            .into_iter()
            .map(|entry| make_hit(entry, MatchTier::Recent, &[]))
            .collect())
    }

    fn entries_with_tags(&self, tags: &[String], limit: usize) -> Result<Vec<SearchHit>> {
        let tag_clause = tag_exists_clause(tags.len());
        let sql = format!(
            "SELECT {ENTRY_COLUMNS} FROM entries
             WHERE 1 = 1{tag_clause}
             ORDER BY pinned DESC, updated_at DESC, id DESC
             LIMIT {limit}"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(tags.iter()), entry_from_row)?;
        let mut hits = Vec::new();
        for row in rows {
            hits.push(make_hit(row?, MatchTier::Content, &[]));
        }
        Ok(hits)
    }

    fn fts_has_match(&self, fts_query: &str) -> Result<bool> {
        let found: i64 = self.conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM entries_fts WHERE entries_fts MATCH ?1)",
            params![fts_query],
            |row| row.get(0),
        )?;
        Ok(found != 0)
    }

    fn title_tier_hits(
        &self,
        folded: &str,
        tier: TitleTier,
        tags: &[String],
        limit: usize,
    ) -> Result<Vec<Entry>> {
        let tag_clause = tag_exists_clause(tags.len());
        let mut bind: Vec<String> = Vec::new();
        let sql = match tier {
            TitleTier::Exact => {
                bind.push(folded.to_string());
                format!(
                    "SELECT {ENTRY_COLUMNS} FROM entries
                     WHERE title_fold = ?{tag_clause}
                     ORDER BY pinned DESC, updated_at DESC, id DESC
                     LIMIT {limit}"
                )
            }
            TitleTier::Prefix => match prefix_upper_bound(folded) {
                Some(upper) => {
                    bind.push(folded.to_string());
                    bind.push(upper);
                    bind.push(folded.to_string());
                    format!(
                        "SELECT {ENTRY_COLUMNS} FROM entries
                         WHERE title_fold >= ? AND title_fold < ? AND title_fold != ?{tag_clause}
                         ORDER BY pinned DESC, updated_at DESC, id DESC
                         LIMIT {limit}"
                    )
                }
                None => {
                    for _ in 0..4 {
                        bind.push(folded.to_string());
                    }
                    format!(
                        "SELECT {ENTRY_COLUMNS} FROM entries
                         WHERE title_fold >= ?
                           AND substr(title_fold, 1, length(?)) = ?
                           AND title_fold != ?{tag_clause}
                         ORDER BY pinned DESC, updated_at DESC, id DESC
                         LIMIT {limit}"
                    )
                }
            },
            TitleTier::Substring => {
                let char_count = folded.chars().count();
                let has_punctuation = folded
                    .chars()
                    .any(|c| !c.is_alphanumeric() && !c.is_whitespace());
                // The trigram index is excellent for selective or punctuated
                // queries. Very short common substrings are faster with the
                // ordered index scan, which stops as soon as `limit` rows match.
                let use_trigram = char_count >= 3 && (has_punctuation || char_count >= 6);
                if use_trigram {
                    bind.push(quote_fts_phrase(folded));
                    bind.push(folded.to_string());
                    bind.push(folded.to_string());
                    bind.push(folded.to_string());
                    format!(
                        "SELECT {ENTRY_COLUMNS} FROM entries
                         WHERE id IN (SELECT rowid FROM entries_title_trgm
                                      WHERE entries_title_trgm MATCH ?)
                           AND title_fold != ?
                           AND substr(title_fold, 1, length(?)) != ?{tag_clause}
                         ORDER BY pinned DESC, updated_at DESC, id DESC
                         LIMIT {limit}"
                    )
                } else {
                    for _ in 0..4 {
                        bind.push(folded.to_string());
                    }
                    format!(
                        "SELECT {ENTRY_COLUMNS} FROM entries
                         WHERE instr(title_fold, ?) > 0
                           AND title_fold != ?
                           AND substr(title_fold, 1, length(?)) != ?{tag_clause}
                         ORDER BY pinned DESC, updated_at DESC, id DESC
                         LIMIT {limit}"
                    )
                }
            }
        };
        bind.extend(tags.iter().cloned());
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind.iter()), entry_from_row)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    /// Content candidates for a query without tag filters.
    ///
    /// Returns `(candidates, has_any_fts_match)`. Candidates combine:
    /// - the top bm25 matches (or recent matches for a single-character query),
    /// - the top phrase matches for multi-token queries,
    /// - all pinned entries that match the query tokens.
    fn content_candidates(
        &self,
        fts_query: &str,
        tokens: &[String],
        tokens_lower: &[String],
        folded_text: &str,
        limit: usize,
    ) -> Result<(Vec<ContentCandidate>, bool)> {
        let candidate_limit = CONTENT_CANDIDATE_LIMIT.max(limit.saturating_mul(4));
        let phrase_limit = PHRASE_CANDIDATE_LIMIT.max(limit);
        let single_token = tokens.len() == 1;
        let single_short = single_token && tokens[0].chars().count() <= 1;

        let mut by_id: HashMap<i64, ContentCandidate> = HashMap::new();
        let mut has_any = false;

        if single_short {
            // A one-character prefix matches a huge fraction of the index;
            // bm25 scoring is expensive and not very meaningful here. Take the
            // most recent matches instead, which FTS5 can return very quickly.
            let sql = "SELECT entries.id, entries.title, entries.content, entries.pinned,
                              entries.created_at, entries.updated_at
                       FROM entries
                       JOIN (SELECT rowid AS id FROM entries_fts
                             WHERE entries_fts MATCH ?1
                             ORDER BY rowid DESC
                             LIMIT ?2) f ON entries.id = f.id
                       ORDER BY entries.updated_at DESC, entries.id DESC
                       LIMIT ?2";
            let mut stmt = self.conn.prepare(sql)?;
            let rows =
                stmt.query_map(params![fts_query, candidate_limit as i64], entry_from_row)?;
            for row in rows {
                let entry = row?;
                has_any = true;
                if entry.pinned {
                    continue;
                }
                let literal = contains_phrase(&entry, folded_text);
                by_id.insert(
                    entry.id,
                    ContentCandidate {
                        entry,
                        relevance: 0.0,
                        literal,
                        phrase: true,
                    },
                );
            }
        } else {
            let sql = "SELECT entries.id, entries.title, entries.content, entries.pinned,
                              entries.created_at, entries.updated_at, f.score
                       FROM entries
                       JOIN (SELECT rowid AS id, bm25(entries_fts, 10.0, 1.0) AS score
                             FROM entries_fts
                             WHERE entries_fts MATCH ?1
                             ORDER BY score
                             LIMIT ?2) f ON entries.id = f.id
                       ORDER BY f.score ASC, entries.updated_at DESC, entries.id DESC
                       LIMIT ?2";
            let mut stmt = self.conn.prepare(sql)?;
            let rows = stmt.query_map(
                params![fts_query, candidate_limit as i64],
                entry_and_score_from_row,
            )?;
            for row in rows {
                let (entry, score) = row?;
                has_any = true;
                if entry.pinned {
                    continue;
                }
                let literal = contains_phrase(&entry, folded_text);
                let phrase = single_token || literal;
                by_id.insert(
                    entry.id,
                    ContentCandidate {
                        entry,
                        relevance: score,
                        literal,
                        phrase,
                    },
                );
            }
        }

        if !has_any {
            return Ok((Vec::new(), false));
        }

        // Phrase matches for multi-token queries are guaranteed a slot even if
        // their bm25 score would place them outside the candidate window.
        if !single_token {
            if let Some(phrase_query) = build_phrase_query(tokens) {
                let sql = "SELECT rowid, bm25(entries_fts, 10.0, 1.0) AS score
                           FROM entries_fts
                           WHERE entries_fts MATCH ?1
                           ORDER BY score
                           LIMIT ?2";
                let mut stmt = self.conn.prepare(sql)?;
                let rows = stmt.query_map(params![phrase_query, phrase_limit as i64], |row| {
                    Ok((row.get::<_, i64>(0)?, row.get::<_, f64>(1)?))
                })?;
                let mut phrase_scores: HashMap<i64, f64> = HashMap::new();
                let mut missing: Vec<i64> = Vec::new();
                for row in rows {
                    let (id, score) = row?;
                    phrase_scores.insert(id, score);
                    if let Some(candidate) = by_id.get_mut(&id) {
                        candidate.phrase = true;
                        if score < candidate.relevance {
                            candidate.relevance = score;
                        }
                    } else {
                        missing.push(id);
                    }
                }
                if !missing.is_empty() {
                    for entry in self.entries_by_ids(&missing)? {
                        if entry.pinned {
                            continue;
                        }
                        let literal = contains_phrase(&entry, folded_text);
                        let relevance = phrase_scores.get(&entry.id).copied().unwrap_or(0.0);
                        by_id.insert(
                            entry.id,
                            ContentCandidate {
                                entry,
                                relevance,
                                literal,
                                phrase: true,
                            },
                        );
                    }
                }
            }
        }

        // Pinned entries: scan them directly so a weak bm25 score can never
        // push a pinned match out of the candidate window.
        let pinned_sql = format!(
            "SELECT {ENTRY_COLUMNS} FROM entries
             WHERE pinned = 1
             ORDER BY updated_at DESC, id DESC
             LIMIT ?1"
        );
        let mut pinned_stmt = self.conn.prepare(&pinned_sql)?;
        let pinned_rows =
            pinned_stmt.query_map(params![PINNED_SCAN_LIMIT as i64], entry_from_row)?;
        let lps = build_kmp(tokens_lower);
        for row in pinned_rows {
            let entry = row?;
            if !entry_matches_tokens(&entry, tokens_lower) {
                continue;
            }
            let literal = contains_phrase(&entry, folded_text);
            let (token_phrase, relevance) = token_phrase_and_relevance(&entry, tokens_lower, &lps);
            let phrase = single_token || literal || token_phrase;
            by_id.insert(
                entry.id,
                ContentCandidate {
                    entry,
                    relevance,
                    literal,
                    phrase,
                },
            );
        }

        Ok((by_id.into_values().collect(), has_any))
    }

    /// Content matches when tag filters are present. The tag filter is applied
    /// inside the FTS query so tagged matches outside a candidate window are
    /// never lost.
    fn tagged_content_hits(
        &self,
        fts_query: &str,
        tags: &[String],
        limit: usize,
    ) -> Result<Vec<(Entry, f64)>> {
        let tag_clause = tag_exists_clause(tags.len());
        let sql = format!(
            "SELECT entries.id, entries.title, entries.content, entries.pinned,
                    entries.created_at, entries.updated_at,
                    bm25(entries_fts, 10.0, 1.0) AS score
             FROM entries_fts
             JOIN entries ON entries.id = entries_fts.rowid
             WHERE entries_fts MATCH ?1{tag_clause}
             ORDER BY entries.pinned DESC, score ASC, entries.updated_at DESC, entries.id DESC
             LIMIT {limit}"
        );
        let mut bind: Vec<String> = Vec::with_capacity(1 + tags.len());
        bind.push(fts_query.to_string());
        bind.extend(tags.iter().cloned());
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind.iter()), entry_and_score_from_row)?;
        let mut hits = Vec::new();
        for row in rows {
            hits.push(row?);
        }
        Ok(hits)
    }

    fn tokenless_content_hits(
        &self,
        text: &str,
        tags: &[String],
        limit: usize,
    ) -> Result<Vec<Entry>> {
        let tag_clause = tag_exists_clause(tags.len());
        // Title matches are handled by the title substring tier; this query
        // only needs to find the query inside content.
        let sql = format!(
            "SELECT {ENTRY_COLUMNS} FROM entries
             WHERE instr(content, ?) > 0{tag_clause}
             ORDER BY pinned DESC, updated_at DESC, id DESC
             LIMIT {limit}"
        );
        let mut bind: Vec<String> = Vec::with_capacity(1 + tags.len());
        bind.push(text.to_string());
        bind.extend(tags.iter().cloned());
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(bind.iter()), entry_from_row)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    fn entries_by_ids(&self, ids: &[i64]) -> Result<Vec<Entry>> {
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let placeholders = vec!["?"; ids.len()].join(",");
        let sql = format!("SELECT {ENTRY_COLUMNS} FROM entries WHERE id IN ({placeholders})");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(ids.iter()), entry_from_row)?;
        let mut entries = Vec::with_capacity(ids.len());
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }
}

#[derive(Clone, Copy)]
enum TitleTier {
    Exact,
    Prefix,
    Substring,
}

fn entry_and_score_from_row(row: &Row<'_>) -> rusqlite::Result<(Entry, f64)> {
    let entry = entry_from_row(row)?;
    let score = row.get::<_, f64>(6)?;
    Ok((entry, score))
}

fn parse_filters(raw: &str) -> (Vec<String>, String) {
    let mut tags = Vec::new();
    let mut words = Vec::new();

    for token in raw.split_whitespace() {
        if let Some(rest) = token.strip_prefix("tag:") {
            let name = rest.trim().trim_start_matches('#').to_lowercase();
            if !name.is_empty() && !tags.contains(&name) {
                tags.push(name);
            }
        } else {
            words.push(token);
        }
    }

    (tags, words.join(" "))
}

fn tag_exists_clause(tag_count: usize) -> String {
    let mut clause = String::new();
    for _ in 0..tag_count {
        clause.push_str(
            " AND EXISTS (SELECT 1 FROM entry_tags et JOIN tags t ON t.id = et.tag_id
               WHERE et.entry_id = entries.id AND t.name = ? COLLATE NOCASE)",
        );
    }
    clause
}

/// Smallest string that sorts after every string starting with `prefix`.
/// Returns `None` when the prefix consists only of the maximum scalar value.
fn prefix_upper_bound(prefix: &str) -> Option<String> {
    let mut chars: Vec<char> = prefix.chars().collect();
    while let Some(last) = chars.pop() {
        if let Some(next) = char::from_u32(last as u32 + 1) {
            chars.push(next);
            return Some(chars.into_iter().collect());
        }
    }
    None
}

/// Quote a string as an FTS5 phrase, doubling embedded double quotes.
fn quote_fts_phrase(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        if c == '"' {
            out.push('"');
        }
        out.push(c);
    }
    out.push('"');
    out
}

/// Split a query term into FTS-friendly alphanumeric tokens.
/// This mirrors the `unicode61` tokenizer's punctuation splitting.
fn fts_tokens(text: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();

    for c in text.chars() {
        if c.is_alphanumeric() {
            current.push(c);
        } else if !current.is_empty() {
            tokens.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        tokens.push(current);
    }
    tokens
}

fn build_fts_query(tokens: &[String]) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    let mut seen: HashSet<String> = HashSet::new();

    for token in tokens {
        // Tokens contain alphanumerics only, so quoting neutralises any FTS5
        // operator keywords such as AND/OR/NOT/NEAR.
        let key = token.to_lowercase();
        if !seen.insert(key) {
            continue;
        }
        parts.push(format!("\"{}\"*", token));
    }

    if parts.is_empty() {
        None
    } else {
        Some(parts.join(" AND "))
    }
}

fn build_phrase_query(tokens: &[String]) -> Option<String> {
    if tokens.len() < 2 {
        return None;
    }
    Some(format!("\"{}\"", tokens.join(" ")))
}

/// Scan lowercase alphanumeric tokens without allocating a token vector.
fn scan_tokens(text: &str, buf: &mut String, mut visit: impl FnMut(&str)) {
    buf.clear();
    for c in text.chars() {
        if c.is_alphanumeric() {
            for lower in c.to_lowercase() {
                buf.push(lower);
            }
        } else if !buf.is_empty() {
            visit(buf);
            buf.clear();
        }
    }
    if !buf.is_empty() {
        visit(buf);
    }
}

fn scan_token_mask(text: &str, tokens: &[String], mask: &mut u64, buf: &mut String) {
    scan_tokens(text, buf, |token| {
        for (index, query) in tokens.iter().enumerate() {
            let bit = 1u64 << index;
            if *mask & bit == 0 && token.starts_with(query.as_str()) {
                *mask |= bit;
            }
        }
    });
}

fn entry_matches_tokens(entry: &Entry, tokens_lower: &[String]) -> bool {
    if tokens_lower.is_empty() {
        return false;
    }
    if tokens_lower.len() > 64 {
        return entry_matches_tokens_slow(entry, tokens_lower);
    }
    let full = if tokens_lower.len() == 64 {
        u64::MAX
    } else {
        (1u64 << tokens_lower.len()) - 1
    };
    let mut mask = 0u64;
    let mut buf = String::new();
    scan_token_mask(&entry.title, tokens_lower, &mut mask, &mut buf);
    if mask != full {
        scan_token_mask(&entry.content, tokens_lower, &mut mask, &mut buf);
    }
    mask == full
}

fn entry_matches_tokens_slow(entry: &Entry, tokens_lower: &[String]) -> bool {
    let mut title = Vec::new();
    let mut content = Vec::new();
    let mut buf = String::new();
    scan_tokens(&entry.title, &mut buf, |token| {
        title.push(token.to_string())
    });
    scan_tokens(&entry.content, &mut buf, |token| {
        content.push(token.to_string())
    });
    tokens_lower.iter().all(|query| {
        title.iter().any(|t| t.starts_with(query.as_str()))
            || content.iter().any(|t| t.starts_with(query.as_str()))
    })
}

/// KMP failure table for exact token-sequence (phrase) matching.
fn build_kmp(pattern: &[String]) -> Vec<usize> {
    let mut lps = vec![0usize; pattern.len()];
    let mut len = 0usize;
    let mut index = 1usize;
    while index < pattern.len() {
        if pattern[index] == pattern[len] {
            len += 1;
            lps[index] = len;
            index += 1;
        } else if len > 0 {
            len = lps[len - 1];
        } else {
            lps[index] = 0;
            index += 1;
        }
    }
    lps
}

fn advance_kmp(token: &str, pattern: &[String], lps: &[usize], matched: &mut usize) -> bool {
    if pattern.is_empty() {
        return false;
    }
    while *matched > 0 && token != pattern[*matched].as_str() {
        *matched = lps[*matched - 1];
    }
    if token == pattern[*matched].as_str() {
        *matched += 1;
        if *matched == pattern.len() {
            *matched = lps[*matched - 1];
            return true;
        }
    }
    false
}

/// Returns `(contains_exact_token_phrase, relevance)` for a pinned entry.
/// Lower relevance is better; title hits weigh more than content hits.
fn token_phrase_and_relevance(
    entry: &Entry,
    tokens_lower: &[String],
    lps: &[usize],
) -> (bool, f64) {
    let mut title_mask = 0u64;
    let mut content_counts = vec![0usize; tokens_lower.len()];
    let mut phrase = false;
    let mut buf = String::new();

    let mut matched = 0usize;
    scan_tokens(&entry.title, &mut buf, |token| {
        for (index, query) in tokens_lower.iter().enumerate() {
            if index < 64 && token.starts_with(query.as_str()) {
                title_mask |= 1u64 << index;
            }
        }
        if advance_kmp(token, tokens_lower, lps, &mut matched) {
            phrase = true;
        }
    });

    matched = 0;
    scan_tokens(&entry.content, &mut buf, |token| {
        for (index, query) in tokens_lower.iter().enumerate() {
            if token.starts_with(query.as_str()) && content_counts[index] < 20 {
                content_counts[index] += 1;
            }
        }
        if advance_kmp(token, tokens_lower, lps, &mut matched) {
            phrase = true;
        }
    });

    let title_hits = title_mask.count_ones() as f64;
    let content_hits: usize = content_counts.iter().sum();
    let relevance = -(title_hits * 10.0 + content_hits as f64);
    (phrase, relevance)
}

fn contains_phrase(entry: &Entry, folded_text: &str) -> bool {
    if folded_text.is_empty() {
        return false;
    }
    if folded_text.is_ascii() {
        // Allocation-free case-insensitive search for the common ASCII case.
        // Non-ASCII bytes in the haystack can never equal an ASCII needle byte.
        contains_ascii_ci(&entry.title, folded_text)
            || contains_ascii_ci(&entry.content, folded_text)
    } else {
        fold_title(&entry.title).contains(folded_text)
            || fold_title(&entry.content).contains(folded_text)
    }
}

fn contains_ascii_ci(haystack: &str, needle_lower: &str) -> bool {
    let haystack = haystack.as_bytes();
    let needle = needle_lower.as_bytes();
    if needle.is_empty() {
        return true;
    }
    if needle.len() > haystack.len() {
        return false;
    }
    let first = needle[0];
    for start in 0..=haystack.len() - needle.len() {
        if haystack[start].to_ascii_lowercase() != first {
            continue;
        }
        let mut matched = true;
        for offset in 1..needle.len() {
            if haystack[start + offset].to_ascii_lowercase() != needle[offset] {
                matched = false;
                break;
            }
        }
        if matched {
            return true;
        }
    }
    false
}

fn make_hit(entry: Entry, tier: MatchTier, terms: &[String]) -> SearchHit {
    let snippet = snippet(&entry.content, terms);
    let title_highlights = match_ranges_with_terms(&entry.title, terms);
    let snippet_highlights = match_ranges_with_terms(&snippet, terms);
    SearchHit {
        entry,
        snippet,
        tier,
        title_highlights,
        snippet_highlights,
    }
}

/// Folded query terms used for snippet centering and UI highlighting.
/// Includes the full query text (so punctuation-heavy phrases highlight as a
/// unit) and each alphanumeric token.
pub fn highlight_terms(query: &str) -> Vec<String> {
    let (_, text) = parse_filters(query.trim());
    if text.is_empty() {
        return Vec::new();
    }
    let mut terms = Vec::new();
    let folded = fold_title(&text);
    if !folded.is_empty() {
        terms.push(folded);
    }
    for token in fts_tokens(&text) {
        let lower = token.to_lowercase();
        if !lower.is_empty() && !terms.contains(&lower) {
            terms.push(lower);
        }
    }
    terms
}

/// Byte ranges in `text` that match the query, case-insensitively. Ranges are
/// sorted, non-overlapping and suitable for drawing highlighted text runs.
pub fn match_ranges(text: &str, query: &str) -> Vec<(usize, usize)> {
    let terms = highlight_terms(query);
    match_ranges_with_terms(text, &terms)
}

fn match_ranges_with_terms(text: &str, terms: &[String]) -> Vec<(usize, usize)> {
    if text.is_empty() || terms.is_empty() {
        return Vec::new();
    }
    let (folded, map) = fold_with_map(text);
    let mut ranges: Vec<(usize, usize)> = Vec::new();
    for term in terms {
        if term.is_empty() {
            continue;
        }
        let mut count = 0usize;
        for (byte_idx, _) in folded.match_indices(term.as_str()) {
            let end_byte = byte_idx + term.len();
            if end_byte > folded.len() {
                continue;
            }
            let orig_start = map[byte_idx];
            let last_orig = map[end_byte - 1];
            let orig_end = last_orig + text[last_orig..].chars().next().map_or(0, |c| c.len_utf8());
            if orig_end > orig_start {
                ranges.push((orig_start, orig_end));
            }
            count += 1;
            if count >= MAX_HIGHLIGHTS {
                break;
            }
        }
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                if end > last.1 {
                    last.1 = end;
                }
                continue;
            }
        }
        merged.push((start, end));
    }
    merged.truncate(MAX_HIGHLIGHTS);
    merged
}

/// Lowercase `text` while remembering, for every byte of the folded string,
/// the byte offset of the original character that produced it.
fn fold_with_map(text: &str) -> (String, Vec<usize>) {
    let mut folded = String::with_capacity(text.len());
    let mut map: Vec<usize> = Vec::with_capacity(text.len() + 1);
    for (orig_idx, ch) in text.char_indices() {
        for lower in ch.to_lowercase() {
            let before = folded.len();
            folded.push(lower);
            let after = folded.len();
            for _ in before..after {
                map.push(orig_idx);
            }
        }
    }
    map.push(text.len());
    (folded, map)
}

fn snippet(content: &str, terms: &[String]) -> String {
    let collapsed = content.split_whitespace().collect::<Vec<_>>().join(" ");
    if collapsed.is_empty() {
        return String::new();
    }
    let chars: Vec<char> = collapsed.chars().collect();
    if chars.len() <= SNIPPET_CHARS {
        return collapsed;
    }

    // Center the preview window on the first match so content matches deep in
    // a long note are visible and can be highlighted.
    let (folded, map) = fold_with_map(&collapsed);
    let mut first_char: Option<usize> = None;
    for term in terms {
        if term.is_empty() {
            continue;
        }
        if let Some(byte_idx) = folded.find(term.as_str()) {
            let orig_byte = map[byte_idx];
            let char_idx = collapsed[..orig_byte].chars().count();
            first_char = Some(first_char.map_or(char_idx, |current| current.min(char_idx)));
        }
    }

    let start = match first_char {
        Some(idx) if idx > 40 => {
            let mut start = idx.saturating_sub(30);
            while start > 0 && !chars[start].is_whitespace() {
                start -= 1;
            }
            if start == 0 {
                0
            } else {
                start + 1
            }
        }
        _ => 0,
    };
    let end = (start + SNIPPET_CHARS).min(chars.len());
    let mut out = String::new();
    if start > 0 {
        out.push('…');
    }
    out.extend(&chars[start..end]);
    if end < chars.len() {
        out.push('…');
    }
    out
}
