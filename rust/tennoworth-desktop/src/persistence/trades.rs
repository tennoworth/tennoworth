use market_domain::listing::SCAN_WALK_SECS;

use super::{guard, read_allowance, write_allowance, Db, LineOutcome, TradeRow};

/// When a scan stamped `taken_at` began walking memory, unix seconds: the
/// kept `started_at`, else [`SCAN_WALK_SECS`] before the stamp, the earliest
/// the walk can have begun.
pub(crate) fn walk_began(started_at: Option<i64>, taken_at: i64) -> i64 {
    started_at.unwrap_or(taken_at - SCAN_WALK_SECS)
}

impl Db {
    /// Ledger, replay protection and allowance progress commit together, with
    /// what became of each line's listing so far (`lines`, by place in
    /// `t.items`). None means already recorded: callers must not notify or
    /// auto-close again.
    pub fn insert_trade(
        &self,
        t: &crate::contracts::trading::TradeEvent,
        at: i64,
        position: &crate::contracts::trading::LogPosition,
        lines: &[Option<LineOutcome>],
    ) -> rusqlite::Result<Option<i64>> {
        let mut conn = guard(&self.conn);
        let tx = conn.transaction()?;
        let duplicate: bool = tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM trade_log_event WHERE session = ?1 AND end_offset = ?2)",
            (&position.session, position.end),
            |r| r.get(0),
        )?;
        if duplicate {
            return Ok(None);
        }
        let items = serde_json::to_string(&t.items).unwrap_or_else(|_| "[]".into());
        let lines = serde_json::to_string(lines)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        tx.execute(
            "INSERT INTO trade (at, partner, kind, plat, items, log_stamp, line_outcomes) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (at, &t.partner, &t.kind, t.plat, items, &t.log_stamp, lines),
        )?;
        let id = tx.last_insert_rowid();
        let raw = serde_json::to_string(position)
            .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
        tx.execute("INSERT INTO trade_log_event (session, end_offset, position, trade_id) VALUES (?1, ?2, ?3, ?4)",
            (&position.session, position.end, raw, id))?;
        if let Some(mut observation) = read_allowance(&tx)? {
            if observation.run_id == self.run_id {
                observation.reconcile(position, at);
            } else {
                observation.mark_uncertain(
                    "Monitoring restarted; scan again to confirm the account and remaining trades.",
                );
            }
            write_allowance(&tx, &observation)?;
        }
        tx.commit()?;
        Ok(Some(id))
    }

    pub fn save_allowance(
        &self,
        mut observation: crate::contracts::trading::Observation,
    ) -> rusqlite::Result<()> {
        let mut conn = guard(&self.conn);
        let tx = conn.transaction()?;
        observation.run_id = self.run_id.clone();
        if let Some(before) = &observation.before {
            // A callback can commit between capturing the scan's end cursor
            // and saving the observation. Reconcile that race under the DB lock.
            let mut stmt = tx.prepare("SELECT position FROM trade_log_event WHERE session = ?1 AND end_offset > ?2 ORDER BY end_offset")?;
            let rows = stmt.query_map((&before.session, before.end), |r| r.get::<_, String>(0))?;
            for row in rows {
                let position = serde_json::from_str(&row?).map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?;
                observation.reconcile(&position, observation.observed_at);
            }
        }
        write_allowance(&tx, &observation)?;
        tx.commit()
    }

    pub fn trade_allowance(
        &self,
        now: i64,
    ) -> rusqlite::Result<crate::contracts::trading::AllowanceView> {
        let conn = guard(&self.conn);
        Ok(read_allowance(&conn)?
            .map(|o| o.view(&self.run_id, now))
            .unwrap_or_else(|| crate::contracts::trading::unknown(now)))
    }

    pub fn session_allowance(
        &self,
        snapshot_id: i64,
        utc_day: i64,
        now: i64,
    ) -> Result<crate::contracts::trading::AllowanceView, String> {
        let conn = guard(&self.conn);
        let observation = read_allowance(&conn)
            .map_err(|e| e.to_string())?
            .ok_or("Scan the game before submitting a Trade Session batch.")?;
        let latest: Option<i64> = conn
            .query_row("SELECT MAX(id) FROM snapshot", [], |r| r.get(0))
            .map_err(|e| e.to_string())?;
        if observation.run_id != self.run_id
            || observation.snapshot_id != snapshot_id
            || latest != Some(snapshot_id)
        {
            return Err("Inventory or account changed, or monitoring restarted. Scan and review a new batch.".into());
        }
        let view = observation.view(&self.run_id, now);
        if view.utc_day != utc_day || utc_day != now.div_euclid(86_400) {
            return Err("The UTC allowance day changed. Review a new batch.".into());
        }
        Ok(view)
    }

    pub fn allowance_gap(&self, reason: &str) -> rusqlite::Result<bool> {
        let conn = guard(&self.conn);
        let Some(mut observation) = read_allowance(&conn)? else {
            return Ok(false);
        };
        if !observation.monitoring {
            return Ok(false);
        }
        observation.mark_uncertain(reason);
        write_allowance(&conn, &observation)?;
        Ok(true)
    }

    pub fn clear_allowance(&self) -> rusqlite::Result<()> {
        guard(&self.conn).execute("DELETE FROM trade_allowance", [])?;
        Ok(())
    }

    /// The latest scan's trade allowance row when it is snapshot `id`'s.
    fn scan_observation(
        &self,
        id: i64,
    ) -> rusqlite::Result<Option<crate::contracts::trading::Observation>> {
        let conn = guard(&self.conn);
        Ok(read_allowance(&conn)?.filter(|observation| observation.snapshot_id == id))
    }

    /// When the scan that recorded snapshot `id` began walking memory, unix
    /// seconds, as its trade allowance row keeps it; `None` when the row is
    /// another snapshot's, or an older build saved it.
    pub fn scan_started_at(&self, id: i64) -> rusqlite::Result<Option<i64>> {
        Ok(self
            .scan_observation(id)?
            .and_then(|observation| observation.started_at))
    }

    /// From when trades may have moved copies snapshot `id` did not count,
    /// unix seconds: when its walk began, else [`SCAN_WALK_SECS`] before its
    /// stamp. `None` when there is no such snapshot.
    pub fn scan_window_start(&self, id: i64) -> rusqlite::Result<Option<i64>> {
        let Some(taken_at) = self.snapshot_taken_at(id)? else {
            return Ok(None);
        };
        Ok(Some(walk_began(self.scan_started_at(id)?, taken_at)))
    }

    /// The trades since snapshot `id` was scanned, oldest first: the one
    /// window holdings, Trade Session, the trade check and My orders read.
    ///
    /// When the scan's trade allowance row has the log position read before
    /// its walk, a trade in that log counts when it ends past the position,
    /// whatever its time, so a sale during the walk is never lost to a clock
    /// or a restart. A trade in another log, and every trade without that
    /// position, counts from [`Db::scan_window_start`]: a copy counted twice
    /// only warns, a copy missed hides an oversold listing.
    pub fn trades_since_scan(&self, id: i64) -> rusqlite::Result<Vec<TradeRow>> {
        let Some(taken_at) = self.snapshot_taken_at(id)? else {
            return Ok(Vec::new());
        };
        let observation = self.scan_observation(id)?;
        let start = walk_began(
            observation
                .as_ref()
                .and_then(|observation| observation.started_at),
            taken_at,
        );
        let Some(before) = observation.and_then(|observation| observation.before) else {
            return self.trades_between(start - 1, i64::MAX);
        };
        let end = i64::try_from(before.end).unwrap_or(i64::MAX);
        self.query_trades(
            "SELECT id, at, partner, kind, plat, items, log_stamp, line_outcomes, r.as_parts, r.shares, r.hidden FROM trade LEFT JOIN trade_reading r ON r.trade_id = trade.id
             WHERE EXISTS (SELECT 1 FROM trade_log_event e WHERE e.trade_id = trade.id AND e.session = ?1 AND e.end_offset > ?2)
                OR (NOT EXISTS (SELECT 1 FROM trade_log_event e WHERE e.trade_id = trade.id AND e.session = ?1) AND at >= ?3)
             ORDER BY id",
            (&before.session, end, start),
        )
    }

    /// Record what became of the listing for the lines of trade `id` at the
    /// given places in its items. Each line is set on its own, so a scan
    /// settling one line and the sale's own follow-up deciding the others
    /// never overwrite each other.
    pub fn set_line_outcomes(
        &self,
        id: i64,
        lines: &[(usize, LineOutcome)],
    ) -> rusqlite::Result<()> {
        let mut conn = guard(&self.conn);
        let tx = conn.transaction()?;
        for (index, outcome) in lines {
            let outcome = serde_json::to_string(outcome)
                .map_err(|e| rusqlite::Error::ToSqlConversionFailure(Box::new(e)))?;
            tx.execute(
                "UPDATE trade SET line_outcomes = json_set(line_outcomes, '$[' || ?2 || ']', json(?3))
                 WHERE id = ?1",
                (id, *index as i64, outcome),
            )?;
        }
        tx.commit()
    }

    /// Newest first.
    pub fn list_trades(&self, limit: i64) -> rusqlite::Result<Vec<TradeRow>> {
        self.query_trades(
            "SELECT id, at, partner, kind, plat, items, log_stamp, line_outcomes, r.as_parts, r.shares, r.hidden FROM trade LEFT JOIN trade_reading r ON r.trade_id = trade.id ORDER BY at DESC, id DESC LIMIT ?1",
            [limit],
        )
    }

    /// Oldest first, by id: the order trades were recorded in.
    pub fn trades_after(&self, id: i64, limit: i64) -> rusqlite::Result<Vec<TradeRow>> {
        self.query_trades(
            "SELECT id, at, partner, kind, plat, items, log_stamp, line_outcomes, r.as_parts, r.shares, r.hidden FROM trade LEFT JOIN trade_reading r ON r.trade_id = trade.id WHERE id > ?1 ORDER BY id LIMIT ?2",
            [id, limit],
        )
    }

    /// Trades recorded after unix time `after`, up to and including `until`,
    /// oldest first.
    pub fn trades_between(&self, after: i64, until: i64) -> rusqlite::Result<Vec<TradeRow>> {
        self.query_trades(
            "SELECT id, at, partner, kind, plat, items, log_stamp, line_outcomes, r.as_parts, r.shares, r.hidden FROM trade LEFT JOIN trade_reading r ON r.trade_id = trade.id WHERE at > ?1 AND at <= ?2 ORDER BY id",
            [after, until],
        )
    }

    /// Store the user's correction of how trade `id` is read; `None`, or a
    /// reading that changes nothing, goes back to the trade as logged.
    /// `Ok(false)` when there is no such trade.
    pub fn set_trade_reading(
        &self,
        id: i64,
        reading: Option<&market_domain::ledger::TradeReading>,
        now: i64,
    ) -> Result<bool, String> {
        let conn = guard(&self.conn);
        let plat: Option<i64> = conn
            .query_row("SELECT plat FROM trade WHERE id = ?1", [id], |r| r.get(0))
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })
            .map_err(|e| e.to_string())?;
        let Some(plat) = plat else {
            return Ok(false);
        };
        match reading.filter(|r| !r.is_unchanged()) {
            None => {
                conn.execute("DELETE FROM trade_reading WHERE trade_id = ?1", [id])
                    .map_err(|e| e.to_string())?;
            }
            Some(reading) => {
                reading.check(plat as f64)?;
                let shares = reading
                    .shares
                    .as_ref()
                    .map(serde_json::to_string)
                    .transpose()
                    .map_err(|e| e.to_string())?;
                conn.execute(
                    "INSERT INTO trade_reading (trade_id, as_parts, shares, hidden, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5)
                     ON CONFLICT(trade_id) DO UPDATE SET as_parts = excluded.as_parts,
                       shares = excluded.shares, hidden = excluded.hidden, updated_at = excluded.updated_at",
                    (id, reading.as_parts, shares, reading.hidden, now),
                )
                .map_err(|e| e.to_string())?;
            }
        }
        Ok(true)
    }

    pub fn last_trade_id(&self) -> rusqlite::Result<i64> {
        guard(&self.conn).query_row("SELECT COALESCE(MAX(id), 0) FROM trade", [], |r| r.get(0))
    }

    pub(super) fn query_trades(
        &self,
        sql: &str,
        params: impl rusqlite::Params,
    ) -> rusqlite::Result<Vec<TradeRow>> {
        let conn = guard(&self.conn);
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params, |r| {
            let items_json: String = r.get(5)?;
            let lines_json: String = r.get(7)?;
            Ok(TradeRow {
                id: r.get(0)?,
                at: r.get(1)?,
                partner: r.get(2)?,
                kind: r.get(3)?,
                plat: r.get(4)?,
                items: serde_json::from_str(&items_json).unwrap_or_default(),
                log_stamp: r.get(6)?,
                // Unreadable outcomes read as none recorded: nothing waits
                // for a scan and no listing counts as updated.
                line_outcomes: serde_json::from_str(&lines_json).unwrap_or_default(),
                reading: match r.get::<_, Option<i64>>(8)? {
                    None => None,
                    Some(as_parts) => Some(market_domain::ledger::TradeReading {
                        as_parts: as_parts != 0,
                        // Shares that no longer parse are dropped, not fatal:
                        // the ledger falls back to the split by quantity.
                        shares: r
                            .get::<_, Option<String>>(9)?
                            .and_then(|json| serde_json::from_str(&json).ok()),
                        hidden: r.get::<_, i64>(10)? != 0,
                    }),
                },
            })
        })?;
        rows.collect()
    }
}
