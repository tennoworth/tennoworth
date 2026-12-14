#![allow(
    clippy::unreachable,
    reason = "tauri::command injects unreachable code into async wrappers"
)]

use tauri::{AppHandle, Manager, State};

use crate::contracts::command_error::CmdError;
use crate::persistence::Db;
use crate::services::wfm::presence::{
    self, PresenceChoice, PresenceSettings, PresenceState, PresenceStatus,
};

#[tauri::command]
pub fn presence_status(state: State<'_, PresenceState>) -> PresenceStatus {
    state.status()
}

#[tauri::command]
pub async fn set_presence(
    app: AppHandle,
    status: PresenceChoice,
) -> Result<PresenceStatus, CmdError> {
    tauri::async_runtime::spawn_blocking(move || {
        let state = app.state::<PresenceState>();
        state.set(status)?;
        Ok(state.status())
    })
    .await
    .map_err(|e| CmdError::internal(e.to_string()))?
}

#[tauri::command]
pub fn update_presence_settings(
    db: State<'_, Db>,
    state: State<'_, PresenceState>,
    settings: PresenceSettings,
) -> Result<PresenceSettings, CmdError> {
    let saved = presence::save_settings(&db, settings).map_err(CmdError::internal)?;
    state.settings_changed(saved);
    Ok(saved)
}

#[tauri::command]
pub fn follow_game_now(state: State<'_, PresenceState>) {
    state.follow_now();
}
