//! The private inbox. Nothing here is ever published: the service only adds
//! to it, and the maintainer reads it with the binary's own commands.

use super::contract::{Kind, ValidReport};
use axum::http::StatusCode;
use jiff::Timestamp;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::Path;

const DAY: i64 = 24 * 60 * 60;
/// A picture and a Discord name are only useful while a report is being
/// worked on, and they are the most personal parts of one.
pub const KEEP_PRIVATE_DAYS: i64 = 90;
pub const KEEP_REPORT_DAYS: i64 = 365;
/// Far above what players send, and low enough that a flood fills neither the
/// disk nor the maintainer's day.
pub const MAX_REPORTS_PER_DAY: i64 = 100;
const MIB: i64 = 1024 * 1024;
/// Every day at both limits, for as long as pictures and text are kept, still
/// leaves the inbox room for the next report.
pub const MAX_PICTURE_BYTES_PER_DAY: i64 = 10 * MIB;
pub const MAX_TEXT_BYTES_PER_DAY: i64 = 2 * MIB;
pub const MAX_BYTES: i64 = 2048 * MIB;
/// Past this only words are kept: they are what a report is about.
const PICTURES_STOP_AT: i64 = 1792 * MIB;
const NEARLY_FULL_AT: i64 = 1536 * MIB;
/// How long a player can send a corrected copy of the same report.
const RESEND_WINDOW: i64 = DAY;

const PAGE: i64 = 4096;

pub const STATUSES: [&str; 4] = ["new", "planned", "fixed", "declined"];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: i64,
    pub code: Option<String>,
    pub received_at: i64,
    pub kind: String,
    pub surface: String,
    pub version: Option<String>,
    pub os: Option<String>,
    pub item: Option<String>,
    pub text: String,
    pub contact: Option<String>,
    pub picture_bytes: i64,
    pub status: String,
    pub issue: Option<i64>,
}

pub struct ManualReport {
    pub kind: Kind,
    pub item: Option<String>,
    pub contact: Option<String>,
    pub text: String,
}

pub struct Unannounced {
    pub newest: i64,
    pub counts: Vec<(Kind, i64)>,
}

/// Space freed by a deleted report is used again, so it does not count.
fn used_bytes(conn: &Connection) -> rusqlite::Result<i64> {
    let pragma = |sql| conn.query_row(sql, [], |r| r.get::<_, i64>(0));
    Ok((pragma("PRAGMA page_count")? - pragma("PRAGMA freelist_count")?) * PAGE)
}

struct Earlier {
    id: i64,
    received_at: i64,
    status: String,
    picture_bytes: i64,
}

const ENTRY: &str = "SELECT id, substr(ref,1,8), received_at, kind, surface, version, os, item, text, contact, COALESCE(length(picture),0), status, issue FROM report";

fn entry(r: &rusqlite::Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        id: r.get(0)?,
        code: r.get(1)?,
        received_at: r.get(2)?,
        kind: r.get(3)?,
        surface: r.get(4)?,
        version: r.get(5)?,
        os: r.get(6)?,
        item: r.get(7)?,
        text: r.get(8)?,
        contact: r.get(9)?,
        picture_bytes: r.get(10)?,
        status: r.get(11)?,
        issue: r.get(12)?,
    })
}

pub struct Store {
    conn: Connection,
    pub(super) pictures_stop_at: i64,
    pub(super) nearly_full_at: i64,
}

impl Store {
    pub fn open(path: &Path) -> anyhow::Result<Self> {
        Self::new(Connection::open(path)?)
    }

    pub fn existing(path: &Path) -> anyhow::Result<Self> {
        Self::new(Connection::open_with_flags(
            path,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_WRITE,
        )?)
    }

    pub(super) fn new(conn: Connection) -> anyhow::Result<Self> {
        conn.execute_batch(&format!(
            "PRAGMA journal_mode=DELETE; PRAGMA secure_delete=ON;
            PRAGMA max_page_count={};
            CREATE TABLE IF NOT EXISTS report (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                ref TEXT UNIQUE,
                received_at INTEGER NOT NULL,
                kind TEXT NOT NULL,
                surface TEXT NOT NULL,
                version TEXT,
                os TEXT,
                item TEXT,
                text TEXT NOT NULL,
                contact TEXT,
                status TEXT NOT NULL DEFAULT 'new',
                issue INTEGER,
                announced INTEGER NOT NULL DEFAULT 0,
                picture BLOB);
            CREATE INDEX IF NOT EXISTS report_received ON report(received_at);",
            MAX_BYTES / PAGE
        ))?;
        Ok(Self {
            conn,
            pictures_stop_at: PICTURES_STOP_AT,
            nearly_full_at: NEARLY_FULL_AT,
        })
    }

    pub fn used_bytes(&self) -> rusqlite::Result<i64> {
        used_bytes(&self.conn)
    }

    pub fn nearly_full(&self) -> rusqlite::Result<bool> {
        Ok(self.used_bytes()? >= self.nearly_full_at)
    }

    pub fn tick(&mut self, now: Timestamp) -> anyhow::Result<()> {
        let now = now.as_second();
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM report WHERE received_at <= ?1",
            [now - KEEP_REPORT_DAYS * DAY],
        )?;
        tx.execute(
            "UPDATE report SET picture=NULL, contact=NULL
             WHERE received_at <= ?1 AND (picture IS NOT NULL OR contact IS NOT NULL)",
            [now - KEEP_PRIVATE_DAYS * DAY],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Keep a report, or replace the one already sent under the same reference.
    pub fn accept(&mut self, report: &ValidReport, now: Timestamp) -> Result<(), StatusCode> {
        self.try_accept(report, now)
            .unwrap_or(Err(StatusCode::SERVICE_UNAVAILABLE))
    }

    fn try_accept(
        &mut self,
        report: &ValidReport,
        now: Timestamp,
    ) -> rusqlite::Result<Result<(), StatusCode>> {
        let now = now.as_second();
        let picture = report.picture.as_deref();
        let size = |len: usize| i64::try_from(len).unwrap_or(i64::MAX);
        let bytes = picture.map_or(0, |p| size(p.len()));
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let earlier = tx
            .query_row(
                "SELECT id, received_at, status, COALESCE(length(picture),0) FROM report WHERE ref=?1",
                [&report.reference],
                |r| {
                    Ok(Earlier {
                        id: r.get(0)?,
                        received_at: r.get(1)?,
                        status: r.get(2)?,
                        picture_bytes: r.get(3)?,
                    })
                },
            )
            .optional()?;
        if let Some(earlier) = &earlier {
            // One already being worked on must not change under the maintainer.
            if earlier.status != "new" || now - earlier.received_at > RESEND_WINDOW {
                return Ok(Err(StatusCode::CONFLICT));
            }
        }
        // A resend stays part of the day the report first arrived, so it is
        // that day's allowance it uses.
        let arrived = earlier.as_ref().map_or(now, |e| e.received_at);
        let day = arrived - arrived.rem_euclid(DAY);
        let (reports, words, pictures): (i64, i64, i64) = tx.query_row(
            "SELECT COUNT(*), COALESCE(SUM(length(CAST(text AS BLOB))),0),
                    COALESCE(SUM(length(picture)),0) FROM report
             WHERE received_at >= ?1 AND received_at < ?2 AND surface <> 'discord' AND id <> ?3",
            [day, day + DAY, earlier.as_ref().map_or(0, |e| e.id)],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        if (earlier.is_none() && reports >= MAX_REPORTS_PER_DAY)
            || words.saturating_add(size(report.text.len())) > MAX_TEXT_BYTES_PER_DAY
        {
            return Ok(Err(StatusCode::TOO_MANY_REQUESTS));
        }
        if bytes > 0 {
            let used = used_bytes(&tx)? - earlier.as_ref().map_or(0, |e| e.picture_bytes);
            if pictures.saturating_add(bytes) > MAX_PICTURE_BYTES_PER_DAY
                || used.saturating_add(bytes) > self.pictures_stop_at
            {
                return Ok(Err(StatusCode::UNPROCESSABLE_ENTITY));
            }
        }
        if let Some(Earlier { id, .. }) = earlier {
            tx.execute(
                "UPDATE report SET kind=?2, surface=?3, version=?4, os=?5, item=?6, text=?7,
                 contact=?8, picture=?9 WHERE id=?1",
                params![
                    id,
                    report.kind.as_str(),
                    report.surface,
                    report.version,
                    report.os,
                    report.item,
                    report.text,
                    report.contact,
                    picture
                ],
            )?;
        } else {
            tx.execute(
                "INSERT INTO report (ref, received_at, kind, surface, version, os, item, text, contact, picture)
                 VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?10)",
                params![
                    report.reference,
                    now,
                    report.kind.as_str(),
                    report.surface,
                    report.version,
                    report.os,
                    report.item,
                    report.text,
                    report.contact,
                    picture
                ],
            )?;
        }
        tx.commit()?;
        Ok(Ok(()))
    }

    /// File something a player said elsewhere, so there is one list to work from.
    pub fn add(&mut self, report: &ManualReport, now: Timestamp) -> anyhow::Result<i64> {
        self.conn.execute(
            "INSERT INTO report (received_at, kind, surface, item, text, contact, announced)
             VALUES (?1,?2,'discord',?3,?4,?5,1)",
            params![
                now.as_second(),
                report.kind.as_str(),
                report.item,
                report.text,
                report.contact
            ],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// Newest first. Open work only, unless `all`.
    pub fn list(&self, all: bool) -> anyhow::Result<Vec<Entry>> {
        let mut stmt = self.conn.prepare(&format!(
            "{ENTRY} WHERE ?1 OR status IN ('new','planned') ORDER BY id DESC"
        ))?;
        let rows = stmt.query_map([all], entry)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// By number, or by the code the player was shown: the reference's first
    /// eight characters. No number is that long.
    pub fn find(&self, which: &str) -> anyhow::Result<Entry> {
        let (clause, value) = if which.len() >= 8 {
            ("substr(ref,1,length(?1)) = ?1", which.to_lowercase())
        } else {
            let id: i64 = which
                .parse()
                .map_err(|_| anyhow::anyhow!("{which:?} is not a report number or code"))?;
            ("id = CAST(?1 AS INTEGER)", id.to_string())
        };
        let mut stmt = self.conn.prepare(&format!("{ENTRY} WHERE {clause}"))?;
        let mut found = stmt
            .query_map([value], entry)?
            .collect::<Result<Vec<_>, _>>()?;
        if found.len() > 1 {
            let numbers: Vec<String> = found.iter().map(|e| format!("#{}", e.id)).collect();
            anyhow::bail!(
                "{which} matches reports {}; use a number",
                numbers.join(", ")
            );
        }
        found.pop().ok_or_else(|| anyhow::anyhow!("no such report"))
    }

    pub fn picture(&self, id: i64) -> anyhow::Result<Option<Vec<u8>>> {
        Ok(self
            .conn
            .query_row("SELECT picture FROM report WHERE id=?1", [id], |r| r.get(0))?)
    }

    pub fn set_status(&self, id: i64, status: &str, issue: Option<i64>) -> anyhow::Result<()> {
        anyhow::ensure!(
            STATUSES.contains(&status),
            "status is one of {}",
            STATUSES.join(", ")
        );
        self.conn.execute(
            "UPDATE report SET status=?2, issue=COALESCE(?3, issue) WHERE id=?1",
            params![id, status, issue],
        )?;
        Ok(())
    }

    pub fn delete(&self, id: i64) -> anyhow::Result<()> {
        self.conn.execute("DELETE FROM report WHERE id=?1", [id])?;
        Ok(())
    }

    /// Reports nobody has been told about, counted by type, and the newest
    /// number among them. Counts only: a report's own words stay in the inbox.
    pub fn unannounced(&self) -> anyhow::Result<Option<Unannounced>> {
        let mut newest = 0;
        let mut counts = Vec::new();
        for kind in Kind::ALL {
            let (count, last): (i64, i64) = self.conn.query_row(
                "SELECT COUNT(*), COALESCE(MAX(id),0) FROM report WHERE announced=0 AND kind=?1",
                [kind.as_str()],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            if count > 0 {
                counts.push((kind, count));
                newest = newest.max(last);
            }
        }
        Ok((!counts.is_empty()).then_some(Unannounced { newest, counts }))
    }

    pub fn mark_announced(&self, up_to: i64) -> anyhow::Result<()> {
        self.conn.execute(
            "UPDATE report SET announced=1 WHERE announced=0 AND id<=?1",
            [up_to],
        )?;
        Ok(())
    }

    #[cfg(test)]
    pub(super) fn limit_pages_to_current(&self) -> i64 {
        let limit = |sql| self.conn.query_row(sql, [], |r| r.get(0)).unwrap();
        let production: i64 = limit("PRAGMA max_page_count");
        let _: i64 = limit("PRAGMA max_page_count=1");
        production * PAGE
    }
}
