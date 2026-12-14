//! Automatic scanning: while the game is running, rescan it on a user-chosen
//! cadence instead of waiting for a click.
//!
//! Detection and the memory read stay in game-acquisition (`find_wf_pid` /
//! `scan_session`), so this module adds a schedule, not a second scan path.
//! The timing decision is pure ([`decide`]) and tested; the loop around it is
//! the same thin shell as `services/watches/poll.rs`.
//!
//! Two rules are deliberately NOT user options:
//!
//! * A scan records a new snapshot, and both
//!   `services::trading::protection::validate_snapshot` and `Db::session_allowance`
//!   require the snapshot a listing submits to be the LATEST one. An automatic
//!   scan landing while a listing review or Trade Session batch is being
//!   prepared would fail that submit ("Inventory changed... prepare a new
//!   batch"), so the webview holds scanning while an interactive listing flow
//!   is open.
//! * A failure is expected - the game sits at the login screen for minutes
//!   after launch, and Linux may not have granted ptrace - so a failure never
//!   notifies. It is logged once per distinct message, kept in the status for
//!   Settings, and retried on the schedule.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager};

use crate::contracts::command_error::ErrorCategory;
use crate::persistence::Db;

/// Where the settings ride in the `setting` key/value table.
pub const SETTINGS_KEY: &str = "auto-scan-v1";

/// How often the loop wakes to re-evaluate. Cheap: one process-list refresh,
/// and a scan only when [`decide`] says so.
pub const TICK: Duration = Duration::from_secs(30);

/// How long a freshly detected game run is left alone before the first scan.
/// Warframe spends its first minute in a launcher and loading screens, where a
/// scan walks the whole address space and can only come back empty.
pub const FIRST_SCAN_DELAY: Duration = Duration::from_secs(60);

/// How long a run's prompt attempts wait for the game log to say the
/// inventory loaded, from the run's detection or its last attempt. The
/// session credentials a scan reads are in the game's memory only around one
/// of its own requests, so a walk long after the last one fails (an app
/// started mid-session is the usual case). The limit keeps a log that never
/// says so, such as one from another install, from stopping automatic
/// scanning.
pub const SYNC_WAIT: Duration = Duration::from_secs(10 * 60);

/// Retry spacing inside the bounded prompt window.
pub const PROMPT_RETRY: Duration = Duration::from_secs(90);

/// How many prompt attempts a run gets before it falls back to the user's
/// cadence. Six attempts is about nine minutes of the game being up, which
/// covers "still logging in" without turning a game parked at the login screen
/// into an endless full address-space walk.
pub const PROMPT_ATTEMPTS: u32 = 6;

/// Something the game log reported that changes the inventory. Once a run has
/// scanned with the log followed, only a load and the end of a trading session
/// bring a walk forward ([`decide`]): a walk at other moments finds no
/// credentials, and the one after trades settles the sales. The rest still
/// time a run's prompt attempts once the wait for a load gives up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Nudge {
    /// A trade completed. The delay lets a run of trades with one buyer
    /// finish; a further trade does not push the scan back (see
    /// [`Nudged::after`]), but a trading session holds it until the session
    /// ends.
    Trade,
    /// A mod or arcane was ranked up, or the mod station closed; more
    /// fusions usually follow.
    Fusion,
    /// The player is on the way back to the ship; the game loads for a while
    /// first.
    ReturningToShip,
    /// The game finished loading the inventory, at login or on arriving at a
    /// hub, so a scan now reads it whole.
    InventorySynced,
    /// A trading session with a trade in it ended: the buyer left, or the
    /// trading went quiet. The trades are done, so the scan need not wait.
    TradesDone,
}

impl Nudge {
    pub fn delay(self) -> Duration {
        match self {
            Nudge::Trade | Nudge::Fusion => Duration::from_secs(60),
            Nudge::ReturningToShip => Duration::from_secs(30),
            Nudge::InventorySynced => Duration::from_secs(10),
            Nudge::TradesDone => Duration::from_secs(5),
        }
    }
}

/// The latest nudge: when it was noted and when its scan is due.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Nudged {
    pub noted_at: Instant,
    pub due: Instant,
    /// When the game last loaded the inventory, the request whose credentials
    /// a scan reads. Kept past its nudge's due: the loop wakes only every
    /// [`TICK`], so a later nudge may land before the scan the load asked for.
    pub synced_at: Option<Instant>,
    /// When a trading session with a trade in it last ended, kept the same
    /// way: its walk settles the sales.
    pub trades_done_at: Option<Instant>,
}

impl Nudged {
    pub fn new(nudge: Nudge, at: Instant) -> Self {
        Self {
            noted_at: at,
            due: at + nudge.delay(),
            synced_at: (nudge == Nudge::InventorySynced).then_some(at),
            trades_done_at: (nudge == Nudge::TradesDone).then_some(at),
        }
    }

    /// `self` noted on top of `earlier`. The scan comes at the earlier of the
    /// two dues: an inventory load asks for one in 10 s, and a fusion five
    /// seconds later must not push it to a minute. An earlier nudge already
    /// due is spent and its due counts for nothing, though the load time it
    /// carries is kept. The note is the newer one, so a scan that began in
    /// between does not swallow it.
    pub fn after(self, earlier: Option<Nudged>) -> Self {
        let pending = earlier.filter(|earlier| earlier.due > self.noted_at);
        Self {
            noted_at: self.noted_at,
            due: pending.map_or(self.due, |earlier| earlier.due.min(self.due)),
            synced_at: self
                .synced_at
                .max(earlier.and_then(|earlier| earlier.synced_at)),
            trades_done_at: self
                .trades_done_at
                .max(earlier.and_then(|earlier| earlier.trades_done_at)),
        }
    }
}

/// The least time between a successful scan and one a nudge brings forward. A
/// scan walks gigabytes of the game's memory, so a busy session of trades and
/// fusions must not turn into one walk a minute. A run that has scanned with
/// the game log followed walks on loads instead, and on the end of a trading
/// session after this spacing ([`decide`]).
pub const NUDGE_SPACING: Duration = Duration::from_secs(5 * 60);

/// How long an open trade window holds scanning when the log never says it
/// closed.
pub const TRADE_WINDOW_LIMIT: Duration = Duration::from_secs(10 * 60);

/// How long a trading session outlives the trade window or trading post
/// closing when no one leaves the squad. A buyer trading again reopens the
/// window well within it; a clanmate in the dojo never joins a squad.
pub const SESSION_QUIET: Duration = Duration::from_secs(2 * 60);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TradeActivity {
    /// The trading post or the trade window opened.
    Opened,
    /// The trading post or the trade window closed.
    Closed,
    /// A trade completed.
    Traded,
    /// Someone left the squad: in a trading session, the buyer.
    PartnerLeft,
    /// A trade the player confirmed was not seen completing. Usually the
    /// other player cancelled, but a mangled success line looks the same, so
    /// it counts as a trade: the scan after the session tells which.
    Lost,
}

/// One visit's trading, from the trading post or trade window opening until
/// the buyer leaves or trading goes quiet. No scan starts during it, so a
/// memory walk never runs mid-trade or between two trades with one buyer.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TradeSession {
    /// When the latest activity was, while a session is on.
    last: Option<Instant>,
    /// A window or the post is open.
    open: bool,
    /// A trade completed in this session.
    traded: bool,
}

impl TradeSession {
    /// Take in `activity` at `now`. Returns whether a trade happened when it
    /// ends the session, `None` otherwise.
    pub fn record(&mut self, activity: TradeActivity, now: Instant) -> Option<bool> {
        let ended = self.expire(now);
        match activity {
            TradeActivity::Opened => {
                self.last = Some(now);
                self.open = true;
            }
            TradeActivity::Closed | TradeActivity::Traded if self.last.is_some() => {
                self.last = Some(now);
                self.open &= activity == TradeActivity::Traded;
                self.traded |= activity == TradeActivity::Traded;
            }
            TradeActivity::PartnerLeft if self.last.is_some() && !self.open => {
                return Some(self.end());
            }
            // It does not extend the session: it is reported once the close
            // grace has passed, which says nothing about the buyer still
            // being there.
            TradeActivity::Lost if self.last.is_some() => self.traded = true,
            // The session already ended, often on the buyer leaving before the
            // grace ran out: it is a session with a trade that just ended.
            TradeActivity::Lost => return Some(true),
            _ => {}
        }
        ended
    }

    /// Whether a session is on at `now`, ending it when it has gone quiet;
    /// the second value is [`Self::record`]'s.
    pub fn active(&mut self, now: Instant) -> (bool, Option<bool>) {
        let ended = self.expire(now);
        (self.last.is_some(), ended)
    }

    fn expire(&mut self, now: Instant) -> Option<bool> {
        let last = self.last?;
        let limit = if self.open {
            TRADE_WINDOW_LIMIT
        } else {
            SESSION_QUIET
        };
        (now.saturating_duration_since(last) >= limit).then(|| self.end())
    }

    fn end(&mut self) -> bool {
        std::mem::take(self).traded
    }
}

/// The cadences the setting offers. A memory scan is a multi-gigabyte walk plus
/// one DE request, so the choices stay coarse on purpose.
pub const CADENCE_CHOICES: [u32; 3] = [15, 30, 60];

/// Cadence for a settings blob that names none.
pub const DEFAULT_CADENCE_MINUTES: u32 = 30;

/// The user's automatic-scan preferences, one JSON blob in the settings table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AutoScanSettings {
    pub enabled: bool,
    /// Minutes between attempts while the game is running.
    pub cadence_minutes: u32,
    /// Whether a background scan that finishes while the app is open replaces
    /// the inventory on screen. Off means the app offers it instead.
    pub adopt_automatically: bool,
}

impl Default for AutoScanSettings {
    /// Off. An automatic feature that reads the game's memory must be opted
    /// into, and this is also what a corrupt or absent stored value falls back
    /// to.
    fn default() -> Self {
        Self {
            enabled: false,
            cadence_minutes: DEFAULT_CADENCE_MINUTES,
            adopt_automatically: true,
        }
    }
}

impl AutoScanSettings {
    /// Snap the cadence onto an offered choice.
    ///
    /// Applied on read as well as on write: a row an older build stored (when
    /// the generic `set_setting` could still reach it) may hold a value this
    /// module never validated.
    pub fn sanitized(self) -> Self {
        let cadence_minutes = CADENCE_CHOICES
            .iter()
            .copied()
            .min_by_key(|choice| choice.abs_diff(self.cadence_minutes))
            .unwrap_or(DEFAULT_CADENCE_MINUTES);
        Self {
            cadence_minutes,
            ..self
        }
    }
}

/// The fixed category and optional HTTP status of an automatic scan failure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct FailureDetail {
    pub category: ErrorCategory,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub http_status: Option<u16>,
}

/// What the Settings panel shows about the loop. No inventory bytes and no
/// credentials: `last_error` is the same redacted message a manual scan
/// surfaces, and `last_failure` its fixed diagnostic category/status.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct AutoScanStatus {
    pub enabled: bool,
    pub cadence_minutes: u32,
    pub adopt_automatically: bool,
    /// An interactive listing flow is open, so scanning is suspended.
    pub held: bool,
    pub game_running: bool,
    /// Unix seconds of the last successful automatic scan.
    pub last_scan_at: Option<i64>,
    /// The last failure, redacted; cleared by a success or a settings change.
    pub last_error: Option<String>,
    /// The fixed category and HTTP status of `last_error`, when one was recorded.
    pub last_failure: Option<FailureDetail>,
    /// Unix seconds of the next scheduled attempt, when one is scheduled.
    pub next_check_at: Option<i64>,
    /// The next attempt waits for the game to load the inventory.
    pub awaiting_load: bool,
}

impl AutoScanStatus {
    fn from_settings(settings: AutoScanSettings) -> Self {
        Self {
            enabled: settings.enabled,
            cadence_minutes: settings.cadence_minutes,
            adopt_automatically: settings.adopt_automatically,
            held: false,
            game_running: false,
            last_scan_at: None,
            last_error: None,
            last_failure: None,
            next_check_at: None,
            awaiting_load: false,
        }
    }

    fn mirror_settings(&mut self, settings: AutoScanSettings) {
        self.enabled = settings.enabled;
        self.cadence_minutes = settings.cadence_minutes;
        self.adopt_automatically = settings.adopt_automatically;
    }
}

pub struct AutoScanState {
    settings: Mutex<AutoScanSettings>,
    status: Mutex<AutoScanStatus>,
    held: AtomicBool,
    nudge: Mutex<Option<Nudged>>,
    trade_session: Mutex<TradeSession>,
}

impl AutoScanState {
    pub fn new(settings: AutoScanSettings) -> Self {
        let settings = settings.sanitized();
        Self {
            status: Mutex::new(AutoScanStatus::from_settings(settings)),
            settings: Mutex::new(settings),
            held: AtomicBool::new(false),
            nudge: Mutex::new(None),
            trade_session: Mutex::new(TradeSession::default()),
        }
    }

    pub fn from_db(db: &Db) -> Self {
        Self::new(load_settings(db))
    }

    pub fn settings(&self) -> AutoScanSettings {
        *crate::poison::guard(&self.settings)
    }

    pub fn set_settings(&self, settings: AutoScanSettings) {
        let settings = settings.sanitized();
        *crate::poison::guard(&self.settings) = settings;
        let mut status = crate::poison::guard(&self.status);
        status.mirror_settings(settings);
        // The old failure belonged to the old configuration.
        status.last_error = None;
        status.last_failure = None;
    }

    pub fn status(&self) -> AutoScanStatus {
        crate::poison::guard(&self.status).clone()
    }

    pub fn update_status(&self, update: impl FnOnce(&mut AutoScanStatus)) {
        update(&mut crate::poison::guard(&self.status));
    }

    pub fn held(&self) -> bool {
        self.held.load(Ordering::SeqCst)
    }

    /// The inventory the last scan read is out of date; the latest nudge
    /// sets when the next scan is due.
    pub fn note(&self, nudge: Nudge) {
        let now = Instant::now();
        self.nudge_at(Nudged::new(nudge, now));
        if nudge == Nudge::Trade {
            self.trade_activity_at(TradeActivity::Traded, now);
        }
    }

    fn nudge_at(&self, nudged: Nudged) {
        let mut current = crate::poison::guard(&self.nudge);
        *current = Some(nudged.after(*current));
    }

    pub fn nudge(&self) -> Option<Nudged> {
        *crate::poison::guard(&self.nudge)
    }

    pub fn trade_activity(&self, activity: TradeActivity) {
        self.trade_activity_at(activity, Instant::now());
    }

    fn trade_activity_at(&self, activity: TradeActivity, now: Instant) {
        let ended = crate::poison::guard(&self.trade_session).record(activity, now);
        self.session_ended(ended, now);
    }

    /// A trade the player confirmed was not seen completing
    /// ([`TradeActivity::Lost`]). Returns whether automatic scanning is on,
    /// so the scan that ends the session settles it without asking the
    /// player.
    pub fn trade_lost(&self) -> bool {
        self.trade_activity(TradeActivity::Lost);
        self.settings().enabled
    }

    pub fn trading(&self, now: Instant) -> bool {
        let (on, ended) = crate::poison::guard(&self.trade_session).active(now);
        self.session_ended(ended, now);
        on
    }

    /// A session with a trade in it ended: scan once, now, rather than when
    /// its first trade's nudge was due.
    fn session_ended(&self, ended: Option<bool>, now: Instant) {
        if ended == Some(true) {
            self.nudge_at(Nudged::new(Nudge::TradesDone, now));
        }
    }

    /// The game closed: what its log said no longer applies.
    pub fn forget_game(&self) {
        *crate::poison::guard(&self.nudge) = None;
        *crate::poison::guard(&self.trade_session) = TradeSession::default();
    }

    pub fn set_held(&self, held: bool) {
        self.held.store(held, Ordering::SeqCst);
        self.update_status(|status| status.held = held);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Run {
    pub pid: u32,
    pub detected_at: Instant,
    pub attempts: u32,
    pub succeeded: bool,
}

#[derive(Debug, Clone, Copy)]
pub struct Tick {
    pub enabled: bool,
    /// An interactive listing flow is open, or the player is trading.
    pub held: bool,
    pub cadence: Duration,
    pub pid: Option<u32>,
    pub run: Option<Run>,
    /// When the last attempt began. Shared across runs on purpose: a game that
    /// restarts immediately after a scan must not buy an instant second walk.
    pub last_attempt_at: Option<Instant>,
    /// The latest nudge from the game log. One noted after the last attempt
    /// brings the next scan forward.
    pub nudge: Option<Nudged>,
    /// The game log is followed, so an inventory load would be heard.
    pub log_followed: bool,
    pub now: Instant,
}

/// What this tick should do.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Decision {
    Off,
    Held,
    NoGame,
    Wait(Instant),
    /// Nothing to do until the game loads the inventory, or this instant.
    AwaitLoad(Instant),
    Scan,
}

/// Decide one tick. Pure: no clock, no process lookup, no I/O.
pub fn decide(tick: &Tick) -> Decision {
    if !tick.enabled {
        return Decision::Off;
    }
    if tick.held {
        return Decision::Held;
    }
    let Some(pid) = tick.pid else {
        return Decision::NoGame;
    };
    // A run the loop is not tracking yet - a first sighting, or a pid that
    // changed. It gets the settling delay before anything reads its memory.
    let Some(run) = tick.run.filter(|tracked| tracked.pid == pid) else {
        return wait_or_scan(tick.now + FIRST_SCAN_DELAY, tick.now);
    };
    // Bounded prompt window. Right after a launch the game is still logging in,
    // so the first attempts usually walk the whole address space and find no
    // credentials. Retrying on a short interval is what makes the first useful
    // scan arrive minutes after launch rather than one cadence later; the
    // attempt cap is what stops a game left sitting at the login screen from
    // being walked forever.
    if !run.succeeded && run.attempts < PROMPT_ATTEMPTS {
        // While the log can say when the inventory loads, a prompt attempt
        // waits for a load since the last one: a walk before it finds no
        // credentials, and a failed attempt says the scan judged may be out
        // of date.
        if tick.log_followed {
            let since = tick
                .last_attempt_at
                .map_or(run.detected_at, |last| last.max(run.detected_at));
            let limit = since + SYNC_WAIT;
            if tick.now < limit {
                return match loaded_since(tick, Some(since)) {
                    Some(at) => wait_or_scan(at + Nudge::InventorySynced.delay(), tick.now),
                    None => Decision::AwaitLoad(limit),
                };
            }
        }
        // The later of the run's settling delay and the retry spacing: the last
        // attempt may belong to a previous run, and must not let a relaunched
        // game be walked the moment it is seen.
        let settled = run.detected_at + FIRST_SCAN_DELAY;
        let due = match tick.last_attempt_at {
            Some(at) => settled.max(at + PROMPT_RETRY),
            None => settled,
        };
        return wait_or_scan(after_nudge(tick, run, due), tick.now);
    }
    match tick.last_attempt_at {
        // A walk away from a load finds no credentials, so while the log can
        // say when one comes, the cadence is only the latest a walk waits.
        // A run whose prompt attempts all failed waits the same way. The end
        // of a trading session still walks, as its sales wait for that scan.
        Some(at) if tick.log_followed => {
            let limit = at + tick.cadence;
            let loaded =
                loaded_since(tick, Some(at)).map(|loaded| loaded + Nudge::InventorySynced.delay());
            let settles = tick
                .nudge
                .and_then(|nudge| nudge.trades_done_at)
                .filter(|ended| *ended > at)
                .map(|ended| {
                    let due = ended + Nudge::TradesDone.delay();
                    if run.succeeded {
                        due.max(at + NUDGE_SPACING)
                    } else {
                        due
                    }
                });
            match loaded.into_iter().chain(settles).min() {
                Some(due) => wait_or_scan(due.min(limit), tick.now),
                None if tick.now >= limit => Decision::Scan,
                None => Decision::AwaitLoad(limit),
            }
        }
        Some(at) => wait_or_scan(after_nudge(tick, run, at + tick.cadence), tick.now),
        None => Decision::Scan,
    }
}

/// `due`, or earlier when the log nudged since the last attempt. Reached by a
/// run's prompt attempts once their wait for a load gave up, and by every
/// walk when no log is followed. A nudge comes from a logged-in game, so it
/// skips the settling delay a fresh launch otherwise waits out. After a
/// successful scan it waits [`NUDGE_SPACING`], and a nudge older than the
/// last attempt changes nothing, so one nudge never buys more than one extra
/// scan.
fn after_nudge(tick: &Tick, run: Run, due: Instant) -> Instant {
    let Some(nudge) = tick.nudge else {
        return due;
    };
    let Some(last) = tick.last_attempt_at else {
        return due.min(nudge.due);
    };
    if last >= nudge.noted_at {
        return due;
    }
    let earliest = if run.succeeded {
        nudge.due.max(last + NUDGE_SPACING)
    } else {
        nudge.due
    };
    due.min(earliest)
}

/// When the game loaded the inventory after `last`.
fn loaded_since(tick: &Tick, last: Option<Instant>) -> Option<Instant> {
    tick.nudge
        .and_then(|nudge| nudge.synced_at)
        .filter(|at| last.is_none_or(|last| *at > last))
}

/// A check, without a walk, that the game's memory can be opened.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AccessChecked {
    pub pid: u32,
    pub at: Instant,
    pub refused: bool,
}

/// Whether to check access now. A run waiting for the inventory to load
/// would otherwise show a refused grant only at the load, minutes later: it
/// is checked once the game settles, as a walk was before, and a refusal
/// again at the prompt retry spacing.
pub fn access_check_due(
    decision: Decision,
    run: Option<Run>,
    checked: Option<AccessChecked>,
    now: Instant,
) -> bool {
    let Some(run) = run.filter(|_| matches!(decision, Decision::AwaitLoad(_))) else {
        return false;
    };
    if now < run.detected_at + FIRST_SCAN_DELAY {
        return false;
    }
    match checked.filter(|checked| checked.pid == run.pid) {
        None => true,
        Some(checked) => checked.refused && now >= checked.at + PROMPT_RETRY,
    }
}

fn wait_or_scan(due: Instant, now: Instant) -> Decision {
    if now >= due {
        Decision::Scan
    } else {
        Decision::Wait(due)
    }
}

/// Read the stored settings, falling back to the default (off) for an absent,
/// corrupt, or hand-written value.
pub fn load_settings(db: &Db) -> AutoScanSettings {
    db.get_setting(SETTINGS_KEY)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<AutoScanSettings>(&raw).ok())
        .unwrap_or_default()
        .sanitized()
}

/// Persist the settings and return what was actually stored.
pub fn save_settings(db: &Db, settings: AutoScanSettings) -> Result<AutoScanSettings, String> {
    let settings = settings.sanitized();
    let raw = serde_json::to_string(&settings).map_err(|e| e.to_string())?;
    db.set_setting(SETTINGS_KEY, &raw)
        .map_err(|e| e.to_string())?;
    Ok(settings)
}

/// Start the background loop. Detached thread: sleep, evaluate, maybe scan.
/// Nothing here can take the app down - every failure is logged and the loop
/// simply re-evaluates on the next tick.
///
/// `on_scanned` runs after each recorded scan, as it does after the manual and
/// tray scans: the shell passes its tray and notification refresh, which this
/// layer cannot import.
pub fn start(app: AppHandle, on_scanned: fn(&AppHandle)) {
    std::thread::Builder::new()
        .name("auto-scan".into())
        .spawn(move || run_loop(app, on_scanned))
        .map(|_| ())
        .unwrap_or_else(|e| tracing::error!("automatic scan thread failed to start: {e}"));
}

#[allow(
    clippy::too_many_arguments,
    reason = "one argument per Tick field the loop reads from its own state"
)]
/// Assemble one tick's inputs. A function rather than a closure so the loop can
/// keep mutating its bookkeeping after an attempt.
fn tick_at(
    settings: AutoScanSettings,
    held: bool,
    pid: Option<u32>,
    run: Option<Run>,
    last_attempt_at: Option<Instant>,
    nudge: Option<Nudged>,
    log_followed: bool,
    now: Instant,
) -> Tick {
    Tick {
        enabled: settings.enabled,
        held,
        cadence: Duration::from_secs(u64::from(settings.cadence_minutes) * 60),
        pid,
        run,
        last_attempt_at,
        nudge,
        log_followed,
        now,
    }
}

/// Whether the game log is found. A log in an unreadable stretch still
/// counts: [`SYNC_WAIT`] bounds what waiting on it costs.
fn log_followed(app: &AppHandle) -> bool {
    app.try_state::<crate::services::game_log::state::EeLogState>()
        .is_some_and(|log| log.path().is_some())
}

fn run_loop(app: AppHandle, on_scanned: fn(&AppHandle)) {
    let mut run: Option<Run> = None;
    let mut last_attempt_at: Option<Instant> = None;
    // The last failure already written to stderr. A scan that keeps failing the
    // same way - no ptrace, or a game parked at the login screen - must not fill
    // the log at one line per tick.
    let mut logged_error: Option<String> = None;
    let mut access: Option<AccessChecked> = None;
    let mut refusal: Option<String> = None;

    loop {
        std::thread::sleep(TICK);
        let Some(state) = app.try_state::<AutoScanState>() else {
            return;
        };
        let settings = state.settings();
        let pid = game_acquisition::scan::find_wf_pid();
        let now = Instant::now();
        if pid.is_none() {
            state.forget_game();
        }
        if let Some(pid) = pid {
            if run.is_none_or(|tracked| tracked.pid != pid) {
                run = Some(Run {
                    pid,
                    detected_at: now,
                    attempts: 0,
                    succeeded: false,
                });
            }
        }

        let decision = decide(&tick_at(
            settings,
            state.held() || state.trading(now),
            pid,
            run,
            last_attempt_at,
            state.nudge(),
            log_followed(&app),
            now,
        ));
        let mut due = match decision {
            Decision::Wait(at) => Some(at),
            _ => None,
        };
        let mut awaiting_load = matches!(decision, Decision::AwaitLoad(_));
        if let Some(tracked) = run.filter(|_| access_check_due(decision, run, access, now)) {
            let refused = crate::services::inventory::acquisition::access_refused(tracked.pid);
            let was_refused =
                access.is_some_and(|checked| checked.pid == tracked.pid && checked.refused);
            if refused.is_none() && was_refused {
                // The player fixed the grant: say so now rather than at the
                // next load's walk.
                crate::services::inventory::acquisition::access_restored();
                let fixed = refusal.take();
                state.update_status(|status| {
                    if status.last_error == fixed {
                        status.last_error = None;
                        status.last_failure = None;
                    }
                });
                logged_error = None;
            }
            access = Some(AccessChecked {
                pid: tracked.pid,
                at: now,
                refused: refused.is_some(),
            });
            if let Some(error) = refused {
                if logged_error.as_deref() != Some(error.as_str()) {
                    eprintln!("tennoworth: automatic scan cannot read the game: {error}");
                    logged_error = Some(error.clone());
                }
                refusal = Some(error.clone());
                state.update_status(|status| {
                    status.last_error = Some(error);
                    status.last_failure = Some(FailureDetail {
                        category: ErrorCategory::PermissionDenied,
                        http_status: None,
                    });
                });
            }
        }
        if decision == Decision::Scan {
            if crate::services::inventory::acquisition::scan_in_progress() {
                // A scan the user asked for owns the scanner. Skip without
                // spending an attempt, so a race does not consume the cadence.
                due = Some(now + TICK);
            } else {
                let previous_attempt_at = last_attempt_at;
                if let Some(tracked) = run.as_mut() {
                    tracked.attempts += 1;
                }
                last_attempt_at = Some(now);
                match crate::services::inventory::acquisition::scan_and_record_unless(&app, || {
                    state.held()
                }) {
                    Ok(None) => {
                        // A listing flow opened during the walk. Not an attempt:
                        // the next tick sees the hold and waits it out.
                        if let Some(tracked) = run.as_mut() {
                            tracked.attempts = tracked.attempts.saturating_sub(1);
                        }
                        last_attempt_at = previous_attempt_at;
                    }
                    Ok(Some(payload)) => {
                        if let Some(tracked) = run.as_mut() {
                            tracked.succeeded = true;
                        }
                        logged_error = None;
                        tracing::info!(
                            "automatic scan recorded snapshot {:?}",
                            payload.snapshot_id
                        );
                        state.update_status(|status| {
                            status.last_scan_at = Some(crate::services::unix_now());
                            status.last_error = None;
                            status.last_failure = None;
                        });
                        crate::services::inventory::acquisition::publish_scan(&app, &payload);
                        on_scanned(&app);
                    }
                    Err(error) => {
                        if logged_error.as_deref() != Some(error.message.as_str()) {
                            tracing::warn!("automatic scan failed: {error}");
                            logged_error = Some(error.message.clone());
                        }
                        // A settings change during the walk cleared the old
                        // configuration's error; this one belongs to it too.
                        if state.settings() == settings {
                            let detail = FailureDetail {
                                category: error.category,
                                http_status: error.http_status,
                            };
                            state.update_status(|status| {
                                status.last_error = Some(error.message);
                                status.last_failure = Some(detail);
                            });
                        }
                    }
                }
                let next = decide(&tick_at(
                    settings,
                    state.held() || state.trading(Instant::now()),
                    pid,
                    run,
                    last_attempt_at,
                    state.nudge(),
                    log_followed(&app),
                    Instant::now(),
                ));
                due = match next {
                    Decision::Wait(at) => Some(at),
                    _ => None,
                };
                awaiting_load = matches!(next, Decision::AwaitLoad(_));
            }
        }

        let after = Instant::now();
        // The current settings, not this tick's copy: a save during the scan
        // must not be written back over.
        let current = state.settings();
        state.update_status(|status| {
            status.mirror_settings(current);
            status.game_running = pid.is_some();
            status.awaiting_load = awaiting_load;
            status.next_check_at = due.map(|at| {
                crate::services::unix_now() + at.saturating_duration_since(after).as_secs() as i64
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: Duration = Duration::from_secs(60 * 60);

    /// `Instant - Duration`. The workspace denies unchecked time subtraction
    /// everywhere, tests included.
    fn ago(base: Instant, offset: Duration) -> Instant {
        base.checked_sub(offset)
            .expect("the test base instant is far enough from zero")
    }

    fn run(pid: u32, detected_at: Instant, attempts: u32, succeeded: bool) -> Run {
        Run {
            pid,
            detected_at,
            attempts,
            succeeded,
        }
    }

    fn tick(now: Instant, pid: Option<u32>, run: Option<Run>, last: Option<Instant>) -> Tick {
        Tick {
            enabled: true,
            held: false,
            cadence: HOUR,
            pid,
            run,
            last_attempt_at: last,
            nudge: None,
            log_followed: false,
            now,
        }
    }

    #[test]
    fn a_trade_brings_the_next_scan_forward() {
        let now = Instant::now();
        let last = ago(now, Duration::from_secs(600));
        let running = run(7, ago(now, HOUR), 1, true);
        let mut t = tick(now, Some(7), Some(running), Some(last));
        // Traded just now: scan a minute from now, not an hour after the last.
        t.nudge = Some(Nudged::new(Nudge::Trade, now));
        assert_eq!(decide(&t), Decision::Wait(now + Nudge::Trade.delay()));
        // Another trade pushes it back; the delay passing makes it due.
        let later = now + Duration::from_secs(30);
        t.nudge = Some(Nudged::new(Nudge::Trade, later));
        assert_eq!(decide(&t), Decision::Wait(later + Nudge::Trade.delay()));
        t.now = later + Nudge::Trade.delay();
        assert_eq!(decide(&t), Decision::Scan);
        // Once a scan has run since the trade, the cadence is back in charge.
        t.last_attempt_at = Some(t.now);
        assert_eq!(decide(&t), Decision::Wait(t.now + HOUR));
    }

    #[test]
    fn a_trade_never_overrides_the_switch_a_hold_or_a_settling_game() {
        let now = Instant::now();
        let running = run(7, ago(now, HOUR), 1, true);
        let mut t = tick(now, Some(7), Some(running), Some(ago(now, HOUR / 2)));
        t.nudge = Some(Nudged::new(Nudge::Trade, ago(now, HOUR / 4)));
        t.enabled = false;
        assert_eq!(decide(&t), Decision::Off);
        t.enabled = true;
        t.held = true;
        assert_eq!(decide(&t), Decision::Held);
        t.held = false;
        assert_eq!(decide(&t), Decision::Scan);
    }

    #[test]
    fn a_loaded_inventory_is_scanned_before_the_settling_delay() {
        // The game logged its inventory in 14 seconds; waiting out the minute
        // a fresh launch gets would only delay the first useful scan.
        let now = Instant::now();
        let fresh = run(7, ago(now, Duration::from_secs(5)), 0, false);
        let mut t = tick(now, Some(7), Some(fresh), None);
        assert_eq!(
            decide(&t),
            Decision::Wait(fresh.detected_at + FIRST_SCAN_DELAY)
        );
        t.nudge = Some(Nudged::new(Nudge::InventorySynced, now));
        assert_eq!(
            decide(&t),
            Decision::Wait(now + Nudge::InventorySynced.delay())
        );
        // A failed attempt at the login screen does not delay it either.
        let failed = run(7, ago(now, Duration::from_secs(200)), 1, false);
        let mut t = tick(
            now,
            Some(7),
            Some(failed),
            Some(ago(now, Duration::from_secs(20))),
        );
        t.nudge = Some(Nudged::new(Nudge::InventorySynced, now));
        assert_eq!(
            decide(&t),
            Decision::Wait(now + Nudge::InventorySynced.delay())
        );
    }

    #[test]
    fn nudged_scans_stay_spaced_after_a_successful_one() {
        let now = Instant::now();
        let last = ago(now, Duration::from_secs(60));
        let running = run(7, ago(now, HOUR), 2, true);
        let mut t = tick(now, Some(7), Some(running), Some(last));
        t.nudge = Some(Nudged::new(Nudge::Fusion, now));
        assert_eq!(decide(&t), Decision::Wait(last + NUDGE_SPACING));
    }

    // Scenario: the app starts with the game already logged in at a relay.
    // Its first walks found no credentials, the scan judged looked out of
    // date, and the inventory first loaded again when the player went back
    // to the ship.
    #[test]
    fn the_first_scan_waits_for_the_inventory_to_load_while_the_log_is_followed() {
        let now = Instant::now();
        let fresh = run(7, ago(now, Duration::from_secs(120)), 0, false);
        let mut t = tick(now, Some(7), Some(fresh), None);
        assert_eq!(decide(&t), Decision::Scan, "without the log, it settles");
        t.log_followed = true;
        let limit = fresh.detected_at + SYNC_WAIT;
        assert_eq!(decide(&t), Decision::AwaitLoad(limit));
        t.nudge = Some(Nudged::new(
            Nudge::Fusion,
            ago(now, Duration::from_secs(90)),
        ));
        assert_eq!(
            decide(&t),
            Decision::AwaitLoad(limit),
            "only a load opens it"
        );
        t.nudge = Some(Nudged::new(Nudge::InventorySynced, now));
        assert_eq!(
            decide(&t),
            Decision::Wait(now + Nudge::InventorySynced.delay())
        );
        t.now = now + Nudge::InventorySynced.delay();
        assert_eq!(decide(&t), Decision::Scan);
        // A log that never says so stops nothing for long.
        let mut t = tick(limit, Some(7), Some(fresh), None);
        t.log_followed = true;
        assert_eq!(decide(&t), Decision::Scan);
    }

    // Scenario: the app starts mid-mission. A walk then finds no
    // credentials, so the retries wait for the mission to end and the
    // inventory to load rather than walk every 90 s in combat.
    #[test]
    fn a_failed_prompt_attempt_waits_for_the_next_load() {
        let now = Instant::now();
        let last = ago(now, Duration::from_secs(100));
        let failing = run(7, ago(now, Duration::from_secs(700)), 1, false);
        let mut t = tick(now, Some(7), Some(failing), Some(last));
        assert_eq!(decide(&t), Decision::Scan, "without the log, it retries");
        t.log_followed = true;
        assert_eq!(decide(&t), Decision::AwaitLoad(last + SYNC_WAIT));
        // A load the last attempt already followed opens nothing.
        t.nudge = Some(Nudged::new(
            Nudge::InventorySynced,
            ago(now, Duration::from_secs(400)),
        ));
        assert_eq!(decide(&t), Decision::AwaitLoad(last + SYNC_WAIT));
        t.nudge = Some(Nudged::new(Nudge::InventorySynced, now));
        assert_eq!(
            decide(&t),
            Decision::Wait(now + Nudge::InventorySynced.delay())
        );
        // A relaunched game is not opened by the old run's load, even one
        // after the last attempt.
        let relaunched = run(9, now, 0, false);
        let mut t = tick(now, Some(9), Some(relaunched), Some(last));
        t.log_followed = true;
        t.nudge = Some(Nudged::new(
            Nudge::InventorySynced,
            ago(now, Duration::from_secs(50)),
        ));
        assert_eq!(decide(&t), Decision::AwaitLoad(now + SYNC_WAIT));
    }

    // Scenario: an update replaced the binary and wiped its ptrace grant;
    // the player starts the app in the ship. The scan waits for a load, but
    // the refusal shows once the game settles, as a failed walk showed it.
    #[test]
    fn access_is_checked_while_waiting_for_a_load() {
        let now = Instant::now();
        let detected = ago(now, FIRST_SCAN_DELAY);
        let waiting = run(7, detected, 0, false);
        let awaiting = Decision::AwaitLoad(detected + SYNC_WAIT);
        assert!(access_check_due(awaiting, Some(waiting), None, now));
        assert!(
            !access_check_due(
                awaiting,
                Some(waiting),
                None,
                ago(now, Duration::from_secs(1))
            ),
            "not before the game settles"
        );
        assert!(!access_check_due(
            Decision::Wait(now),
            Some(waiting),
            None,
            now
        ));
        assert!(
            !access_check_due(Decision::Scan, Some(waiting), None, now),
            "the walk checks"
        );
        let checked = |refused, at| AccessChecked {
            pid: 7,
            at,
            refused,
        };
        assert!(!access_check_due(
            awaiting,
            Some(waiting),
            Some(checked(false, now)),
            now + HOUR
        ));
        assert!(!access_check_due(
            awaiting,
            Some(waiting),
            Some(checked(true, now)),
            ago(now + PROMPT_RETRY, Duration::from_secs(1))
        ));
        assert!(access_check_due(
            awaiting,
            Some(waiting),
            Some(checked(true, now)),
            now + PROMPT_RETRY
        ));
        let relaunched = run(9, detected, 0, false);
        assert!(access_check_due(
            awaiting,
            Some(relaunched),
            Some(checked(false, now)),
            now
        ));
    }

    // Scenario: a 15-minute cadence through a long mission. A walk mid-mission
    // finds no credentials, so the scan after a good one waits for the
    // mission to end, a trade or a fusion included, unless the cadence runs out.
    #[test]
    fn after_a_scan_every_walk_waits_for_a_load_up_to_the_cadence() {
        let now = Instant::now();
        let last = ago(now, Duration::from_secs(600));
        let running = run(7, ago(now, HOUR), 1, true);
        let mut t = tick(now, Some(7), Some(running), Some(last));
        t.log_followed = true;
        assert_eq!(decide(&t), Decision::AwaitLoad(last + HOUR));
        t.nudge = Some(Nudged::new(Nudge::Trade, ago(now, HOUR / 6)));
        assert_eq!(
            decide(&t),
            Decision::AwaitLoad(last + HOUR),
            "a trade alone walks nothing"
        );
        t.nudge = Some(Nudged::new(Nudge::InventorySynced, now).after(t.nudge));
        assert_eq!(
            decide(&t),
            Decision::Wait(now + Nudge::InventorySynced.delay())
        );
        // No load by the cadence: the walk runs at the limit.
        let mut t = tick(last + HOUR, Some(7), Some(running), Some(last));
        t.log_followed = true;
        assert_eq!(decide(&t), Decision::Scan);
        // A load the last walk already followed counts for nothing.
        t.now = now;
        t.nudge = Some(Nudged::new(
            Nudge::InventorySynced,
            ago(now, Duration::from_secs(700)),
        ));
        assert_eq!(decide(&t), Decision::AwaitLoad(last + HOUR));
        // A load due past the cadence comes no later than the cadence.
        let mut t = tick(
            now,
            Some(7),
            Some(running),
            Some(ago(now, HOUR) + Duration::from_secs(5)),
        );
        t.log_followed = true;
        t.nudge = Some(Nudged::new(Nudge::InventorySynced, now));
        assert_eq!(
            decide(&t),
            Decision::Wait(ago(now, HOUR) + Duration::from_secs(5) + HOUR)
        );
    }

    // Scenario: the player sells in the dojo, where no inventory loads, and
    // the buyer leaves. The scan that settles the sales still comes.
    #[test]
    fn the_end_of_a_trading_session_walks_without_a_load() {
        let now = Instant::now();
        let last = ago(now, HOUR / 2);
        let running = run(7, ago(now, HOUR), 1, true);
        let mut t = tick(now, Some(7), Some(running), Some(last));
        t.log_followed = true;
        t.nudge = Some(Nudged::new(Nudge::Trade, ago(now, Duration::from_secs(60))));
        assert_eq!(decide(&t), Decision::AwaitLoad(last + HOUR));
        t.nudge = Some(Nudged::new(Nudge::TradesDone, now).after(t.nudge));
        assert_eq!(decide(&t), Decision::Wait(now + Nudge::TradesDone.delay()));
        // A fusion after it does not take it back.
        let fused = now + Duration::from_secs(20);
        t.nudge = Some(Nudged::new(Nudge::Fusion, fused).after(t.nudge));
        t.now = fused;
        assert_eq!(decide(&t), Decision::Scan);
        // Still spaced from a scan just before, as before.
        let just = ago(now, Duration::from_secs(60));
        let mut t = tick(now, Some(7), Some(running), Some(just));
        t.log_followed = true;
        t.nudge = Some(Nudged::new(Nudge::TradesDone, now));
        assert_eq!(decide(&t), Decision::Wait(just + NUDGE_SPACING));
    }

    // Scenario: a scan on the return to the ship, a relay visit, and the
    // inventory loading on the next return 3.5 minutes after that scan. Held
    // back to the spacing, the walk came 85 s after the load and found no
    // credentials.
    #[test]
    fn an_inventory_load_is_scanned_before_the_cadence_and_the_spacing() {
        let now = Instant::now();
        let last = ago(now, Duration::from_secs(217));
        let running = run(7, ago(now, HOUR), 2, true);
        let mut t = tick(now, Some(7), Some(running), Some(last));
        t.log_followed = true;
        t.nudge = Some(Nudged::new(
            Nudge::ReturningToShip,
            ago(now, Duration::from_secs(5)),
        ));
        assert_eq!(decide(&t), Decision::AwaitLoad(last + HOUR));
        t.nudge = Some(Nudged::new(Nudge::InventorySynced, now).after(t.nudge));
        assert_eq!(
            decide(&t),
            Decision::Wait(now + Nudge::InventorySynced.delay())
        );
        // A nudge after the load's own due, before the tick that scans,
        // keeps it.
        let late = now + Duration::from_secs(15);
        t.nudge = Some(Nudged::new(Nudge::Fusion, late).after(t.nudge));
        t.now = late;
        assert_eq!(decide(&t), Decision::Scan);
        t.now = now;
        t.nudge = Some(Nudged::new(Nudge::InventorySynced, now));
        // A fusion right after the load keeps it.
        t.nudge = Some(Nudged::new(Nudge::Fusion, now + Duration::from_secs(5)).after(t.nudge));
        assert_eq!(
            decide(&t),
            Decision::Wait(now + Nudge::InventorySynced.delay())
        );
    }

    #[test]
    fn a_later_nudge_never_delays_an_earlier_one() {
        let t0 = Instant::now();
        let at = |secs| t0 + Duration::from_secs(secs);
        // The sampled order: the inventory loads, then a fusion 5 s later.
        let synced = Nudged::new(Nudge::InventorySynced, at(0));
        let fusion = Nudged::new(Nudge::Fusion, at(5)).after(Some(synced));
        assert_eq!(fusion.due, synced.due);
        assert_eq!(
            fusion.noted_at,
            at(5),
            "the newer note survives a scan between"
        );
        // A later nudge due sooner wins.
        let trade = Nudged::new(Nudge::Trade, at(0));
        let sync = Nudged::new(Nudge::InventorySynced, at(5)).after(Some(trade));
        assert_eq!(sync.due, at(15));
        // A nudge already due is spent: the new one keeps its own delay.
        let spent = Nudged::new(Nudge::InventorySynced, at(0));
        let late = Nudged::new(Nudge::Fusion, at(30)).after(Some(spent));
        assert_eq!(late.due, at(30) + Nudge::Fusion.delay());
        assert_eq!(
            Nudged::new(Nudge::Fusion, at(0)).after(None).due,
            at(0) + Nudge::Fusion.delay()
        );
    }

    #[test]
    fn a_trading_session_lasts_until_the_buyer_leaves_or_it_goes_quiet() {
        use TradeActivity::*;
        let t0 = Instant::now();
        let at = |secs| t0 + Duration::from_secs(secs);
        let on = |s: &mut TradeSession, secs| s.active(at(secs)).0;

        // The sampled visit: post opens, window replaces it, one trade, the
        // window closes, and the buyer leaves 27 s later.
        let mut s = TradeSession::default();
        assert!(!on(&mut s, 0));
        assert_eq!(s.record(Opened, at(0)), None);
        s.record(Closed, at(3));
        s.record(Opened, at(3));
        s.record(Traded, at(24));
        s.record(Closed, at(25));
        assert!(on(&mut s, 50), "between trades the session holds");
        assert_eq!(s.record(PartnerLeft, at(52)), Some(true));
        assert!(!on(&mut s, 53));

        // Someone leaving while the window is open is not the end.
        let mut s = TradeSession::default();
        s.record(Opened, at(0));
        assert_eq!(s.record(PartnerLeft, at(5)), None);
        assert!(on(&mut s, 6));
        // No one leaves: quiet after the close ends it, with no trade.
        s.record(Closed, at(10));
        assert!(on(&mut s, 10 + SESSION_QUIET.as_secs() - 1));
        assert_eq!(
            s.active(at(10 + SESSION_QUIET.as_secs())),
            (false, Some(false))
        );
        // A window whose close line never came ends at the limit.
        let mut s = TradeSession::default();
        s.record(Opened, at(0));
        assert!(on(&mut s, TRADE_WINDOW_LIMIT.as_secs() - 1));
        assert!(!on(&mut s, TRADE_WINDOW_LIMIT.as_secs()));

        // A confirmed trade that never completed counts as a trade, without
        // holding the session open any longer.
        let mut s = TradeSession::default();
        s.record(Opened, at(0));
        s.record(Closed, at(10));
        s.record(Lost, at(21));
        assert!(!on(&mut s, 10 + SESSION_QUIET.as_secs()));
        let mut s = TradeSession::default();
        s.record(Opened, at(0));
        s.record(Closed, at(10));
        assert_eq!(s.record(Lost, at(21)), None);
        assert_eq!(s.record(PartnerLeft, at(30)), Some(true));
        // Reported after the buyer already left, it ends a traded session of
        // its own.
        assert_eq!(s.record(Lost, at(31)), Some(true));
        assert!(!on(&mut s, 32));

        // Outside a session, nothing but an opening starts one.
        let mut s = TradeSession::default();
        for activity in [Closed, Traded, PartnerLeft] {
            assert_eq!(s.record(activity, at(0)), None);
            assert!(!on(&mut s, 1));
        }
    }

    #[test]
    fn a_session_with_a_trade_scans_once_when_it_ends() {
        let state = AutoScanState::new(AutoScanSettings::default());
        assert!(!state.trading(Instant::now()));
        state.trade_activity(TradeActivity::Opened);
        assert!(state.trading(Instant::now()));
        state.note(Nudge::Trade);
        state.trade_activity(TradeActivity::Closed);
        let ending = Instant::now();
        state.trade_activity(TradeActivity::PartnerLeft);
        assert!(!state.trading(Instant::now()));
        let due = state.nudge().expect("the scan is due").due;
        assert!(due >= ending + Nudge::TradesDone.delay());
        assert!(due <= Instant::now() + Nudge::TradesDone.delay());
        // A session without a trade leaves the nudge alone.
        let state = AutoScanState::new(AutoScanSettings::default());
        state.trade_activity(TradeActivity::Opened);
        state.trade_activity(TradeActivity::Closed);
        state.trade_activity(TradeActivity::PartnerLeft);
        assert_eq!(state.nudge(), None);
        // A closed game drops both the hold and any pending nudge.
        state.trade_activity(TradeActivity::Opened);
        state.note(Nudge::Trade);
        state.forget_game();
        assert!(!state.trading(Instant::now()));
        assert_eq!(state.nudge(), None);
    }

    #[test]
    fn a_confirmed_trade_that_never_completed_is_settled_by_the_session_scan() {
        let on = AutoScanSettings {
            enabled: true,
            ..AutoScanSettings::default()
        };
        // In a session: the session ends as one with a trade, and scans.
        let state = AutoScanState::new(on);
        state.trade_activity(TradeActivity::Opened);
        state.trade_activity(TradeActivity::Closed);
        assert!(state.trade_lost(), "the scan settles it");
        assert_eq!(state.nudge(), None, "not while the buyer is still there");
        let ending = Instant::now();
        state.trade_activity(TradeActivity::PartnerLeft);
        let due = state.nudge().expect("the session scan is due").due;
        assert!(due >= ending + Nudge::TradesDone.delay());
        // After the buyer left: it scans just the same.
        let state = AutoScanState::new(on);
        state.trade_activity(TradeActivity::Opened);
        state.trade_activity(TradeActivity::Closed);
        state.trade_activity(TradeActivity::PartnerLeft);
        assert_eq!(state.nudge(), None);
        let ending = Instant::now();
        assert!(state.trade_lost());
        assert!(state.nudge().expect("the scan is due").due >= ending + Nudge::TradesDone.delay());
        // With automatic scanning off, nothing will settle it: the player is
        // the one to be told.
        let state = AutoScanState::new(AutoScanSettings::default());
        assert!(!state.trade_lost());
    }

    #[test]
    fn a_closed_game_is_not_scanned() {
        let now = Instant::now();
        assert_eq!(
            decide(&tick(now, None, None, Some(ago(now, HOUR)))),
            Decision::NoGame
        );
    }

    #[test]
    fn disabled_never_scans() {
        let now = Instant::now();
        let running = run(7, ago(now, HOUR), 0, false);
        let mut t = tick(now, Some(7), Some(running), Some(ago(now, HOUR)));
        t.enabled = false;
        assert_eq!(decide(&t), Decision::Off);
    }

    #[test]
    fn a_listing_flow_holds_scanning_even_when_due() {
        let now = Instant::now();
        let running = run(7, ago(now, HOUR), 0, true);
        let mut t = tick(now, Some(7), Some(running), Some(ago(now, HOUR)));
        t.held = true;
        assert_eq!(decide(&t), Decision::Held);
    }

    #[test]
    fn the_first_scan_waits_for_the_game_to_settle() {
        let now = Instant::now();
        let running = run(7, now, 0, false);
        assert_eq!(
            decide(&tick(now, Some(7), Some(running), None)),
            Decision::Wait(now + FIRST_SCAN_DELAY)
        );
        let later = now + FIRST_SCAN_DELAY;
        assert_eq!(
            decide(&tick(later, Some(7), Some(running), None)),
            Decision::Scan
        );
    }

    #[test]
    fn a_successful_run_waits_the_users_cadence() {
        let now = Instant::now();
        let last = ago(now, HOUR) + Duration::from_secs(1);
        let running = run(7, ago(now, HOUR), 1, true);
        assert_eq!(
            decide(&tick(now, Some(7), Some(running), Some(last))),
            Decision::Wait(last + HOUR)
        );
        let due = last + HOUR;
        assert_eq!(
            decide(&tick(due, Some(7), Some(running), Some(last))),
            Decision::Scan
        );
    }

    #[test]
    fn a_failed_first_scan_retries_quickly_then_falls_back_to_the_cadence() {
        let now = Instant::now();
        let detected = ago(now, Duration::from_secs(300));
        let last = ago(now, PROMPT_RETRY) + Duration::from_secs(1);
        let failing = run(7, detected, 1, false);
        assert_eq!(
            decide(&tick(now, Some(7), Some(failing), Some(last))),
            Decision::Wait(last + PROMPT_RETRY)
        );

        // Once the prompt attempts are spent, the retry spacing is the cadence.
        let spent = run(7, detected, PROMPT_ATTEMPTS, false);
        assert_eq!(
            decide(&tick(now, Some(7), Some(spent), Some(last))),
            Decision::Wait(last + HOUR)
        );
    }

    #[test]
    fn a_restarted_game_gets_its_own_prompt_window() {
        let now = Instant::now();
        // No tracked run yet - the loop has just seen the new pid.
        assert_eq!(
            decide(&tick(
                now,
                Some(9),
                None,
                Some(ago(now, Duration::from_secs(1)))
            )),
            Decision::Wait(now + FIRST_SCAN_DELAY)
        );
        // A run that changed pid is not the tracked run: same answer.
        let stale = run(7, ago(now, HOUR), PROMPT_ATTEMPTS, true);
        assert_eq!(
            decide(&tick(
                now,
                Some(9),
                Some(stale),
                Some(ago(now, Duration::from_secs(1)))
            )),
            Decision::Wait(now + FIRST_SCAN_DELAY)
        );
    }

    /// The path the loop actually takes: it starts tracking a new pid before
    /// deciding, so the relaunched run is tracked and the last attempt belongs
    /// to the previous game.
    #[test]
    fn a_relaunched_game_still_settles_before_its_first_scan() {
        let now = Instant::now();
        let relaunched = run(9, now, 0, false);
        let previous_attempt = ago(now, HOUR);
        assert_eq!(
            decide(&tick(
                now,
                Some(9),
                Some(relaunched),
                Some(previous_attempt)
            )),
            Decision::Wait(now + FIRST_SCAN_DELAY)
        );
        // And a very recent attempt still spaces the retry.
        let just_now = ago(now, Duration::from_secs(1));
        let settled = run(9, ago(now, HOUR), 1, false);
        assert_eq!(
            decide(&tick(now, Some(9), Some(settled), Some(just_now))),
            Decision::Wait(just_now + PROMPT_RETRY)
        );
    }

    #[test]
    fn cadence_snaps_to_the_nearest_offered_choice() {
        let with = |cadence_minutes: u32| AutoScanSettings {
            cadence_minutes,
            ..AutoScanSettings::default()
        };
        assert_eq!(with(0).sanitized().cadence_minutes, 15);
        assert_eq!(with(16).sanitized().cadence_minutes, 15);
        assert_eq!(with(23).sanitized().cadence_minutes, 30);
        assert_eq!(with(45).sanitized().cadence_minutes, 30);
        assert_eq!(with(200).sanitized().cadence_minutes, 60);
        for choice in CADENCE_CHOICES {
            assert_eq!(with(choice).sanitized().cadence_minutes, choice);
        }
    }

    #[test]
    fn defaults_are_off_with_adoption_on() {
        let default = AutoScanSettings::default();
        assert!(!default.enabled, "automatic scanning is opt-in");
        assert_eq!(default.cadence_minutes, DEFAULT_CADENCE_MINUTES);
        assert!(default.adopt_automatically);
    }

    #[test]
    fn a_corrupt_stored_setting_leaves_scanning_off() {
        let db = Db::open_in_memory().unwrap();
        for raw in [
            "not json",
            "{}",
            r#"{"enabled":"yes","cadenceMinutes":30,"adoptAutomatically":true}"#,
        ] {
            db.set_setting(SETTINGS_KEY, raw).unwrap();
            let settings = load_settings(&db);
            assert!(!settings.enabled, "{raw} must not enable scanning");
            assert!(CADENCE_CHOICES.contains(&settings.cadence_minutes));
        }
        // A hand-written raw value still gets its cadence snapped on read.
        db.set_setting(
            SETTINGS_KEY,
            r#"{"enabled":true,"cadenceMinutes":1000,"adoptAutomatically":false}"#,
        )
        .unwrap();
        let settings = load_settings(&db);
        assert!(settings.enabled);
        assert_eq!(settings.cadence_minutes, 60);
        assert!(!settings.adopt_automatically);
    }

    #[test]
    fn settings_round_trip_through_the_store() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(load_settings(&db), AutoScanSettings::default());
        let saved = save_settings(
            &db,
            AutoScanSettings {
                enabled: true,
                cadence_minutes: 45,
                adopt_automatically: false,
            },
        )
        .unwrap();
        assert_eq!(
            saved.cadence_minutes, 30,
            "an off-choice cadence is snapped before it is stored"
        );
        assert_eq!(load_settings(&db), saved);
    }
}
