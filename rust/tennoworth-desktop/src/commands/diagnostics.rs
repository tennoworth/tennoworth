//! The local problem history: read it, turn it on or off, and clear it. The
//! file work blocks, so each command leaves the main thread.

use crate::contracts::command_error::CmdError;
use crate::services::diagnostics::{self, NotDone, ProblemHistory};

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
