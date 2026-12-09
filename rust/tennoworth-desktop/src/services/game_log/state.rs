//! Managed state: where (if anywhere) the EE.log tailer is reading from, and
//! whether the trades it reads are being recorded.

pub struct EeLogState {
    /// Set once the tailer finds the log, which may be well after startup.
    path: std::sync::Mutex<Option<std::path::PathBuf>>,
    /// Shared with the tailer. Read through `eelog_status` so a surface that
    /// mounts after a pause - or after the notification was missed - can ask
    /// what is true now, instead of depending on having been listening.
    pub recording: std::sync::Arc<crate::services::game_log::recording::Recorder>,
}

impl EeLogState {
    pub fn new(recording: std::sync::Arc<crate::services::game_log::recording::Recorder>) -> Self {
        Self {
            path: std::sync::Mutex::new(None),
            recording,
        }
    }

    /// The log the tailer reads, once it has found one.
    pub fn path(&self) -> Option<std::path::PathBuf> {
        crate::poison::guard(&self.path).clone()
    }

    pub fn set_path(&self, path: std::path::PathBuf) {
        *crate::poison::guard(&self.path) = Some(path);
    }
}
