//! The history file. Only the writer thread in `mod.rs` touches it.

use super::codes::{
    AppVersion, CrashLocation, Hour, Problem, ProblemArea, ProblemCode, ProblemEntry,
};
use serde::{Deserialize, Serialize};
use std::io::{ErrorKind, Read};
use std::path::{Path, PathBuf};

const SCHEMA: u32 = 1;
const MAX_AGE_HOURS: i64 = 7 * 24;
const MAX_ENTRIES: usize = 200;
const MAX_FILE_BYTES: u64 = 128 * 1024;
/// A clock moved back leaves entries in the future; one hour covers rounding.
const MAX_AHEAD_HOURS: i64 = 1;

#[derive(Serialize)]
struct FileOut<'a> {
    schema: u32,
    entries: &'a [ProblemEntry],
}

/// Read before anything else, so a newer file is recognised whatever its shape.
#[derive(Deserialize)]
struct SchemaOnly {
    schema: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FileIn {
    #[serde(rename = "schema")]
    _schema: u32,
    entries: Vec<serde_json::Value>,
}

enum Loaded {
    Entries(Vec<ProblemEntry>),
    /// Unusable and ours to replace.
    Corrupt,
    /// A newer build's file, or one that cannot be read: not ours to replace.
    Untouchable,
}

fn load(path: &Path) -> Loaded {
    let mut bytes = Vec::new();
    let read = std::fs::File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes));
    match read {
        Err(e) if e.kind() == ErrorKind::NotFound => return Loaded::Entries(Vec::new()),
        Err(_) => return Loaded::Untouchable,
        Ok(_) if bytes.len() as u64 > MAX_FILE_BYTES => return Loaded::Corrupt,
        Ok(_) => {}
    }
    match serde_json::from_slice::<SchemaOnly>(&bytes) {
        Ok(file) if file.schema > SCHEMA => return Loaded::Untouchable,
        Ok(file) if file.schema == SCHEMA => {}
        _ => return Loaded::Corrupt,
    }
    let Ok(file) = serde_json::from_slice::<FileIn>(&bytes) else {
        return Loaded::Corrupt;
    };
    let mut entries = Vec::new();
    for value in file.entries {
        // A newer build may add codes without a new schema. After a downgrade
        // those entries are dropped; anything else wrong is corruption.
        if names_a_later_code(&value) {
            continue;
        }
        match serde_json::from_value::<ProblemEntry>(value) {
            Ok(entry) if entry.is_consistent() => entries.push(entry),
            _ => return Loaded::Corrupt,
        }
    }
    Loaded::Entries(entries)
}

fn names_a_later_code(value: &serde_json::Value) -> bool {
    let unknown = |field: &str, known: fn(serde_json::Value) -> bool| {
        value
            .get(field)
            .filter(|name| name.is_string())
            .is_some_and(|name| !known(name.clone()))
    };
    unknown("area", |v| serde_json::from_value::<ProblemArea>(v).is_ok())
        || unknown("code", |v| serde_json::from_value::<ProblemCode>(v).is_ok())
}

pub(super) struct Store {
    path: PathBuf,
    entries: Vec<ProblemEntry>,
    untouchable: bool,
    write_failed: bool,
    /// The entries differ from the file.
    pub(super) unsaved: bool,
}

impl Store {
    pub(super) fn open(path: PathBuf) -> Self {
        let mut store = Self {
            path,
            entries: Vec::new(),
            untouchable: false,
            write_failed: false,
            unsaved: false,
        };
        match load(&store.path) {
            Loaded::Entries(entries) => store.entries = entries,
            Loaded::Corrupt => store.unsaved = true,
            Loaded::Untouchable => store.untouchable = true,
        }
        store
    }

    /// The file was corrupt and nothing has replaced it yet.
    pub(super) fn needs_reset(&self) -> bool {
        self.unsaved && self.entries.is_empty()
    }

    pub(super) fn entries(&self) -> &[ProblemEntry] {
        &self.entries
    }

    pub(super) fn can_save(&self) -> bool {
        !self.untouchable && !self.write_failed
    }

    pub(super) fn add(&mut self, problem: Problem, hour: Hour) {
        self.add_from(problem, hour, AppVersion::current(), None);
        self.prune(hour);
    }

    /// Add what another run left. Its hour is not now, so the caller prunes.
    pub(super) fn add_from(
        &mut self,
        problem: Problem,
        hour: Hour,
        version: AppVersion,
        location: Option<CrashLocation>,
    ) {
        let (area, code, http_status) = problem.parts();
        let same = |entry: &&mut ProblemEntry| {
            (entry.hour, entry.version) == (hour, version)
                && (entry.code, entry.http_status) == (code, http_status)
                && entry.location == location
        };
        match self.entries.iter_mut().find(same) {
            Some(entry) => entry.count = entry.count.saturating_add(1),
            None => self.entries.push(ProblemEntry {
                hour,
                version,
                area,
                code,
                http_status,
                location,
                count: 1,
            }),
        }
        self.unsaved = true;
    }

    pub(super) fn prune(&mut self, now: Hour) {
        let before = self.entries.len();
        self.entries.retain(|entry| {
            let age = now.since(entry.hour);
            (-MAX_AHEAD_HOURS..=MAX_AGE_HOURS).contains(&age)
        });
        self.entries.sort_by_key(|entry| entry.hour);
        let excess = self.entries.len().saturating_sub(MAX_ENTRIES);
        self.entries.drain(..excess);
        self.unsaved |= self.entries.len() != before;
    }

    pub(super) fn save(&mut self) {
        if self.untouchable || !self.unsaved {
            return;
        }
        let file = FileOut {
            schema: SCHEMA,
            entries: &self.entries,
        };
        let written = serde_json::to_vec(&file)
            .map_err(std::io::Error::other)
            .and_then(|bytes| replace(&self.path, &bytes));
        self.write_failed = written.is_err();
        self.unsaved = written.is_err();
    }

    /// Delete the history because the user asked, whatever is in the file. The
    /// entries stay listed if the file could not be deleted, so the app never
    /// says they are gone while they are not.
    pub(super) fn delete(&mut self) -> std::io::Result<()> {
        // A write cut short leaves its copy of the entries here.
        remove(&partial(&self.path))?;
        remove(&self.path)?;
        self.entries.clear();
        self.untouchable = false;
        self.write_failed = false;
        self.unsaved = false;
        Ok(())
    }
}

fn partial(path: &Path) -> PathBuf {
    path.with_extension("tmp")
}

pub(super) fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Replace `path` in one step, readable only by this user from the first write.
pub(super) fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let partial = partial(path);
    remove(&partial)?;
    wfm_trading::platform::write_restricted(&partial, bytes).map_err(std::io::Error::other)?;
    std::fs::OpenOptions::new()
        .write(true)
        .open(&partial)?
        .sync_all()?;
    std::fs::rename(&partial, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    const ENTRY: &str = r#"{"hour":"2026-12-01T12:00:00Z","version":"0.10.111","area":"storage","code":"open_failed","count":2}"#;

    fn now() -> Hour {
        Hour::containing("2026-12-01T12:30:00Z".parse().unwrap())
    }

    fn store(dir: &tempfile::TempDir) -> Store {
        Store::open(dir.path().join("diagnostics.json"))
    }

    fn with_file(text: &str) -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("diagnostics.json"), text).unwrap();
        let store = store(&dir);
        (dir, store)
    }

    fn file(entries: &str) -> String {
        format!(r#"{{"schema":1,"entries":[{entries}]}}"#)
    }

    #[test]
    fn repeats_within_an_hour_merge_and_survive_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let mut first = store(&dir);
        first.add(Problem::new(ProblemCode::OpenFailed), now());
        first.add(Problem::new(ProblemCode::OpenFailed), now());
        first.add(Problem::new(ProblemCode::BackupFailed), now());
        first.save();
        first.add(Problem::new(ProblemCode::OpenFailed), now().plus(1));
        // The second save replaces an existing file, which Windows must allow.
        first.save();
        assert!(first.can_save() && !first.unsaved);

        let second = store(&dir);
        assert_eq!(second.entries(), first.entries());
        let counts: Vec<_> = second.entries().iter().map(|e| (e.code, e.count)).collect();
        assert_eq!(
            counts,
            [
                (ProblemCode::OpenFailed, 2),
                (ProblemCode::BackupFailed, 1),
                (ProblemCode::OpenFailed, 1)
            ]
        );
        assert!(!partial(&second.path).exists());
    }

    #[test]
    fn counts_saturate() {
        let max = ENTRY
            .replace("\"count\":2", &format!("\"count\":{}", u32::MAX))
            .replace("0.10.111", env!("CARGO_PKG_VERSION"));
        let (_dir, mut store) = with_file(&file(&max));
        store.add(Problem::new(ProblemCode::OpenFailed), now());
        assert_eq!(store.entries().len(), 1);
        assert_eq!(store.entries()[0].count, u32::MAX);
    }

    #[test]
    fn old_future_and_excess_entries_are_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let mut store = store(&dir);
        for hours in [-MAX_AGE_HOURS - 1, -MAX_AGE_HOURS, 0, 1, 2] {
            let hour = now().plus(hours);
            let mut other = Store::open(dir.path().join("unused.json"));
            other.add(Problem::new(ProblemCode::OpenFailed), hour);
            store.entries.extend(other.entries);
        }
        store.prune(now());
        let left: Vec<_> = store
            .entries()
            .iter()
            .map(|e| e.hour.since(now()))
            .collect();
        assert_eq!(left, [-MAX_AGE_HOURS, 0, 1]);
        assert!(store.unsaved);

        store.entries = (0..MAX_ENTRIES as u32 + 5)
            .map(|count| ProblemEntry {
                count,
                ..store.entries[0]
            })
            .collect();
        store.entries.iter_mut().for_each(|e| e.hour = now());
        store.prune(now());
        assert_eq!(store.entries().len(), MAX_ENTRIES);
        assert_eq!(store.entries()[0].count, 5);
    }

    #[test]
    fn corrupt_files_are_started_again() {
        let oversized = file(&" ".repeat(MAX_FILE_BYTES as usize));
        for text in [
            "",
            "{",
            "[]",
            r#"{"schema":0,"entries":[]}"#,
            r#"{"schema":1}"#,
            r#"{"schema":1,"entries":[],"note":"x"}"#,
            &file(&ENTRY.replace("12:00:00", "12:34:56")),
            &file(&ENTRY.replace("0.10.111", "/home/someone")),
            &file(&ENTRY.replace("\"storage\"", "\"scan\"")),
            &file(&ENTRY.replace("\"count\"", "\"http_status\":403,\"count\"")),
            &file(&ENTRY.replace("\"count\"", "\"message\":\"x\",\"count\"")),
            &oversized,
        ] {
            let (_dir, store) = with_file(text);
            assert!(store.needs_reset(), "{:.80}", text);
            assert!(store.can_save());
        }
        let (_dir, store) = with_file(&file(ENTRY));
        assert!(!store.needs_reset());
        assert_eq!(store.entries().len(), 1);
    }

    #[test]
    fn a_later_code_is_dropped_without_losing_the_rest() {
        let later = ENTRY.replace("open_failed", "a_later_code");
        let (_dir, store) = with_file(&file(&format!("{later},{ENTRY}")));
        assert!(!store.needs_reset());
        assert_eq!(store.entries().len(), 1);
    }

    #[test]
    fn a_newer_file_is_left_alone_until_the_user_deletes_it() {
        let newer = r#"{"schema":2,"shape":"different"}"#;
        let (dir, mut store) = with_file(newer);
        let path = dir.path().join("diagnostics.json");
        store.add(Problem::new(ProblemCode::OpenFailed), now());
        store.save();
        assert!(!store.can_save());
        assert_eq!(std::fs::read_to_string(&path).unwrap(), newer);

        store.delete().unwrap();
        assert!(!path.exists() && store.can_save());
    }

    #[test]
    fn deleting_also_removes_a_write_that_was_cut_short() {
        let (dir, mut store) = with_file(&file(ENTRY));
        let partial = partial(&store.path);
        std::fs::write(&partial, file(ENTRY)).unwrap();
        store.delete().unwrap();
        assert!(store.entries().is_empty());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }

    #[test]
    fn entries_stay_listed_when_the_file_cannot_be_deleted_or_written() {
        let (dir, mut store) = with_file(&file(ENTRY));
        // A directory in the way refuses both the write and the delete.
        std::fs::create_dir(partial(&store.path)).unwrap();
        store.add(Problem::new(ProblemCode::BackupFailed), now());
        store.save();
        assert!(!store.can_save() && store.unsaved);
        assert!(store.delete().is_err());
        assert_eq!(store.entries().len(), 2);

        std::fs::remove_dir(partial(&store.path)).unwrap();
        store.save();
        assert!(store.can_save() && !store.unsaved);
        drop(dir);
    }

    #[cfg(unix)]
    #[test]
    fn only_this_user_can_read_the_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = tempfile::tempdir().unwrap();
        let mut store = store(&dir);
        store.add(Problem::new(ProblemCode::OpenFailed), now());
        store.save();
        let mode = std::fs::metadata(&store.path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
    }
}
