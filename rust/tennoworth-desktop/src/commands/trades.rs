//! Ledger + EE.log status commands.

use tauri::{AppHandle, Manager, State};

use crate::contracts::command_error::CmdError;
use crate::persistence::{Db, TradeRow};
use crate::services::game_log::state::EeLogState;

#[tauri::command]
pub fn trade_session_state(
    app: AppHandle,
    db: State<'_, Db>,
) -> Result<TradeSessionState, CmdError> {
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let allowance = db
        .trade_allowance(crate::services::unix_now())
        .map_err(|e| CmdError::internal(e.to_string()))?;
    let quantities = market.session_quantities(&db).map_err(CmdError::internal)?;
    let session = app.state::<std::sync::Arc<crate::services::wfm::session::WfmSession>>();
    let unlocked = session.require_unlocked().ok();
    let bulk_slugs = unlocked
        .as_ref()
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
        .filter(|(slug, _)| {
            unlocked
                .as_ref()
                .and_then(|s| s.catalog.get(slug))
                .is_some_and(|c| {
                    c.session_supported && c.max_rank.is_none() && c.subtypes.is_empty()
                })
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
        quantities,
        bulk_slugs,
        supported_slugs,
        set_recipes,
    })
}

#[derive(serde::Serialize)]
pub struct TradeSessionState {
    pub set_recipes: std::collections::BTreeMap<String, std::collections::BTreeMap<String, u32>>,
    pub allowance: crate::services::game_log::allowance::AllowanceView,
    pub quantities: std::collections::BTreeMap<String, u32>,
    pub bulk_slugs: Vec<String>,
    pub supported_slugs: Option<Vec<String>>,
}

#[tauri::command]
pub fn list_trades(db: State<'_, Db>, limit: Option<i64>) -> Result<Vec<TradeRow>, CmdError> {
    db.list_trades(limit.unwrap_or(200).clamp(1, 2000))
        .map_err(|e| CmdError::internal(format!("list trades: {e}")))
}

/// Correct how a recorded trade is read, or (`reading: null`) go back to the
/// trade as the game logged it. The trade itself never changes.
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
    /// found (game never run on this machine, non-Steam install, custom
    /// prefix) - the SPA explains the `TENNOWORTH_EELOG` override.
    pub path: Option<String>,
    pub auto_close: bool,
    /// Whether completed trades are being recorded right now.
    ///
    /// Read from memory, deliberately not from the database: the pause this
    /// reports is usually a database that refused a write, and a health flag
    /// stored there would answer with the health of the thing that just failed.
    pub recording: crate::services::game_log::recording::RecordingState,
    /// The game's language as a warframe.market code, read from the head of
    /// its log; null when the log is missing or names a language the reward
    /// overlay cannot read.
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
