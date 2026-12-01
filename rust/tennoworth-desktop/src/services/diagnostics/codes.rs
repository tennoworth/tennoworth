//! What a problem record may hold. Every type here is closed: an enum, a number
//! or a bounded list of those. No message, path, URL, name or id can be stored,
//! and `tests/diagnostics_private.rs` fails if a text field is added.

use jiff::Timestamp;
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};

/// A shipped format: add areas, never rename or reuse one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum ProblemArea {
    Storage,
}

/// A shipped format: add codes, never rename or reuse one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum ProblemCode {
    /// The database was written by a newer version, so it was not opened.
    NewerSchema,
    /// The database could not be copied before an upgrade, so it was not opened.
    BackupFailed,
    /// SQLite could not open or upgrade the database.
    OpenFailed,
    /// The problem history itself could not be read and was started again.
    DiagnosticsReset,
}

/// The only thing `record` accepts. Each variant fixes its area and code, so an
/// invalid pair cannot be written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[expect(
    clippy::enum_variant_names,
    reason = "variants start with their area, and storage is the only one so far"
)]
pub enum Problem {
    StorageNewerSchema,
    StorageBackupFailed,
    StorageOpenFailed,
    StorageDiagnosticsReset,
}

impl Problem {
    const ALL: [Problem; 4] = [
        Problem::StorageNewerSchema,
        Problem::StorageBackupFailed,
        Problem::StorageOpenFailed,
        Problem::StorageDiagnosticsReset,
    ];

    pub fn parts(self) -> (ProblemArea, ProblemCode) {
        use ProblemArea::Storage;
        match self {
            Problem::StorageNewerSchema => (Storage, ProblemCode::NewerSchema),
            Problem::StorageBackupFailed => (Storage, ProblemCode::BackupFailed),
            Problem::StorageOpenFailed => (Storage, ProblemCode::OpenFailed),
            Problem::StorageDiagnosticsReset => (Storage, ProblemCode::DiagnosticsReset),
        }
    }

    pub fn is_known(area: ProblemArea, code: ProblemCode) -> bool {
        Self::ALL.iter().any(|known| known.parts() == (area, code))
    }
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
    /// How often it happened in that hour.
    pub count: u32,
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
    fn every_problem_has_its_own_area_and_code() {
        for (index, problem) in Problem::ALL.iter().enumerate() {
            let (area, code) = problem.parts();
            assert!(Problem::is_known(area, code));
            assert!(Problem::ALL[index + 1..]
                .iter()
                .all(|other| other.parts() != (area, code)));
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
