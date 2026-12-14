use crate::poison::guard;
use crate::services::diagnostics::{self, ComponentState, Fault, Problem, ProblemCode};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

pub const EVENT_UPDATE_AVAILABLE: &str = "update-available";

pub const EVENT_UPDATE_PROGRESS: &str = "update-progress";

const PROGRESS_EVERY: Duration = Duration::from_millis(100);

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct UpdateProgress {
    pub downloaded: u64,
    pub total: Option<u64>,
    pub finished: bool,
}

#[derive(Default)]
struct ProgressPacer {
    downloaded: u64,
    last: Option<Instant>,
}

impl ProgressPacer {
    fn chunk(&mut self, len: usize, total: Option<u64>, now: Instant) -> Option<UpdateProgress> {
        self.downloaded = self.downloaded.saturating_add(len as u64);
        let complete = total.is_some_and(|t| self.downloaded >= t);
        let due = self
            .last
            .is_none_or(|last| now.duration_since(last) >= PROGRESS_EVERY);
        if !(due || complete) {
            return None;
        }
        self.last = Some(now);
        Some(UpdateProgress {
            downloaded: self.downloaded,
            total,
            finished: false,
        })
    }

    fn finished(&self, total: Option<u64>) -> UpdateProgress {
        UpdateProgress {
            downloaded: self.downloaded,
            total: total.or(Some(self.downloaded)),
            finished: true,
        }
    }
}

const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

#[derive(serde::Serialize, Clone, Debug)]
pub struct UpdateStatus {
    pub checked: bool,
    pub outcome: UpdateCheckOutcome,
    pub available: bool,
    pub support: UpdateSupport,
    pub current_version: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    pub linux_requirement: Option<LinuxRequirement>,
}

#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct LinuxRequirement {
    pub glibc_required: String,
    pub glibc_found: Option<String>,
}

#[cfg(target_os = "linux")]
const LINUX_GLIBC_REQUIRED: &str = "2.39";

#[cfg(target_os = "linux")]
fn linux_requirement() -> Option<LinuxRequirement> {
    // SAFETY: gnu_get_libc_version takes no arguments and returns a pointer to
    // a static NUL-terminated string owned by glibc for the process lifetime.
    let found = unsafe {
        let version = libc::gnu_get_libc_version();
        (!version.is_null()).then(|| std::ffi::CStr::from_ptr(version))
    }
    .and_then(|version| version.to_str().ok())
    .map(str::to_string);
    Some(LinuxRequirement {
        glibc_required: LINUX_GLIBC_REQUIRED.into(),
        glibc_found: found,
    })
}

#[cfg(not(target_os = "linux"))]
fn linux_requirement() -> Option<LinuxRequirement> {
    None
}

#[derive(serde::Serialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateSupport {
    Supported,
    AppimageRequired,
    DisabledTestBuild,
}

#[derive(serde::Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateCheckOutcome {
    #[default]
    NotChecked,
    Ok,
    Offline,
    Rejected,
    InvalidManifest,
    Unavailable,
}

fn classify_check_error(error: &tauri_plugin_updater::Error) -> UpdateCheckOutcome {
    use std::error::Error as _;
    use tauri_plugin_updater::Error;
    match error {
        Error::Reqwest(e) if e.source().is_some_and(|s| s.is::<serde_json::Error>()) => {
            UpdateCheckOutcome::InvalidManifest
        }
        Error::Reqwest(e) if e.is_builder() => UpdateCheckOutcome::Unavailable,
        Error::Reqwest(_) => UpdateCheckOutcome::Offline,
        Error::ReleaseNotFound => UpdateCheckOutcome::Rejected,
        Error::Serialization(_)
        | Error::Semver(_)
        | Error::TargetNotFound(_)
        | Error::TargetsNotFound(_) => UpdateCheckOutcome::InvalidManifest,
        _ => UpdateCheckOutcome::Unavailable,
    }
}

impl Default for UpdateStatus {
    fn default() -> Self {
        Self {
            checked: false,
            outcome: UpdateCheckOutcome::NotChecked,
            available: false,
            support: update_support(),
            current_version: env!("CARGO_PKG_VERSION").to_string(),
            version: None,
            notes: None,
            linux_requirement: linux_requirement(),
        }
    }
}

#[derive(Default)]
pub struct UpdateState {
    last: Mutex<UpdateStatus>,
    pending: Mutex<Option<Update>>,
    check_fault: Fault,
    install_fault: Fault,
}

impl UpdateState {
    pub fn health(&self) -> ComponentState {
        let check = self.check_fault.state();
        self.install_fault.state().or_worse(check)
    }
}

impl UpdateCheckOutcome {
    fn problem(self) -> Option<Problem> {
        match self {
            Self::NotChecked | Self::Ok | Self::Offline => None,
            Self::Rejected => Some(Problem::new(ProblemCode::Rejected)),
            Self::InvalidManifest => Some(Problem::new(ProblemCode::InvalidManifest)),
            Self::Unavailable => Some(Problem::new(ProblemCode::Unavailable)),
        }
    }
}

impl UpdateState {
    pub fn last(&self) -> UpdateStatus {
        guard(&self.last).clone()
    }

    /// Clone (not take): a failed install must stay retryable.
    fn pending(&self) -> Option<Update> {
        guard(&self.pending).clone()
    }

    fn store(&self, status: UpdateStatus, update: Option<Update>) {
        *guard(&self.last) = status;
        *guard(&self.pending) = update;
    }

    fn record(&self, result: Result<Option<Update>, UpdateCheckOutcome>) -> UpdateStatus {
        match result {
            Ok(update) => {
                self.check_fault.worked();
                let status = UpdateStatus {
                    checked: true,
                    outcome: UpdateCheckOutcome::Ok,
                    available: update.is_some(),
                    version: update.as_ref().map(|u| u.version.clone()),
                    notes: update.as_ref().and_then(|u| u.body.clone()),
                    ..Default::default()
                };
                self.store(status.clone(), update);
                status
            }
            Err(outcome) => {
                if let Some(problem) = outcome.problem() {
                    self.check_fault.failed(problem);
                }
                let mut last = guard(&self.last);
                last.checked = true;
                last.outcome = outcome;
                last.clone()
            }
        }
    }
}

fn classify_update_support(
    linux: bool,
    appimage: bool,
    endpoint_override: bool,
    test_build: bool,
) -> UpdateSupport {
    if test_build {
        UpdateSupport::DisabledTestBuild
    } else if linux && !appimage && !endpoint_override {
        UpdateSupport::AppimageRequired
    } else {
        UpdateSupport::Supported
    }
}

fn update_support() -> UpdateSupport {
    classify_update_support(
        cfg!(target_os = "linux"),
        std::env::var_os("APPIMAGE").is_some(),
        std::env::var_os("TENNOWORTH_UPDATE_URL").is_some(),
        option_env!("TENNOWORTH_OCR_TEST_BUILD") == Some("1")
            // scripts/dev-desktop.ts: a dev identity must never install a release over itself.
            || option_env!("TENNOWORTH_DEV_BUILD") == Some("1"),
    )
}

fn build_updater(app: &AppHandle) -> Option<tauri_plugin_updater::Updater> {
    let exiting = app.clone();
    let mut builder = app
        .updater_builder()
        .timeout(CHECK_TIMEOUT)
        // Windows: the updater exits without `RunEvent::Exit`, so this hook does that cleanup.
        .on_before_exit(move || {
            diagnostics::end_session();
            exiting.cleanup_before_exit();
        });
    if let Ok(raw) = std::env::var("TENNOWORTH_UPDATE_URL") {
        let url = match raw.parse() {
            Ok(u) => u,
            Err(e) => {
                tracing::warn!("TENNOWORTH_UPDATE_URL invalid ({raw}): {e}");
                return None;
            }
        };
        builder = match builder.endpoints(vec![url]) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!("update endpoint override rejected: {e}");
                return None;
            }
        };
    }
    match builder.build() {
        Ok(u) => Some(u),
        Err(e) => {
            tracing::warn!("updater unavailable: {e}");
            None
        }
    }
}

pub async fn check(app: &AppHandle) -> UpdateStatus {
    let status = UpdateStatus {
        checked: true,
        ..Default::default()
    };
    let state = app.state::<UpdateState>();
    if status.support != UpdateSupport::Supported {
        match status.support {
            UpdateSupport::AppimageRequired => {
                tracing::info!("update check skipped - this Linux install is not an AppImage")
            }
            UpdateSupport::DisabledTestBuild => {
                tracing::info!("update check skipped - disabled in test builds")
            }
            UpdateSupport::Supported => {}
        }
        state.store(status.clone(), None);
        return status;
    }
    let Some(updater) = build_updater(app) else {
        return state.record(Err(UpdateCheckOutcome::Unavailable));
    };
    state.record(updater.check().await.map_err(|e| {
        tracing::warn!("update check failed: {e}");
        classify_check_error(&e)
    }))
}

pub async fn check_and_emit(app: &AppHandle) -> UpdateStatus {
    let status = check(app).await;
    if status.available && status.outcome == UpdateCheckOutcome::Ok {
        if let Err(e) = app.emit(EVENT_UPDATE_AVAILABLE, &status) {
            tracing::warn!("update-available emit failed: {e}");
        }
    }
    status
}

pub async fn install_pending(app: &AppHandle) -> Result<(), String> {
    let update = app
        .state::<UpdateState>()
        .pending()
        .ok_or("No update is pending - check for updates first.")?;
    let pacer = Mutex::new(ProgressPacer::default());
    let total = Mutex::new(None::<u64>);
    let report = |progress: UpdateProgress| {
        if let Err(e) = app.emit(EVENT_UPDATE_PROGRESS, &progress) {
            tracing::warn!("update-progress emit failed: {e}");
        }
    };
    update
        .download_and_install(
            |len, content_length| {
                *guard(&total) = content_length;
                let progress = guard(&pacer).chunk(len, content_length, Instant::now());
                if let Some(progress) = progress {
                    report(progress);
                }
            },
            || report(guard(&pacer).finished(*guard(&total))),
        )
        .await
        .map_err(|e| {
            diagnostics::resume_session();
            if classify_check_error(&e) != UpdateCheckOutcome::Offline {
                app.state::<UpdateState>()
                    .install_fault
                    .failed(Problem::new(ProblemCode::InstallFailed));
            }
            format!("Update could not be installed: {e}")
        })?;
    app.state::<UpdateState>().install_fault.worked();
    Ok(())
}

#[tauri::command]
pub async fn check_update(app: AppHandle) -> UpdateStatus {
    check_and_emit(&app).await
}

#[tauri::command]
pub fn update_status(state: State<'_, UpdateState>) -> UpdateStatus {
    state.last()
}

#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    install_pending(&app).await
}

#[tauri::command]
pub fn restart_app(app: AppHandle) {
    // `restart` skips the exit events when called on the main thread.
    app.request_restart();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_is_paced_but_always_reports_the_first_and_last_bytes() {
        let start = Instant::now();
        let mut pacer = ProgressPacer::default();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(
            pacer.chunk(10, Some(100), at(0)).map(|p| p.downloaded),
            Some(10)
        );
        assert_eq!(pacer.chunk(10, Some(100), at(50)), None, "inside the pace");
        assert_eq!(
            pacer.chunk(10, Some(100), at(100)).map(|p| p.downloaded),
            Some(30)
        );
        assert_eq!(
            pacer.chunk(60, Some(100), at(120)),
            None,
            "still inside the pace"
        );
        let last = pacer
            .chunk(10, Some(100), at(130))
            .expect("the last byte always reports");
        assert_eq!(
            (last.downloaded, last.total, last.finished),
            (100, Some(100), false)
        );
        assert_eq!(
            pacer.finished(Some(100)),
            UpdateProgress {
                downloaded: 100,
                total: Some(100),
                finished: true
            }
        );
    }

    #[test]
    fn an_unsized_download_finishes_at_what_arrived() {
        let mut pacer = ProgressPacer::default();
        assert_eq!(pacer.chunk(5, None, Instant::now()).unwrap().total, None);
        assert_eq!(pacer.finished(None).total, Some(5));
    }

    fn serve(response: String) -> String {
        use std::io::{BufRead, BufReader, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/latest.json", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            stream.write_all(response.as_bytes()).unwrap();
        });
        url
    }

    fn respond(status: &str, body: &str) -> String {
        serve(format!(
            "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        ))
    }

    fn manifest(version: &str, target: &str) -> String {
        serde_json::json!({
            "version": version,
            "notes": "Release notes",
            "platforms": { target: { "url": "https://example.invalid/app", "signature": "unused" } },
        })
        .to_string()
    }

    fn check_against(url: &str) -> Result<Option<Update>, UpdateCheckOutcome> {
        let mut context = tauri::test::mock_context(tauri::test::noop_assets());
        context
            .config_mut()
            .plugins
            .0
            .insert("updater".into(), serde_json::json!({ "pubkey": "" }));
        let app = tauri::test::mock_builder()
            .plugin(tauri_plugin_updater::Builder::new().build())
            .build(context)
            .unwrap();
        let updater = app
            .updater_builder()
            .target("test-target")
            .no_proxy()
            .timeout(Duration::from_secs(5))
            .endpoints(vec![url.parse().unwrap()])
            .unwrap()
            .build()
            .unwrap();
        tauri::async_runtime::block_on(updater.check()).map_err(|e| classify_check_error(&e))
    }

    #[test]
    fn each_kind_of_failed_check_has_its_own_outcome() {
        let refused = {
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            format!("http://{}/latest.json", listener.local_addr().unwrap())
        };
        let cut_off = serve(
            "HTTP/1.1 200 OK\r\nContent-Length: 500\r\nConnection: close\r\n\r\n{\"version\":"
                .into(),
        );
        for (name, url, expected) in [
            ("refused", refused, UpdateCheckOutcome::Offline),
            ("cut off", cut_off, UpdateCheckOutcome::Offline),
            (
                "404",
                respond("404 Not Found", ""),
                UpdateCheckOutcome::Rejected,
            ),
            (
                "500",
                respond("500 Internal Server Error", ""),
                UpdateCheckOutcome::Rejected,
            ),
            (
                "not JSON",
                respond("200 OK", "<html>"),
                UpdateCheckOutcome::InvalidManifest,
            ),
            (
                "wrong shape",
                respond("200 OK", "{}"),
                UpdateCheckOutcome::InvalidManifest,
            ),
            (
                "missing target",
                respond("200 OK", &manifest("99.0.0", "another-target")),
                UpdateCheckOutcome::InvalidManifest,
            ),
        ] {
            assert_eq!(check_against(&url).err(), Some(expected), "{name}");
        }
        assert_eq!(
            classify_check_error(&tauri_plugin_updater::Error::EmptyEndpoints),
            UpdateCheckOutcome::Unavailable
        );
    }

    #[test]
    fn a_failed_check_keeps_an_update_found_earlier() {
        let state = UpdateState::default();
        let none = check_against(&respond("200 OK", &manifest("0.0.0", "test-target")));
        let current = state.record(none);
        assert_eq!(
            (current.checked, current.outcome, current.available),
            (true, UpdateCheckOutcome::Ok, false)
        );

        let found = check_against(&respond("200 OK", &manifest("99.0.0", "test-target")));
        assert!(state.record(found).available);

        let failed = state.record(Err(UpdateCheckOutcome::Offline));
        assert_eq!(failed.outcome, UpdateCheckOutcome::Offline);
        assert!(failed.available);
        assert_eq!(failed.version.as_deref(), Some("99.0.0"));
        assert_eq!(failed.notes.as_deref(), Some("Release notes"));
        assert_eq!(state.last().outcome, UpdateCheckOutcome::Offline);
        assert_eq!(
            state.pending().map(|update| update.version).as_deref(),
            Some("99.0.0")
        );

        assert!(!state.record(Ok(None)).available);
        assert!(state.pending().is_none());
    }

    #[test]
    fn check_outcomes_match_the_frontend() {
        let expected: Vec<String> = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/update-check-outcomes.json"
        ))
        .unwrap();
        let actual = [
            UpdateCheckOutcome::NotChecked,
            UpdateCheckOutcome::Ok,
            UpdateCheckOutcome::Offline,
            UpdateCheckOutcome::Rejected,
            UpdateCheckOutcome::InvalidManifest,
            UpdateCheckOutcome::Unavailable,
        ]
        .into_iter()
        .map(|outcome| {
            let expected = match outcome {
                UpdateCheckOutcome::NotChecked => "not_checked",
                UpdateCheckOutcome::Ok => "ok",
                UpdateCheckOutcome::Offline => "offline",
                UpdateCheckOutcome::Rejected => "rejected",
                UpdateCheckOutcome::InvalidManifest => "invalid_manifest",
                UpdateCheckOutcome::Unavailable => "unavailable",
            };
            assert_eq!(serde_json::to_value(outcome).unwrap(), expected);
            expected.to_string()
        })
        .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_linux_requirement_matches_the_release_floor_and_reads_this_glibc() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/linux-requirements.json"
        ))
        .unwrap();
        assert_eq!(fixture["glibc"], LINUX_GLIBC_REQUIRED);
        let requirement = linux_requirement().unwrap();
        assert_eq!(requirement.glibc_required, LINUX_GLIBC_REQUIRED);
        let found = requirement.glibc_found.expect("glibc reports its version");
        assert!(
            found.split('.').all(|part| part.parse::<u32>().is_ok()),
            "{found}"
        );
    }

    #[test]
    fn update_support_distinguishes_appimage_windows_and_test_builds() {
        assert_eq!(
            classify_update_support(true, false, false, false),
            UpdateSupport::AppimageRequired
        );
        assert_eq!(
            classify_update_support(true, true, false, false),
            UpdateSupport::Supported
        );
        assert_eq!(
            classify_update_support(false, false, false, false),
            UpdateSupport::Supported
        );
        assert_eq!(
            classify_update_support(true, false, true, false),
            UpdateSupport::Supported
        );
        assert_eq!(
            classify_update_support(false, false, false, true),
            UpdateSupport::DisabledTestBuild
        );

        let expected: Vec<String> = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/update-support.json"
        ))
        .unwrap();
        let actual = [
            UpdateSupport::Supported,
            UpdateSupport::AppimageRequired,
            UpdateSupport::DisabledTestBuild,
        ]
        .into_iter()
        .map(|support| {
            let expected = match support {
                UpdateSupport::Supported => "supported",
                UpdateSupport::AppimageRequired => "appimage_required",
                UpdateSupport::DisabledTestBuild => "disabled_test_build",
            };
            assert_eq!(serde_json::to_value(support).unwrap(), expected);
            expected.to_string()
        })
        .collect::<Vec<_>>();
        assert_eq!(actual, expected);
    }

    #[test]
    fn failed_checks_are_recorded_once_and_being_offline_never_is() {
        use crate::services::diagnostics::take_recorded;
        take_recorded();
        let state = UpdateState::default();
        state.record(Err(UpdateCheckOutcome::Offline));
        assert_eq!(take_recorded(), []);
        state.record(Err(UpdateCheckOutcome::Rejected));
        state.record(Err(UpdateCheckOutcome::Offline));
        state.record(Err(UpdateCheckOutcome::Rejected));
        assert_eq!(take_recorded(), [Problem::new(ProblemCode::Rejected)]);
        state.record(Ok(None));
        state.record(Err(UpdateCheckOutcome::Rejected));
        assert_eq!(take_recorded(), [Problem::new(ProblemCode::Rejected)]);
    }
}
