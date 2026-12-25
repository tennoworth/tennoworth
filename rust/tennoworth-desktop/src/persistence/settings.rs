use super::{guard, Db};
use rusqlite::OptionalExtension;

impl Db {
    pub fn get_setting(&self, key: &str) -> rusqlite::Result<Option<String>> {
        let conn = guard(&self.conn);
        conn.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
            r.get(0)
        })
        .optional()
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        let conn = guard(&self.conn);
        conn.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            (key, value),
        )?;
        Ok(())
    }

    /// Store all of `rows` or none of them. The sharing choices go through here,
    /// so once it returns they survive a power cut.
    pub fn set_settings(&self, rows: &[(&str, String)]) -> rusqlite::Result<()> {
        let mut conn = guard(&self.conn);
        conn.pragma_update(None, "synchronous", "FULL")?;
        let stored = store_all(&mut conn, rows);
        let _ = conn.pragma_update(None, "synchronous", "NORMAL");
        stored
    }
}

fn store_all(conn: &mut rusqlite::Connection, rows: &[(&str, String)]) -> rusqlite::Result<()> {
    let tx = conn.transaction()?;
    for (key, value) in rows {
        tx.execute(
            "INSERT INTO setting (key, value) VALUES (?1, ?2)
                 ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            (key, value),
        )?;
    }
    tx.commit()
}
