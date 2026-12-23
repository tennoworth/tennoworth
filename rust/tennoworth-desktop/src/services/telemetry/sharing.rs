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
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::sync::Mutex;
use tauri::{Manager, State};

/// Set once the player has picked a level, Nothing included, so the app does
/// not ask again.
const CHOSEN: &str = "sharing.chosen-v1";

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
}

#[derive(Default)]
pub struct Sharing {
    change: Mutex<()>,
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

    fn switch(&self, wanted: impl Fn(bool, SharingLevel) -> bool) {
        let count = wanted(self.usage.is_on(), SharingLevel::Count);
        let prices = wanted(self.prices.is_on(), SharingLevel::Prices);
        let problems = wanted(self.problems.is_on(), SharingLevel::Diagnostics);
        self.usage.switch(count);
        self.prices.switch(prices);
        self.problems.switch(problems);
    }
}

fn status(db: &Db, kinds: &Kinds) -> SharingStatus {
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
    }
}

/// Share exactly what `level` covers. What it leaves out stops first, in
/// memory. Every choice is then stored in one transaction, and only after that
/// does anything new start, so a failure at any point leaves the player sharing
/// no more than they did before and no more than they chose.
pub(super) fn choose(
    db: &Db,
    sharing: &Sharing,
    kinds: &Kinds,
    level: SharingLevel,
    now: Timestamp,
) -> Result<(), String> {
    let _change = crate::poison::guard(&sharing.change);
    if level > SharingLevel::Nothing && !kinds.available() {
        return Err("Sharing is disabled in this build or launch.".into());
    }
    kinds.switch(|on, from| on && level >= from);
    let failed = || {
        "Could not save this choice. Anything it leaves out is stopped for this session; retry before restarting."
            .to_string()
    };
    let _queue = kinds.problems.hold_queue();
    let mut rows = usage::consent_rows(level >= SharingLevel::Count);
    rows.extend(
        reports::consent_rows(db, kinds.prices, level >= SharingLevel::Prices, now)
            .map_err(|()| failed())?,
    );
    let diagnostics = level >= SharingLevel::Diagnostics;
    if !(diagnostics && kinds.problems.is_on()) {
        rows.extend(problems::consent_rows(db, diagnostics, now).map_err(|()| failed())?);
    }
    rows.push((CHOSEN, "true".into()));
    db.set_settings(&rows).map_err(|_| failed())?;
    kinds.switch(|_, from| level >= from);
    Ok(())
}

#[tauri::command]
pub fn get_sharing(
    db: State<'_, Db>,
    usage: State<'_, Usage>,
    prices: State<'_, PriceReports>,
    problems: State<'_, Problems>,
) -> SharingStatus {
    status(
        &db,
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
    Ok(status(&db, &kinds))
}

/// Extend an existing price consent to riven sales. Only sales from now on: the
/// queue mark already covers every trade recorded before this.
#[tauri::command]
pub fn include_riven_sales(
    db: State<'_, Db>,
    sharing: State<'_, Sharing>,
    usage: State<'_, Usage>,
    prices: State<'_, PriceReports>,
    problems: State<'_, Problems>,
) -> Result<SharingStatus, String> {
    let _change = crate::poison::guard(&sharing.change);
    reports::include_rivens(&db, &prices)?;
    Ok(status(
        &db,
        &Kinds {
            usage: &usage,
            prices: &prices,
            problems: &problems,
        },
    ))
}

pub fn start(app: tauri::AppHandle) {
    app.manage(Sharing::default());
    usage::start(app.clone());
    reports::start(app.clone());
    problems::start(app);
}

#[cfg(test)]
mod tests;
