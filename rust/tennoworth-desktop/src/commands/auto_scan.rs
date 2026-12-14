use tauri::State;

use crate::persistence::Db;
use crate::services::inventory::auto_scan::{
    self, AutoScanSettings, AutoScanState, AutoScanStatus,
};

#[tauri::command]
pub fn get_auto_scan_settings(db: State<'_, Db>) -> AutoScanSettings {
    auto_scan::load_settings(&db)
}

#[tauri::command]
pub fn update_auto_scan_settings(
    db: State<'_, Db>,
    state: State<'_, AutoScanState>,
    settings: AutoScanSettings,
) -> Result<AutoScanSettings, String> {
    let saved = auto_scan::save_settings(&db, settings)?;
    state.set_settings(saved);
    Ok(saved)
}

#[tauri::command]
pub fn auto_scan_status(state: State<'_, AutoScanState>) -> AutoScanStatus {
    state.status()
}

/// Held while an interactive listing flow is open: a background scan records a
/// new snapshot, and a listing submit is rejected unless it names the latest one.
#[tauri::command]
pub fn set_auto_scan_hold(state: State<'_, AutoScanState>, hold: bool) {
    state.set_held(hold);
}
