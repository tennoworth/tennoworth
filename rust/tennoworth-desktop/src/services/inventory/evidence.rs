//! What My orders needs to judge a listing against the scan the webview
//! shows: when that scan was taken, and the items traded since. Read from the
//! snapshot history and the ledger, so the webview neither keeps its own
//! clock for the scan nor pages through the ledger.
//!
//! A scan is evidence only while the app can vouch that it still describes
//! the inventory (see [`Watch`]). Otherwise "not owned" or "over quantity"
//! would offer to delete or shrink a live listing on a count that a trade
//! nobody recorded, a gain outside a trade, or another account's inventory
//! has made wrong.

use market_domain::listing::TradedItem;
use serde::Serialize;
use ts_rs::TS;

use crate::persistence::Db;
use crate::services::trading::trades::split_rank;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(rename_all = "camelCase")]
pub struct ScanTrades {
    /// When the snapshot was last confirmed, epoch ms.
    pub taken_at: f64,
    /// Items in the trades since the scan ([`Db::trades_since_scan`]).
    pub traded: Vec<TradedItem>,
}

/// What the running app knows that a scan does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watch {
    /// The game log is found and its trades are being recorded, with none
    /// held back by a ledger that refused one.
    pub recording: bool,
    /// Whether the game is logged in to the signed-in warframe.market
    /// account; `None` when the log has named no account this run or no
    /// account is signed in.
    pub same_account: Option<bool>,
    /// When the log last said the inventory changed outside a trade (the
    /// inventory loaded, a return to the ship, which also ends a visit to
    /// Baro's relay, or a fusion), unix seconds; 0 when it has not this run.
    pub inventory_changed_at: i64,
    /// Unix seconds.
    pub now: i64,
}

/// Whether the scan of `snapshot_id` still says what the
/// player owns. Every trade since it must be in the ledger: the trade
/// allowance follows the same log region from that scan, and stops
/// monitoring at a gap, a new game log, a trade overlapping the scan or an
/// app restart. The game must not have said the inventory changed since the
/// walk began ([`Db::scan_window_start`]), and the inventory must be the
/// signed-in account's.
fn holds(db: &Db, snapshot_id: i64, watch: &Watch) -> rusqlite::Result<bool> {
    if !watch.recording || watch.same_account != Some(true) {
        return Ok(false);
    }
    let Some(walk_from) = db.scan_window_start(snapshot_id)? else {
        return Ok(false);
    };
    if watch.inventory_changed_at >= walk_from {
        return Ok(false);
    }
    let allowance = db.trade_allowance(watch.now)?;
    Ok(allowance.monitoring && allowance.snapshot_id == Some(snapshot_id))
}

/// The stamp of `snapshot_id` and the items traded since, `None` unless it is
/// the newest snapshot and still holds ([`Watch`]): a newer one, adopted or
/// held for the player to load, means the inventory changed after the one on
/// screen. `slug_for` names an item by its display name, without the
/// "(RARE RANK 0)" tag the game prints after a mod or arcane; `None` keeps the
/// line unnamed.
pub fn scan_trades(
    db: &Db,
    snapshot_id: i64,
    watch: &Watch,
    slug_for: impl Fn(&str) -> Option<String>,
) -> rusqlite::Result<Option<ScanTrades>> {
    let Some((latest, taken_at)) = db.latest_snapshot_stamp()? else {
        return Ok(None);
    };
    if latest != snapshot_id || !holds(db, snapshot_id, watch)? {
        return Ok(None);
    }
    let trades = db.trades_since_scan(snapshot_id)?;
    let traded = trades
        .iter()
        .flat_map(|trade| {
            trade.items.iter().map(|item| TradedItem {
                slug: slug_for(split_rank(&item.name).0),
                at: trade.at as f64 * 1000.0,
            })
        })
        .collect();
    Ok(Some(ScanTrades {
        taken_at: taken_at as f64 * 1000.0,
        traded,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::trading::{Observation, TradeEvent, TradeItem};
    use crate::persistence::SnapshotItem;
    use crate::services::game_log::eelog::LogPosition;

    /// Taken at a fixed midday: the trade allowance rolls over at 00:00 UTC,
    /// so a stamp from the real clock put these tests' trades across that
    /// reset whenever they ran in the last quarter hour of a UTC day.
    fn snapshot(db: &Db, slug: &str) -> i64 {
        snapshot_at(db, slug, "2026-06-15T12:00:00Z")
    }

    fn snapshot_at(db: &Db, slug: &str, taken: &str) -> i64 {
        db.insert_snapshot(
            "memory",
            Some(taken),
            None,
            &[SnapshotItem {
                slug: slug.into(),
                count: 1,
                leveled: 0,
            }],
        )
        .unwrap()
    }

    /// Log offsets in these tests are the unix seconds the line was written.
    fn position(session: &str, start: i64, end: i64, observed_after: i64) -> LogPosition {
        LogPosition {
            session: session.into(),
            start: start as u64,
            end: end as u64,
            observed_after,
        }
    }

    /// The trade allowance the scan of `id` starts following the log from,
    /// as a scan with the log found records it, its walk begun 30 s before
    /// its stamp.
    fn monitored(db: &Db, id: i64, taken: i64) {
        monitored_from(db, id, taken, Some(taken - 30));
    }

    /// [`monitored`], with the walk's start as the row keeps it.
    fn monitored_from(db: &Db, id: i64, taken: i64, started_at: Option<i64>) {
        let at = position("s", taken, taken, taken);
        let mut observation = Observation::scanned(
            "account".into(),
            id,
            &serde_json::json!({"TradesRemaining": 8}),
            Some(at.clone()),
            Some(at),
            taken - 30,
            taken,
        );
        observation.started_at = started_at;
        db.save_allowance(observation).unwrap();
    }

    fn trade_in(db: &Db, session: &str, at: i64, observed_after: i64, names: &[&str]) {
        let event = TradeEvent {
            partner: "p".into(),
            kind: "purchase".into(),
            plat: 10,
            items: names
                .iter()
                .map(|name| TradeItem {
                    name: (*name).into(),
                    qty: 1,
                    direction: "received".into(),
                })
                .collect(),
            log_stamp: Some(at.to_string()),
        };
        db.insert_trade(
            &event,
            at,
            &position(session, at, at + 1, observed_after),
            &[],
        )
        .unwrap();
    }

    fn trade(db: &Db, at: i64, observed_after: i64, names: &[&str]) {
        trade_in(db, "s", at, observed_after, names);
    }

    fn known(name: &str) -> Option<String> {
        match name {
            "Nikana Prime Blade" => Some("nikana_prime_blade".into()),
            "Primed Flow" => Some("primed_flow".into()),
            "Infernum" => Some("infernum".into()),
            _ => None,
        }
    }

    /// Everything that lets the scan stand: recording, the right account,
    /// nothing changed since its walk began.
    fn watching(taken: i64) -> Watch {
        Watch {
            recording: true,
            same_account: Some(true),
            inventory_changed_at: 0,
            now: taken,
        }
    }

    /// A scan taken this run with the log followed since, and its stamp.
    fn followed(db: &Db) -> (i64, i64) {
        let id = snapshot(db, "/Lotus/A");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        monitored(db, id, taken);
        (id, taken)
    }

    #[test]
    fn the_scan_on_screen_gets_its_stamp_and_the_trades_since() {
        let db = Db::open_in_memory().unwrap();
        let (id, taken) = followed(&db);
        trade(&db, taken - 3600, taken - 3600, &["Nikana Prime Blade"]);
        // Inside the walk margin, but logged before the scan began reading.
        trade(&db, taken - 60, taken - 60, &["Nikana Prime Blade"]);
        trade(
            &db,
            taken + 600,
            taken,
            &["Nikana Prime Blade", "Something New"],
        );
        // Mods and arcanes as EE.log prints them.
        trade(
            &db,
            taken + 900,
            taken,
            &["Primed Flow (LEGENDARY RANK 0)", "Infernum (RARE RANK 3)"],
        );
        let evidence = scan_trades(&db, id, &watching(taken), known)
            .unwrap()
            .unwrap();
        assert_eq!(evidence.taken_at, taken as f64 * 1000.0);
        let traded: Vec<_> = evidence
            .traded
            .iter()
            .map(|t| (t.slug.as_deref(), t.at))
            .collect();
        assert_eq!(
            traded,
            [
                (Some("nikana_prime_blade"), (taken + 600) as f64 * 1000.0),
                (None, (taken + 600) as f64 * 1000.0),
                (Some("primed_flow"), (taken + 900) as f64 * 1000.0),
                (Some("infernum"), (taken + 900) as f64 * 1000.0),
            ]
        );
    }

    #[test]
    fn a_scan_with_a_newer_one_behind_it_or_none_at_all_is_no_evidence() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(scan_trades(&db, 1, &watching(0), known).unwrap(), None);
        let shown = snapshot(&db, "/Lotus/A");
        let held = snapshot(&db, "/Lotus/B");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        monitored(&db, held, taken);
        assert_eq!(
            scan_trades(&db, shown, &watching(taken), known).unwrap(),
            None
        );
        assert!(scan_trades(&db, held, &watching(taken), known)
            .unwrap()
            .is_some());
    }

    // Scenario: the player scans late in the UTC day, trades either side of
    // the reset, and opens My orders after it. The reset changes the trade
    // allowance, not what the inventory holds.
    #[test]
    fn a_scan_still_holds_after_the_utc_reset() {
        let db = Db::open_in_memory().unwrap();
        let id = snapshot_at(&db, "/Lotus/A", "2026-06-15T23:50:00Z");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        monitored(&db, id, taken);
        trade(&db, taken + 300, taken + 300, &["Nikana Prime Blade"]);
        trade(
            &db,
            taken + 900,
            taken + 900,
            &["Primed Flow (LEGENDARY RANK 0)"],
        );
        let after_reset = Watch {
            now: taken + 1800,
            ..watching(taken)
        };
        assert_ne!(after_reset.now.div_euclid(86_400), taken.div_euclid(86_400));
        let evidence = scan_trades(&db, id, &after_reset, known)
            .unwrap()
            .expect("a consistent trade across the reset keeps the scan");
        let traded: Vec<_> = evidence.traded.iter().map(|t| t.slug.as_deref()).collect();
        assert_eq!(traded, [Some("nikana_prime_blade"), Some("primed_flow")]);
    }

    // Scenario: a trade the log saw open at 23:59:59 completes after the
    // reset. Which day's allowance it spent is unknown, so the allowance stops
    // following the log and the scan is no longer evidence.
    #[test]
    fn a_trade_straddling_the_utc_reset_ends_the_evidence() {
        let db = Db::open_in_memory().unwrap();
        let id = snapshot_at(&db, "/Lotus/A", "2026-06-15T23:50:00Z");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        monitored(&db, id, taken);
        let midnight = (taken.div_euclid(86_400) + 1) * 86_400;
        trade(&db, midnight + 5, midnight - 1, &["Nikana Prime Blade"]);
        let after_reset = Watch {
            now: midnight + 600,
            ..watching(taken)
        };
        assert_eq!(scan_trades(&db, id, &after_reset, known).unwrap(), None);
    }

    // Scenario: the game log is not found (a custom Proton prefix), the
    // player buys a part in game and lists it on the website. With no trade
    // recorded, the scan would call it unowned.
    #[test]
    fn a_scan_is_no_evidence_unless_every_trade_since_it_was_recorded() {
        let db = Db::open_in_memory().unwrap();
        let id = snapshot(&db, "/Lotus/A");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        // The log was not found when the scan was taken, so nothing follows it.
        db.save_allowance(Observation::scanned(
            "account".into(),
            id,
            &serde_json::json!({"TradesRemaining": 8}),
            None,
            None,
            taken,
            taken,
        ))
        .unwrap();
        assert_eq!(scan_trades(&db, id, &watching(taken), known).unwrap(), None);

        // Followed, then recording stops: a trade may be held or unread.
        monitored(&db, id, taken);
        assert!(scan_trades(&db, id, &watching(taken), known)
            .unwrap()
            .is_some());
        let paused = Watch {
            recording: false,
            ..watching(taken)
        };
        assert_eq!(scan_trades(&db, id, &paused, known).unwrap(), None);

        // A gap in the log, or a new game run's log, ends the following.
        db.allowance_gap("the game log could not be read").unwrap();
        assert_eq!(scan_trades(&db, id, &watching(taken), known).unwrap(), None);
        monitored(&db, id, taken);
        trade_in(&db, "next-game", taken + 60, taken, &["Nikana Prime Blade"]);
        assert_eq!(scan_trades(&db, id, &watching(taken), known).unwrap(), None);

        // The allowance follows a different scan.
        monitored(&db, id + 1, taken);
        assert_eq!(scan_trades(&db, id, &watching(taken), known).unwrap(), None);
    }

    // Scenario: the app restarts, and the restored scan is followed by a
    // log nobody watched while the app was closed.
    #[test]
    fn a_scan_followed_by_another_app_run_is_no_evidence() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        let (id, taken) = {
            let db = Db::open(&path).unwrap();
            followed(&db)
        };
        let db = Db::open(&path).unwrap();
        assert_eq!(scan_trades(&db, id, &watching(taken), known).unwrap(), None);
    }

    // Scenario: Baro week. The player scans, buys two Primed Flow from Baro
    // and returns to the ship, then raises the listing on the website. No
    // trade says so; the log's return to the ship does.
    #[test]
    fn a_scan_is_no_evidence_once_the_game_says_the_inventory_changed() {
        let db = Db::open_in_memory().unwrap();
        let (id, taken) = followed(&db);
        let since = |changed: i64| Watch {
            inventory_changed_at: changed,
            ..watching(taken)
        };
        // Before the walk began: the scan saw it.
        assert!(scan_trades(&db, id, &since(taken - 31), known)
            .unwrap()
            .is_some());
        // During the walk or after it.
        assert_eq!(
            scan_trades(&db, id, &since(taken - 30), known).unwrap(),
            None
        );
        assert_eq!(
            scan_trades(&db, id, &since(taken + 600), known).unwrap(),
            None
        );
        // A row an older build saved keeps no walk start, so the whole walk
        // margin counts.
        monitored_from(&db, id, taken, None);
        assert_eq!(
            scan_trades(&db, id, &since(taken - 120), known).unwrap(),
            None
        );
    }

    // Scenario: the player switches to an alt account and scans it, as the
    // account-switch notice asks; the listings are the main account's.
    #[test]
    fn a_scan_of_another_account_or_an_unknown_one_is_no_evidence() {
        let db = Db::open_in_memory().unwrap();
        let (id, taken) = followed(&db);
        for same_account in [Some(false), None] {
            let other = Watch {
                same_account,
                ..watching(taken)
            };
            assert_eq!(scan_trades(&db, id, &other, known).unwrap(), None);
        }
    }
}
