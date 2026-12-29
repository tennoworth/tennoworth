//! Market snapshot cache access + refresh, and the sellables ranking the SPA
//! reads directly (the tray reads the same ranking via [`crate::shell::tray`]).
#![allow(
    clippy::unreachable,
    reason = "tauri::command injects unreachable code into async wrappers"
)]

use std::sync::Arc;

use market_domain::advisor::AdviceAnswer;
use market_domain::limits::MAX_LIVE_QUERIES;
use tauri::{AppHandle, Emitter, Manager, State};

use crate::poison::guard;
use wfm_trading::market::live_top::{fetch_live_tops, LiveTop, LiveTopQuery};
use wfm_trading::market::rivens::{fetch_riven_comps, RivenAuction, RivenStatFilter};

use crate::contracts::command_error::{CmdError, ErrorCategory};
use crate::persistence::Db;
use crate::services::market::cache::{MarketCache, RefreshResult};
use crate::services::market::sellables::{self, SellableRow};
use crate::services::notifications::reminders::HISTORY_EVENT;
use crate::services::wfm::session::WfmSession;
use crate::shell::tray::{rebuild_tray, TrayState};

/// The tray labels the last rebuild pushed + the last post-scan summary -
/// evidence surface for the probe (the GTK menu isn't screenshot-able headless)
/// and the backing for a later in-window "last scan" recap.
#[derive(serde::Serialize)]
pub struct TrayStateReport {
    labels: Vec<String>,
    last_notification: Option<sellables::ScanNotification>,
}

/// The app-data-cached market snapshot, or null on a first run / unreadable
/// cache. No network: the SPA prefers the cache over the compile-time floor.
#[tauri::command]
pub fn cached_market(cache: State<'_, MarketCache>) -> Option<String> {
    sellables::MarketData::hand_to_page(&cache)
}

/// The prime calendar's advice on `slugs`, worked out from the snapshot the
/// page shows (named by its `updated_at`) and the price history on disk.
#[tauri::command]
pub async fn sell_advice(
    app: AppHandle,
    slugs: Vec<String>,
    snapshot: String,
) -> Result<AdviceAnswer, CmdError> {
    tauri::async_runtime::spawn_blocking(move || {
        let now = jiff::Timestamp::now().as_millisecond() as f64;
        sellables::page_advice(&app.state::<MarketCache>(), &slugs, &snapshot, now)
    })
    .await
    .map_err(|e| CmdError::internal(format!("advice task failed to run: {e}")))?
    .ok_or_else(|| CmdError::of("snapshot_changed", "The market prices changed. Try again."))
}

#[tauri::command]
pub fn get_announcements(
    cache: State<'_, MarketCache>,
) -> Option<crate::services::announcements::AnnouncementFeed> {
    crate::services::announcements::load(&cache)
}

/// Conditionally refresh the market snapshot from tennoworth.app (ETag /
/// If-None-Match), updating the app-data cache. Async + spawn_blocking so the
/// network call never blocks the event loop (reqwest::blocking must not run on
/// an async worker). Network/HTTP/body failures are swallowed inside `market::refresh`
/// and return a no-op result - the only Err here is the blocking task failing to run.
#[tauri::command]
pub async fn refresh_market(
    app: AppHandle,
    cache: State<'_, MarketCache>,
) -> Result<RefreshResult, CmdError> {
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        handle.state::<MarketCache>().refresh_market()
    })
    .await
    .map_err(|e| {
        CmdError::diagnostic(
            "market_refresh_failed",
            format!("market refresh task failed to run: {e}"),
            ErrorCategory::UnclassifiedError,
            None,
        )
    })?;
    // A fresh snapshot can re-price the tray's sellables - rebuild it (no
    // notification; that's a scan-only surface). Only when the body changed.
    if result.updated {
        if let Some(body) = result.body.as_deref() {
            cache.hand_over(body);
        }
        rebuild_tray(&app);
    }
    Ok(result)
}

/// An item's description and max-rank effect for the picture viewer, or null
/// when the host has none. May fetch `item-text.json`, so it runs off the webview's thread.
#[tauri::command]
pub async fn item_text(
    app: AppHandle,
    slug: String,
) -> Option<crate::services::market::item_text::ItemText> {
    tauri::async_runtime::spawn_blocking(move || {
        app.try_state::<crate::services::market::item_text::TextStore>()?
            .text(&slug)
    })
    .await
    .ok()
    .flatten()
}

#[tauri::command]
pub fn tray_state(state: State<'_, TrayState>) -> TrayStateReport {
    TrayStateReport {
        labels: guard(&state.labels).clone(),
        last_notification: *guard(&state.last_notification),
    }
}

/// Rank the latest snapshot x market by the shared sell-priority score and
/// return the top `limit` sellables. The single join both the tray menu and the
/// post-scan notification consume; reads the freshest market it holds.
#[tauri::command]
pub fn top_sellables(
    db: State<'_, Db>,
    cache: State<'_, MarketCache>,
    session: State<'_, Arc<WfmSession>>,
    limit: usize,
) -> Vec<SellableRow> {
    let market = sellables::MarketData::load(&cache);
    let mut rows = sellables::rank_sellables(
        &db,
        &market,
        crate::services::trading::protection::signed_in_orders(&session),
    );
    rows.truncate(limit);
    rows
}

/// The cached history.json body (year-long daily medians derived from relics.run),
/// or null when never fetched.
///
/// Off the main thread: the file is ~10 MB.
#[tauri::command]
pub async fn cached_history(app: AppHandle) -> Option<String> {
    tauri::async_runtime::spawn_blocking(move || app.try_state::<MarketCache>()?.cached_history())
        .await
        .ok()
        .flatten()
}

/// Conditionally refresh history.json from tennoworth.app (~1 MB gzipped, new
/// once a day). Every ranking uses it, so a new one rebuilds the tray and has
/// the page ask for advice again.
#[tauri::command]
pub async fn refresh_history(app: AppHandle) -> Result<RefreshResult, CmdError> {
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        handle.state::<MarketCache>().refresh_history()
    })
    .await
    .map_err(|e| {
        CmdError::diagnostic(
            "history_refresh_failed",
            format!("history refresh task failed to run: {e}"),
            ErrorCategory::UnclassifiedError,
            None,
        )
    })?;
    if result.updated {
        rebuild_tray(&app);
        let _ = app.emit(HISTORY_EVENT, ());
    }
    Ok(result)
}

/// Progress event for [`live_top_prices`]: `{ request_id, done, total }` after
/// each item. Every live-price surface listens on this one channel, so the id
/// lets each keep only its own request's progress.
pub const EVENT_LIVE_TOP_PROGRESS: &str = "live-top-progress";

#[derive(serde::Serialize, Clone)]
struct LiveTopProgress {
    request_id: u32,
    done: usize,
    total: usize,
}

/// Live top-of-book (≤5 best online asks/bids) for each query's exact tier, from
/// WFM v2 `/orders/item/{slug}/top`. Public endpoint: when a login is unlocked its
/// platform is used so the prices match the market the user lists on (else `pc`),
/// and the user's own orders are reported separately (`own_ask` / `own_bid`)
/// instead of being counted as competition. Paced at WFM's 3 req/s ceiling and
/// capped at `MAX_LIVE_QUERIES` per call: a whole-inventory sweep is the scraper's job.
/// A caller that passes no `request_id` gets no progress emitted.
#[tauri::command]
pub async fn live_top_prices(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
    queries: Vec<LiveTopQuery>,
    request_id: Option<u32>,
) -> Result<Vec<LiveTop>, CmdError> {
    if queries.len() > MAX_LIVE_QUERIES {
        return Err(CmdError::of(
            "too_many",
            format!(
                "{} items requested; the live-price check takes at most {MAX_LIVE_QUERIES} at a time",
                queries.len()
            ),
        ));
    }
    // Logged in: use the login's market and keep the user's own orders out of
    // the competition figures. Logged out: pc, everyone counts.
    let (platform, me) = session
        .require_unlocked()
        .map(|u| (u.platform.clone(), Some(u.username.clone())))
        .unwrap_or_else(|_| ("pc".to_string(), None));
    tauri::async_runtime::spawn_blocking(move || {
        fetch_live_tops(&platform, me.as_deref(), &queries, |done, total| {
            if let Some(request_id) = request_id {
                let _ = app.emit(
                    EVENT_LIVE_TOP_PROGRESS,
                    LiveTopProgress {
                        request_id,
                        done,
                        total,
                    },
                );
            }
        })
        .map_err(CmdError::wfm)
    })
    .await
    .map_err(|e| CmdError::internal(format!("live price task failed to run: {e}")))?
}

/// The ≤20 cheapest buyouts for one weapon's rivens, optionally narrowed to
/// rolls sharing `stats`, from WFM's v1 `/auctions/search` (public; a login only
/// chooses the market platform). WFM's shared 10/min auction cap is enforced in
/// `wfm_trading::market::rivens`.
#[tauri::command]
pub async fn riven_comps(
    session: State<'_, Arc<WfmSession>>,
    weapon: String,
    stats: Option<RivenStatFilter>,
) -> Result<Vec<RivenAuction>, CmdError> {
    if weapon.is_empty() || weapon.len() > 80 {
        return Err(CmdError::of("bad_weapon", "invalid weapon slug"));
    }
    let stats = stats.unwrap_or_default();
    let platform = session
        .require_unlocked()
        .map(|u| u.platform.clone())
        .unwrap_or_else(|_| "pc".to_string());
    tauri::async_runtime::spawn_blocking(move || {
        fetch_riven_comps(&platform, &weapon, &stats).map_err(CmdError::wfm)
    })
    .await
    .map_err(|e| CmdError::internal(format!("riven comps task failed to run: {e}")))?
}
