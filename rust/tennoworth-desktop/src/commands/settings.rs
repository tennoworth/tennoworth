//! Key/value settings, the protection plan, and snapshot history listing - thin
//! pass-throughs to [`crate::persistence::Db`].
#![allow(
    clippy::unreachable,
    reason = "tauri::command injects unreachable code into async wrappers"
)]

use tauri::{AppHandle, Manager, State};

use super::listing::{AccountOrders, HoldingsRead};
use crate::contracts::command_error::CmdError;
use crate::persistence::{Db, SnapshotSummary};
use crate::services::trading::protection::{GuidanceInventory, ProtectionPlan};
use crate::services::wfm::session::WfmSession;
use std::sync::Arc;

#[tauri::command]
pub async fn protection_state(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
    inventory: GuidanceInventory,
) -> Result<HoldingsRead, CmdError> {
    let session = Arc::clone(&session);
    tauri::async_runtime::spawn_blocking(move || {
        let market = crate::services::market::sellables::MarketData::load(
            &app.state::<crate::services::market::cache::MarketCache>(),
        );
        let db = app.state::<Db>();
        // One request answers both what may be listed and what is: read apart,
        // the two could describe different moments.
        let signed_in = session.require_signed_in();
        let read = signed_in
            .as_ref()
            .ok()
            .map(|signed_in| signed_in.reads.start_read());
        let body = signed_in.as_ref().map_err(Clone::clone).and_then(|s| {
            wfm_trading::orders::listing::list_user_order_rows(&s.unlocked).map_err(CmdError::wfm)
        });
        let verified =
            crate::services::trading::protection::validate_snapshot(&db, inventory.snapshot_id);
        let whole = verified.and_then(|()| match (&signed_in, &body) {
            (Err(e), _) if e.code == "needs_login" => {
                Err("Sign in to warframe.market to account for your current listings.".into())
            }
            (Err(_), _) => {
                Err("Unlock warframe.market to account for your current listings.".into())
            }
            (_, Err(e)) => Err(e.message.clone()),
            (Ok(s), Ok(body)) => wfm_trading::orders::listing::whole_account(&s.unlocked, body)
                .map_err(|e| e.to_string()),
        });
        // Order verdicts and the tray go on this read, whatever holdings can
        // make of it.
        if let (Ok(s), Ok(body), Some(read)) = (&signed_in, &body, read) {
            if let Ok(book) = crate::services::trading::trades::own_sell_book(body, &s.unlocked) {
                read.keep(book);
            }
        }
        let account = match (&signed_in, &body) {
            (Ok(s), Ok(body)) => crate::commands::listing::own_orders(body, &s.unlocked),
            (Err(error), _) | (_, Err(error)) => Err(error.clone()),
        }
        .map_or_else(|error| AccountOrders::Failed { error }, AccountOrders::Read);
        crate::services::trading::protection::guidance_state(
            &db,
            &market,
            whole,
            inventory,
            &crate::services::trading::verdicts::Judge::gather(&app, &db),
        )
        .map(|state| HoldingsRead { state, account })
        .map_err(CmdError::internal)
    })
    .await
    .map_err(|e| CmdError::internal(e.to_string()))?
}

#[tauri::command]
pub fn save_protection_plan(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
    plan: Option<ProtectionPlan>,
    keep_copies: Option<u32>,
) -> Result<(), CmdError> {
    let _guard = session.begin_plan().ok_or_else(|| {
        CmdError::of(
            "busy",
            "Wait for the current listing operation before changing protection.",
        )
    })?;
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    crate::services::trading::protection::save_keep_rules(
        &app.state::<Db>(),
        &market,
        plan.as_ref(),
        keep_copies,
    )
    .map_err(CmdError::internal)?;
    crate::shell::tray::rebuild_tray(&app);
    Ok(())
}

/// What the Keep editor opens on (`protection::keep_settings`).
#[tauri::command]
pub fn get_keep_settings(
    db: State<'_, Db>,
) -> Result<crate::services::trading::protection::KeepSettings, String> {
    crate::services::trading::protection::keep_settings(&db)
}

/// The global keep-copies count, or the reason it cannot be read.
#[tauri::command]
pub fn get_keep_copies(db: State<'_, Db>) -> Result<u32, String> {
    crate::services::trading::protection::reserve_copies(&db)
}

#[tauri::command]
pub fn set_keep_copies(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
    count: u32,
) -> Result<u32, CmdError> {
    let _guard = session.begin_plan().ok_or_else(|| {
        CmdError::of(
            "busy",
            "Wait for the current listing operation before changing protection.",
        )
    })?;
    let db = app.state::<Db>();
    crate::services::trading::protection::set_reserve_copies(&db, count)
        .map_err(CmdError::internal)?;
    crate::shell::tray::rebuild_tray(&app);
    Ok(count)
}

/// The only rows the generic commands reach: the webview's own settings and its
/// reload-restore snapshot. Every other row has a typed owner, and a generic
/// write would skip that owner's validation or consent - turning listing
/// outcomes off without deleting them, saving a protection plan unchecked, or
/// linking an install's weekly report pseudonyms.
/// `tests/fixtures/setting-keys.json` keeps this list and the webview's in step.
const WEBVIEW_SETTINGS: &[&str] = &[
    "app-icon",
    "app-language",
    "auto-update",
    "calendar",
    "dismissed-announcements",
    "display",
    "filters-open",
    "keep-copies-nudge-dismissed",
    "kept-hidden-listings",
    "keyboard",
    "layout",
    "listing-health",
    "price-rule",
    "prompts",
    "relic-crack-anyway",
    "relic-order",
    "routine-checklist",
    "sell-columns",
    "sell-onboarding-dismissed",
    "settings-collapsed",
    "sidebar",
    "theme.mode",
    "tray-toast-seen",
    "view",
    // The reload-restore snapshot.
    "last-owned-v2",
];

fn webview_setting(key: &str) -> Result<(), String> {
    if WEBVIEW_SETTINGS.contains(&key) {
        Ok(())
    } else {
        Err("This setting is managed by its own command.".into())
    }
}

#[tauri::command]
pub fn get_setting(db: State<'_, Db>, key: String) -> Result<Option<String>, String> {
    webview_setting(&key)?;
    db.get_setting(&key).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn set_setting(db: State<'_, Db>, key: String, value: String) -> Result<(), String> {
    webview_setting(&key)?;
    db.set_setting(&key, &value).map_err(|e| e.to_string())
}

#[tauri::command]
pub fn list_snapshots(db: State<'_, Db>, limit: i64) -> Result<Vec<SnapshotSummary>, String> {
    db.list_snapshots(limit).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::{webview_setting, WEBVIEW_SETTINGS};
    use std::collections::BTreeSet;

    #[test]
    fn typed_settings_are_unreachable_through_the_generic_commands() {
        for key in [
            "usage.enabled",
            "reports.key-v1",
            "reports.sales-consent-v1",
            "reports.sales-mark-v1",
            "reports.sent-v1",
            "update-notes.history-v1",
            crate::shell::app_icon::SETTING_APPLIED,
            "protected-selling-plan-v1",
            "listing-outcomes",
            "auto-scan-v1",
            "relic-overlay-v1",
            "presence-v1",
            "notifications-v1",
            "game-login-v1",
            crate::services::trading::protection::RESERVE_COPIES,
            crate::services::trading::trades::SETTING_AUTO_CLOSE,
            "last-owned",
            "reportsx",
            "",
        ] {
            assert!(webview_setting(key).is_err(), "{key:?}");
        }
    }

    #[test]
    fn the_allowlist_matches_the_webview_keys() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../../tests/fixtures/setting-keys.json"))
                .unwrap();
        let expected: BTreeSet<&str> = ["settings", "snapshots"]
            .iter()
            .flat_map(|group| fixture[group].as_array().unwrap())
            .map(|key| key.as_str().unwrap())
            .collect();
        let allowed: BTreeSet<&str> = WEBVIEW_SETTINGS.iter().copied().collect();
        assert_eq!(allowed, expected);
        assert_eq!(
            allowed.len(),
            WEBVIEW_SETTINGS.len(),
            "a key is listed twice"
        );
    }
}
