//! Inventory acquisition: memory scan (the app's only UI path) landing in the
//! snapshot history via [`record_snapshot`], plus an `import_snapshot` command
//! the probe uses to seed history without a running game.

use tauri::{AppHandle, State};

use crate::contracts::command_error::{CmdError, ErrorCategory};
use crate::persistence::Db;
use crate::services::inventory::acquisition::{record_snapshot, scan_and_record, ScannedInventory};
use crate::shell::tray::post_scan_surfaces;

#[tauri::command]
pub async fn scan_inventory(app: AppHandle) -> Result<ScannedInventory, CmdError> {
    let scan_app = app.clone();
    let scan = tauri::async_runtime::spawn_blocking(move || scan_and_record(&scan_app))
        .await
        .map_err(|e| {
            CmdError::diagnostic(
                "scan_failed",
                format!("scan task failed to run: {e}"),
                ErrorCategory::UnclassifiedError,
                None,
            )
        })??;

    // Refresh the tray off the new snapshot and record the post-scan payload.
    // Best-effort - a surface problem must never fail the scan.
    post_scan_surfaces(&app);

    Ok(scan)
}

/// Seed an import snapshot as `source='import'` history. Probe-only now (the UI
/// file-drop is gone; the app scans from the game); gated behind TENNOWORTH_PROBE
/// like every other probe-only command, so a stock build cannot reach it.
#[tauri::command]
pub fn import_snapshot(db: State<'_, Db>, inventory_json: String) -> Result<i64, String> {
    if !crate::shell::probe::enabled() {
        return Err("import_snapshot is probe-only".into());
    }
    record_snapshot(&db, "import", None, inventory_json.as_bytes())
}
