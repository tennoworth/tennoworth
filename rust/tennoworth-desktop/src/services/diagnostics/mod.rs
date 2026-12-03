//! A short history of what went wrong, kept on this computer only.
//!
//! Nothing here sends anything, and nothing here can hold text: `record` takes a
//! closed `Problem` (see `codes.rs`). It is separate from `telemetry/`, which
//! holds what a user opted in to sending.
//!
//! One thread owns the file. Records, Clear and turning the history off reach it
//! through one queue and are handled in order. It also keeps its own on/off
//! flag, so a record that arrives late cannot bring deleted entries back.

mod codes;
mod store;

pub use codes::{ComponentState, ComponentStates, Problem, ProblemCode, ProblemHistory};

use codes::Hour;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use store::Store;

const QUEUE: usize = 256;
const WRITE_EVERY: Duration = Duration::from_secs(5);
/// Drops old entries while the app sits in the tray with nothing to record.
const PRUNE_EVERY: Duration = Duration::from_secs(60 * 60);
const ANSWER_WITHIN: Duration = Duration::from_secs(5);

static RECORDER: OnceLock<Recorder> = OnceLock::new();

/// The change was not fully saved or the history not fully deleted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotDone;

/// Start recording. Before the database opens, so its failures are recorded.
pub fn start(data_dir: &Path) {
    let Some(dir) = storage_dir(data_dir) else {
        return;
    };
    if let Ok(recorder) = Recorder::start(&dir, Hour::now) {
        let _ = RECORDER.set(recorder);
    }
}

/// Probes and test builds record nothing. Debug builds share the installed
/// app's data directory, so they keep a history of their own.
fn storage_dir(data_dir: &Path) -> Option<PathBuf> {
    if !super::is_user_session() {
        return None;
    }
    if !cfg!(debug_assertions) {
        return Some(data_dir.to_path_buf());
    }
    let dir = data_dir.join("diagnostics-dev");
    std::fs::create_dir_all(&dir).ok().map(|()| dir)
}

/// Note a problem. Never blocks and never fails: a full queue drops it.
pub fn record(problem: Problem) {
    #[cfg(test)]
    RECORDED_HERE.with_borrow_mut(|seen| seen.push(problem));
    if let Some(recorder) = RECORDER.get() {
        recorder.record(problem);
    }
}

#[cfg(test)]
thread_local! {
    static RECORDED_HERE: std::cell::RefCell<Vec<Problem>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// What this test's thread has recorded since it last asked.
#[cfg(test)]
pub fn take_recorded() -> Vec<Problem> {
    RECORDED_HERE.take()
}

/// Write what is waiting, for at most `limit`. For when the process is ending.
pub fn flush(limit: Duration) {
    if let Some(recorder) = RECORDER.get() {
        recorder.ask(limit, Message::Flush);
    }
}

/// Blocks on the file, so call it off the main thread.
pub fn history() -> Result<ProblemHistory, NotDone> {
    match RECORDER.get() {
        Some(recorder) => recorder.history(),
        None => Ok(ProblemHistory::default()),
    }
}

/// Blocks on the file, so call it off the main thread.
pub fn set_enabled(enabled: bool) -> Result<(), NotDone> {
    RECORDER.get().ok_or(NotDone)?.set_enabled(enabled)
}

/// Blocks on the file, so call it off the main thread.
pub fn clear() -> Result<(), NotDone> {
    RECORDER.get().ok_or(NotDone)?.clear()
}

/// One thing that can be failing. It is recorded when it starts failing or
/// fails in a new way, and not again until it has worked, so a count means
/// occurrences rather than retries.
pub struct Fault(Mutex<ComponentState>);

impl Default for Fault {
    fn default() -> Self {
        Self::new()
    }
}

impl Fault {
    pub const fn new() -> Self {
        Self(Mutex::new(ComponentState::Unknown))
    }

    pub fn state(&self) -> ComponentState {
        *crate::poison::guard(&self.0)
    }

    pub fn failed(&self, problem: Problem) {
        if self.starts(problem) {
            record(problem);
        }
    }

    pub fn worked(&self) {
        *crate::poison::guard(&self.0) = ComponentState::Working;
    }

    fn starts(&self, problem: Problem) -> bool {
        let failing = ComponentState::from(problem);
        std::mem::replace(&mut *crate::poison::guard(&self.0), failing) != failing
    }
}

type Done = Result<(), NotDone>;

enum Message {
    Record(Problem),
    Read(SyncSender<ProblemHistory>),
    Clear(SyncSender<Done>),
    SetEnabled(bool, SyncSender<Done>),
    Flush(SyncSender<()>),
}

struct Recorder {
    queue: SyncSender<Message>,
    recording: Arc<AtomicBool>,
}

impl Recorder {
    fn start(dir: &Path, now: fn() -> Hour) -> std::io::Result<Self> {
        let preference = Preference(dir.join("diagnostics-enabled"));
        let choice = preference.read();
        let (recorder, messages) = Self::queue(QUEUE, choice == Choice::On);
        let recording = recorder.recording.clone();
        let path = dir.join("diagnostics.json");
        std::thread::Builder::new()
            .name("diagnostics".into())
            .spawn(move || {
                Writer::open(path, preference, choice, recording, now).run(&messages);
            })?;
        Ok(recorder)
    }

    fn queue(size: usize, enabled: bool) -> (Self, Receiver<Message>) {
        let (queue, messages) = sync_channel(size);
        let recording = Arc::new(AtomicBool::new(enabled));
        (Self { queue, recording }, messages)
    }

    fn record(&self, problem: Problem) {
        if self.recording.load(Ordering::Acquire) {
            let _ = self.queue.try_send(Message::Record(problem));
        }
    }

    fn history(&self) -> Result<ProblemHistory, NotDone> {
        self.ask(ANSWER_WITHIN, Message::Read).ok_or(NotDone)
    }

    fn set_enabled(&self, enabled: bool) -> Done {
        if !enabled {
            // Stop now, even if saving the choice then fails.
            self.recording.store(false, Ordering::Release);
        }
        self.ask(ANSWER_WITHIN, |reply| Message::SetEnabled(enabled, reply))
            .unwrap_or(Err(NotDone))
    }

    fn clear(&self) -> Done {
        self.ask(ANSWER_WITHIN, Message::Clear)
            .unwrap_or(Err(NotDone))
    }

    /// Queue a request and wait for its answer, for at most `limit` in total.
    fn ask<T>(&self, limit: Duration, request: impl FnOnce(SyncSender<T>) -> Message) -> Option<T> {
        let deadline = Instant::now() + limit;
        let (reply, answer) = sync_channel(1);
        let mut message = request(reply);
        loop {
            message = match self.queue.try_send(message) {
                Ok(()) => break,
                Err(TrySendError::Full(message)) if Instant::now() < deadline => message,
                Err(_) => return None,
            };
            std::thread::sleep(Duration::from_millis(5));
        }
        answer
            .recv_timeout(deadline.saturating_duration_since(Instant::now()))
            .ok()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Choice {
    On,
    Off,
    /// Something is there that this build cannot read. Recording stays off, but
    /// the user did not ask for the history to be deleted.
    Unreadable,
}

/// The on/off choice. Not a database setting: it is needed before the database
/// opens, and the generic settings commands must not reach it.
struct Preference(PathBuf);

impl Preference {
    fn read(&self) -> Choice {
        use std::io::Read;
        let mut bytes = Vec::new();
        match std::fs::File::open(&self.0).and_then(|file| file.take(16).read_to_end(&mut bytes)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Choice::On,
            Ok(_) if bytes == b"true" => Choice::On,
            Ok(_) if bytes == b"false" => Choice::Off,
            _ => Choice::Unreadable,
        }
    }

    fn save(&self, enabled: bool) -> Done {
        let text: &[u8] = if enabled { b"true" } else { b"false" };
        store::replace(&self.0, text).map_err(|_| NotDone)
    }
}

struct Writer {
    store: Store,
    preference: Preference,
    enabled: bool,
    /// Read by `record` so it can skip the queue; `enabled` is what counts.
    recording: Arc<AtomicBool>,
    now: fn() -> Hour,
    last_write: Option<Instant>,
    /// When the next write is due, if one is.
    due: Option<Instant>,
}

impl Writer {
    fn open(
        path: PathBuf,
        preference: Preference,
        choice: Choice,
        recording: Arc<AtomicBool>,
        now: fn() -> Hour,
    ) -> Self {
        let mut writer = Self {
            store: Store::open(path),
            preference,
            enabled: choice == Choice::On,
            recording,
            now,
            last_write: None,
            due: None,
        };
        match choice {
            Choice::On if writer.store.needs_reset() => {
                writer.add(Problem::new(ProblemCode::DiagnosticsReset));
            }
            Choice::On => writer.prune(),
            // Finishes a deletion that failed when it was turned off.
            Choice::Off => {
                let _ = writer.store.delete();
            }
            Choice::Unreadable => {}
        }
        writer
    }

    fn run(mut self, messages: &Receiver<Message>) {
        loop {
            // Checked before each message, so a busy queue cannot put it off.
            if self.due.is_some_and(|due| due <= Instant::now()) {
                self.write();
            }
            let wait = self.due.map_or(PRUNE_EVERY, |due| {
                due.saturating_duration_since(Instant::now())
            });
            match messages.recv_timeout(wait) {
                Ok(message) => self.handle(message),
                Err(RecvTimeoutError::Timeout) => self.prune(),
                Err(RecvTimeoutError::Disconnected) => return self.write(),
            }
        }
    }

    fn handle(&mut self, message: Message) {
        match message {
            Message::Record(problem) => {
                if self.enabled {
                    self.add(problem);
                }
            }
            Message::Read(reply) => {
                self.prune();
                let _ = reply.send(ProblemHistory {
                    available: true,
                    enabled: self.enabled,
                    saved: self.store.can_save(),
                    entries: self.store.entries().to_vec(),
                });
            }
            Message::Clear(reply) => {
                let _ = reply.send(self.delete());
            }
            Message::SetEnabled(enabled, reply) => {
                let _ = reply.send(self.set_enabled(enabled));
            }
            Message::Flush(reply) => {
                self.write();
                let _ = reply.send(());
            }
        }
    }

    fn set_enabled(&mut self, enabled: bool) -> Done {
        if enabled {
            self.preference.save(true)?;
            self.enabled = true;
            self.recording.store(true, Ordering::Release);
            return Ok(());
        }
        self.enabled = false;
        self.recording.store(false, Ordering::Release);
        // Delete even if the choice could not be saved.
        let saved = self.preference.save(false);
        self.delete().and(saved)
    }

    fn add(&mut self, problem: Problem) {
        self.store.add(problem, (self.now)());
        self.schedule();
    }

    fn prune(&mut self) {
        if self.enabled {
            self.store.prune((self.now)());
            if self.store.unsaved && self.store.can_save() {
                self.schedule();
            }
        }
    }

    fn delete(&mut self) -> Done {
        self.due = None;
        self.store.delete().map_err(|_| NotDone)
    }

    fn schedule(&mut self) {
        let earliest = self.last_write.map(|last| last + WRITE_EVERY);
        self.due
            .get_or_insert_with(|| earliest.unwrap_or_else(Instant::now));
    }

    /// A failed write waits for the next record or flush rather than retrying.
    fn write(&mut self) {
        self.due = None;
        if self.enabled && self.store.unsaved {
            self.store.save();
            self.last_write = Some(Instant::now());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PROBLEM: Problem = Problem::new(ProblemCode::OpenFailed);

    fn start(dir: &tempfile::TempDir) -> Recorder {
        Recorder::start(dir.path(), Hour::now).unwrap()
    }

    fn flush(recorder: &Recorder) {
        recorder.ask(ANSWER_WITHIN, Message::Flush).unwrap();
    }

    fn count(recorder: &Recorder) -> u32 {
        let history = recorder.history().unwrap();
        history.entries.iter().map(|entry| entry.count).sum()
    }

    #[test]
    fn it_is_on_by_default_and_the_choice_survives_a_restart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("diagnostics.json");
        let first = start(&dir);
        first.record(PROBLEM);
        flush(&first);
        assert!(first.history().unwrap().enabled && file.exists());
        drop(first);

        let second = start(&dir);
        assert_eq!(count(&second), 1);
        second.set_enabled(false).unwrap();
        second.record(PROBLEM);
        flush(&second);
        assert!(!file.exists());
        drop(second);

        let third = start(&dir);
        third.record(PROBLEM);
        flush(&third);
        let history = third.history().unwrap();
        assert!(!history.enabled && history.entries.is_empty() && !file.exists());
        third.set_enabled(true).unwrap();
        third.record(PROBLEM);
        assert_eq!(count(&third), 1);
    }

    #[test]
    fn clear_deletes_records_that_were_still_waiting_to_be_written() {
        let dir = tempfile::tempdir().unwrap();
        let recorder = start(&dir);
        // The first write is immediate; the rest wait for the next one.
        recorder.record(PROBLEM);
        flush(&recorder);
        for _ in 0..50 {
            recorder.record(PROBLEM);
        }
        recorder.clear().unwrap();
        flush(&recorder);
        assert_eq!(count(&recorder), 0);
        assert!(!dir.path().join("diagnostics.json").exists());
        recorder.record(PROBLEM);
        assert_eq!(count(&recorder), 1);
    }

    #[test]
    fn a_record_that_arrives_after_turning_it_off_is_dropped() {
        let dir = tempfile::tempdir().unwrap();
        let recorder = start(&dir);
        recorder.set_enabled(false).unwrap();
        // As if `record` had read the old flag just before it changed.
        recorder.queue.send(Message::Record(PROBLEM)).unwrap();
        flush(&recorder);
        assert_eq!(count(&recorder), 0);
        assert!(!dir.path().join("diagnostics.json").exists());
    }

    #[test]
    fn a_full_queue_drops_records_without_waiting() {
        let (recorder, messages) = Recorder::queue(4, true);
        for _ in 0..100 {
            recorder.record(PROBLEM);
        }
        assert_eq!(messages.try_iter().count(), 4);

        for _ in 0..4 {
            recorder.record(PROBLEM);
        }
        let started = Instant::now();
        let limit = Duration::from_millis(50);
        assert!(recorder.ask(limit, Message::Flush).is_none());
        assert!(started.elapsed() < Duration::from_secs(2));
    }

    #[test]
    fn an_unreadable_choice_means_off_but_deletes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let recorder = start(&dir);
        recorder.record(PROBLEM);
        flush(&recorder);
        drop(recorder);
        std::fs::write(dir.path().join("diagnostics-enabled"), "perhaps").unwrap();

        let recorder = start(&dir);
        recorder.record(PROBLEM);
        assert_eq!(count(&recorder), 1);
        assert!(!recorder.history().unwrap().enabled);
        assert!(dir.path().join("diagnostics.json").exists());
    }

    #[test]
    fn turning_it_off_stops_recording_even_when_the_choice_cannot_be_saved() {
        let dir = tempfile::tempdir().unwrap();
        let recorder = start(&dir);
        recorder.record(PROBLEM);
        flush(&recorder);
        let blocked = dir.path().join("diagnostics-enabled");
        std::fs::create_dir(&blocked).unwrap();

        assert_eq!(recorder.set_enabled(false), Err(NotDone));
        recorder.record(PROBLEM);
        assert_eq!(count(&recorder), 0);
        assert!(!dir.path().join("diagnostics.json").exists());
        assert_eq!(recorder.set_enabled(true), Err(NotDone));
        assert!(!recorder.history().unwrap().enabled);

        std::fs::remove_dir(&blocked).unwrap();
        recorder.set_enabled(false).unwrap();
        drop(recorder);
        assert!(!start(&dir).history().unwrap().enabled);
    }

    #[test]
    fn a_deletion_that_failed_is_reported_and_finished_at_the_next_start() {
        let dir = tempfile::tempdir().unwrap();
        let recorder = start(&dir);
        recorder.record(PROBLEM);
        flush(&recorder);
        let blocked = dir.path().join("diagnostics.tmp");
        std::fs::create_dir(&blocked).unwrap();
        assert_eq!(recorder.set_enabled(false), Err(NotDone));
        assert_eq!(count(&recorder), 1, "still listed while still on disk");
        drop(recorder);

        std::fs::remove_dir(&blocked).unwrap();
        assert_eq!(count(&start(&dir)), 0);
        assert!(!dir.path().join("diagnostics.json").exists());
    }

    #[test]
    fn a_corrupt_history_is_replaced_and_says_so() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("diagnostics.json");
        std::fs::write(&file, "token=secret /home/someone").unwrap();
        let recorder = start(&dir);
        flush(&recorder);
        assert_eq!(count(&recorder), 1);
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains("diagnostics_reset"));
        assert!(!text.contains("secret") && !text.contains("someone"));
    }

    #[test]
    fn a_fault_counts_once_until_it_has_worked_or_changes() {
        let fault = Fault::new();
        let other = Problem::new(ProblemCode::BackupFailed);
        assert!(fault.starts(PROBLEM));
        assert!(!fault.starts(PROBLEM));
        assert!(fault.starts(other));
        fault.worked();
        assert!(fault.starts(other));
    }

    #[test]
    fn a_fault_remembers_how_it_last_did() {
        let fault = Fault::new();
        assert_eq!(fault.state(), ComponentState::Unknown);
        fault.failed(Problem::with_status(ProblemCode::HttpError, 503));
        assert_eq!(
            serde_json::to_value(fault.state()).unwrap(),
            serde_json::json!({
                "state": "failing", "area": "market", "code": "http_error", "http_status": 503
            })
        );
        let failing = fault.state();
        fault.worked();
        assert_eq!(fault.state(), ComponentState::Working);
        for (a, b, worst) in [
            (failing, ComponentState::Working, failing),
            (ComponentState::Working, failing, failing),
            (ComponentState::Unknown, failing, failing),
            (
                ComponentState::Working,
                ComponentState::Unknown,
                ComponentState::Working,
            ),
            (
                ComponentState::Unknown,
                ComponentState::Working,
                ComponentState::Working,
            ),
        ] {
            assert_eq!(a.or_worse(b), worst);
        }
    }

    #[test]
    fn seeded_error_text_never_reaches_the_file() {
        use crate::services::game_log::recording::{RecordingState, RecordingStop};
        const SEEDS: [&str; 5] = [
            "eyJhbGciOi.fake.token",
            "SomePlayer",
            "ash_prime_set",
            "/home/someone/.config/wfminv",
            "https://example.test/?accountId=0123456789abcdef01234567&nonce=918273645",
        ];
        let seeded = SEEDS.join(" ");
        let pause = |stop| {
            crate::services::trading::trades::recording_problem(&RecordingState::Paused(stop))
                .unwrap()
        };
        let problems = [
            pause(RecordingStop::Ledger {
                error: seeded.clone(),
            }),
            pause(RecordingStop::Log { error: seeded }),
        ];

        let dir = tempfile::tempdir().unwrap();
        let recorder = start(&dir);
        problems.into_iter().for_each(|p| recorder.record(p));
        flush(&recorder);
        assert_eq!(count(&recorder), 2);
        let text = std::fs::read_to_string(dir.path().join("diagnostics.json")).unwrap();
        for seed in SEEDS {
            assert!(!text.contains(seed), "{seed} in {text}");
        }
    }

    #[test]
    fn writes_are_spaced_out() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("diagnostics.json");
        let recorder = start(&dir);
        recorder.record(PROBLEM);
        flush(&recorder);
        let first = std::fs::read(&file).unwrap();
        recorder.record(Problem::new(ProblemCode::BackupFailed));
        assert_eq!(count(&recorder), 2);
        assert_eq!(std::fs::read(&file).unwrap(), first);
        flush(&recorder);
        assert_ne!(std::fs::read(&file).unwrap(), first);
    }
}
