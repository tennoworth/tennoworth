//! A short history of what went wrong, kept on this computer.
//!
//! Nothing here sends anything, and nothing here can hold text: `record` takes a
//! closed `Problem` (see `codes.rs`). For players who chose the Diagnostics
//! level, `telemetry/problems.rs` reads it through `history` and sends the codes.
//!
//! One thread owns the file. Records, Clear and turning the history off reach it
//! through one queue and are handled in order. It also keeps its own on/off
//! flag, so a record that arrives late cannot bring deleted entries back.

mod codes;
mod crash;
mod store;

pub use codes::{
    AppVersion, ComponentState, ComponentStates, FrontendFailure, Problem, ProblemCode,
    ProblemHistory,
};

use codes::Hour;
use crash::{Ending, Session};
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

/// Keep the default hook's output and add a record with no text in it. Until
/// `start` has a place to write, or with the history off, it adds nothing.
pub fn install_panic_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        if let Some(recorder) = RECORDER.get() {
            recorder.note_panic(panic.location().map(|at| (at.file(), at.line())));
        }
        default(panic);
    }));
}

pub fn end_session() {
    if let Some(recorder) = RECORDER.get() {
        recorder.session.end();
    }
}

pub fn resume_session() {
    if let Some(recorder) = RECORDER.get() {
        recorder.resume();
    }
}

/// While sharing codes was stopped and nowhere could keep that choice, note no
/// problem at all: a later run could not tell it from one that may be sent.
pub fn pause(paused: bool) {
    if let Some(recorder) = RECORDER.get() {
        recorder.pause(paused);
    }
}

/// Startup stops after this, for a reason already recorded. Tauri turns that
/// into a panic, which is not a second problem.
pub fn expect_startup_failure() {
    if let Some(recorder) = RECORDER.get() {
        recorder.session.expect_failure();
    }
}

/// Whether the last run ended in a panic. True once, so it is offered once.
pub fn take_crash_notice() -> bool {
    RECORDER
        .get()
        .is_some_and(|recorder| recorder.crash_notice.swap(false, Ordering::AcqRel))
}

/// The page can fail in a loop, so each kind is recorded once per run.
pub fn record_frontend(failure: FrontendFailure) {
    static SEEN: [AtomicBool; 4] = [const { AtomicBool::new(false) }; 4];
    let seen = SEEN.get(failure as usize);
    if seen.is_some_and(|seen| !seen.swap(true, Ordering::AcqRel)) {
        record(failure.problem());
    }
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
    session: Arc<Session>,
    crash_notice: Arc<AtomicBool>,
    paused: AtomicBool,
}

impl Recorder {
    fn start(dir: &Path, now: fn() -> Hour) -> std::io::Result<Self> {
        let preference = Preference(dir.join("diagnostics-enabled"));
        let choice = preference.read();
        let (recorder, messages) = Self::queue(dir, QUEUE, choice == Choice::On);
        let recording = recorder.recording.clone();
        let session = recorder.session.clone();
        let crash_notice = recorder.crash_notice.clone();
        // Before anything else can panic, so a new record is not taken for an old
        // one, and the marker is this run's.
        let ending = session.last_ending().filter(|_| choice == Choice::On);
        match choice {
            Choice::On => {
                let _ = session.forget_panic();
                session.arm();
            }
            Choice::Off => {
                let _ = session.forget_panic();
                let _ = session.disarm();
            }
            Choice::Unreadable => {}
        }
        crash_notice.store(matches!(ending, Some(Ending::Panic(_))), Ordering::Release);
        let path = dir.join("diagnostics.json");
        std::thread::Builder::new()
            .name("diagnostics".into())
            .spawn(move || {
                let links = Links {
                    recording,
                    session,
                    crash_notice,
                };
                let mut writer = Writer::open(path, preference, choice, links, now);
                writer.add_ending(ending);
                writer.run(&messages);
            })?;
        Ok(recorder)
    }

    fn queue(dir: &Path, size: usize, enabled: bool) -> (Self, Receiver<Message>) {
        let (queue, messages) = sync_channel(size);
        let recorder = Self {
            queue,
            recording: Arc::new(AtomicBool::new(enabled)),
            session: Arc::new(Session::new(dir)),
            crash_notice: Arc::default(),
            paused: AtomicBool::default(),
        };
        (recorder, messages)
    }

    fn pause(&self, paused: bool) {
        if self.paused.swap(paused, Ordering::AcqRel) == paused {
            return;
        }
        if paused {
            self.session.end();
        } else {
            self.resume();
        }
    }

    fn resume(&self) {
        if !self.paused.load(Ordering::Acquire) {
            self.session.resume(&self.recording);
        }
    }

    fn records(&self) -> bool {
        self.recording.load(Ordering::Acquire) && !self.paused.load(Ordering::Acquire)
    }

    /// Called from the panic hook: no queue and no locks.
    fn note_panic(&self, location: Option<(&str, u32)>) {
        if self.records() {
            self.session.note_panic(location);
        }
    }

    fn record(&self, problem: Problem) {
        if self.records() {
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

struct Links {
    /// Read by `record` so it can skip the queue; `Writer::enabled` is what counts.
    recording: Arc<AtomicBool>,
    session: Arc<Session>,
    crash_notice: Arc<AtomicBool>,
}

struct Writer {
    store: Store,
    preference: Preference,
    enabled: bool,
    links: Links,
    now: fn() -> Hour,
    last_write: Option<Instant>,
    due: Option<Instant>,
}

impl Writer {
    fn open(
        path: PathBuf,
        preference: Preference,
        choice: Choice,
        links: Links,
        now: fn() -> Hour,
    ) -> Self {
        let mut writer = Self {
            store: Store::open(path),
            preference,
            enabled: choice == Choice::On,
            links,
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

    fn add_ending(&mut self, ending: Option<Ending>) {
        let now = (self.now)();
        match ending {
            Some(Ending::Panic(panic)) => self.store.add_from(
                Problem::new(ProblemCode::Panic),
                panic.hour,
                panic.version,
                Some(panic.location),
            ),
            Some(Ending::Abnormal(version)) => {
                let problem = Problem::new(ProblemCode::AbnormalExit);
                self.store.add_from(problem, now, version, None);
            }
            None => return,
        }
        self.store.prune(now);
        self.write();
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
            self.links.recording.store(true, Ordering::Release);
            self.links.session.arm();
            return Ok(());
        }
        self.enabled = false;
        self.links.recording.store(false, Ordering::Release);
        // Delete even if the choice could not be saved.
        let saved = self.preference.save(false);
        let disarmed = self.links.session.disarm().map_err(|_| NotDone);
        self.delete().and(disarmed).and(saved)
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
        self.links.crash_notice.store(false, Ordering::Release);
        let forgotten = self.links.session.forget_panic();
        self.store.delete().and(forgotten).map_err(|_| NotDone)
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
        first.session.end();
        drop(first);

        let second = start(&dir);
        assert_eq!(count(&second), 1);
        second.set_enabled(false).unwrap();
        second.record(PROBLEM);
        flush(&second);
        assert!(!file.exists());
        second.session.end();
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
    fn a_paused_recorder_leaves_no_trace_of_what_happens() {
        let dir = tempfile::tempdir().unwrap();
        let recorder = start(&dir);
        recorder.pause(true);
        recorder.record(Problem::new(ProblemCode::ScanBusy));
        recorder.note_panic(Some(("src/main.rs", 1)));
        recorder.resume();
        flush(&recorder);
        assert_eq!(count(&recorder), 0);
        assert!(!dir.path().join("crash.json").exists());
        assert!(!dir.path().join("session.marker").exists());
        recorder.pause(false);
        assert!(dir.path().join("session.marker").exists());
        recorder.record(Problem::new(ProblemCode::ScanBusy));
        flush(&recorder);
        assert_eq!(count(&recorder), 1);
    }

    #[test]
    fn a_full_queue_drops_records_without_waiting() {
        let (recorder, messages) = Recorder::queue(Path::new(""), 4, true);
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
        let blocked = atomic_file::partial_path(&dir.path().join("diagnostics.json")).unwrap();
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

    fn codes(recorder: &Recorder) -> Vec<String> {
        let history = serde_json::to_value(recorder.history().unwrap()).unwrap();
        let entries = history["entries"].as_array().unwrap();
        let code = |entry: &serde_json::Value| entry["code"].as_str().unwrap().to_string();
        entries.iter().map(code).collect()
    }

    const SECRET: &str = "eyJhbGciOi.fake.token /home/someone";

    /// The process that panics for the test below. Alone, it does nothing.
    #[test]
    fn panicking_child() {
        let Some(dir) = std::env::var_os("TENNOWORTH_TEST_PANIC_DIR") else {
            return;
        };
        let recorder = Recorder::start(Path::new(&dir), Hour::now).unwrap();
        assert!(RECORDER.set(recorder).is_ok());
        install_panic_hook();
        let crash = || {
            let _held = RECORDER.get().unwrap().session.hold();
            panic!("{SECRET}");
        };
        if std::env::var_os("TENNOWORTH_TEST_PANIC_WORKER").is_some() {
            let _ = std::thread::spawn(crash).join();
        } else {
            crash();
        }
    }

    #[test]
    fn a_panic_is_recorded_whatever_is_locked_and_without_its_message() {
        for worker in [false, true] {
            let dir = tempfile::tempdir().unwrap();
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .args(["--exact", "services::diagnostics::tests::panicking_child"])
                .arg("--nocapture")
                .env("TENNOWORTH_TEST_PANIC_DIR", dir.path());
            if worker {
                child.env("TENNOWORTH_TEST_PANIC_WORKER", "1");
            }
            let output = child.output().unwrap();
            let shown = String::from_utf8_lossy(&output.stderr).into_owned();
            assert!(
                shown.contains(SECRET),
                "the default hook still runs: {shown}"
            );
            assert!(dir.path().join("crash.json").exists(), "worker={worker}");
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let file = std::fs::metadata(dir.path().join("crash.json")).unwrap();
                assert_eq!(file.permissions().mode() & 0o777, 0o600);
            }
            for file in std::fs::read_dir(dir.path()).unwrap() {
                let text = std::fs::read_to_string(file.unwrap().path()).unwrap();
                assert!(
                    !text.contains("fake") && !text.contains("someone"),
                    "{text}"
                );
            }

            let recorder = start(&dir);
            assert_eq!(codes(&recorder), ["panic"], "not an abnormal exit too");
            let history = serde_json::to_string(&recorder.history().unwrap()).unwrap();
            let here = "rust/tennoworth-desktop/src/services/diagnostics/mod.rs:";
            assert!(history.contains(here), "{history}");
            assert!(recorder.crash_notice.load(Ordering::Acquire));
            assert!(!dir.path().join("crash.json").exists());
            recorder.session.end();
            let next = start(&dir);
            assert_eq!(codes(&next), ["panic"], "imported once");
            assert!(!next.crash_notice.load(Ordering::Acquire));
        }
    }

    #[test]
    fn only_a_run_that_did_not_end_is_abnormal() {
        let dir = tempfile::tempdir().unwrap();
        let marker = dir.path().join("session.marker");
        let first = start(&dir);
        assert!(marker.exists());
        first.session.end();
        assert!(!marker.exists());
        let second = start(&dir);
        assert!(codes(&second).is_empty());
        // An exit that then fails, such as an installer that does not launch.
        second.session.end();
        second.session.resume(&second.recording);
        assert!(marker.exists());
        drop(second);
        let third = start(&dir);
        assert_eq!(codes(&third), ["abnormal_exit"]);
        assert!(!third.crash_notice.load(Ordering::Acquire), "no prompt");
        third.session.end();
        third.set_enabled(true).unwrap();
        assert!(!marker.exists(), "an ending run is not marked again");
    }

    #[test]
    fn off_and_clear_also_delete_crash_records() {
        let dir = tempfile::tempdir().unwrap();
        let (record, marker) = (
            dir.path().join("crash.json"),
            dir.path().join("session.marker"),
        );
        let recorder = start(&dir);
        recorder.note_panic(None);
        assert!(record.exists());
        recorder.clear().unwrap();
        assert!(!record.exists() && marker.exists());
        // Partials a write cut short would leave, under both names.
        let partials = [
            atomic_file::partial_path(&marker).unwrap(),
            marker.with_extension("tmp"),
        ];
        for partial in &partials {
            std::fs::write(partial, "{}").unwrap();
        }
        recorder.set_enabled(false).unwrap();
        assert!(!marker.exists());
        for partial in &partials {
            assert!(!partial.exists(), "{}", partial.display());
        }
        recorder.session.end();
        recorder.session.resume(&recorder.recording);
        assert!(!marker.exists(), "nothing to mark while off");
        drop(recorder);

        let off = start(&dir);
        off.note_panic(None);
        assert!(!record.exists() && !marker.exists());
        off.set_enabled(true).unwrap();
        assert!(marker.exists());
        off.session.expect_failure();
        off.note_panic(None);
        assert!(!record.exists() && !marker.exists(), "already recorded");
    }

    #[test]
    fn a_damaged_crash_record_is_not_believed() {
        let long = format!("{{\"schema\":1{}}}", " ".repeat(600));
        let newer = r#"{"schema":2,"version":"1.2.3","hour":"2026-12-01T12:00:00Z","location":"dependency"}"#;
        let path = r#"{"schema":1,"version":"1.2.3","hour":"2026-12-01T12:00:00Z","location":"/home/someone/a.rs:1"}"#;
        for bad in ["", "{", "{\"schema\":1}", newer, path, long.as_str()] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::write(dir.path().join("crash.json"), bad).unwrap();
            let recorder = start(&dir);
            assert!(codes(&recorder).is_empty(), "{bad}");
            assert!(!dir.path().join("crash.json").exists(), "{bad}");
        }
    }

    #[test]
    fn each_page_failure_is_recorded_once() {
        take_recorded();
        for _ in 0..3 {
            record_frontend(FrontendFailure::RenderFailed);
            record_frontend(FrontendFailure::UnhandledError);
        }
        assert_eq!(
            take_recorded(),
            [
                Problem::new(ProblemCode::RenderFailed),
                Problem::new(ProblemCode::UnhandledError)
            ]
        );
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
