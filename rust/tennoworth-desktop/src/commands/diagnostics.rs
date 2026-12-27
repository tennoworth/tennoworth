//! The local problem history: read it, turn it on or off, and clear it. The
//! file work blocks, so each command leaves the main thread.

use crate::contracts::command_error::CmdError;
use crate::persistence::Db;
use crate::services::diagnostics::{
    self, ComponentState, ComponentStates, FrontendFailure, NotDone, ProblemHistory,
};
use crate::services::telemetry::problems::Problems;
use crate::services::{inventory, market, trading, watches, wfm};
use crate::shell::update::UpdateState;
use tauri::{Manager, State};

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

/// Turning it off also deletes the history. A failure may be partial, so the
/// caller reads the history again and offers a retry.
#[tauri::command]
pub async fn set_diagnostics_enabled(
    app: tauri::AppHandle,
    enabled: bool,
) -> Result<ProblemHistory, CmdError> {
    let change: fn() -> Result<(), NotDone> = if enabled {
        || diagnostics::set_enabled(true)
    } else {
        || diagnostics::set_enabled(false)
    };
    let changed = off_thread(change, "The problem history setting was not fully applied.").await;
    if !enabled {
        forget_unsent(&app)?;
    }
    changed?;
    get_diagnostics().await
}

#[tauri::command]
pub async fn clear_diagnostics(app: tauri::AppHandle) -> Result<ProblemHistory, CmdError> {
    let cleared = off_thread(diagnostics::clear, "The problem history was not deleted.").await;
    forget_unsent(&app)?;
    cleared?;
    get_diagnostics().await
}

/// Codes waiting to be sent came from the history, so they are deleted with it.
/// After the history, so nothing can be taken from it again in between.
fn forget_unsent(app: &tauri::AppHandle) -> Result<(), CmdError> {
    app.state::<Problems>()
        .forget_waiting(&app.state::<Db>(), jiff::Timestamp::now())
        .map_err(|()| CmdError::internal("Problem codes waiting to be sent were not deleted."))
}

/// How each part of the app last did, for a bug report. Off the main thread
/// because it reads the database.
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
        // A read that only proves the table answers: no row has this key, and
        // `Ok(None)` counts as working.
        storage: match db.get_setting("storage-probe") {
            Ok(_) => ComponentState::Working,
            Err(_) => ComponentState::Unknown,
        },
    }
}

/// The page names the kind of failure and nothing else.
#[tauri::command]
pub fn report_frontend_failure(failure: FrontendFailure) {
    diagnostics::record_frontend(failure);
}

/// True once after a run that ended in a panic.
#[tauri::command]
pub fn take_crash_notice() -> bool {
    diagnostics::take_crash_notice()
}
