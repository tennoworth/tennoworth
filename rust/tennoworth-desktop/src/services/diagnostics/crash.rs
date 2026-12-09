//! What a run that ended badly leaves for the next one: a record from the panic
//! hook, and a marker that every intended exit removes.

use super::codes::{AppVersion, CrashLocation, Hour};
use super::store::{remove, replace};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

const SCHEMA: u32 = 1;
const MAX_BYTES: u64 = 512;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct PanicRecord {
    schema: u32,
    pub(super) version: AppVersion,
    pub(super) hour: Hour,
    pub(super) location: CrashLocation,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    schema: u32,
    version: AppVersion,
}

/// How the last run ended, when it was not on purpose.
pub(super) enum Ending {
    Panic(PanicRecord),
    /// No panic was recorded. A forced quit or a power cut looks the same.
    Abnormal(AppVersion),
}

pub(super) struct Session {
    record: PathBuf,
    marker: PathBuf,
    /// True until an intended exit. The panic hook never takes this lock.
    running: Mutex<bool>,
    /// Startup is about to stop for a reason that is already recorded.
    expected: AtomicBool,
    panicked: AtomicBool,
}

impl Session {
    pub(super) fn new(dir: &Path) -> Self {
        Self {
            record: dir.join("crash.json"),
            marker: dir.join("session.marker"),
            running: Mutex::new(true),
            expected: AtomicBool::new(false),
            panicked: AtomicBool::new(false),
        }
    }

    /// A panic explains the marker it leaves, so it is never both.
    pub(super) fn last_ending(&self) -> Option<Ending> {
        if let Some(record) = read::<PanicRecord>(&self.record).filter(|r| r.schema == SCHEMA) {
            return Some(Ending::Panic(record));
        }
        read::<Marker>(&self.marker)
            .filter(|marker| marker.schema == SCHEMA)
            .map(|marker| Ending::Abnormal(marker.version))
    }

    /// Mark this run as under way, unless it is already ending.
    pub(super) fn arm(&self) {
        let running = crate::poison::guard(&self.running);
        if *running {
            let marker = Marker {
                schema: SCHEMA,
                version: AppVersion::current(),
            };
            if let Ok(bytes) = serde_json::to_vec(&marker) {
                let _ = replace(&self.marker, &bytes);
            }
        }
    }

    /// Recording is off, so leave nothing for the next run.
    pub(super) fn disarm(&self) -> std::io::Result<()> {
        let _running = crate::poison::guard(&self.running);
        // A write cut short leaves a partial beside the marker; 0.10.111 and
        // earlier named it `<stem>.tmp`.
        remove(&atomic_file::partial_path(&self.marker)?)?;
        remove(&self.marker.with_extension("tmp"))?;
        remove(&self.marker)
    }

    /// This exit is intended.
    pub(super) fn end(&self) {
        *crate::poison::guard(&self.running) = false;
        let _ = self.disarm();
    }

    /// The exit did not happen after all.
    pub(super) fn resume(&self, recording: &AtomicBool) {
        *crate::poison::guard(&self.running) = true;
        if recording.load(Ordering::Acquire) {
            self.arm();
            // It may have been turned off while the marker was written.
            if !recording.load(Ordering::Acquire) {
                let _ = self.disarm();
            }
        }
    }

    pub(super) fn expect_failure(&self) {
        self.expected.store(true, Ordering::Release);
        self.end();
    }

    #[cfg(test)]
    pub(super) fn hold(&self) -> std::sync::MutexGuard<'_, bool> {
        crate::poison::guard(&self.running)
    }

    pub(super) fn forget_panic(&self) -> std::io::Result<()> {
        remove(&self.record)
    }

    /// Runs inside the panic hook, where this thread may hold any lock in the
    /// app: it takes none, ignores every error and runs once per process. It is
    /// given a source location only, never the message, which can hold paths.
    pub(super) fn note_panic(&self, location: Option<(&str, u32)>) {
        if self.expected.load(Ordering::Acquire) || self.panicked.swap(true, Ordering::AcqRel) {
            return;
        }
        let record = PanicRecord {
            schema: SCHEMA,
            version: AppVersion::current(),
            hour: Hour::now(),
            location: location.map_or_else(CrashLocation::default, |(file, line)| {
                CrashLocation::of(file, line)
            }),
        };
        let mut buffer = [0u8; MAX_BYTES as usize];
        let mut rest = &mut buffer[..];
        if serde_json::to_writer(&mut rest, &record).is_err() {
            return;
        }
        let unused = rest.len();
        let written = buffer.len().saturating_sub(unused);
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create(true).truncate(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        if let (Ok(mut file), Some(bytes)) = (options.open(&self.record), buffer.get(..written)) {
            let _ = file.write_all(bytes);
            let _ = file.sync_all();
        }
    }
}

fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    let mut bytes = Vec::new();
    let file = std::fs::File::open(path).ok()?;
    file.take(MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > MAX_BYTES {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}
