//! C5 auto-update: check the GitHub-releases `latest.json`, notify, install
//! only when the SPA asks, apply on restart. The check is the only thing that
//! runs unprompted (at launch), and it downloads nothing but the manifest. The
//! SPA asks for an install on the user's click, or by itself only when the user
//! turned on automatic updates (the `auto-update` setting, off by default).
//!
//! Failure posture mirrors market.rs: `check` never panics and never returns
//! Err, because an update check must never crash the app or block launch. A
//! failed check says why in `UpdateStatus::outcome` and keeps any update found
//! earlier; only `UpdateCheckOutcome::Ok` means this version is current. An
//! install that cannot self-update is reported by `support` instead. A bad *bundle signature* surfaces later, in `install_pending`:
//! the plugin verifies the minisign signature against the pubkey in
//! tauri.conf.json after download and refuses to install on mismatch, which
//! reaches the user as a plain error banner while the running app stays intact.

use crate::poison::guard;
use crate::services::diagnostics::{self, ComponentState, Fault, Problem, ProblemCode};
use std::sync::Mutex;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_updater::{Update, UpdaterExt};

/// Emitted to the webview whenever a launch, manual, or periodic check finds an
/// update. The SPA also reads `update_status` at mount, so a listener
/// registered after the launch emit still sees the result.
pub const EVENT_UPDATE_AVAILABLE: &str = "update-available";

/// Emitted while `install_pending` downloads, so the SPA can draw a progress
/// bar and the current speed. Speed is the SPA's to work out from the
/// timestamps it receives; this side reports bytes only.
pub const EVENT_UPDATE_PROGRESS: &str = "update-progress";

/// Chunks arrive every few KiB; the webview needs a few frames a second.
const PROGRESS_EVERY: Duration = Duration::from_millis(100);

#[derive(serde::Serialize, Clone, Debug, PartialEq)]
pub struct UpdateProgress {
    pub downloaded: u64,
    /// None when the server sent no Content-Length.
    pub total: Option<u64>,
    /// The download is complete and the installer is running.
    pub finished: bool,
}

/// Turns the updater's per-chunk callback into a paced event stream: the first
/// chunk, then at most one report per `PROGRESS_EVERY`, and always the last
/// byte, so the bar ends full.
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

/// Manifest fetch cap - a hung check must never hold a pending `check_update`
/// invoke (or the launch task) open indefinitely.
const CHECK_TIMEOUT: Duration = Duration::from_secs(15);

/// What the SPA sees. `checked` means an attempt finished (the launch task may
/// still be in flight when the SPA boots); `outcome` says how. `available` can
/// be true beside a failed outcome: that update was found by an earlier check.
#[derive(serde::Serialize, Clone, Debug)]
pub struct UpdateStatus {
    pub checked: bool,
    pub outcome: UpdateCheckOutcome,
    pub available: bool,
    pub support: UpdateSupport,
    pub current_version: String,
    pub version: Option<String>,
    pub notes: Option<String>,
    /// Linux only: the glibc this build needs and the one this system has.
    pub linux_requirement: Option<LinuxRequirement>,
}

#[derive(serde::Serialize, Clone, Debug, PartialEq, Eq)]
pub struct LinuxRequirement {
    pub glibc_required: String,
    pub glibc_found: Option<String>,
}

/// The oldest glibc the AppImage starts on: the release build host's. The
/// release workflow fails a build that needs more, reading the same value from
/// `tests/fixtures/linux-requirements.json`.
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

/// How the last check ended. Mirrored by `UPDATE_CHECK_OUTCOMES` in the
/// frontend; `tests/fixtures/update-check-outcomes.json` keeps them equal.
#[derive(serde::Serialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum UpdateCheckOutcome {
    /// No check ran, including when this install cannot update itself.
    #[default]
    NotChecked,
    Ok,
    /// The request did not complete: no connection, a timeout, a cut-off body.
    Offline,
    /// A non-2xx response. The updater plugin discards the status code.
    Rejected,
    InvalidManifest,
    Unavailable,
}

fn classify_check_error(error: &tauri_plugin_updater::Error) -> UpdateCheckOutcome {
    use std::error::Error as _;
    use tauri_plugin_updater::Error;
    match error {
        // reqwest reports a body cut off in transit as a decode error too; only
        // a JSON error underneath means the manifest itself was bad.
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

/// Managed state: the last check's outcome (pull surface for the SPA + probe
/// evidence) and the checked `Update` handle `install_pending` consumes - so
/// installing never re-downloads the manifest, and there is no window for a
/// different release to appear between "user saw vX" and "user installed".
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
    /// Being offline is ordinary, so it is not a problem.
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

    /// A finished check replaces what is stored. A failed one only changes the
    /// outcome, so an update found earlier stays offered and installable.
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

/// Build the updater, honoring a `TENNOWORTH_UPDATE_URL` endpoint override so
/// the probe can exercise the offline / malformed-manifest paths against a
/// controlled endpoint (the market.rs `TENNOWORTH_MARKET_URL` pattern). None on
/// any builder failure - including a non-https override, which the plugin
/// rejects in release builds.
/// Tauri's Linux updater only supports the AppImage bundle, and that is
/// precisely why the AppImage is now the ONLY Linux channel we ship: it is the
/// one that can replace itself. In an AppImage run (the runtime sets
/// `APPIMAGE`) self-update works and latest.json carries a linux-x86_64 entry,
/// so the check is real. Any other Linux run - such as a `cargo run` dev build
/// or an extracted bundle - cannot self-update. The explicit support state
/// lets Settings explain that instead of claiming a skipped check found the
/// current version.
///
/// (History: the first AppImage was withdrawn for an EGL abort on rolling
/// Mesa. Root cause found 2026-08-20: the bundle carried ubuntu-22.04's
/// libwayland-*, which host Mesa's Wayland-EGL platform rejects - fixed at
/// bundle time in release-desktop.yml by stripping those libs, verified on
/// Mesa 26.2. The WebKit stack itself was never the problem.)
///
/// The `TENNOWORTH_UPDATE_URL` override still forces a real check, so probe.rs
/// can exercise the full flow on the Linux CI runner.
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
        // Windows only: the updater then exits without `RunEvent::Exit`. This
        // replaces the plugin's own hook, so it does that hook's cleanup too.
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

/// One update check. Always completes with a status (stored for `update_status`
/// and returned); `available: true` also parks the `Update` handle for
/// `install_pending`. Every failure is logged and reported in `outcome`.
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
    // An update kept through a failed check was already announced.
    if status.available && status.outcome == UpdateCheckOutcome::Ok {
        if let Err(e) = app.emit(EVENT_UPDATE_AVAILABLE, &status) {
            tracing::warn!("update-available emit failed: {e}");
        }
    }
    status
}

/// Download + install the update the last check found. Nothing calls this but
/// `install_update`, which the SPA invokes on "Install update" or under the
/// user's automatic-updates choice. Unlike `check`, failures here ARE surfaced: a
/// download error or a signature mismatch becomes the banner text, the running
/// app is untouched, and the pending update stays retryable. On success nothing
/// restarts by itself - the new version applies when the user restarts (the
/// SPA offers `restart_app`; the Windows installer restarts as part of its
/// passive install flow).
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
            // The installer can fail to launch after `on_before_exit` ran.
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

// ---- Tauri commands -----------------------------------------------------

/// Run an update check now and notify the SPA when one is available. Never
/// rejects: a failure is in the returned `outcome` (see `check` above). Launch,
/// manual, and periodic checks share this routine.
#[tauri::command]
pub async fn check_update(app: AppHandle) -> UpdateStatus {
    check_and_emit(&app).await
}

/// The last check's outcome, no network. The SPA reads this at mount so an
/// `update-available` event emitted before its listener registered is never
/// lost (`checked: false` means the launch check hasn't completed yet).
#[tauri::command]
pub fn update_status(state: State<'_, UpdateState>) -> UpdateStatus {
    state.last()
}

/// C5: download + install the pending update - invoked from the SPA's "Install
/// update" button, or by the SPA alone when the user turned on automatic
/// updates. Errors (download failure, bad
/// signature) surface verbatim in the SPA's banner; the running app is
/// untouched and the update stays retryable.
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    install_pending(&app).await
}

/// Relaunch to apply an installed update ("apply on restart" - the SPA's
/// "Restart now" button after a successful install).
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

    /// A one-shot HTTP server for the real updater plugin to check against.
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

        // Only a check that worked may withdraw the offer.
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
            // Serialization alone cannot detect a variant omitted from this list.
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
            // Serialization alone cannot detect a variant omitted from this list.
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
