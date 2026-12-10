//! Inventory acquisition: memory scan (the app's only UI path) landing in the
//! snapshot history via [`record_snapshot`], plus an `import_snapshot` command
//! the probe uses to seed history without a running game.

use tauri::{AppHandle, Manager, State};

use crate::persistence::Db;
use crate::services::inventory::acquisition::{record_snapshot, scan_and_record, ScannedInventory};
use crate::shell::tray::post_scan_surfaces;

#[tauri::command]
pub async fn scan_inventory(app: AppHandle) -> Result<ScannedInventory, String> {
    let scan_app = app.clone();
    let scan = tauri::async_runtime::spawn_blocking(move || scan_and_record(&scan_app))
        .await
        .map_err(|e| format!("scan task failed to run: {e}"))??;

    // C6: refresh the tray off the new snapshot and fire the post-scan
    // notification. Best-effort - never let a surface problem fail the scan
    // (the SPA still gets its inventory JSON below).
    post_scan_surfaces(&app);

    Ok(scan)
}

/// Seed an import snapshot as `source='import'` history. Probe-only now (the
/// UI file-drop it used to back is gone - the app scans from the game); the
/// probe calls it to exercise the record path and reach the sell view. Gated
/// behind TENNOWORTH_PROBE like every other probe-only command, so a stock
/// build can't reach it.
#[tauri::command]
pub fn import_snapshot(db: State<'_, Db>, inventory_json: String) -> Result<i64, String> {
    if !crate::shell::probe::enabled() {
        return Err("import_snapshot is probe-only".into());
    }
    record_snapshot(&db, "import", None, inventory_json.as_bytes())
}

/// When the scan on screen (`snapshot_id`) was taken and what was traded
/// since, for My orders' quantity checks; `None` when a newer scan exists.
#[tauri::command]
pub fn scan_trades(
    app: AppHandle,
    db: State<'_, Db>,
    snapshot_id: i64,
) -> Result<Option<crate::services::inventory::evidence::ScanTrades>, String> {
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let log = app.state::<crate::services::game_log::state::EeLogState>();
    let watch = crate::services::inventory::evidence::Watch {
        recording: log.path().is_some()
            && !matches!(
                log.recording.state(),
                crate::services::game_log::recording::RecordingState::Paused(_)
            ),
        same_account: app
            .state::<std::sync::Arc<crate::services::wfm::session::WfmSession>>()
            .require_unlocked()
            .ok()
            .and_then(|market| crate::services::game_log::reactions::playing_as(&market)),
        inventory_changed_at: crate::services::game_log::reactions::inventory_changed_at(),
        scan_started_at: crate::services::trading::trades::scan_started(snapshot_id),
        now: crate::services::unix_now(),
    };
    crate::services::inventory::evidence::scan_trades(&db, snapshot_id, &watch, |name| {
        market.slug_for_name(name)
    })
    .map_err(|e| e.to_string())
}
