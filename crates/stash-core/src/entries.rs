use rusqlite::{params, Row};

use crate::db::Store;
use crate::error::{now_ms, Error, Result};
use crate::hash::content_hash;
use crate::model::Entry;
use crate::title::{derive_title, fold_title};

pub(crate) const ENTRY_COLUMNS: &str = "id, title, content, pinned, created_at, updated_at";

pub(crate) fn entry_from_row(row: &Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: row.get(0)?,
        title: row.get(1)?,
        content: row.get(2)?,
        pinned: row.get::<_, i64>(3)? != 0,
        created_at: row.get(4)?,
        updated_at: row.get(5)?,
    })
}

fn resolve_title(title: Option<&str>, content: &str) -> Result<String> {
    let explicit = title
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);

    match explicit {
        Some(title) => Ok(title),
        None => {
            if content.trim().is_empty() {
                Err(Error::InvalidInput(
                    "an entry needs a title or some content".to_string(),
                ))
            } else {
                Ok(derive_title(content))
            }
        }
    }
}

fn normalize_tag(name: &str) -> Result<String> {
    let cleaned = name
        .trim()
        .trim_start_matches('#')
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("-")
        .to_lowercase();
    if cleaned.is_empty() {
        return Err(Error::InvalidInput("tag name is empty".to_string()));
    }
    if cleaned.chars().count() > 40 {
        return Err(Error::InvalidInput("tag name is too long".to_string()));
    }
    Ok(cleaned)
}

impl Store {
    pub fn create_entry(&mut self, content: &str, title: Option<&str>) -> Result<Entry> {
        let title = resolve_title(title, content)?;
        let hash = content_hash(content);
        let now = now_ms();

        self.conn.execute(
            "INSERT INTO entries
                (title, title_fold, content, content_hash, pinned, created_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, 0, ?5, ?5)",
            params![title, fold_title(&title), content, hash, now],
        )?;
        let id = self.conn.last_insert_rowid();
        self.get_entry(id)?.ok_or(Error::NotFound(id))
    }

    pub fn update_entry(&mut self, id: i64, title: &str, content: &str) -> Result<Entry> {
        let title = if title.trim().is_empty() {
            if content.trim().is_empty() {
                return Err(Error::InvalidInput(
                    "an entry needs a title or some content".to_string(),
                ));
            }
            derive_title(content)
        } else {
            title.trim().to_string()
        };
        let hash = content_hash(content);
        let now = now_ms();

        let changed = self.conn.execute(
            "UPDATE entries
             SET title = ?1, title_fold = ?2, content = ?3, content_hash = ?4, updated_at = ?5
             WHERE id = ?6",
            params![title, fold_title(&title), content, hash, now, id],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        self.get_entry(id)?.ok_or(Error::NotFound(id))
    }

    pub fn delete_entry(&mut self, id: i64) -> Result<()> {
        let changed = self
            .conn
            .execute("DELETE FROM entries WHERE id = ?1", params![id])?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        Ok(())
    }

    pub fn get_entry(&self, id: i64) -> Result<Option<Entry>> {
        use rusqlite::OptionalExtension;

        let sql = format!("SELECT {ENTRY_COLUMNS} FROM entries WHERE id = ?1");
        Ok(self
            .conn
            .query_row(&sql, params![id], entry_from_row)
            .optional()?)
    }

    pub fn recent_entries(&self, limit: usize) -> Result<Vec<Entry>> {
        let sql = format!(
            "SELECT {ENTRY_COLUMNS} FROM entries
             ORDER BY pinned DESC, updated_at DESC, id DESC
             LIMIT ?1"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(params![limit as i64], entry_from_row)?;
        let mut entries = Vec::new();
        for row in rows {
            entries.push(row?);
        }
        Ok(entries)
    }

    pub fn count_entries(&self) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT COUNT(*) FROM entries", [], |row| row.get(0))?)
    }

    pub fn find_duplicate(&self, content: &str, exclude: Option<i64>) -> Result<Option<Entry>> {
        use rusqlite::OptionalExtension;

        let Some(hash) = content_hash(content) else {
            return Ok(None);
        };
        let sql = format!(
            "SELECT {ENTRY_COLUMNS} FROM entries
             WHERE content_hash = ?1 AND (?2 IS NULL OR id != ?2)
             ORDER BY updated_at DESC, id DESC
             LIMIT 1"
        );
        Ok(self
            .conn
            .query_row(&sql, params![hash, exclude], entry_from_row)
            .optional()?)
    }

    pub fn set_pinned(&mut self, id: i64, pinned: bool) -> Result<()> {
        let changed = self.conn.execute(
            "UPDATE entries SET pinned = ?1 WHERE id = ?2",
            params![if pinned { 1 } else { 0 }, id],
        )?;
        if changed == 0 {
            return Err(Error::NotFound(id));
        }
        Ok(())
    }

    pub fn add_tag(&mut self, entry_id: i64, name: &str) -> Result<()> {
        let name = normalize_tag(name)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "INSERT OR IGNORE INTO tags (name) VALUES (?1)",
            params![name],
        )?;
        tx.execute(
            "INSERT OR IGNORE INTO entry_tags (entry_id, tag_id)
             SELECT ?1, id FROM tags WHERE name = ?2 COLLATE NOCASE",
            params![entry_id, name],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn remove_tag(&mut self, entry_id: i64, name: &str) -> Result<()> {
        let name = normalize_tag(name)?;
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM entry_tags
             WHERE entry_id = ?1
               AND tag_id IN (SELECT id FROM tags WHERE name = ?2 COLLATE NOCASE)",
            params![entry_id, name],
        )?;
        tx.execute(
            "DELETE FROM tags
             WHERE NOT EXISTS (SELECT 1 FROM entry_tags WHERE entry_tags.tag_id = tags.id)",
            [],
        )?;
        tx.commit()?;
        Ok(())
    }

    pub fn tags_for(&self, entry_id: i64) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT tags.name FROM tags
             JOIN entry_tags ON entry_tags.tag_id = tags.id
             WHERE entry_tags.entry_id = ?1
             ORDER BY tags.name COLLATE NOCASE",
        )?;
        let rows = stmt.query_map(params![entry_id], |row| row.get::<_, String>(0))?;
        let mut tags = Vec::new();
        for row in rows {
            tags.push(row?);
        }
        Ok(tags)
    }
}
