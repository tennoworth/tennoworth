//! What a problem record may hold. Every type here is closed: an enum, a number
//! or a bounded list of those. No message, path, URL, name or id can be stored,
//! and `tests/diagnostics_private.rs` fails if a text field is added.

use jiff::Timestamp;
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};

/// A shipped format: add areas, never rename or reuse one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum ProblemArea {
    Scan,
    Definitions,
    Market,
    Update,
    Overlay,
    Trades,
    Storage,
    Wfm,
    Crash,
    Frontend,
    Webview,
}

/// A shipped format: add codes, never rename or reuse one. Each code belongs to
/// one area (see `area`), so a new one needs a name no other area uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum ProblemCode {
    /// Warframe was not running when a scan was asked for.
    GameNotRunning,
    /// A scan was already running, so another was refused.
    ScanBusy,
    /// The game's memory held no usable session.
    CredentialsNotFound,
    /// The system refused access to the game's memory.
    PermissionDenied,
    /// The inventory endpoint refused, or answered with too little to be one.
    EndpointRejected,
    /// Scan definitions, fetched or cached, were not signed by our key.
    Unsigned,
    /// Signed scan definitions held a pattern that could not be used.
    PatternRejected,
    /// Signed scan definitions held reward-screen markers that were refused.
    RewardMarkerRejected,
    /// Market data was answered with an HTTP error.
    HttpError,
    /// Market data had no valid signature in two refreshes in a row.
    SignatureInvalid,
    /// Market data did not match its contract.
    BodyInvalid,
    /// Market data was fetched but could not be saved.
    CacheWriteFailed,
    /// The update server refused the check.
    Rejected,
    /// The update manifest could not be used.
    InvalidManifest,
    /// The updater could not run a check.
    Unavailable,
    /// An update could not be downloaded, verified or installed.
    InstallFailed,
    /// The game window could not be captured for a scan the game's log started.
    CaptureFailed,
    /// The text reader failed on a captured frame.
    OcrFailed,
    /// A scan the game's log started did not find all the reward names.
    LayoutNotFound,
    /// Results were ready but could not be shown over the game.
    PresentationFailed,
    /// The ledger refused a completed trade.
    LedgerBlocked,
    /// The game log could not be read.
    LogUnreadable,
    /// The database was written by a newer version, so it was not opened.
    NewerSchema,
    /// The database could not be copied before an upgrade, so it was not opened.
    BackupFailed,
    /// SQLite could not open or upgrade the database.
    OpenFailed,
    /// The problem history itself could not be read and was started again.
    DiagnosticsReset,
    /// warframe.market refused the sign-in.
    AuthRejected,
    /// The system key store did not answer.
    KeyringUnavailable,
    /// warframe.market refused a presence change.
    PresenceFailed,
    /// warframe.market refused the live order stream, or broke its protocol.
    StreamFailed,
    /// A listing was sent, but whether it was applied is unknown.
    ListingUnknownOutcome,
    /// The app stopped because of a bug in its native code.
    Panic,
    /// The last run left no sign of an intended exit or a panic. A forced quit
    /// or a power cut looks the same.
    AbnormalExit,
    /// The app's page could not start.
    StartupFailed,
    /// Part of the page could not be drawn.
    RenderFailed,
    /// An error in the page was not handled.
    UnhandledError,
    /// A failed task in the page was not handled.
    UnhandledRejection,
    /// A page's process crashed (WebKitGTK).
    PageCrashed,
    /// A page's process used too much memory (WebKitGTK).
    PageMemoryLimit,
    /// A page's process ended for a reason this version does not know (WebKitGTK).
    PageFailed,
    /// A page's process ended (WebView2).
    RendererExited,
    /// The browser process behind every page ended (WebView2).
    BrowserExited,
    /// The graphics process ended. WebView2 starts another, so the page may
    /// be unaffected.
    GpuExited,
}

impl ProblemCode {
    pub fn area(self) -> ProblemArea {
        match self {
            Self::GameNotRunning
            | Self::ScanBusy
            | Self::CredentialsNotFound
            | Self::PermissionDenied
            | Self::EndpointRejected => ProblemArea::Scan,
            Self::Unsigned | Self::PatternRejected | Self::RewardMarkerRejected => {
                ProblemArea::Definitions
            }
            Self::HttpError
            | Self::SignatureInvalid
            | Self::BodyInvalid
            | Self::CacheWriteFailed => ProblemArea::Market,
            Self::Rejected | Self::InvalidManifest | Self::Unavailable | Self::InstallFailed => {
                ProblemArea::Update
            }
            Self::CaptureFailed
            | Self::OcrFailed
            | Self::LayoutNotFound
            | Self::PresentationFailed => ProblemArea::Overlay,
            Self::LedgerBlocked | Self::LogUnreadable => ProblemArea::Trades,
            Self::NewerSchema | Self::BackupFailed | Self::OpenFailed | Self::DiagnosticsReset => {
                ProblemArea::Storage
            }
            Self::AuthRejected
            | Self::KeyringUnavailable
            | Self::PresenceFailed
            | Self::StreamFailed
            | Self::ListingUnknownOutcome => ProblemArea::Wfm,
            Self::Panic | Self::AbnormalExit => ProblemArea::Crash,
            Self::StartupFailed
            | Self::RenderFailed
            | Self::UnhandledError
            | Self::UnhandledRejection => ProblemArea::Frontend,
            Self::PageCrashed
            | Self::PageMemoryLimit
            | Self::PageFailed
            | Self::RendererExited
            | Self::BrowserExited
            | Self::GpuExited => ProblemArea::Webview,
        }
    }

    fn may_have_status(self) -> bool {
        matches!(self, Self::EndpointRejected | Self::HttpError)
    }
}

/// All the page can say about its own failures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum FrontendFailure {
    StartupFailed,
    RenderFailed,
    UnhandledError,
    UnhandledRejection,
}

impl FrontendFailure {
    pub fn problem(self) -> Problem {
        Problem::new(match self {
            Self::StartupFailed => ProblemCode::StartupFailed,
            Self::RenderFailed => ProblemCode::RenderFailed,
            Self::UnhandledError => ProblemCode::UnhandledError,
            Self::UnhandledRejection => ProblemCode::UnhandledRejection,
        })
    }
}

const OUR_CRATES: [&str; 7] = [
    "tennoworth-desktop",
    "tennoworth-collectors",
    "announcement-feed",
    "game-acquisition",
    "market-domain",
    "wfm-client",
    "wfm-trading",
];

/// A line in one of this app's own source files, or `dependency`. The one text
/// in the history: only `rust/<our crate>/src/....rs` can be held, so it can
/// never be a path on the user's computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CrashLocation {
    path: [u8; 96],
    /// 0 for a dependency.
    length: u8,
    line: u32,
}

impl Default for CrashLocation {
    fn default() -> Self {
        Self {
            path: [0; 96],
            length: 0,
            line: 0,
        }
    }
}

impl CrashLocation {
    /// From the compiler's path, which is relative to `rust/` for our crates,
    /// with the separators of the system that built it. Allocates nothing.
    pub fn of(file: &str, line: u32) -> Self {
        let mut location = Self {
            line,
            ..Self::default()
        };
        let from_rust = file.strip_prefix("rust/").unwrap_or(file);
        let bytes = b"rust/".iter().chain(from_rust.as_bytes());
        let mut length = 0;
        for byte in bytes {
            let Some(slot) = location.path.get_mut(length) else {
                return Self::default();
            };
            *slot = if *byte == b'\\' { b'/' } else { *byte };
            length += 1;
        }
        location.length = u8::try_from(length).unwrap_or(0);
        if location.path().is_some_and(is_our_source) {
            location
        } else {
            Self::default()
        }
    }

    fn path(&self) -> Option<&str> {
        let bytes = self.path.get(..usize::from(self.length))?;
        std::str::from_utf8(bytes).ok().filter(|p| !p.is_empty())
    }

    fn parse(text: &str) -> Option<Self> {
        if text == "dependency" {
            return Some(Self::default());
        }
        let (path, line) = text.rsplit_once(':')?;
        let location = Self::of(path.strip_prefix("rust/")?, line.parse().ok()?);
        (location.length > 0).then_some(location)
    }
}

fn is_our_source(path: &str) -> bool {
    let mut parts = path.split('/');
    parts.next() == Some("rust")
        && parts.next().is_some_and(|name| OUR_CRATES.contains(&name))
        && parts.next() == Some("src")
        && path.ends_with(".rs")
        && parts.all(|part| {
            let name = part.strip_suffix(".rs").unwrap_or(part);
            !name.is_empty()
                && name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        })
}

impl Serialize for CrashLocation {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self.path() {
            Some(path) => serializer.collect_str(&format_args!("{path}:{}", self.line)),
            None => serializer.serialize_str("dependency"),
        }
    }
}

impl<'de> Deserialize<'de> for CrashLocation {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom("not one of our source files"))
    }
}

/// An HTTP status from 100 to 599, and nothing else.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "u16")]
pub struct HttpStatus(u16);

impl TryFrom<u16> for HttpStatus {
    type Error = &'static str;

    fn try_from(status: u16) -> Result<Self, Self::Error> {
        if (100..=599).contains(&status) {
            Ok(Self(status))
        } else {
            Err("not an HTTP status")
        }
    }
}

/// The only thing `record` accepts. Only a problem built here can be written,
/// so an invalid combination cannot be.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Problem {
    code: ProblemCode,
    status: Option<HttpStatus>,
}

impl Problem {
    pub const fn new(code: ProblemCode) -> Self {
        Self { code, status: None }
    }

    /// The status is dropped when it is out of range or the code takes none.
    pub fn with_status(code: ProblemCode, status: u16) -> Self {
        let status = HttpStatus::try_from(status).ok();
        Self {
            code,
            status: status.filter(|_| code.may_have_status()),
        }
    }

    pub(super) fn parts(self) -> (ProblemArea, ProblemCode, Option<HttpStatus>) {
        (self.code.area(), self.code, self.status)
    }
}

/// How one part of the app last did in this run. Not stored.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum ComponentState {
    /// It has not run yet, or its state could not be read.
    #[default]
    Unknown,
    Working,
    Failing {
        area: ProblemArea,
        code: ProblemCode,
        #[serde(skip_serializing_if = "Option::is_none")]
        #[ts(type = "number | null", optional)]
        http_status: Option<HttpStatus>,
    },
}

impl ComponentState {
    /// One state for two faults: a failure first, then whatever is known.
    pub fn or_worse(self, other: Self) -> Self {
        match (self, other) {
            (Self::Failing { .. }, _) | (_, Self::Unknown) => self,
            _ => other,
        }
    }
}

impl From<Problem> for ComponentState {
    fn from(problem: Problem) -> Self {
        let (area, code, http_status) = problem.parts();
        Self::Failing {
            area,
            code,
            http_status,
        }
    }
}

/// For a bug report. Works with the history off.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
pub struct ComponentStates {
    pub scan: ComponentState,
    pub definitions: ComponentState,
    pub market: ComponentState,
    pub update: ComponentState,
    pub overlay: ComponentState,
    pub trades: ComponentState,
    pub sign_in: ComponentState,
    pub presence: ComponentState,
    pub watches: ComponentState,
    pub listings: ComponentState,
    pub storage: ComponentState,
}

/// A UTC hour, as whole hours since 1970. Nothing finer is ever kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Hour(i64);

impl Hour {
    pub fn now() -> Self {
        Self::containing(Timestamp::now())
    }

    pub fn containing(time: Timestamp) -> Self {
        Self(time.as_second().div_euclid(3600))
    }

    /// Whole hours since 1970.
    pub fn number(self) -> i64 {
        self.0
    }

    /// Hours from `earlier` to `self`, negative when `earlier` is later.
    pub fn since(self, earlier: Hour) -> i64 {
        self.0.saturating_sub(earlier.0)
    }

    #[cfg(test)]
    pub fn plus(self, hours: i64) -> Self {
        Self(self.0 + hours)
    }
}

impl Serialize for Hour {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let time = Timestamp::from_second(self.0.saturating_mul(3600))
            .map_err(serde::ser::Error::custom)?;
        serializer.collect_str(&time)
    }
}

impl<'de> Deserialize<'de> for Hour {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(deserializer)?;
        let time: Timestamp = text.parse().map_err(D::Error::custom)?;
        let hour = Self::containing(time);
        if Timestamp::from_second(hour.0 * 3600).ok() != Some(time) {
            return Err(D::Error::custom("not a whole hour"));
        }
        Ok(hour)
    }
}

/// `major.minor.patch` of the build that recorded the problem.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppVersion([u16; 3]);

impl AppVersion {
    pub fn current() -> Self {
        Self::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Self([0; 3]))
    }

    fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('.').map(|part| part.parse::<u16>().ok());
        let version = [parts.next()??, parts.next()??, parts.next()??];
        parts.next().is_none().then_some(Self(version))
    }
}

impl Serialize for AppVersion {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let [major, minor, patch] = self.0;
        serializer.collect_str(&format_args!("{major}.{minor}.{patch}"))
    }
}

impl<'de> Deserialize<'de> for AppVersion {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(deserializer)?;
        Self::parse(&text).ok_or_else(|| D::Error::custom("not a version"))
    }
}

/// One line of the history, the same on disk and over IPC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(deny_unknown_fields)]
pub struct ProblemEntry {
    /// The UTC hour it happened in, e.g. `2026-12-01T12:00:00Z`.
    #[ts(type = "string")]
    pub hour: Hour,
    /// The app version that recorded it.
    #[ts(type = "string")]
    pub version: AppVersion,
    pub area: ProblemArea,
    pub code: ProblemCode,
    /// Only for problems that come with an HTTP response.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "number | null", optional)]
    pub http_status: Option<HttpStatus>,
    /// Only for a panic: a line in the app's own source, or `dependency`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(type = "string | null", optional)]
    pub location: Option<CrashLocation>,
    /// How often it happened in that hour.
    pub count: u32,
}

impl ProblemEntry {
    pub(super) fn is_consistent(&self) -> bool {
        self.code.area() == self.area
            && (self.http_status.is_none() || self.code.may_have_status())
            && (self.location.is_none() || self.code == ProblemCode::Panic)
    }
}

/// What Settings shows.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, ts_rs::TS)]
pub struct ProblemHistory {
    /// False in probes and test builds, which record nothing.
    pub available: bool,
    pub enabled: bool,
    /// False when the history cannot be saved and lasts only until the app closes.
    pub saved: bool,
    /// Oldest first.
    pub entries: Vec<ProblemEntry>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_real_status_on_a_code_that_takes_one_is_kept() {
        let status = |code, status| Problem::with_status(code, status).parts().2.map(|s| s.0);
        assert_eq!(status(ProblemCode::EndpointRejected, 403), Some(403));
        assert_eq!(status(ProblemCode::HttpError, 599), Some(599));
        for out_of_range in [0, 99, 600, u16::MAX] {
            assert_eq!(status(ProblemCode::HttpError, out_of_range), None);
        }
        assert_eq!(status(ProblemCode::OpenFailed, 403), None);
        assert!(serde_json::from_str::<HttpStatus>("600").is_err());
    }

    #[test]
    fn a_location_is_one_of_our_source_files_or_a_dependency() {
        let text = |file| serde_json::to_value(CrashLocation::of(file, 12)).unwrap();
        for ours in [
            "tennoworth-desktop/src/overlay/mod.rs",
            "rust/tennoworth-desktop/src/overlay/mod.rs",
            "tennoworth-desktop\\src\\overlay\\mod.rs",
        ] {
            assert_eq!(text(ours), "rust/tennoworth-desktop/src/overlay/mod.rs:12");
        }
        let long = format!("wfm-client/src/{}.rs", "a".repeat(90));
        for other in [
            "",
            "/home/someone/.cargo/registry/src/x-1.0/src/lib.rs",
            "C:\\Users\\someone\\wfm-client\\src\\lib.rs",
            "/rustc/abc/library/core/src/option.rs",
            "wfm-client/src/../../someone.rs",
            "wfm-client/src/Some Player.rs",
            "wfm-client/src/é.rs",
            "wfm-client/src//lib.rs",
            "wfm-client/tests/lib.rs",
            "wfm-client/src/lib.txt",
            "someone/src/lib.rs",
            long.as_str(),
        ] {
            assert_eq!(text(other), "dependency", "{other}");
        }
        let read = |text: &str| serde_json::from_value::<CrashLocation>(text.into()).ok();
        let ours = CrashLocation::of("wfm-client/src/lib.rs", 7);
        assert_eq!(read("rust/wfm-client/src/lib.rs:7"), Some(ours));
        assert_eq!(read("dependency"), Some(CrashLocation::default()));
        for bad in [
            "",
            "/home/someone/lib.rs:1",
            "rust/wfm-client/src/lib.rs",
            "wfm-client/src/lib.rs:7",
        ] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }

    #[test]
    fn times_are_kept_to_the_hour_and_nothing_finer_is_accepted() {
        let time: Timestamp = "2026-12-01T12:59:59.9Z".parse().unwrap();
        let hour = Hour::containing(time);
        assert_eq!(serde_json::to_value(hour).unwrap(), "2026-12-01T12:00:00Z");
        let read = |text: &str| serde_json::from_value::<Hour>(text.into()).ok();
        assert_eq!(read("2026-12-01T12:00:00Z"), Some(hour));
        assert_eq!(read("2026-12-01T12:00:01Z"), None);
        assert_eq!(read("/home/someone"), None);
    }

    #[test]
    fn a_version_is_three_numbers_and_nothing_else() {
        let read = |text: &str| serde_json::from_value::<AppVersion>(text.into()).ok();
        let current = AppVersion::current();
        assert_eq!(
            serde_json::to_value(current).unwrap(),
            env!("CARGO_PKG_VERSION")
        );
        assert_eq!(read(env!("CARGO_PKG_VERSION")), Some(current));
        for bad in ["", "1.2", "1.2.3.4", "1.2.x", "1.2.70000", "1.2.3-someone"] {
            assert_eq!(read(bad), None, "{bad}");
        }
    }
}
