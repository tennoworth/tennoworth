//! Instant price-watch alerts from WFM's live order stream.
//!
//! The polling checker (watch.rs) stays the reliable path - every 10 minutes
//! it evaluates each watch against the real top-of-book, so state converges
//! even if this stream is down for hours. This thread adds the fast path:
//! `newOrders` pushes every order anyone posts, and a fresh order that
//! satisfies a watch notifies in seconds. Same notification, same re-arm
//! window, same Db bookkeeping as a poll hit - a fire from either path
//! re-arms both.
//!
//! Behaviour under uncertainty is deliberately conservative: anything that
//! can't be resolved (unknown itemId, stale cache, no watches) does nothing,
//! because the poll pass will catch it within 10 minutes anyway.

use crate::services::unix_now;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use wfm_trading::http::browser_client;
use wfm_trading::market::catalog::{fetch_wfm_catalog, index_item_meta, ItemMeta, WfmCatalogItem};
use wfm_trading::presence::ws::{order_matches_watch, run_new_orders_stream, NewOrder};

use crate::persistence::{Db, Watch};
use crate::services::diagnostics::{ComponentState, Fault, Problem, ProblemCode};
use crate::services::watches::poll::{
    describe, is_rearmed, price_for_watch, WatchOutcome, EVENT_WATCH_FIRED,
};
use crate::services::wfm::session::WfmSession;

/// With no watches configured there is nothing to stream for; re-check this
/// often. (The rules prefer WS over polling, but an idle firehose for zero
/// watches is still waste.)
const IDLE_RECHECK: Duration = Duration::from_secs(5 * 60);
/// Reconnect backoff bounds after a dropped stream.
const BACKOFF_MIN: Duration = Duration::from_secs(15);
const BACKOFF_MAX: Duration = Duration::from_secs(15 * 60);
/// How stale the in-memory watch list may get before an event re-reads it.
const WATCH_CACHE_TTL: Duration = Duration::from_secs(60);

/// When the current stream connection delivered its first order; `None` while
/// it is down. The poll pass reads it to decide how long it may wait.
static LIVE_SINCE: std::sync::Mutex<Option<Instant>> = std::sync::Mutex::new(None);

pub fn live_since() -> Option<Instant> {
    *LIVE_SINCE.lock().unwrap_or_else(|e| e.into_inner())
}

fn set_live(since: Option<Instant>) {
    *LIVE_SINCE.lock().unwrap_or_else(|e| e.into_inner()) = since;
}

struct WatchCache {
    watches: Vec<Watch>,
    read_at: Instant,
}

impl WatchCache {
    fn fresh(db: &Db) -> Self {
        WatchCache {
            watches: db.list_watches().unwrap_or_default(),
            read_at: Instant::now(),
        }
    }
    fn refresh_if_stale(&mut self, db: &Db) {
        if self.read_at.elapsed() > WATCH_CACHE_TTL {
            *self = WatchCache::fresh(db);
        }
    }
}

/// The pure decision: which watch (if any) does this streamed order fire?
/// Own orders never fire (listing your own item must not "satisfy" your own
/// watch); re-arming mirrors watch.rs.
pub fn match_order(
    o: &NewOrder,
    slug: &str,
    watches: &[Watch],
    me: Option<&str>,
    now: i64,
) -> Option<usize> {
    if let (Some(me), Some(by)) = (me, o.user_name.as_deref()) {
        if by.eq_ignore_ascii_case(me) {
            return None;
        }
    }
    watches.iter().position(|w| {
        w.slug == slug
            && order_matches_watch(
                o,
                &w.side,
                w.threshold,
                w.rank.map(|r| r.max(0) as u32),
                w.subtype.as_deref(),
            )
            && is_rearmed(w.last_fired_at, now)
    })
}

// The unlocked session already owns the index; cloning its Arc avoids both
// the multi-MB request and reindexing on reconnect. Logged-out watches still
// need an anonymous catalog fetch.
fn stream_catalog(
    cached: Option<Arc<BTreeMap<String, ItemMeta>>>,
    fetch: impl FnOnce() -> anyhow::Result<BTreeMap<String, WfmCatalogItem>>,
) -> anyhow::Result<Arc<BTreeMap<String, ItemMeta>>> {
    if let Some(catalog) = cached {
        return Ok(catalog);
    }
    fetch().map(|catalog| Arc::new(index_item_meta(&catalog)))
}

/// Start the stream thread. Never takes the app down; every failure logs and
/// backs off.
pub fn start_stream(app: AppHandle) {
    std::thread::Builder::new()
        .name("watch-stream".into())
        .spawn(move || {
            wfm_client::governor::with_context(
                wfm_client::governor::Context {
                    background: true,
                    ..Default::default()
                },
                || run(app),
            )
        })
        .map(|_| ())
        .unwrap_or_else(|e| eprintln!("tennoworth: watch stream thread failed to start: {e}"));
}

static STREAM: Fault = Fault::new();

pub fn state() -> ComponentState {
    STREAM.state()
}

fn run(app: AppHandle) {
    let mut backoff = BACKOFF_MIN;
    loop {
        if wfm_client::governor::process()
            .check(
                wfm_client::governor::Kind::WebSocket,
                &wfm_client::governor::context(),
            )
            .is_err()
        {
            std::thread::sleep(Duration::from_secs(5));
            continue;
        }
        // No watches → no connection. Cheap Db read every 5 min.
        let have_watches = app
            .state::<Db>()
            .list_watches()
            .map(|w| !w.is_empty())
            .unwrap_or(false);
        if !have_watches {
            std::thread::sleep(IDLE_RECHECK);
            continue;
        }

        let (platform, me, cached_catalog) = app
            .state::<Arc<WfmSession>>()
            .require_unlocked()
            .map(|u| {
                (
                    u.platform.clone(),
                    Some(u.username.clone()),
                    Some(u.id_to_item.clone()),
                )
            })
            .unwrap_or_else(|_| ("pc".to_string(), None, None));

        let id_to_item = match stream_catalog(cached_catalog, || {
            browser_client(60).and_then(|c| fetch_wfm_catalog(&c, &platform))
        }) {
            Ok(catalog) => catalog,
            Err(e) => {
                eprintln!(
                    "tennoworth: watch stream: catalog load failed: {e}; retrying in {backoff:?}"
                );
                std::thread::sleep(backoff + wfm_client::governor::jitter(5000));
                backoff = (backoff * 2).min(BACKOFF_MAX);
                continue;
            }
        };

        let app2 = app.clone();
        let me2 = me.clone();
        let mut cache = WatchCache::fresh(&app.state::<Db>());
        let mut on_order = move |o: NewOrder| {
            // A delivered order, not the handshake, proves the stream is live.
            if live_since().is_none() {
                set_live(Some(Instant::now()));
            }
            let Some(ItemMeta { name: _, slug }) = id_to_item.get(&o.item_id) else {
                return; // item newer than the cached catalog - poll path covers it
            };
            let db = app2.state::<Db>();
            cache.refresh_if_stale(&db);
            let now = unix_now();
            let Some(i) = match_order(&o, slug, &cache.watches, me2.as_deref(), now) else {
                return;
            };
            let Some(w) = cache.watches.get(i) else {
                return;
            };
            let mut outcome = WatchOutcome {
                id: w.id,
                slug: w.slug.clone(),
                name: w.name.clone(),
                side: w.side.clone(),
                threshold: w.threshold,
                price: price_for_watch(&w.side, o.platinum),
                satisfied: true,
                fire: true,
            };
            let offer = outcome
                .price
                .zip(o.user_name.as_deref())
                .and_then(|(price, player)| {
                    crate::services::watches::offer::offer_for(w, price, player, now)
                });
            outcome.fire =
                crate::services::watches::poll::notify_watch(&app2, &outcome, offer, now);
            if let Err(e) =
                db.record_watch_check(w.id, outcome.price, now, outcome.fire.then_some(now))
            {
                eprintln!("tennoworth: watch stream: record failed for #{}: {e}", w.id);
            }
            let body = describe(&outcome);
            if outcome.fire {
                let _ = app2.emit(EVENT_WATCH_FIRED, &outcome);
                eprintln!("tennoworth: watch stream fired #{} ({})", w.id, body);
            }
            // The fire stamped last_fired_at - reload so the re-arm window
            // holds even inside the cache TTL.
            cache = WatchCache::fresh(&db);
        };

        eprintln!("tennoworth: watch stream connecting ({platform})");
        let connected_at = Instant::now();
        let ended = run_new_orders_stream(&platform, &mut on_order, &|| false);
        set_live(None);
        match ended {
            Ok(()) => continue,
            Err(e) => {
                // A connection that lived a while earned a fresh backoff; only
                // consecutive fast failures escalate.
                if connected_at.elapsed() > Duration::from_secs(300) {
                    backoff = BACKOFF_MIN;
                    STREAM.worked();
                }
                if wfm_trading::presence::ws::is_stream_fault(&e) {
                    STREAM.failed(Problem::new(ProblemCode::StreamFailed));
                }
                eprintln!("tennoworth: watch stream dropped: {e}; reconnecting in {backoff:?}");
                std::thread::sleep(backoff + wfm_client::governor::jitter(5000));
                backoff = (backoff * 2).min(BACKOFF_MAX);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::watches::poll::REARM_AFTER_SECS;

    #[test]
    fn reconnect_with_cached_catalog_makes_no_catalog_request() {
        let cached = Arc::new(BTreeMap::from([(
            "item-id".into(),
            ItemMeta {
                name: "Primed Flow".into(),
                slug: "primed_flow".into(),
            },
        )]));
        let requests = std::cell::Cell::new(0);
        for _ in 0..3 {
            let result = stream_catalog(Some(cached.clone()), || {
                requests.set(requests.get() + 1);
                Err(anyhow::anyhow!("catalog endpoint unavailable"))
            });
            assert_eq!(requests.get(), 0);
            assert!(Arc::ptr_eq(&cached, &result.unwrap()));
        }
    }

    #[test]
    fn logged_out_stream_fetches_and_indexes_the_catalog() {
        let requests = std::cell::Cell::new(0);
        let catalog = stream_catalog(None, || {
            requests.set(requests.get() + 1);
            Ok(BTreeMap::from([(
                "primed_flow".into(),
                WfmCatalogItem {
                    item_id: "item-id".into(),
                    bulk_tradable: false,
                    session_supported: true,
                    display_name: "Primed Flow".into(),
                    max_rank: Some(10),
                    subtypes: vec![],
                },
            )]))
        })
        .unwrap();
        assert_eq!(requests.get(), 1);
        assert_eq!(catalog["item-id"].slug, "primed_flow");
        assert_eq!(catalog["item-id"].name, "Primed Flow");
        assert!(stream_catalog(None, || Err(anyhow::anyhow!("offline"))).is_err());
    }

    fn watch(id: i64, slug: &str, side: &str, threshold: i64, last_fired_at: Option<i64>) -> Watch {
        Watch {
            id,
            slug: slug.into(),
            name: slug.into(),
            subtype: None,
            rank: Some(0),
            side: side.into(),
            threshold,
            created_at: String::new(),
            last_price: None,
            last_checked_at: None,
            last_fired_at,
        }
    }

    fn order(side: &str, plat: u32, by: Option<&str>) -> NewOrder {
        NewOrder {
            id: "o".into(),
            side: side.into(),
            platinum: f64::from(plat),
            quantity: 1,
            rank: Some(0),
            subtype: None,
            item_id: "i".into(),
            user_name: by.map(String::from),
            user_status: None,
            visible: true,
        }
    }

    #[test]
    fn streaming_and_polling_agree_on_fractional_unit_quotes() {
        for side in ["buy", "sell"] {
            let w = watch(1, "item", side, 8, None);
            let frame = serde_json::json!({"route":"@wfm|event/subscriptions/newOrder", "payload":{
                "id":"lot", "itemId":"i", "type":side, "platinum":36, "perTrade":5, "quantity":5
            }});
            let wfm_trading::presence::ws::WsEvent::NewOrder(order) =
                wfm_trading::presence::ws::parse_ws_event(&frame.to_string())
            else {
                panic!("expected bulk order")
            };
            let top = wfm_trading::market::live_top::LiveTop {
                slug: "item".into(),
                rank: Some(0),
                subtype: None,
                sells: vec![7.2],
                buys: vec![7.2],
                low_sell: Some(7.2),
                top_buy: Some(7.2),
                own_ask: None,
                own_bid: None,
                low_sell_by: None,
                top_buy_by: None,
                error: None,
                buyer_book: None,
            };
            let polled = crate::services::watches::poll::evaluate(&w, Some(&top), 1000);
            assert_eq!(
                match_order(&order, "item", &[w], None, 1000).is_some(),
                polled.fire
            );
            assert_eq!(price_for_watch(side, order.platinum), polled.price);
            assert_eq!(polled.price, Some(if side == "sell" { 8 } else { 7 }));
        }
    }

    #[test]
    fn fires_the_matching_armed_watch_and_only_that_one() {
        let ws = vec![
            watch(1, "primed_flow", "buy", 60, None),
            watch(2, "primed_flow", "buy", 40, None),
            watch(3, "other_item", "buy", 1, None),
        ];
        // 50p bid: below watch 1's floor, at/above watch 2's.
        assert_eq!(
            match_order(
                &order("buy", 50, Some("Stranger")),
                "primed_flow",
                &ws,
                None,
                1000
            ),
            Some(1)
        );
    }

    #[test]
    fn own_orders_and_unarmed_watches_never_fire() {
        let ws = vec![watch(1, "primed_flow", "buy", 40, Some(900))];
        // own order (case-insensitive)
        assert_eq!(
            match_order(
                &order("buy", 99, Some("prowly")),
                "primed_flow",
                &ws,
                Some("Prowly"),
                1000
            ),
            None
        );
        // within the re-arm window
        assert_eq!(
            match_order(
                &order("buy", 99, Some("Stranger")),
                "primed_flow",
                &ws,
                None,
                900 + REARM_AFTER_SECS - 1
            ),
            None
        );
        // re-armed
        assert_eq!(
            match_order(
                &order("buy", 99, Some("Stranger")),
                "primed_flow",
                &ws,
                None,
                900 + REARM_AFTER_SECS
            ),
            Some(0)
        );
    }
}
