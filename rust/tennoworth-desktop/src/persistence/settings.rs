use super::{guard, Db};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

fn read(conn: &Connection, key: &str) -> rusqlite::Result<Option<String>> {
    conn.query_row("SELECT value FROM setting WHERE key = ?1", [key], |r| {
        r.get(0)
    })
    .optional()
}

fn write(conn: &Connection, key: &str, value: &str) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO setting (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        (key, value),
    )?;
    Ok(())
}

impl Db {
    pub fn get_setting(&self, key: &str) -> rusqlite::Result<Option<String>> {
        read(&guard(&self.conn), key)
    }

    pub fn set_setting(&self, key: &str, value: &str) -> rusqlite::Result<()> {
        write(&guard(&self.conn), key, value)
    }

    /// Stores the rows `rows` answers for the value now under `key`: every one
    /// of them or, when it refuses or a write fails, none. Nothing else can
    /// write between that read and the commit. `rows` must not use this store.
    pub fn change_settings(
        &self,
        key: &str,
        rows: impl FnOnce(Option<String>) -> Result<Vec<(&'static str, String)>, String>,
    ) -> Result<(), String> {
        let mut conn = guard(&self.conn);
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| e.to_string())?;
        let stored = read(&tx, key).map_err(|e| e.to_string())?;
        for (key, value) in rows(stored)? {
            write(&tx, key, &value).map_err(|e| e.to_string())?;
        }
        tx.commit().map_err(|e| e.to_string())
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
