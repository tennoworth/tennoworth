use crate::contracts::command_error::CmdError;
use crate::persistence::Db;
use crate::services::diagnostics::{
    self, ComponentState, ComponentStates, FrontendFailure, NotDone, ProblemHistory,
};
use crate::services::{inventory, market, trading, watches, wfm};
use crate::shell::update::UpdateState;
use tauri::State;

async fn off_thread<T: Send + 'static>(
    work: fn() -> Result<T, NotDone>,
    failed: &'static str,
) -> Result<T, CmdError> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .ok()
        .and_then(Result::ok)
        .ok_or_else(|| CmdError::internal(failed))
}

#[tauri::command]
pub async fn get_diagnostics() -> Result<ProblemHistory, CmdError> {
    off_thread(diagnostics::history, "The problem history did not answer.").await
}

#[tauri::command]
pub async fn set_diagnostics_enabled(enabled: bool) -> Result<ProblemHistory, CmdError> {
    let change: fn() -> Result<(), NotDone> = if enabled {
        || diagnostics::set_enabled(true)
    } else {
        || diagnostics::set_enabled(false)
    };
    off_thread(change, "The problem history setting was not fully applied.").await?;
    get_diagnostics().await
}

#[tauri::command]
pub async fn clear_diagnostics() -> Result<ProblemHistory, CmdError> {
    off_thread(diagnostics::clear, "The problem history was not deleted.").await?;
    get_diagnostics().await
}

#[tauri::command(async)]
pub fn component_states(db: State<'_, Db>, update: State<'_, UpdateState>) -> ComponentStates {
    ComponentStates {
        scan: inventory::acquisition::scan_state(),
        definitions: market::definitions::state(),
        market: market::cache::state(),
        update: update.health(),
        overlay: crate::overlay::scan_state(),
        trades: trading::trades::recording_health(),
        sign_in: wfm::session::sign_in_state(),
        presence: wfm::presence::state(),
        watches: watches::stream::state(),
        listings: super::listing::listing_state(),
        storage: match db.get_setting("storage-probe") {
            Ok(_) => ComponentState::Working,
            Err(_) => ComponentState::Unknown,
        },
    }
}

#[tauri::command]
pub fn report_frontend_failure(failure: FrontendFailure) {
    diagnostics::record_frontend(failure);
}

#[tauri::command]
pub fn take_crash_notice() -> bool {
    diagnostics::take_crash_notice()
}
