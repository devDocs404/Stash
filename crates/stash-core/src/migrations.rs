use rusqlite::{params, Connection};

use crate::error::{Error, Result};
use crate::title::fold_title;

/// Embedded migrations. Index + 1 is the schema version stored in
/// `PRAGMA user_version`.
pub const MIGRATIONS: &[&str] = &[
    include_str!("../migrations/0001_init.sql"),
    include_str!("../migrations/0002_search.sql"),
];

pub fn migrate(conn: &mut Connection) -> Result<()> {
    let current: i64 = conn.query_row("PRAGMA user_version", [], |row| row.get(0))?;
    let supported = MIGRATIONS.len() as i64;

    if current > supported {
        return Err(Error::SchemaTooNew {
            found: current,
            supported,
        });
    }

    for (index, sql) in MIGRATIONS.iter().enumerate() {
        let version = (index + 1) as i64;
        if version <= current {
            continue;
        }
        let tx = conn.transaction()?;
        tx.execute_batch(sql)?;
        tx.execute_batch(&format!("PRAGMA user_version = {version};"))?;
        tx.commit()?;
    }

    backfill_title_fold(conn)?;
    conn.execute_batch(TRIGRAM_TRIGGERS)?;
    Ok(())
}

/// Keeps the trigram title index in sync. Created after the one-time
/// `title_fold` backfill so the backfill updates cannot fire these triggers
/// against an index that has not been populated yet.
const TRIGRAM_TRIGGERS: &str = "
CREATE TRIGGER IF NOT EXISTS entries_title_trgm_ai AFTER INSERT ON entries BEGIN
  INSERT INTO entries_title_trgm(rowid, title_fold)
    VALUES (new.id, new.title_fold);
END;

CREATE TRIGGER IF NOT EXISTS entries_title_trgm_ad AFTER DELETE ON entries BEGIN
  INSERT INTO entries_title_trgm(entries_title_trgm, rowid, title_fold)
    VALUES ('delete', old.id, old.title_fold);
END;

CREATE TRIGGER IF NOT EXISTS entries_title_trgm_au AFTER UPDATE OF title_fold ON entries BEGIN
  INSERT INTO entries_title_trgm(entries_title_trgm, rowid, title_fold)
    VALUES ('delete', old.id, old.title_fold);
  INSERT INTO entries_title_trgm(rowid, title_fold)
    VALUES (new.id, new.title_fold);
END;
";

/// Fill `title_fold` for rows created before migration 0002. The index on
/// `title_fold` makes the "is there anything to do" check cheap on every open.
fn backfill_title_fold(conn: &mut Connection) -> Result<()> {
    let pending: i64 = conn.query_row(
        "SELECT COUNT(*) FROM entries WHERE title_fold = ''",
        [],
        |row| row.get(0),
    )?;
    if pending == 0 {
        return Ok(());
    }

    let rows: Vec<(i64, String)> = {
        let mut stmt = conn.prepare("SELECT id, title FROM entries WHERE title_fold = ''")?;
        let mapped = stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        let mut rows = Vec::with_capacity(pending as usize);
        for row in mapped {
            rows.push(row?);
        }
        rows
    };

    let tx = conn.transaction()?;
    {
        let mut update = tx.prepare("UPDATE entries SET title_fold = ?1 WHERE id = ?2")?;
        for (id, title) in rows {
            update.execute(params![fold_title(&title), id])?;
        }
    }
    // The trigram index was created empty by the SQL migration; rebuild it from
    // the freshly folded titles.
    tx.execute(
        "INSERT INTO entries_title_trgm(entries_title_trgm) VALUES ('rebuild')",
        [],
    )?;
    tx.commit()?;
    Ok(())
}
