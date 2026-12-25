//! The sharing scale: one choice that covers every kind of automatic sharing.
//! Each level includes the ones below it.
//!
//! Each kind keeps a consent of its own, dated by its key, and a level only
//! grants the kinds its description names today. Something new therefore needs
//! a new consent, which nobody has until they choose a level again: see
//! `RIVEN_CONSENT` in `reports`.

use super::problems::{self, Problems};
use super::reports::{self, PriceReports};
use super::usage::{self, Usage};
use crate::persistence::Db;
use crate::services::diagnostics;
use crate::services::market::cache::write_atomic;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use tauri::{Manager, State};

/// Set once the player has picked a level, Nothing included, so the app does
/// not ask again.
const CHOSEN: &str = "sharing.chosen-v1";
const FAILED: &str = "Could not save this choice.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum SharingLevel {
    Nothing,
    /// The daily check-in.
    Count,
    /// And sale prices, riven sales and roll ratings.
    Prices,
    /// And problem codes.
    Diagnostics,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, ts_rs::TS)]
pub struct SharingStatus {
    /// Null for prices without the daily count, which the separate switches
    /// before the scale allowed. It stays so until the player picks a level.
    pub level: Option<SharingLevel>,
    /// False in builds and launches that never send.
    pub available: bool,
    pub chosen: bool,
    pub count: bool,
    pub prices: bool,
    /// Riven sales are covered. False for an install that shared prices under
    /// the first terms, which left riven trades out.
    pub rivens: bool,
    pub diagnostics: bool,
    /// Sales the service accepted during the current ISO week.
    pub sent_this_week: u32,
    /// Kinds that are on but send nothing, because a stored record cannot be
    /// used. [`repair_sharing`] starts them over.
    pub blocked: Vec<SharingLevel>,
    pub unsaved: Option<Unsaved>,
}

/// A lower level the settings would not store. Everything above it is stopped.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, ts_rs::TS)]
pub struct Unsaved {
    pub level: SharingLevel,
    /// It is kept in a file instead, so a restart stays stopped. If not, a
    /// restart shares again, without anything from while it was stopped.
    pub survives_restart: bool,
}

#[derive(Default)]
pub struct Sharing {
    state: Mutex<RunState>,
    fallback: Fallback,
    closed: ClosedProperly,
}

#[derive(Default)]
struct RunState {
    unsaved: Option<Unsaved>,
    /// The run has ended and only waits for the process to go.
    closing: bool,
}

/// A file each run removes as it starts and leaves only when it closes. If it
/// is missing, the last run may have had sharing stopped with nowhere to record
/// that, so sales from before now are not sent. Removing a file is the one
/// change a full disk still allows.
#[derive(Default)]
struct ClosedProperly(PathBuf);

impl ClosedProperly {
    fn leave(&self) {
        let _ = write_atomic(&self.0, b"");
    }

    fn take(&self) -> std::io::Result<bool> {
        atomic_file::delete(&self.0)
    }
}

/// Where a lower level goes when the settings refuse it: a file that caps what
/// the stored consents allow until they can be corrected.
#[derive(Default)]
struct Fallback(PathBuf);

impl Fallback {
    fn save(&self, level: SharingLevel) -> bool {
        serde_json::to_vec(&level).is_ok_and(|bytes| write_atomic(&self.0, &bytes).is_ok())
    }

    /// The lowest level when it is there but cannot be read.
    fn read(&self) -> Option<SharingLevel> {
        match std::fs::read(&self.0) {
            Ok(bytes) => Some(serde_json::from_slice(&bytes).unwrap_or(SharingLevel::Nothing)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(_) => Some(SharingLevel::Nothing),
        }
    }

    /// If it cannot go, a cap at the top level does the same.
    fn clear(&self) {
        match std::fs::remove_file(&self.0) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                self.save(SharingLevel::Diagnostics);
            }
            _ => {}
        }
    }
}

pub struct Kinds<'a> {
    pub usage: &'a Usage,
    pub prices: &'a PriceReports,
    pub problems: &'a Problems,
}

impl Kinds<'_> {
    fn available(&self) -> bool {
        self.usage.available() && self.prices.available() && self.problems.available()
    }

    fn on(&self) -> [(SharingLevel, bool); 3] {
        [
            (SharingLevel::Count, self.usage.is_on()),
            (SharingLevel::Prices, self.prices.is_on()),
            (SharingLevel::Diagnostics, self.problems.is_on()),
        ]
    }

    fn switch(&self, wanted: impl Fn(bool, SharingLevel) -> bool) {
        let count = wanted(self.usage.is_on(), SharingLevel::Count);
        let prices = wanted(self.prices.is_on(), SharingLevel::Prices);
        let problems = wanted(self.problems.is_on(), SharingLevel::Diagnostics);
        self.usage.switch(count);
        self.prices.switch(prices);
        self.problems.switch(problems);
    }
}

fn status(db: &Db, sharing: &Sharing, kinds: &Kinds) -> SharingStatus {
    let (count, prices, diagnostics) = (
        kinds.usage.is_on(),
        kinds.prices.is_on(),
        kinds.problems.is_on(),
    );
    SharingStatus {
        level: match (count, prices, diagnostics) {
            (false, false, false) => Some(SharingLevel::Nothing),
            (true, false, false) => Some(SharingLevel::Count),
            (true, true, false) => Some(SharingLevel::Prices),
            (true, true, true) => Some(SharingLevel::Diagnostics),
            _ => None,
        },
        available: kinds.available(),
        chosen: db.get_setting(CHOSEN).ok().flatten().as_deref() == Some("true"),
        count,
        prices,
        rivens: prices && reports::rivens_opted_in(db),
        diagnostics,
        sent_this_week: reports::sent_now(db),
        blocked: [
            (
                SharingLevel::Prices,
                prices && !reports::sendable(db, kinds.prices),
            ),
            (
                SharingLevel::Diagnostics,
                diagnostics && !problems::readable(db),
            ),
        ]
        .into_iter()
        .filter_map(|(kind, blocked)| blocked.then_some(kind))
        .collect(),
        unsaved: crate::poison::guard(&sharing.state).unsaved,
    }
}

fn stored(db: &Db) -> [(SharingLevel, bool); 3] {
    [
        (SharingLevel::Count, usage::opted_in(db)),
        (SharingLevel::Prices, reports::opted_in(db)),
        (SharingLevel::Diagnostics, problems::opted_in(db)),
    ]
}

/// What a new run may share: the stored consents, no higher than a level that
/// only the fallback file could keep. Problem codes also need the kinds below
/// them, as every level does: a version from before the scale turns those off
/// without knowing about the codes.
fn allowed_at_start(db: &Db, cap: Option<SharingLevel>) -> [(SharingLevel, bool); 3] {
    let mut kinds = stored(db);
    let all = kinds.iter().all(|(_, on)| *on);
    for (kind, on) in &mut kinds {
        *on = *on
            && cap.is_none_or(|cap| cap >= *kind)
            && (*kind != SharingLevel::Diagnostics || all);
    }
    kinds
}

/// Share exactly what `level` covers. What it leaves out stops first, in
/// memory. Every choice is then stored in one transaction, and only after that
/// does anything new start, so a failure at any point leaves the player sharing
/// no more than they did before and no more than they chose. A lower level that
/// cannot be stored goes to the fallback file.
pub(super) fn choose(
    db: &Db,
    sharing: &Sharing,
    kinds: &Kinds,
    level: SharingLevel,
    now: Timestamp,
) -> Result<(), String> {
    let mut state = crate::poison::guard(&sharing.state);
    if level > SharingLevel::Nothing && !kinds.available() {
        return Err("Sharing is disabled in this build or launch.".into());
    }
    let above =
        |kinds: [(SharingLevel, bool); 3]| kinds.iter().any(|(kind, on)| *on && level < *kind);
    let lowers = above(kinds.on()) || above(stored(db));
    diagnostics::pause(
        level < SharingLevel::Diagnostics && lowers && problems::may_be_opted_in(db),
    );
    kinds.switch(|on, from| on && level >= from);
    let saved = store(db, kinds, level, now);
    if saved.is_ok() {
        if level >= SharingLevel::Prices {
            kinds.prices.trust(sharing.closed.take().is_ok());
        }
        kinds.switch(|_, from| level >= from);
        state.unsaved = None;
        sharing.fallback.clear();
    } else if lowers || state.unsaved.is_some() {
        let level = state
            .unsaved
            .map_or(level, |earlier| earlier.level.min(level));
        let survives_restart = sharing.fallback.save(level);
        state.unsaved = Some(Unsaved {
            level,
            survives_restart,
        });
        if !survives_restart && level < SharingLevel::Prices {
            kinds.prices.trust(false);
            let _ = sharing.closed.take();
        }
    }
    diagnostics::pause(traceless(db, state.unsaved));
    saved.map_err(|()| FAILED.into())
}

/// Whether problems must go unrecorded for now: see [`diagnostics::pause`].
fn traceless(db: &Db, unsaved: Option<Unsaved>) -> bool {
    unsaved.is_some_and(|it| !it.survives_restart && it.level < SharingLevel::Diagnostics)
        && problems::may_be_opted_in(db)
}

/// Start over from now whatever is on but cannot be sent. Nothing is turned on,
/// so prices shared without the daily count stay without it.
fn repair(db: &Db, sharing: &Sharing, kinds: &Kinds, now: Timestamp) -> Result<(), String> {
    let _state = crate::poison::guard(&sharing.state);
    let stored = {
        let _sales = kinds.prices.hold_queue();
        let _codes = kinds.problems.hold_queue();
        let mut rows = Vec::new();
        if kinds.prices.is_on() {
            rows.extend(
                reports::consent_rows(db, kinds.prices, true, now)
                    .map_err(|()| FAILED.to_string())?,
            );
        }
        if kinds.problems.is_on() && !problems::readable(db) {
            rows.extend(problems::consent_rows(db, true, now).map_err(|()| FAILED.to_string())?);
        }
        db.set_settings(&rows)
    };
    stored.map_err(|_| FAILED.to_string())?;
    if kinds.prices.is_on() {
        let taken = sharing.closed.take();
        kinds.prices.trust(taken.is_ok());
        taken.map_err(|_| FAILED.to_string())?;
    }
    Ok(())
}

fn store(db: &Db, kinds: &Kinds, level: SharingLevel, now: Timestamp) -> Result<(), ()> {
    let _sales = kinds.prices.hold_queue();
    let _codes = kinds.problems.hold_queue();
    let mut rows = usage::consent_rows(level >= SharingLevel::Count);
    rows.extend(reports::consent_rows(
        db,
        kinds.prices,
        level >= SharingLevel::Prices,
        now,
    )?);
    let diagnostics = level >= SharingLevel::Diagnostics;
    if !(diagnostics && kinds.problems.is_on() && problems::readable(db)) {
        rows.extend(problems::consent_rows(db, diagnostics, now)?);
    }
    rows.push((CHOSEN, "true".into()));
    db.set_settings(&rows).map_err(|_| ())
}

/// Store a lower level that was refused before, turning nothing on.
fn store_lower(db: &Db, kinds: &Kinds, level: SharingLevel, now: Timestamp) -> Result<(), ()> {
    let _sales = kinds.prices.hold_queue();
    let _codes = kinds.problems.hold_queue();
    let mut rows = vec![(CHOSEN, "true".into())];
    if level < SharingLevel::Count {
        rows.extend(usage::consent_rows(false));
    }
    if level < SharingLevel::Prices {
        rows.extend(reports::consent_rows(db, kinds.prices, false, now)?);
    }
    if level < SharingLevel::Diagnostics {
        rows.extend(problems::consent_rows(db, false, now)?);
    }
    db.set_settings(&rows).map_err(|_| ())
}

/// Leave out whatever the last run could not vouch for, and send again.
fn follow_last_run(
    state: &RunState,
    db: &Db,
    sharing: &Sharing,
    prices: &PriceReports,
    now: Timestamp,
) {
    let lost_stop = state.unsaved.is_some_and(|it| !it.survives_restart);
    match sharing.closed.take() {
        // An older file cannot vouch for a run whose stop nothing recorded.
        Ok(_) if lost_stop => {}
        Ok(true) => prices.trust(true),
        Ok(false) if !prices.trusted() && prices.is_on() => {
            let _ = reports::start_over(db, prices, now);
        }
        Ok(false) => {}
        // It would vouch for this run as well.
        Err(_) => prices.trust(false),
    }
}

/// Every minute and at the end of a run: store a refused lower level as soon as
/// anywhere takes it.
fn keep(db: &Db, sharing: &Sharing, kinds: &Kinds, now: Timestamp) {
    keep_in(
        &mut crate::poison::guard(&sharing.state),
        db,
        sharing,
        kinds,
        now,
    );
}

fn keep_in(state: &mut RunState, db: &Db, sharing: &Sharing, kinds: &Kinds, now: Timestamp) {
    if state.closing {
        return;
    }
    if let Some(it) = state.unsaved.as_mut() {
        if store_lower(db, kinds, it.level, now).is_ok() {
            state.unsaved = None;
            sharing.fallback.clear();
        } else if !it.survives_restart {
            it.survives_restart = sharing.fallback.save(it.level);
        }
        diagnostics::pause(traceless(db, state.unsaved));
    }
    if !kinds.prices.trusted() {
        follow_last_run(state, db, sharing, kinds.prices, now);
    }
    problems::reopen(db, kinds.problems, now);
}

fn close(db: &Db, sharing: &Sharing, kinds: &Kinds, now: Timestamp) {
    let mut state = crate::poison::guard(&sharing.state);
    keep_in(&mut state, db, sharing, kinds, now);
    state.closing = true;
    if kinds.prices.trusted() {
        sharing.closed.leave();
    }
}

fn reopen(db: &Db, sharing: &Sharing, kinds: &Kinds, now: Timestamp) {
    let mut state = crate::poison::guard(&sharing.state);
    state.closing = false;
    follow_last_run(&state, db, sharing, kinds.prices, now);
}

#[tauri::command]
pub fn get_sharing(
    db: State<'_, Db>,
    sharing: State<'_, Sharing>,
    usage: State<'_, Usage>,
    prices: State<'_, PriceReports>,
    problems: State<'_, Problems>,
) -> SharingStatus {
    status(
        &db,
        &sharing,
        &Kinds {
            usage: &usage,
            prices: &prices,
            problems: &problems,
        },
    )
}

#[tauri::command]
pub fn set_sharing_level(
    db: State<'_, Db>,
    sharing: State<'_, Sharing>,
    usage: State<'_, Usage>,
    prices: State<'_, PriceReports>,
    problems: State<'_, Problems>,
    level: SharingLevel,
) -> Result<SharingStatus, String> {
    let kinds = Kinds {
        usage: &usage,
        prices: &prices,
        problems: &problems,
    };
    choose(&db, &sharing, &kinds, level, Timestamp::now())?;
    Ok(status(&db, &sharing, &kinds))
}

/// Extend an existing price consent to riven sales, from now on.
#[tauri::command]
pub fn include_riven_sales(
    db: State<'_, Db>,
    sharing: State<'_, Sharing>,
    usage: State<'_, Usage>,
    prices: State<'_, PriceReports>,
    problems: State<'_, Problems>,
) -> Result<SharingStatus, String> {
    {
        let _change = crate::poison::guard(&sharing.state);
        reports::include_rivens(&db, &prices, Timestamp::now())?;
    }
    Ok(status(
        &db,
        &sharing,
        &Kinds {
            usage: &usage,
            prices: &prices,
            problems: &problems,
        },
    ))
}

/// Send again what a damaged record stopped, from now on.
#[tauri::command]
pub fn repair_sharing(
    db: State<'_, Db>,
    sharing: State<'_, Sharing>,
    usage: State<'_, Usage>,
    prices: State<'_, PriceReports>,
    problems: State<'_, Problems>,
) -> Result<SharingStatus, String> {
    let kinds = Kinds {
        usage: &usage,
        prices: &prices,
        problems: &problems,
    };
    repair(&db, &sharing, &kinds, Timestamp::now())?;
    Ok(status(&db, &sharing, &kinds))
}

const KEEP_EVERY: Duration = Duration::from_secs(60);

/// A launch that never sends counts as time with sharing stopped: it takes the
/// file the last run left, leaves none, and closes the problem queue.
fn sit_out(db: &Db, sharing: &Sharing) {
    let _ = sharing.closed.take();
    if problems::close(db).is_err() {
        diagnostics::pause(true);
    }
}

pub fn start(app: tauri::AppHandle, data_dir: &Path) {
    let fallback = Fallback(data_dir.join("sharing-lowered.json"));
    let cap = fallback.read();
    let [(_, count), (_, prices), (_, codes)] = allowed_at_start(&app.state::<Db>(), cap);
    app.manage(Sharing {
        state: Mutex::new(RunState {
            unsaved: cap.map(|level| Unsaved {
                level,
                survives_restart: true,
            }),
            closing: false,
        }),
        fallback,
        closed: ClosedProperly(data_dir.join("sharing-closed")),
    });
    usage::start(app.clone(), count);
    reports::start(app.clone(), prices);
    problems::start(app.clone(), codes);
    if !usage::allowed() {
        sit_out(&app.state::<Db>(), &app.state::<Sharing>());
        return;
    }
    run(&app, keep);
    tauri::async_runtime::spawn(async move {
        loop {
            tokio::time::sleep(KEEP_EVERY).await;
            let handle = app.clone();
            let _ = tauri::async_runtime::spawn_blocking(move || run(&handle, keep)).await;
        }
    });
}

fn run(app: &tauri::AppHandle, step: fn(&Db, &Sharing, &Kinds, Timestamp)) {
    let kinds = Kinds {
        usage: &app.state::<Usage>(),
        prices: &app.state::<PriceReports>(),
        problems: &app.state::<Problems>(),
    };
    step(
        &app.state::<Db>(),
        &app.state::<Sharing>(),
        &kinds,
        Timestamp::now(),
    );
}

/// The run is closing properly. Startup can end before this is managed.
pub fn end(app: &tauri::AppHandle) {
    if usage::allowed() && app.try_state::<Problems>().is_some() {
        run(app, close);
    }
}

/// It did not close after all.
pub fn resume(app: &tauri::AppHandle) {
    if usage::allowed() && app.try_state::<Problems>().is_some() {
        run(app, reopen);
    }
}

#[cfg(test)]
mod tests;
