use rusqlite::{params, OptionalExtension};

use crate::db::Store;
use crate::error::{now_ms, Result};
use crate::model::Draft;

impl Store {
    /// Save the single crash-recovery draft row.
    pub fn save_draft(&self, entry_id: Option<i64>, title: &str, content: &str) -> Result<()> {
        let now = now_ms();
        self.conn.execute(
            "INSERT INTO editor_draft (id, entry_id, title, content, updated_at)
             VALUES (1, ?1, ?2, ?3, ?4)
             ON CONFLICT(id) DO UPDATE SET
               entry_id = excluded.entry_id,
               title = excluded.title,
               content = excluded.content,
               updated_at = excluded.updated_at",
            params![entry_id, title, content, now],
        )?;
        Ok(())
    }

    pub fn load_draft(&self) -> Result<Option<Draft>> {
        Ok(self
            .conn
            .query_row(
                "SELECT entry_id, title, content, updated_at FROM editor_draft WHERE id = 1",
                [],
                |row| {
                    Ok(Draft {
                        entry_id: row.get(0)?,
                        title: row.get(1)?,
                        content: row.get(2)?,
                        updated_at: row.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn clear_draft(&self) -> Result<()> {
        self.conn
            .execute("DELETE FROM editor_draft WHERE id = 1", [])?;
        Ok(())
    }
}
