pub struct EeLogState {
    path: std::sync::Mutex<Option<std::path::PathBuf>>,
    pub recording: std::sync::Arc<crate::services::game_log::recording::Recorder>,
}

impl EeLogState {
    pub fn new(recording: std::sync::Arc<crate::services::game_log::recording::Recorder>) -> Self {
        Self {
            path: std::sync::Mutex::new(None),
            recording,
        }
    }

    pub fn path(&self) -> Option<std::path::PathBuf> {
        crate::poison::guard(&self.path).clone()
    }

    pub fn set_path(&self, path: std::path::PathBuf) {
        *crate::poison::guard(&self.path) = Some(path);
    }
}
