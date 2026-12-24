//! Totals only. A report is added to its day's totals, and no copy is kept. On a
//! day with a single report the totals are still that report, so days are folded
//! into months after two weeks.

use super::contract::{Count, Os, ValidReport};
use crate::utc_date;
use axum::http::StatusCode;
use jiff::{civil::Date, Timestamp};
use rusqlite::{params, Connection, OptionalExtension, TransactionBehavior};
use std::path::Path;

const DAY: i64 = 24 * 60 * 60;
/// The app stops retrying a report well before this.
pub const KEEP_TOKEN_DAYS: i64 = 14;
/// The days a player's problems could be followed from one to the next.
pub const KEEP_DAILY_DAYS: i64 = 14;
/// A month goes once its first day is this old, so nothing is kept longer.
pub const KEEP_TOTALS_DAYS: i64 = 365;
/// Far above what the players who agree can send in a day.
pub const MAX_REPORTS_PER_DAY: i64 = 1000;
/// A forger can invent versions, and each one is another set of totals. A
/// version past these is counted as [`OTHER`], so inventing them costs the
/// version of later reports and never the reports.
pub const MAX_VERSIONS_PER_DAY: i64 = 64;
pub const OTHER: &str = "other";
const PAGE: i64 = 4096;
/// A year at both limits fits.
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

pub fn date_of(day: i64) -> anyhow::Result<Date> {
    Ok(utc_date(Timestamp::from_second(day * DAY)?))
}

/// The first day of the month `day` is in.
fn month_of(day: i64) -> anyhow::Result<i64> {
    Ok(day + 1 - i64::from(date_of(day)?.day()))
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
                PRIMARY KEY (day, version, os, code)) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS month (
                first_day INTEGER NOT NULL,
                version TEXT NOT NULL,
                code TEXT NOT NULL,
                windows INTEGER NOT NULL,
                linux INTEGER NOT NULL,
                one INTEGER NOT NULL,
                few INTEGER NOT NULL,
                many INTEGER NOT NULL,
                busiest_day INTEGER NOT NULL,
                PRIMARY KEY (first_day, version, code)) WITHOUT ROWID;
            CREATE TABLE IF NOT EXISTS full_day (
                day INTEGER PRIMARY KEY);",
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
        let ended: Vec<i64> = tx
            .prepare("SELECT DISTINCT day FROM total WHERE day <= ?1")?
            .query_map([today - KEEP_DAILY_DAYS], |r| r.get(0))?
            .collect::<Result<_, _>>()?;
        for day in ended {
            tx.execute(
                "INSERT INTO month(first_day,version,code,windows,linux,one,few,many,busiest_day)
                 SELECT ?2, version, code,
                   sum(CASE WHEN os=?3 THEN one+few+many ELSE 0 END),
                   sum(CASE WHEN os=?4 THEN one+few+many ELSE 0 END),
                   sum(one), sum(few), sum(many), sum(one+few+many)
                 FROM total WHERE day=?1 GROUP BY version, code
                 ON CONFLICT(first_day,version,code) DO UPDATE SET
                   windows=windows+excluded.windows, linux=linux+excluded.linux,
                   one=one+excluded.one, few=few+excluded.few, many=many+excluded.many,
                   busiest_day=max(busiest_day, excluded.busiest_day)",
                params![
                    day,
                    month_of(day)?,
                    Os::Windows.as_str(),
                    Os::Linux.as_str()
                ],
            )?;
            tx.execute("DELETE FROM total WHERE day=?1", [day])?;
        }
        for expired in [
            "DELETE FROM month WHERE first_day <= ?1",
            "DELETE FROM full_day WHERE day <= ?1",
        ] {
            tx.execute(expired, [today - KEEP_TOTALS_DAYS])?;
        }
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
        if reports >= MAX_REPORTS_PER_DAY {
            tx.execute("INSERT OR IGNORE INTO full_day(day) VALUES(?1)", [today])?;
            tx.commit()?;
            return Ok(Err(StatusCode::TOO_MANY_REQUESTS));
        }
        let other_versions: i64 = tx.query_row(
            "SELECT count(DISTINCT version) FROM total WHERE day=?1 AND version NOT IN (?2, ?3)",
            params![today, report.version, OTHER],
            |r| r.get(0),
        )?;
        let version = if other_versions < MAX_VERSIONS_PER_DAY {
            report.version.as_str()
        } else {
            OTHER
        };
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
                    version,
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

    /// The first day of the months that a range this long also takes in, whole.
    /// The month it starts in may be deleted already; then it is the next one.
    pub fn months_from(days: i64, now: Timestamp) -> anyhow::Result<Option<i64>> {
        if days <= KEEP_DAILY_DAYS {
            return Ok(None);
        }
        let today = day_of(now);
        let first = month_of(today - days + 1)?;
        if first <= today - KEEP_TOTALS_DAYS {
            return month_of(first + 31).map(Some);
        }
        Ok(Some(first))
    }

    /// The days [`Self::totals`] covers that refused a report because they were
    /// full.
    pub fn full_days(&self, days: i64, now: Timestamp) -> anyhow::Result<Vec<Date>> {
        let first = Self::months_from(days, now)?.unwrap_or(day_of(now) - days + 1);
        self.conn
            .prepare("SELECT day FROM full_day WHERE day >= ?1 ORDER BY day")?
            .query_map([first], |r| r.get::<_, i64>(0))?
            .map(|day| date_of(day?))
            .collect()
    }

    /// Totals by code and version for the last `days` UTC days, today included,
    /// most reports first. Days already folded come as the whole months from
    /// [`Self::months_from`].
    pub fn totals(&self, days: i64, now: Timestamp) -> anyhow::Result<Vec<Total>> {
        let mut query = self.conn.prepare(
            "SELECT code, version, sum(windows), sum(linux), max(busiest_day), sum(one), sum(few), sum(many)
             FROM (SELECT code, version,
                     sum(CASE WHEN os=?2 THEN one+few+many ELSE 0 END) AS windows,
                     sum(CASE WHEN os=?3 THEN one+few+many ELSE 0 END) AS linux,
                     sum(one+few+many) AS busiest_day,
                     sum(one) AS one, sum(few) AS few, sum(many) AS many
                   FROM total WHERE day > ?1 GROUP BY day, code, version
                   UNION ALL
                   SELECT code, version, windows, linux, busiest_day, one, few, many
                   FROM month WHERE first_day >= ?4)
             GROUP BY code, version
             ORDER BY sum(windows+linux) DESC, code, version",
        )?;
        let rows = query.query_map(
            params![
                day_of(now) - days,
                Os::Windows.as_str(),
                Os::Linux.as_str(),
                Self::months_from(days, now)?.unwrap_or(i64::MAX)
            ],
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
        Ok(rows.collect::<Result<_, _>>()?)
    }
}
