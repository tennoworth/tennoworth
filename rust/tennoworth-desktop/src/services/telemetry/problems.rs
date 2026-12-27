//! Opt-in problem codes: once a day, which parts of the app failed since the
//! last report, for players on the Diagnostics level. docs/diagnostics-counts.md
//! owns the contract; tests/fixtures/diagnostics-report.json pins it on both
//! sides.
//!
//! The problem history itself stays in `services/diagnostics`, which has no
//! network code. This reads it through `history()`, keeps the code and a coarse
//! count, and drops the hour, the HTTP status and the code location.
//! `tests/diagnostics_private.rs` fails if a text field is added here.

use super::{usage, while_unchanged, Signal, Switch};
use crate::persistence::Db;
use crate::services::diagnostics::{self, AppVersion, ProblemCode, ProblemHistory};
use jiff::Timestamp;
use rand::{rngs::SysRng, TryRng};
use serde::{de::Error as _, Deserialize, Deserializer, Serialize, Serializer};
use std::time::Duration;
use tauri::Manager;

const CONSENT: &str = "diagnostics.sharing-consent-v1";
const QUEUE: &str = "diagnostics.sharing-queue-v1";
const ENDPOINT: &str = "https://tennoworth.app/api/diagnostics/report";
const CONTRACT_VERSION: u32 = 1;
const HOUR: i64 = 60 * 60;
/// A report that cannot be delivered is dropped after this, well before the
/// service forgets the token that keeps a retry from counting twice.
const KEEP_WAITING_DAYS: i64 = 7;
const PASS_INTERVAL: Duration = Duration::from_secs(10 * 60);
const FIRST_RETRY: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);

/// Random and used for one report, so a retry is not counted twice and two
/// reports cannot be linked.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Token([u8; 32]);

impl Token {
    fn new() -> Result<Self, ()> {
        let mut bytes = [0u8; 32];
        SysRng.try_fill_bytes(&mut bytes).map_err(|_| ())?;
        Ok(Self(bytes))
    }
}

impl Serialize for Token {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_str(&super::hex(&self.0))
    }
}

impl<'de> Deserialize<'de> for Token {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = std::borrow::Cow::<str>::deserialize(deserializer)?;
        super::key_from_hex(&text)
            .map(Self)
            .ok_or_else(|| D::Error::custom("not a token"))
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum Os {
    Windows,
    Linux,
}

/// Too coarse to tell two players apart by.
#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
enum Count {
    One,
    /// 2 to 9 times.
    Few,
    /// 10 times or more.
    Many,
}

impl Count {
    fn of(times: u32) -> Self {
        match times {
            0 | 1 => Self::One,
            2..=9 => Self::Few,
            _ => Self::Many,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Reported {
    code: ProblemCode,
    count: Count,
}

/// Everything that is sent.
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Report {
    v: u32,
    token: Token,
    version: AppVersion,
    os: Os,
    problems: Vec<Reported>,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Waiting {
    /// The UTC day it was made.
    day: i64,
    report: Report,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(deny_unknown_fields)]
struct Queue {
    /// The first UTC hour not reported yet. Consent sets it, so nothing from
    /// before the player agreed is ever read.
    since: i64,
    /// The last UTC day a report was made or delivered: one a day at most.
    last_day: Option<i64>,
    waiting: Vec<Waiting>,
}

pub struct Problems {
    switch: Switch,
    /// Held while the stored queue is read and written back.
    queue: std::sync::Mutex<()>,
    available: bool,
}

impl Problems {
    pub(super) fn new(available: bool, on: bool) -> Self {
        Self {
            switch: Switch::new(on),
            queue: std::sync::Mutex::new(()),
            available,
        }
    }

    pub(super) fn available(&self) -> bool {
        self.available
    }

    pub(super) fn is_on(&self) -> bool {
        self.switch.now().on
    }

    /// Takes effect at once: a request in flight is cancelled.
    pub(super) fn switch(&self, on: bool) {
        self.switch.set(on);
    }

    pub(super) fn hold_queue(&self) -> std::sync::MutexGuard<'_, ()> {
        crate::poison::guard(&self.queue)
    }

    /// The history was cleared or turned off, so codes already taken from it
    /// go too.
    pub(crate) fn forget_waiting(&self, db: &Db, now: Timestamp) -> Result<(), ()> {
        self.switch.renew(self.is_on());
        let _queue = self.hold_queue();
        let Some(raw) = db.get_setting(QUEUE).map_err(|_| ())? else {
            return Ok(());
        };
        let queue = match serde_json::from_str::<Queue>(&raw) {
            Ok(mut queue) => {
                queue.waiting.clear();
                queue
            }
            Err(_) => Queue::from_now(self.is_on(), now, None),
        };
        save(db, &queue)
    }
}

impl Queue {
    /// The history has hours, not minutes, so sharing starts with the first
    /// whole hour after the player agrees.
    fn from_now(on: bool, now: Timestamp, last_day: Option<i64>) -> Self {
        Self {
            since: if on {
                (now.as_second() + HOUR - 1).div_euclid(HOUR)
            } else {
                i64::MAX
            },
            last_day,
            waiting: Vec::new(),
        }
    }
}

pub(super) fn opted_in(db: &Db) -> bool {
    db.get_setting(CONSENT).ok().flatten().as_deref() == Some("true")
}

/// Codes may be shared by a later run: the consent is stored, or it cannot be
/// read now.
pub(super) fn may_be_opted_in(db: &Db) -> bool {
    match db.get_setting(CONSENT) {
        Ok(consent) => consent.as_deref() == Some("true"),
        Err(_) => true,
    }
}

/// This launch shares nothing, so no later one may send its problems: the
/// queue stays closed until [`reopen`].
pub(super) fn close(db: &Db) -> Result<(), ()> {
    if !may_be_opted_in(db) {
        return Ok(());
    }
    let last_day = load(db).ok().and_then(|queue| queue.last_day);
    save(db, &Queue::from_now(false, Timestamp::UNIX_EPOCH, last_day))
}

pub(super) fn reopen(db: &Db, problems: &Problems, now: Timestamp) {
    let _queue = problems.hold_queue();
    if let (true, Ok(queue)) = (problems.is_on(), load(db)) {
        if queue.since == i64::MAX {
            let _ = save(db, &Queue::from_now(true, now, queue.last_day));
        }
    }
}

fn load(db: &Db) -> Result<Queue, ()> {
    let raw = db.get_setting(QUEUE).map_err(|_| ())?.ok_or(())?;
    serde_json::from_str(&raw).map_err(|_| ())
}

fn save(db: &Db, queue: &Queue) -> Result<(), ()> {
    let raw = serde_json::to_string(queue).map_err(|_| ())?;
    db.set_setting(QUEUE, &raw).map_err(|_| ())
}

/// Whether what a report is made from can be read. If not, none is sent.
pub(super) fn readable(db: &Db) -> bool {
    load(db).is_ok()
}

/// What to store when this kind of sharing changes.
pub(super) fn consent_rows(db: &Db, on: bool, now: Timestamp) -> Result<Vec<super::Row>, ()> {
    let last_day = load(db).ok().and_then(|queue| queue.last_day);
    let queue = Queue::from_now(on, now, last_day);
    Ok(vec![
        (CONSENT, on.to_string()),
        (QUEUE, serde_json::to_string(&queue).map_err(|_| ())?),
    ])
}

/// One report per app version, from the whole hours in `since..until`.
fn reports(history: &ProblemHistory, since: i64, until: i64, os: Os) -> Result<Vec<Report>, ()> {
    let mut by_version: Vec<(AppVersion, Vec<(ProblemCode, u32)>)> = Vec::new();
    for entry in &history.entries {
        if !(since..until).contains(&entry.hour.number()) {
            continue;
        }
        let at = by_version
            .iter()
            .position(|(version, _)| *version == entry.version)
            .unwrap_or_else(|| {
                by_version.push((entry.version, Vec::new()));
                by_version.len() - 1
            });
        let Some((_, codes)) = by_version.get_mut(at) else {
            continue;
        };
        match codes.iter_mut().find(|(code, _)| *code == entry.code) {
            Some((_, times)) => *times = times.saturating_add(entry.count),
            None => codes.push((entry.code, entry.count)),
        }
    }
    by_version
        .into_iter()
        .map(|(version, codes)| {
            Ok(Report {
                v: CONTRACT_VERSION,
                token: Token::new()?,
                version,
                os,
                problems: codes
                    .into_iter()
                    .map(|(code, times)| Reported {
                        code,
                        count: Count::of(times),
                    })
                    .collect(),
            })
        })
        .collect()
}

/// The reports to offer now, and the signal they were made under. A new one is
/// stored before it is sent, so a restart repeats it under the same token.
fn prepare(
    db: &Db,
    problems: &Problems,
    now: Timestamp,
    history: impl FnOnce() -> Result<ProblemHistory, diagnostics::NotDone>,
) -> Result<(Signal, Vec<Report>), ()> {
    let signal = problems.switch.now();
    if !signal.on {
        return Ok((signal, Vec::new()));
    }
    let history = history().map_err(|_| ())?;
    let _queue = problems.hold_queue();
    if problems.switch.now() != signal || !opted_in(db) {
        return Ok((signal, Vec::new()));
    }
    let before = load(db)?;
    let mut queue = before.clone();
    let hour = now.as_second().div_euclid(HOUR);
    let today = hour.div_euclid(24);
    queue
        .waiting
        .retain(|waiting| history.enabled && today - waiting.day <= KEEP_WAITING_DAYS);
    if history.enabled && queue.waiting.is_empty() && queue.last_day.is_none_or(|last| last < today)
    {
        let os = if cfg!(windows) {
            Os::Windows
        } else {
            Os::Linux
        };
        let new = reports(&history, queue.since, hour, os)?;
        if !new.is_empty() {
            queue.since = hour;
            queue.last_day = Some(today);
            queue.waiting = new
                .into_iter()
                .map(|report| Waiting { day: today, report })
                .collect();
        }
    }
    if queue != before {
        save(db, &queue)?;
    }
    let offered = queue.waiting.into_iter().map(|waiting| waiting.report);
    Ok((signal, offered.collect()))
}

/// The service has this report, or will never take it.
fn settle(db: &Db, problems: &Problems, token: Token, now: Timestamp) -> Result<(), ()> {
    let _queue = problems.hold_queue();
    let mut queue = load(db)?;
    let held = queue.waiting.len();
    queue
        .waiting
        .retain(|waiting| waiting.report.token != token);
    if queue.waiting.len() == held {
        return Ok(());
    }
    queue.last_day = queue
        .last_day
        .max(Some(now.as_second().div_euclid(HOUR * 24)));
    save(db, &queue)
}

/// True when the report is settled: counted, or refused with an answer the
/// service documents as final. Anything else, such as a challenge from the
/// proxy or a route that is not there yet, keeps it for later.
async fn deliver(
    client: &reqwest::Client,
    endpoint: &str,
    report: &Report,
    switch: &Switch,
    made_under: Signal,
) -> bool {
    let request = client.post(endpoint).json(report).send();
    while_unchanged(switch, made_under, request)
        .await
        .is_some_and(|response| {
            response.is_ok_and(|response| {
                matches!(
                    response.status(),
                    reqwest::StatusCode::NO_CONTENT
                        | reqwest::StatusCode::BAD_REQUEST
                        | reqwest::StatusCode::PAYLOAD_TOO_LARGE
                )
            })
        })
}

/// Returns false when something must be tried again.
async fn pass(app: &tauri::AppHandle, client: &reqwest::Client) -> bool {
    let handle = app.clone();
    let prepared = tauri::async_runtime::spawn_blocking(move || {
        prepare(
            &handle.state::<Db>(),
            &handle.state::<Problems>(),
            Timestamp::now(),
            diagnostics::history,
        )
    })
    .await;
    let Ok(Ok((made_under, reports))) = prepared else {
        return false;
    };
    let problems = app.state::<Problems>();
    for report in &reports {
        if !deliver(client, ENDPOINT, report, &problems.switch, made_under).await
            || settle(
                &app.state::<Db>(),
                &problems,
                report.token,
                Timestamp::now(),
            )
            .is_err()
        {
            return false;
        }
    }
    true
}

pub(super) fn start(app: tauri::AppHandle, on: bool) {
    let available = usage::allowed();
    let problems = Problems::new(available, available && on);
    let mut signal = problems.switch.subscribe();
    app.manage(problems);
    if !available {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let Ok(client) = usage::client() else { return };
        let mut retry = FIRST_RETRY;
        loop {
            signal.borrow_and_update();
            let wait = if pass(&app, &client).await {
                retry = FIRST_RETRY;
                PASS_INTERVAL
            } else {
                let wait = retry;
                retry = (retry * 2).min(MAX_BACKOFF);
                wait
            };
            tokio::select! {
                _ = signal.changed() => {},
                _ = tokio::time::sleep(wait) => {},
            }
        }
    });
}

#[cfg(test)]
mod tests;
