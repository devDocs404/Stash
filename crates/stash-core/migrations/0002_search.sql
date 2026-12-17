-- Search performance and ranking support.
--
-- `title_fold` stores the Unicode-lowercased title so exact and prefix title
-- matches can use an index. It is maintained by the application and backfilled
-- once by the migration runner for databases created before this migration.
ALTER TABLE entries ADD COLUMN title_fold TEXT NOT NULL DEFAULT '';

-- The old indexes could not satisfy `ORDER BY pinned DESC, updated_at DESC,
-- id DESC` without a temporary sort. One composite index now covers recent
-- lists, tag-only lists and pinned lookups.
DROP INDEX IF EXISTS idx_entries_recent;
DROP INDEX IF EXISTS idx_entries_pinned;

CREATE INDEX idx_entries_pinned_recent ON entries(pinned, updated_at, id);
CREATE INDEX idx_entries_title_fold ON entries(title_fold);

-- Trigram index over folded titles for fast partial-title (substring) search,
-- including punctuation-heavy queries and queries with no matches.
-- Its sync triggers are created by the migration runner after the one-time
-- title_fold backfill, so the backfill cannot fire them against an empty index.
CREATE VIRTUAL TABLE entries_title_trgm USING fts5(
  title_fold,
  content = 'entries',
  content_rowid = 'id',
  tokenize = 'trigram'
);
