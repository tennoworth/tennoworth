//! What the app knows about whether its latest scan still says what the
//! player owns: the facts `market_domain::holdings::evidence` weighs into the
//! evidence every order verdict rests on. Read from the snapshot history, the
//! trade allowance row and what the running app watched, so no surface keeps
//! a clock or a rule of its own for it.
//!
//! An order verdict can offer to delete or shrink a live listing, so a scan
//! counts fully only while the app can vouch that every trade since it was
//! recorded: a trade nobody recorded, a gain outside a trade, or another
//! account's inventory would make its counts wrong.

use market_domain::holdings::EvidenceFacts;

use crate::persistence::Db;

/// How the latest scan attempt failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FailedAttempt {
    /// The walk found no session credentials: they are in the game's memory
    /// only around its own requests, so this says when the walk came, not
    /// what the player holds.
    NoCredentials,
    /// Anything else, such as the game's memory refused to the app.
    Other,
}

/// What the running app knows that a scan does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Watch {
    /// The game log is found and its trades are being recorded, with none
    /// held back by a ledger that refused one.
    pub recording: bool,
    /// Whether the game is logged in to the signed-in warframe.market
    /// account; `None` when the log has named no account this run or no
    /// account is signed in.
    pub same_account: Option<bool>,
    /// When the log last said the inventory changed outside a trade (the
    /// inventory loaded, a return to the ship, which also ends a visit to
    /// Baro's relay, or a fusion), unix seconds; 0 when it has not this run.
    pub inventory_changed_at: i64,
    /// How the latest scan attempt failed, if it did.
    pub failed_attempt: Option<FailedAttempt>,
    /// Unix seconds.
    pub now: i64,
}

impl Watch {
    /// What `app` has watched this run.
    pub fn of<R: tauri::Runtime>(app: &tauri::AppHandle<R>) -> Self {
        use tauri::Manager;
        let recording = app
            .try_state::<crate::services::game_log::state::EeLogState>()
            .is_some_and(|log| {
                log.path().is_some()
                    && !matches!(
                        log.recording.state(),
                        crate::services::game_log::recording::RecordingState::Paused(_)
                    )
            });
        let same_account = app
            .try_state::<std::sync::Arc<crate::services::wfm::session::WfmSession>>()
            .and_then(|session| session.require_unlocked().ok())
            .and_then(|market| crate::services::game_log::reactions::playing_as(&market));
        Self {
            recording,
            same_account,
            inventory_changed_at: crate::services::game_log::reactions::inventory_changed_at(),
            failed_attempt: failed_attempt(super::acquisition::scan_state()),
            now: crate::services::unix_now(),
        }
    }
}

/// How the scan's `state` says its latest attempt failed.
fn failed_attempt(state: crate::services::diagnostics::ComponentState) -> Option<FailedAttempt> {
    use crate::services::diagnostics::{ComponentState, ProblemCode};
    match state {
        ComponentState::Failing {
            code: ProblemCode::CredentialsNotFound,
            ..
        } => Some(FailedAttempt::NoCredentials),
        ComponentState::Failing { .. } => Some(FailedAttempt::Other),
        ComponentState::Working | ComponentState::Unknown => None,
    }
}

/// The facts about the latest scan. Only a game scan counts: an imported
/// backup has no walk to follow trades from. Monitoring holds while the trade
/// allowance still follows the log from that scan, which it stops at a gap,
/// a new game log, a trade overlapping the scan or an app restart. The game
/// must not have said the inventory changed since the walk began
/// ([`Db::scan_window_start`]). A later attempt that found no credentials
/// leaves the scan standing: what it would have said, the log says
/// ([`FailedAttempt::NoCredentials`]).
pub fn facts(db: &Db, watch: &Watch) -> rusqlite::Result<EvidenceFacts> {
    let now = watch.now.saturating_mul(1000);
    let game_scan = db
        .list_snapshots(1)?
        .first()
        .is_some_and(|snapshot| snapshot.source == "memory");
    let Some((id, taken_at)) = db.latest_snapshot_stamp()?.filter(|_| game_scan) else {
        return Ok(EvidenceFacts {
            now,
            ..EvidenceFacts::default()
        });
    };
    let inventory_changed = match db.scan_window_start(id)? {
        Some(walk_from) => watch.inventory_changed_at >= walk_from,
        None => true,
    };
    let allowance = db.trade_allowance(watch.now)?;
    Ok(EvidenceFacts {
        scan: true,
        latest: true,
        attempt_failed: watch.failed_attempt == Some(FailedAttempt::Other),
        same_account: watch.same_account,
        inventory_changed,
        monitoring: watch.recording && allowance.monitoring && allowance.snapshot_id == Some(id),
        taken_at: Some(taken_at.saturating_mul(1000)),
        now,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::contracts::trading::{Observation, TradeEvent, TradeItem};
    use crate::persistence::SnapshotItem;
    use crate::services::game_log::eelog::LogPosition;
    use market_domain::holdings::{evidence, Evidence, Gap};

    /// Taken at a fixed midday: the trade allowance rolls over at 00:00 UTC,
    /// so a stamp from the real clock put these tests' trades across that
    /// reset whenever they ran in the last quarter hour of a UTC day.
    fn snapshot(db: &Db, slug: &str) -> i64 {
        snapshot_at(db, slug, "2026-06-15T12:00:00Z")
    }

    fn snapshot_at(db: &Db, slug: &str, taken: &str) -> i64 {
        db.insert_snapshot(
            "memory",
            Some(taken),
            None,
            &[SnapshotItem {
                slug: slug.into(),
                count: 1,
                leveled: 0,
            }],
        )
        .unwrap()
    }

    /// Log offsets in these tests are the unix seconds the line was written.
    fn position(session: &str, start: i64, end: i64, observed_after: i64) -> LogPosition {
        LogPosition {
            session: session.into(),
            start: start as u64,
            end: end as u64,
            observed_after,
        }
    }

    /// The trade allowance the scan of `id` starts following the log from,
    /// as a scan with the log found records it, its walk begun 30 s before
    /// its stamp.
    fn monitored(db: &Db, id: i64, taken: i64) {
        monitored_from(db, id, taken, Some(taken - 30));
    }

    /// [`monitored`], with the walk's start as the row keeps it.
    fn monitored_from(db: &Db, id: i64, taken: i64, started_at: Option<i64>) {
        let at = position("s", taken, taken, taken);
        let mut observation = Observation::scanned(
            "account".into(),
            id,
            &serde_json::json!({"TradesRemaining": 8}),
            Some(at.clone()),
            Some(at),
            taken - 30,
            taken,
        );
        observation.started_at = started_at;
        db.save_allowance(observation).unwrap();
    }

    fn trade_in(db: &Db, session: &str, at: i64, observed_after: i64, names: &[&str]) {
        let event = TradeEvent {
            partner: "p".into(),
            kind: "purchase".into(),
            plat: 10,
            items: names
                .iter()
                .map(|name| TradeItem {
                    name: (*name).into(),
                    qty: 1,
                    direction: "received".into(),
                })
                .collect(),
            log_stamp: Some(at.to_string()),
        };
        db.insert_trade(
            &event,
            at,
            &position(session, at, at + 1, observed_after),
            &[],
        )
        .unwrap();
    }

    fn trade(db: &Db, at: i64, observed_after: i64, names: &[&str]) {
        trade_in(db, "s", at, observed_after, names);
    }

    /// Everything that lets the scan stand: recording, the right account,
    /// nothing changed since its walk began.
    fn watching(taken: i64) -> Watch {
        Watch {
            recording: true,
            same_account: Some(true),
            inventory_changed_at: 0,
            failed_attempt: None,
            now: taken,
        }
    }

    /// A scan taken this run with the log followed since, and its stamp.
    fn followed(db: &Db) -> (i64, i64) {
        let id = snapshot(db, "/Lotus/A");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        monitored(db, id, taken);
        (id, taken)
    }

    fn judged(db: &Db, watch: &Watch) -> Evidence {
        evidence(&facts(db, watch).unwrap())
    }

    #[test]
    fn a_followed_scan_is_watched_until_a_day_old() {
        let db = Db::open_in_memory().unwrap();
        let (_, taken) = followed(&db);
        assert_eq!(judged(&db, &watching(taken)), Evidence::Watched);
        let later = |seconds: i64| Watch {
            now: taken + seconds,
            ..watching(taken)
        };
        assert_eq!(judged(&db, &later(24 * 3600)), Evidence::Watched);
        assert_eq!(judged(&db, &later(24 * 3600 + 1)), Evidence::WatchedOld);
    }

    #[test]
    fn no_game_scan_or_a_failed_attempt_says_nothing() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(judged(&db, &watching(0)), Evidence::None(Gap::NoScan));
        db.insert_snapshot(
            "import",
            Some("2026-06-15T12:00:00Z"),
            None,
            &[SnapshotItem {
                slug: "/Lotus/A".into(),
                count: 1,
                leveled: 0,
            }],
        )
        .unwrap();
        assert_eq!(judged(&db, &watching(0)), Evidence::None(Gap::NoScan));
        let (_, taken) = followed(&db);
        let failed = Watch {
            failed_attempt: Some(FailedAttempt::Other),
            ..watching(taken)
        };
        assert_eq!(judged(&db, &failed), Evidence::None(Gap::AttemptFailed));
    }

    #[test]
    fn only_a_walk_without_credentials_is_read_as_one() {
        use crate::services::diagnostics::{ComponentState, Problem, ProblemCode};
        let failing = |code| failed_attempt(ComponentState::from(Problem::new(code)));
        assert_eq!(
            failing(ProblemCode::CredentialsNotFound),
            Some(FailedAttempt::NoCredentials)
        );
        assert_eq!(
            failing(ProblemCode::PermissionDenied),
            Some(FailedAttempt::Other)
        );
        assert_eq!(
            failed_attempt(ComponentState::from(Problem::with_status(
                ProblemCode::EndpointRejected,
                403
            ))),
            Some(FailedAttempt::Other)
        );
        assert_eq!(failed_attempt(ComponentState::Working), None);
        assert_eq!(failed_attempt(ComponentState::Unknown), None);
    }

    // Scenario: a scan on the return to the ship, then the next automatic
    // walk comes after the credentials left the game's memory. The scan
    // still says what the player holds unless the log says otherwise.
    #[test]
    fn a_walk_that_found_no_credentials_leaves_the_scan_standing() {
        let db = Db::open_in_memory().unwrap();
        let (_, taken) = followed(&db);
        let after = |failed_attempt, inventory_changed_at| Watch {
            failed_attempt,
            inventory_changed_at,
            now: taken + 300,
            ..watching(taken)
        };
        let no_credentials = Some(FailedAttempt::NoCredentials);
        assert_eq!(judged(&db, &after(no_credentials, 0)), Evidence::Watched);
        assert_eq!(
            judged(&db, &after(no_credentials, taken + 200)),
            Evidence::None(Gap::InventoryChanged)
        );
        assert_eq!(
            judged(&db, &after(Some(FailedAttempt::Other), 0)),
            Evidence::None(Gap::AttemptFailed),
            "a refused grant still stops every verdict"
        );
    }

    // Scenario: the player scans late in the UTC day, trades either side of
    // the reset, and opens My orders after it. The reset changes the trade
    // allowance, not what the inventory holds.
    #[test]
    fn a_scan_still_holds_after_the_utc_reset() {
        let db = Db::open_in_memory().unwrap();
        let id = snapshot_at(&db, "/Lotus/A", "2026-06-15T23:50:00Z");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        monitored(&db, id, taken);
        trade(&db, taken + 300, taken + 300, &["Nikana Prime Blade"]);
        let after_reset = Watch {
            now: taken + 1800,
            ..watching(taken)
        };
        assert_ne!(after_reset.now.div_euclid(86_400), taken.div_euclid(86_400));
        assert_eq!(judged(&db, &after_reset), Evidence::Watched);
    }

    // Scenario: a trade the log saw open at 23:59:59 completes after the
    // reset. Which day's allowance it spent is unknown, so the allowance stops
    // following the log: the scan's verdicts are ones to check.
    #[test]
    fn a_trade_straddling_the_utc_reset_ends_the_watch() {
        let db = Db::open_in_memory().unwrap();
        let id = snapshot_at(&db, "/Lotus/A", "2026-06-15T23:50:00Z");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        monitored(&db, id, taken);
        let midnight = (taken.div_euclid(86_400) + 1) * 86_400;
        trade(&db, midnight + 5, midnight - 1, &["Nikana Prime Blade"]);
        let after_reset = Watch {
            now: midnight + 600,
            ..watching(taken)
        };
        assert_eq!(judged(&db, &after_reset), Evidence::Unwatched);
    }

    // Scenario: the game log is not found (a custom Proton prefix), the
    // player buys a part in game and lists it on the website. With no trade
    // recorded, the scan may call it unowned: a verdict to check, never a
    // one-click fix.
    #[test]
    fn a_scan_is_unwatched_unless_every_trade_since_it_was_recorded() {
        let db = Db::open_in_memory().unwrap();
        let id = snapshot(&db, "/Lotus/A");
        let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
        // The log was not found when the scan was taken, so nothing follows it.
        db.save_allowance(Observation::scanned(
            "account".into(),
            id,
            &serde_json::json!({"TradesRemaining": 8}),
            None,
            None,
            taken,
            taken,
        ))
        .unwrap();
        assert_eq!(judged(&db, &watching(taken)), Evidence::Unwatched);

        // Followed, then recording stops: a trade may be held or unread.
        monitored(&db, id, taken);
        assert_eq!(judged(&db, &watching(taken)), Evidence::Watched);
        let paused = Watch {
            recording: false,
            ..watching(taken)
        };
        assert_eq!(judged(&db, &paused), Evidence::Unwatched);

        // A gap in the log, or a new game run's log, ends the following.
        db.allowance_gap("the game log could not be read").unwrap();
        assert_eq!(judged(&db, &watching(taken)), Evidence::Unwatched);
        monitored(&db, id, taken);
        trade_in(&db, "next-game", taken + 60, taken, &["Nikana Prime Blade"]);
        assert_eq!(judged(&db, &watching(taken)), Evidence::Unwatched);

        // The allowance follows a different scan.
        monitored(&db, id + 1, taken);
        assert_eq!(judged(&db, &watching(taken)), Evidence::Unwatched);
    }

    // Scenario: the app restarts, and the restored scan is followed by a
    // log nobody watched while the app was closed.
    #[test]
    fn a_scan_followed_by_another_app_run_is_unwatched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("db.sqlite");
        let taken = {
            let db = Db::open(&path).unwrap();
            followed(&db).1
        };
        let db = Db::open(&path).unwrap();
        assert_eq!(judged(&db, &watching(taken)), Evidence::Unwatched);
        let a_day_on = Watch {
            now: taken + 2 * 24 * 3600,
            ..watching(taken)
        };
        assert_eq!(judged(&db, &a_day_on), Evidence::Unwatched);
    }

    // Scenario: Baro week. The player scans, buys two Primed Flow from Baro
    // and returns to the ship, then raises the listing on the website. No
    // trade says so; the log's return to the ship does.
    #[test]
    fn a_scan_says_nothing_once_the_game_says_the_inventory_changed() {
        let db = Db::open_in_memory().unwrap();
        let (id, taken) = followed(&db);
        let since = |changed: i64| Watch {
            inventory_changed_at: changed,
            ..watching(taken)
        };
        let changed = Evidence::None(Gap::InventoryChanged);
        // Before the walk began: the scan saw it.
        assert_eq!(judged(&db, &since(taken - 31)), Evidence::Watched);
        // During the walk or after it.
        assert_eq!(judged(&db, &since(taken - 30)), changed);
        assert_eq!(judged(&db, &since(taken + 600)), changed);
        // A row an older build saved keeps no walk start, so the whole walk
        // margin counts.
        monitored_from(&db, id, taken, None);
        assert_eq!(judged(&db, &since(taken - 120)), changed);
    }

    // Scenario: the player switches to an alt account and scans it, as the
    // account-switch notice asks; the listings are the main account's.
    #[test]
    fn another_accounts_scan_says_nothing_and_an_unknown_ones_is_unwatched() {
        let db = Db::open_in_memory().unwrap();
        let (_, taken) = followed(&db);
        let playing = |same_account| Watch {
            same_account,
            ..watching(taken)
        };
        assert_eq!(
            judged(&db, &playing(Some(false))),
            Evidence::None(Gap::OtherAccount)
        );
        assert_eq!(judged(&db, &playing(None)), Evidence::Unwatched);
    }
}
