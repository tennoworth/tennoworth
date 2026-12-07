use super::{guard, read_allowance, write_allowance, Db, TradeRow};

impl Db {
    /// Ledger, replay protection and allowance progress commit together.
    /// None means already recorded: callers must not notify or auto-close again.
    pub fn insert_trade(
        &self,
        t: &crate::contracts::trading::TradeEvent,
        at: i64,
        position: &crate::contracts::trading::LogPosition,
    ) -> rusqlite::Result<Option<i64>> {
        self.insert(t, at, position, false)
    }

    /// [`Self::insert_trade`] for a trade read from the log after the fact:
    /// marked so that no scan ever adjusts a listing for it.
    pub fn insert_replayed_trade(
        &self,
        t: &crate::contracts::trading::TradeEvent,
        at: i64,
        position: &crate::contracts::trading::LogPosition,
    ) -> rusqlite::Result<Option<i64>> {
        self.insert(t, at, position, true)
    }

    fn insert(
        &self,
        t: &crate::contracts::trading::TradeEvent,
        at: i64,
        position: &crate::contracts::trading::LogPosition,
        replayed: bool,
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
        tx.execute(
            "INSERT INTO trade (at, partner, kind, plat, items, log_stamp, replayed) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            (at, &t.partner, &t.kind, t.plat, items, &t.log_stamp, replayed),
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

    pub fn traded_names_since_scan(&self) -> rusqlite::Result<std::collections::BTreeSet<String>> {
        let conn = guard(&self.conn);
        let Some(observation) = read_allowance(&conn)? else {
            return Ok(Default::default());
        };
        let session = observation
            .before
            .as_ref()
            .map(|p| p.session.as_str())
            .unwrap_or("");
        let end = observation.before.as_ref().map(|p| p.end).unwrap_or(0);
        let mut stmt = conn.prepare(
            "SELECT t.items FROM trade_log_event e JOIN trade t ON t.id = e.trade_id
            WHERE (e.session = ?1 AND e.end_offset > ?2) OR (e.session != ?1 AND t.at >= ?3)",
        )?;
        let rows = stmt.query_map((session, end, observation.observed_at), |r| {
            r.get::<_, String>(0)
        })?;
        let mut names = std::collections::BTreeSet::new();
        for row in rows {
            let items: Vec<crate::contracts::trading::TradeItem> = serde_json::from_str(&row?)
                .map_err(|e| {
                    rusqlite::Error::FromSqlConversionFailure(
                        0,
                        rusqlite::types::Type::Text,
                        Box::new(e),
                    )
                })?;
            names.extend(
                items
                    .into_iter()
                    .filter(|i| i.direction == "given" && i.qty > 0)
                    .map(|i| i.name.to_lowercase()),
            );
        }
        Ok(names)
    }

    pub fn mark_trade_wfm_closed(&self, id: i64) -> rusqlite::Result<()> {
        let conn = guard(&self.conn);
        conn.execute("UPDATE trade SET wfm_closed = 1 WHERE id = ?1", [id])?;
        Ok(())
    }

    /// Newest first.
    pub fn list_trades(&self, limit: i64) -> rusqlite::Result<Vec<TradeRow>> {
        self.query_trades(
            "SELECT id, at, partner, kind, plat, items, log_stamp, wfm_closed, r.as_parts, r.shares, r.hidden, trade.replayed FROM trade LEFT JOIN trade_reading r ON r.trade_id = trade.id ORDER BY at DESC, id DESC LIMIT ?1",
            [limit],
        )
    }

    /// Oldest first, by id: the order trades were recorded in.
    pub fn trades_after(&self, id: i64, limit: i64) -> rusqlite::Result<Vec<TradeRow>> {
        self.query_trades(
            "SELECT id, at, partner, kind, plat, items, log_stamp, wfm_closed, r.as_parts, r.shares, r.hidden, trade.replayed FROM trade LEFT JOIN trade_reading r ON r.trade_id = trade.id WHERE id > ?1 ORDER BY id LIMIT ?2",
            [id, limit],
        )
    }

    /// Trades recorded after unix time `after`, up to and including `until`,
    /// oldest first.
    pub fn trades_between(&self, after: i64, until: i64) -> rusqlite::Result<Vec<TradeRow>> {
        self.query_trades(
            "SELECT id, at, partner, kind, plat, items, log_stamp, wfm_closed, r.as_parts, r.shares, r.hidden, trade.replayed FROM trade LEFT JOIN trade_reading r ON r.trade_id = trade.id WHERE at > ?1 AND at <= ?2 ORDER BY id",
            [after, until],
        )
    }

    /// When the log was last read before trade `id` began, from the position
    /// it was recorded at; `None` for a trade without one.
    pub fn trade_observed_after(&self, id: i64) -> rusqlite::Result<Option<i64>> {
        let raw: Option<String> = guard(&self.conn)
            .query_row(
                "SELECT position FROM trade_log_event WHERE trade_id = ?1",
                [id],
                |r| r.get(0),
            )
            .map(Some)
            .or_else(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => Ok(None),
                e => Err(e),
            })?;
        Ok(raw
            .and_then(|raw| {
                serde_json::from_str::<crate::contracts::trading::LogPosition>(&raw).ok()
            })
            .map(|position| position.observed_after))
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
            Ok(TradeRow {
                id: r.get(0)?,
                at: r.get(1)?,
                partner: r.get(2)?,
                kind: r.get(3)?,
                plat: r.get(4)?,
                items: serde_json::from_str(&items_json).unwrap_or_default(),
                log_stamp: r.get(6)?,
                wfm_closed: r.get::<_, i64>(7)? != 0,
                replayed: r.get::<_, i64>(11)? != 0,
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
