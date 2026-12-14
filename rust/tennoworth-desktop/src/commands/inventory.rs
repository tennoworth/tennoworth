use tauri::{AppHandle, State};

use crate::persistence::Db;
use crate::services::inventory::acquisition::{record_snapshot, scan_and_record, ScannedInventory};
use crate::shell::tray::post_scan_surfaces;

#[tauri::command]
pub async fn scan_inventory(app: AppHandle) -> Result<ScannedInventory, String> {
    let scan_app = app.clone();
    let scan = tauri::async_runtime::spawn_blocking(move || scan_and_record(&scan_app))
        .await
        .map_err(|e| format!("scan task failed to run: {e}"))??;

    post_scan_surfaces(&app);

    Ok(scan)
}

#[tauri::command]
pub fn import_snapshot(db: State<'_, Db>, inventory_json: String) -> Result<i64, String> {
    if !crate::shell::probe::enabled() {
        return Err("import_snapshot is probe-only".into());
    }
    record_snapshot(&db, "import", None, inventory_json.as_bytes())
}
