//! Totals only. A report is added to its day's totals and forgotten: which
//! codes arrived together is not stored, and the token kept to recognise a
//! retry leads to nothing.

use super::contract::{Count, Os, ValidReport};
use axum::http::StatusCode;
use jiff::Timestamp;
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::Path;

const DAY: i64 = 24 * 60 * 60;
/// The app stops retrying a report well before this.
pub const KEEP_TOKEN_DAYS: i64 = 14;
pub const KEEP_TOTALS_DAYS: i64 = 365;
/// Far above what the players who agree can send in a day.
pub const MAX_REPORTS_PER_DAY: i64 = 1000;
/// A forger can invent versions, and each one is another set of totals.
pub const MAX_VERSIONS_PER_DAY: i64 = 64;
const PAGE: i64 = 4096;
/// A year of days at both limits fits.
const MAX_BYTES: i64 = 512 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Total {
    pub code: String,
    pub version: String,
    pub windows: i64,
    pub linux: i64,
    /// The most reports in one day. An install sends one a day for each
    /// version, so at least this many installs met the problem.
    pub busiest_day: i64,
    pub one: i64,
    pub few: i64,
    pub many: i64,
}

impl Total {
    pub fn reports(&self) -> i64 {
        self.windows + self.linux
    }
}

pub struct Store {
    conn: Connection,
}

fn day_of(now: Timestamp) -> i64 {
    now.as_second().div_euclid(DAY)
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
        conn.busy_timeout(std::time::Duration::from_secs(5))?;
        conn.execute_batch(&format!(
            "PRAGMA journal_mode=DELETE; PRAGMA secure_delete=ON;
            PRAGMA max_page_count={};
            CREATE TABLE IF NOT EXISTS seen (
                token TEXT PRIMARY KEY,
                day INTEGER NOT NULL) WITHOUT ROWID;
            CREATE INDEX IF NOT EXISTS seen_day ON seen(day);
            CREATE TABLE IF NOT EXISTS total (
                day INTEGER NOT NULL,
                version TEXT NOT NULL,
                os TEXT NOT NULL,
                code TEXT NOT NULL,
                one INTEGER NOT NULL DEFAULT 0,
                few INTEGER NOT NULL DEFAULT 0,
                many INTEGER NOT NULL DEFAULT 0,
                PRIMARY KEY (day, version, os, code)) WITHOUT ROWID;",
            MAX_BYTES / PAGE
        ))?;
        Ok(Self { conn })
    }

    #[cfg(test)]
    pub(super) fn connection(&self) -> &Connection {
        &self.conn
    }

    pub fn tick(&mut self, now: Timestamp) -> anyhow::Result<()> {
        let today = day_of(now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        tx.execute(
            "DELETE FROM seen WHERE day <= ?1",
            [today - KEEP_TOKEN_DAYS],
        )?;
        tx.execute(
            "DELETE FROM total WHERE day <= ?1",
            [today - KEEP_TOTALS_DAYS],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Add a report to today's totals once, however often it is sent.
    pub fn accept(&mut self, report: &ValidReport, now: Timestamp) -> Result<(), StatusCode> {
        self.try_accept(report, now)
            .unwrap_or(Err(StatusCode::SERVICE_UNAVAILABLE))
    }

    fn try_accept(
        &mut self,
        report: &ValidReport,
        now: Timestamp,
    ) -> rusqlite::Result<Result<(), StatusCode>> {
        let today = day_of(now);
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let earlier = tx
            .query_row("SELECT 1 FROM seen WHERE token=?1", [&report.token], |_| {
                Ok(())
            })
            .optional()?;
        if earlier.is_some() {
            return Ok(Ok(()));
        }
        let reports: i64 =
            tx.query_row("SELECT count(*) FROM seen WHERE day=?1", [today], |r| {
                r.get(0)
            })?;
        let other_versions: i64 = tx.query_row(
            "SELECT count(DISTINCT version) FROM total WHERE day=?1 AND version<>?2",
            params![today, report.version],
            |r| r.get(0),
        )?;
        if reports >= MAX_REPORTS_PER_DAY || other_versions >= MAX_VERSIONS_PER_DAY {
            return Ok(Err(StatusCode::TOO_MANY_REQUESTS));
        }
        tx.execute(
            "INSERT INTO seen(token,day) VALUES(?1,?2)",
            params![report.token, today],
        )?;
        for (code, count) in &report.problems {
            let of = |bucket: Count| i64::from(*count == bucket);
            tx.execute(
                "INSERT INTO total(day,version,os,code,one,few,many) VALUES(?1,?2,?3,?4,?5,?6,?7)
                 ON CONFLICT(day,version,os,code) DO UPDATE SET
                   one=one+excluded.one, few=few+excluded.few, many=many+excluded.many",
                params![
                    today,
                    report.version,
                    report.os.as_str(),
                    code,
                    of(Count::One),
                    of(Count::Few),
                    of(Count::Many)
                ],
            )?;
        }
        tx.commit()?;
        Ok(Ok(()))
    }

    /// Totals by code and version for the last `days` UTC days, today included,
    /// most reports first.
    pub fn totals(&self, days: i64, now: Timestamp) -> rusqlite::Result<Vec<Total>> {
        let mut query = self.conn.prepare(
            "SELECT code, version, sum(windows), sum(linux), max(windows+linux), sum(one), sum(few), sum(many)
             FROM (SELECT day, code, version,
                     sum(CASE WHEN os=?2 THEN one+few+many ELSE 0 END) AS windows,
                     sum(CASE WHEN os=?3 THEN one+few+many ELSE 0 END) AS linux,
                     sum(one) AS one, sum(few) AS few, sum(many) AS many
                   FROM total WHERE day > ?1 GROUP BY day, code, version)
             GROUP BY code, version
             ORDER BY sum(windows+linux) DESC, code, version",
        )?;
        let rows = query.query_map(
            params![day_of(now) - days, Os::Windows.as_str(), Os::Linux.as_str()],
            |r| {
                Ok(Total {
                    code: r.get(0)?,
                    version: r.get(1)?,
                    windows: r.get(2)?,
                    linux: r.get(3)?,
                    busiest_day: r.get(4)?,
                    one: r.get(5)?,
                    few: r.get(6)?,
                    many: r.get(7)?,
                })
            },
        )?;
        rows.collect()
    }
}
