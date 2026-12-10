//! What My orders needs to judge a listing against the scan the webview
//! shows: when that scan was taken, and the items traded since. Read from the
//! snapshot history and the ledger, so the webview neither keeps its own
//! clock for the scan nor pages through the ledger.

use market_domain::listing::{TradedItem, SCAN_WALK_MS};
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
    /// Items in the trades logged since, or while its walk may have run.
    pub traded: Vec<TradedItem>,
}

/// The stamp of `snapshot_id` and the items traded since, `None` unless it is
/// the newest snapshot: a newer one, adopted or held for the player to load,
/// means the inventory changed after the one on screen. `slug_for` names an
/// item by its display name, without the "(RARE RANK 0)" tag the game prints
/// after a mod or arcane; `None` keeps the line unnamed.
pub fn scan_trades(
    db: &Db,
    snapshot_id: i64,
    slug_for: impl Fn(&str) -> Option<String>,
) -> rusqlite::Result<Option<ScanTrades>> {
    let Some((latest, taken_at)) = db.latest_snapshot_stamp()? else {
        return Ok(None);
    };
    if latest != snapshot_id {
        return Ok(None);
    }
    let walk_secs = (SCAN_WALK_MS / 1000.0) as i64;
    let trades = db.trades_between(taken_at - walk_secs - 1, i64::MAX)?;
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
    use crate::contracts::trading::{TradeEvent, TradeItem};
    use crate::persistence::SnapshotItem;
    use crate::services::game_log::eelog::LogPosition;

    fn snapshot(db: &Db, slug: &str) -> i64 {
        db.record_snapshot(
            "memory",
            None,
            &[SnapshotItem {
                slug: slug.into(),
                count: 1,
                leveled: 0,
            }],
            &[],
        )
        .unwrap()
    }

    fn trade(db: &Db, at: i64, names: &[&str]) {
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
        let position = LogPosition {
            session: "s".into(),
            start: at as u64,
            end: at as u64 + 1,
            observed_after: 0,
        };
        db.insert_trade(&event, at, &position, &[]).unwrap();
    }

    fn known(name: &str) -> Option<String> {
        match name {
            "Nikana Prime Blade" => Some("nikana_prime_blade".into()),
            "Primed Flow" => Some("primed_flow".into()),
            "Infernum" => Some("infernum".into()),
            _ => None,
        }
    }

    #[test]
    fn the_scan_on_screen_gets_its_stamp_and_the_trades_since() {
        let db = Db::open_in_memory().unwrap();
        let id = snapshot(&db, "/Lotus/A");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        trade(&db, taken - 3600, &["Nikana Prime Blade"]);
        trade(&db, taken - 60, &["Nikana Prime Blade"]);
        trade(&db, taken + 600, &["Nikana Prime Blade", "Something New"]);
        // Mods and arcanes as EE.log prints them.
        trade(
            &db,
            taken + 900,
            &["Primed Flow (LEGENDARY RANK 0)", "Infernum (RARE RANK 3)"],
        );
        let evidence = scan_trades(&db, id, known).unwrap().unwrap();
        assert_eq!(evidence.taken_at, taken as f64 * 1000.0);
        let traded: Vec<_> = evidence
            .traded
            .iter()
            .map(|t| (t.slug.as_deref(), t.at))
            .collect();
        assert_eq!(
            traded,
            [
                (Some("nikana_prime_blade"), (taken - 60) as f64 * 1000.0),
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
        assert_eq!(scan_trades(&db, 1, known).unwrap(), None);
        let shown = snapshot(&db, "/Lotus/A");
        let held = snapshot(&db, "/Lotus/B");
        assert_eq!(scan_trades(&db, shown, known).unwrap(), None);
        assert!(scan_trades(&db, held, known).unwrap().is_some());
    }
}
