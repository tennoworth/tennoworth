//! Ledger + EE.log status commands.
#![allow(
    clippy::unreachable,
    reason = "tauri::command injects unreachable code into async wrappers"
)]

use tauri::{AppHandle, Manager, State};

use crate::contracts::command_error::CmdError;
use crate::persistence::{Db, TradeRow};
use crate::services::game_log::state::EeLogState;

/// How old a read of the account's orders a Trade Session plans from.
const SESSION_ORDERS: std::time::Duration = std::time::Duration::from_secs(2 * 60);

#[tauri::command]
pub async fn trade_session_state(app: AppHandle) -> Result<TradeSessionState, CmdError> {
    tauri::async_runtime::spawn_blocking(move || {
        let market = crate::services::market::sellables::MarketData::load(
            &app.state::<crate::services::market::cache::MarketCache>(),
        );
        let session = app.state::<std::sync::Arc<crate::services::wfm::session::WfmSession>>();
        let signed_in = session.require_signed_in().ok();
        let db = app.state::<Db>();
        session_state(
            &db,
            &market,
            signed_in.as_ref(),
            &crate::services::trading::verdicts::Judge::gather(&app, &db),
            |unlocked| {
                wfm_trading::orders::listing::list_user_order_rows(unlocked)
                    .map_err(|e| e.to_string())
                    .and_then(|body| {
                        crate::services::trading::trades::own_sell_book(&body, unlocked)
                    })
            },
        )
    })
    .await
    .map_err(|e| CmdError::internal(format!("trade session task failed to run: {e}")))?
}

/// Today's allowance first, from the database alone, then the account's orders
/// through the sign-in's shared reads: a failed or missing orders read leaves
/// the copies estimated and never fails the allowance.
fn session_state(
    db: &Db,
    market: &crate::services::market::sellables::MarketData,
    signed_in: Option<&crate::services::wfm::session::SignedIn>,
    judge: &crate::services::trading::verdicts::Judge,
    read: impl FnOnce(
        &wfm_trading::orders::listing::Unlocked,
    ) -> Result<market_domain::orders::OwnSellBook, String>,
) -> Result<TradeSessionState, CmdError> {
    let allowance = db
        .trade_allowance(crate::services::unix_now())
        .map_err(|e| CmdError::internal(e.to_string()))?;
    let book = signed_in
        .and_then(|s| s.reads.orders_or_read(SESSION_ORDERS, || read(&s.unlocked)))
        .filter(|book| book.left_out.is_empty());
    let copies = market
        .session_caps(db, book.as_deref(), judge)
        .map_err(CmdError::internal)?;
    let unlocked = signed_in.map(|s| &s.unlocked);
    let bulk_slugs = unlocked
        .map(|s| {
            s.catalog
                .iter()
                .filter(|(slug, c)| {
                    c.bulk_tradable && c.session_supported && !slug.ends_with("_set")
                })
                .map(|(slug, _)| slug.clone())
                .collect()
        })
        .unwrap_or_default();
    let set_recipes: std::collections::BTreeMap<_, _> = market
        .session_recipes()
        .into_iter()
        .filter(|(slug, _)| match unlocked {
            Some(s) => s.catalog.get(slug).is_some_and(|c| {
                c.session_supported && c.max_rank.is_none() && c.subtypes.is_empty()
            }),
            // Signed out or locked the batch is an estimate, and it offers the
            // sets the snapshot prices, as Sell does; the account's catalog
            // decides once it is open.
            None => market.is_plain_set(slug),
        })
        .collect();
    let supported_slugs = unlocked.map(|s| {
        s.catalog
            .iter()
            .filter(|(slug, c)| c.session_supported || set_recipes.contains_key(*slug))
            .map(|(slug, _)| slug.clone())
            .collect()
    });
    Ok(TradeSessionState {
        allowance,
        listings: book.as_ref().map(|book| {
            // A hidden order cannot be bought from, so it uses no trades.
            let seen = book.orders.iter().filter(|order| order.visible).count();
            u32::try_from(seen).unwrap_or(u32::MAX)
        }),
        orders_read: book.is_some(),
        copies,
        bulk_slugs,
        supported_slugs,
        snapshot_slugs: unlocked.is_none().then(|| market.session_items()),
        set_recipes,
    })
}

#[derive(serde::Serialize)]
pub struct TradeSessionState {
    pub set_recipes: std::collections::BTreeMap<String, std::collections::BTreeMap<String, u32>>,
    pub allowance: crate::services::game_log::allowance::AllowanceView,
    /// Each item's and set's copies, by slug.
    pub copies: std::collections::BTreeMap<String, market_domain::trade_session::SessionCopies>,
    /// Whether the account's orders were read whole: without them nothing
    /// is known to be listed and a plan goes on the estimates.
    pub orders_read: bool,
    /// The account's visible sell orders; null when unread.
    pub listings: Option<u32>,
    pub bulk_slugs: Vec<String>,
    pub supported_slugs: Option<Vec<String>>,
    /// The items an estimated batch may hold while the account is closed and
    /// `supported_slugs` is unknown.
    pub snapshot_slugs: Option<Vec<String>>,
}

/// Newest first; every stored trade without a `limit`.
#[tauri::command]
pub async fn list_trades(app: AppHandle, limit: Option<i64>) -> Result<Vec<TradeRow>, CmdError> {
    tauri::async_runtime::spawn_blocking(move || newest_trades(&app.state::<Db>(), limit))
        .await
        .map_err(|e| CmdError::internal(format!("list trades: {e}")))?
}

fn newest_trades(db: &Db, limit: Option<i64>) -> Result<Vec<TradeRow>, CmdError> {
    db.list_trades(limit.map_or(i64::MAX, |n| n.max(1)))
        .map_err(|e| CmdError::internal(format!("list trades: {e}")))
}

/// The Ledger's figures over every stored trade. `bounds` are the page's local
/// weeks (`market_domain::ledger::WeeklySalesRequest`), and `sets` the ones it
/// reads its history with, so both name a sale the same way.
#[tauri::command]
pub async fn ledger_summary(
    app: AppHandle,
    bounds: Vec<f64>,
    sets: Vec<market_domain::ledger::LedgerSet>,
) -> Result<market_domain::ledger::LedgerSummary, CmdError> {
    tauri::async_runtime::spawn_blocking(move || {
        crate::services::trading::ledger::summary(
            &app.state::<Db>(),
            sets,
            bounds,
            crate::services::unix_now(),
        )
        .map_err(|e| CmdError::internal(format!("ledger summary: {e}")))
    })
    .await
    .map_err(|e| CmdError::internal(format!("ledger summary: {e}")))?
}

/// The trade itself never changes; `reading: null` goes back to it as the game
/// logged it.
#[tauri::command]
pub fn set_trade_reading(
    db: State<'_, Db>,
    id: i64,
    reading: Option<market_domain::ledger::TradeReading>,
) -> Result<(), CmdError> {
    match db.set_trade_reading(id, reading.as_ref(), crate::services::unix_now()) {
        Ok(true) => Ok(()),
        Ok(false) => Err(CmdError::of(
            "not_found",
            "That trade is no longer in the ledger.",
        )),
        Err(e) => Err(CmdError::of("bad_request", e)),
    }
}

#[tauri::command]
pub fn listing_outcomes(
    app: AppHandle,
    db: State<'_, Db>,
) -> Result<crate::services::trading::outcomes::ListingOutcomes, CmdError> {
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    crate::services::trading::outcomes::read(
        &db,
        &market.ledger_sets(),
        &|name| market.report_item(name).map(|(slug, _)| slug),
        crate::services::unix_now(),
    )
    .map_err(|e| CmdError::internal(format!("listing outcomes: {e}")))
}

#[tauri::command]
pub fn set_listing_outcomes(db: State<'_, Db>, enabled: bool) -> Result<(), CmdError> {
    crate::services::trading::outcomes::set_enabled(&db, enabled)
        .map_err(|e| CmdError::internal(format!("listing outcomes: {e}")))
}

/// Whether a detected sale may adjust the matching WFM listings.
#[tauri::command]
pub fn set_auto_close(db: State<'_, Db>, enabled: bool) -> Result<(), CmdError> {
    crate::services::trading::trades::set_auto_close(&db, enabled)
        .map_err(|e| CmdError::internal(format!("auto-close: {e}")))
}

#[derive(serde::Serialize)]
pub struct EeLogStatus {
    /// The EE.log path being tailed, or null when the game's log could not be
    /// found (game never run, non-Steam install, custom prefix) - the SPA
    /// explains the `TENNOWORTH_EELOG` override.
    pub path: Option<String>,
    pub auto_close: bool,
    /// Whether completed trades are being recorded right now.
    /// From memory, not the database: a paused recording usually means the database refused a write.
    pub recording: crate::services::game_log::recording::RecordingState,
    /// The game's language as a warframe.market code, read from the head of its
    /// log; null when the log is missing or names a language the reward overlay
    /// cannot read.
    pub game_language: Option<&'static str>,
}

#[tauri::command]
pub fn eelog_status(db: State<'_, Db>, ee: State<'_, EeLogState>) -> EeLogStatus {
    EeLogStatus {
        path: ee.path().map(|p| p.display().to_string()),
        auto_close: crate::services::trading::trades::auto_close_on(&db),
        recording: ee.recording.state(),
        game_language: ee
            .path()
            .or_else(crate::services::game_log::eelog::locate_log)
            .and_then(|log| crate::overlay::language::game_language(&log)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    fn signed_in(tag: &str) -> crate::services::wfm::session::SignedIn {
        let path =
            std::env::temp_dir().join(format!("session-state-{tag}-{}.enc", std::process::id()));
        let session = crate::services::wfm::session::WfmSession::for_test(path);
        session.debug_set_unlocked(wfm_trading::orders::listing::Unlocked {
            jwt: "jwt.header.body.sig".into(),
            username: tag.into(),
            ingame_name: None,
            platform: "pc".into(),
            catalog: std::sync::Arc::default(),
            id_to_item: std::sync::Arc::default(),
        });
        session.require_signed_in().unwrap()
    }

    fn scanned() -> (Db, crate::services::market::sellables::MarketData) {
        let db = Db::open_in_memory().unwrap();
        let market = serde_json::from_value(serde_json::json!({
            "items": {"test_part": {"vol": 100, "low_sell": 10, "avg": 10, "median_now": 10}},
            "path_to_info": {"/Lotus/TestPart": {"name": "Test Part", "slug": "test_part"}}
        }))
        .unwrap();
        let id = db
            .insert_snapshot(
                "memory",
                Some("1970-01-01T00:01:40Z"),
                None,
                &[crate::persistence::SnapshotItem {
                    slug: "/Lotus/TestPart".into(),
                    count: 4,
                    leveled: 0,
                }],
            )
            .unwrap();
        db.save_allowance(crate::services::game_log::allowance::Observation::scanned(
            "account".into(),
            id,
            &serde_json::json!({"TradesRemaining": 8}),
            None,
            None,
            crate::services::unix_now(),
            crate::services::unix_now(),
        ))
        .unwrap();
        (db, market)
    }

    #[test]
    fn the_trade_list_is_whole_unless_a_limit_is_asked_for() {
        let db = crate::services::trading::ledger::tests::stored(2_001);
        assert_eq!(newest_trades(&db, None).unwrap().len(), 2_001);
        assert_eq!(newest_trades(&db, Some(50)).unwrap()[0].id, 2_001);
        assert_eq!(newest_trades(&db, Some(50)).unwrap().len(), 50);
    }

    #[test]
    fn a_failed_orders_read_is_not_retried_while_the_allowance_still_answers() {
        let (db, market) = scanned();
        let signed_in = signed_in("failed-read");
        let asked = AtomicU32::new(0);
        let failing = |_: &wfm_trading::orders::listing::Unlocked| {
            asked.fetch_add(1, Ordering::SeqCst);
            Err("warframe.market is limiting requests".to_owned())
        };
        for _ in 0..3 {
            let state = session_state(&db, &market, Some(&signed_in), &Default::default(), failing)
                .unwrap();
            assert!(state.allowance.remaining.is_some());
            assert!(!state.orders_read);
            assert_eq!(state.listings, None);
            assert_eq!(state.copies["test_part"].listed, None);
            assert_eq!(state.copies["test_part"].cap, 4);
        }
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn read_orders_count_the_live_listing_and_its_lot() {
        let (db, market) = scanned();
        let signed_in = signed_in("read-orders");
        let state = session_state(&db, &market, Some(&signed_in), &Default::default(), |_| {
            Ok(market_domain::orders::OwnSellBook {
                orders: vec![market_domain::orders::OwnSellOrder {
                    id: "o1".into(),
                    slug: "test_part".into(),
                    rank: None,
                    subtype: None,
                    quantity: 3,
                    platinum: 10,
                    per_trade: 3,
                    visible: true,
                    created_at: None,
                }],
                left_out: vec![],
            })
        })
        .unwrap();
        assert!(state.orders_read);
        assert_eq!(state.listings, Some(1));
        let copies = &state.copies["test_part"];
        assert_eq!(
            (
                copies.free,
                copies.listed,
                copies.listed_per_trade,
                copies.holds
            ),
            (Some(1), Some(3), Some(3), Some(4))
        );
        // Signed out: no orders, the allowance all the same.
        let state =
            session_state(&db, &market, None, &Default::default(), |_| unreachable!()).unwrap();
        assert!(!state.orders_read && state.allowance.remaining.is_some());
    }

    // The account's catalog says which sets it can list. Until it is open the
    // estimates still offer them, or a set Sell sells whole goes in as parts.
    #[test]
    fn a_closed_account_plans_the_sets_the_snapshot_prices() {
        let (db, _) = scanned();
        let parts = serde_json::json!([
            {"slug": "test_part", "quantity": 1}, {"slug": "other_part", "quantity": 1}
        ]);
        let market = serde_json::from_value(serde_json::json!({
            "items": {"test_part": {"tags": ["prime", "component"]},
                "other_part": {"tags": ["prime", "warframe", "blueprint"]},
                "versioned_part": {"tags": ["component"], "subtypes": ["blueprint", "crafted"]},
                "test_set": {"tags": ["prime", "set"]},
                "versioned_set": {"subtypes": ["blueprint", "crafted"]}},
            "set_to_parts": {"test_set": {"name": "Test", "parts": parts.clone()},
                "versioned_set": {"name": "Versioned", "parts": parts}},
            "path_to_info": {"/Lotus/TestPart": {"name": "Test Part", "slug": "test_part"}}
        }))
        .unwrap();
        let closed =
            session_state(&db, &market, None, &Default::default(), |_| unreachable!()).unwrap();
        assert_eq!(closed.set_recipes.keys().collect::<Vec<_>>(), ["test_set"]);
        assert!(closed.supported_slugs.is_none());
        // A main blueprint is refused once the account opens, so it is not
        // promised before.
        assert_eq!(closed.snapshot_slugs.unwrap(), ["test_part"]);
        // Open, the catalog decides: this one lists neither set.
        let open = session_state(
            &db,
            &market,
            Some(&signed_in("sets")),
            &Default::default(),
            |_| Err("unread".to_owned()),
        )
        .unwrap();
        assert!(open.set_recipes.is_empty());
        assert!(open.snapshot_slugs.is_none());
    }

    // The listing of a mod that also comes as an Atragraph card names its
    // regular card; the batch must relist it with its lot and price.
    #[test]
    fn a_regular_card_listing_gives_the_batch_its_lot() {
        let (db, market) = scanned();
        let signed_in = signed_in("regular-card");
        let state = session_state(&db, &market, Some(&signed_in), &Default::default(), |_| {
            Ok(market_domain::orders::OwnSellBook {
                orders: vec![market_domain::orders::OwnSellOrder {
                    id: "o1".into(),
                    slug: "test_part".into(),
                    rank: Some(0),
                    subtype: Some("regular".into()),
                    quantity: 2,
                    platinum: 10,
                    per_trade: 2,
                    visible: true,
                    created_at: None,
                }],
                left_out: vec![],
            })
        })
        .unwrap();
        let copies = &state.copies["test_part"];
        assert_eq!((copies.listed, copies.listed_per_trade), (Some(2), Some(2)));
    }

    #[test]
    fn a_hidden_listing_is_not_counted_among_the_listings_using_trades() {
        let (db, market) = scanned();
        let signed_in = signed_in("hidden-order");
        let state = session_state(&db, &market, Some(&signed_in), &Default::default(), |_| {
            Ok(market_domain::orders::OwnSellBook {
                orders: vec![market_domain::orders::OwnSellOrder {
                    id: "o1".into(),
                    slug: "test_part".into(),
                    rank: None,
                    subtype: None,
                    quantity: 2,
                    platinum: 10,
                    per_trade: 1,
                    visible: false,
                    created_at: None,
                }],
                left_out: vec![],
            })
        })
        .unwrap();
        assert_eq!(state.listings, Some(0));
        assert!(state.copies["test_part"].hidden);
        assert_eq!(state.copies["test_part"].cap, 4);
    }
}
