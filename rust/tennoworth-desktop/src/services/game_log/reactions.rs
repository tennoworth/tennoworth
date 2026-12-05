//! What the app does the moment the game log reports something
//! ([`super::signals`]). Each reaction only reads the game and the app's own
//! state; nothing here sends input to the game.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use super::signals::{classify, GameSignal};
use crate::persistence::Db;
use crate::services::inventory::auto_scan::{AutoScanState, Nudge, TradeActivity};

/// Setting key: a fingerprint of the account the game last logged in to.
/// Never the name itself.
const LAST_LOGIN: &str = "game-login-v1";

/// The account the game is logged in to this run, as [`account_key`] of its
/// name; `None` until the log names one.
static PLAYING_AS: Mutex<Option<String>> = Mutex::new(None);

/// When the log last showed ranks changing (a fusion, or the mod station
/// closing), in unix seconds; 0 when it has not this run.
static RANKS_CHANGED_AT: AtomicI64 = AtomicI64::new(0);

/// A fingerprint that a game name and the market login it belongs to share:
/// warframe.market derives its slug from the in-game name, so only letters and
/// digits, lowercased, are compared. The platform glyph the game appends to a
/// name drops out the same way.
fn account_key(name: &str) -> String {
    let core: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    wfm_trading::identity::local_fingerprint("tennoworth-game-account-v1", core.as_bytes())
}

/// Whether the game is logged in to the account the market login `username`
/// belongs to: `None` when the log has not named one this run.
pub fn playing_as(username: &str) -> Option<bool> {
    crate::poison::guard(&PLAYING_AS)
        .as_deref()
        .map(|playing| playing == account_key(username))
}

/// When the log last showed ranks changing, in unix seconds; 0 when it has not
/// this run.
pub fn ranks_changed_at() -> i64 {
    RANKS_CHANGED_AT.load(Ordering::SeqCst)
}

/// Signal kinds already reported this run.
static SEEN: Mutex<BTreeSet<&'static str>> = Mutex::new(BTreeSet::new());

/// Say once per run, on stderr, that a kind of signal was seen, without the
/// names some carry. Several patterns come from one sampled session, so this
/// is how ordinary play confirms they still match.
fn report_first(kind: &'static str) {
    if crate::poison::guard(&SEEN).insert(kind) {
        eprintln!(
            "tennoworth: game log signal first seen: {kind} (at {})",
            crate::services::unix_now()
        );
    }
}

/// React to one log line. Runs on the tailer's thread, so anything slow goes
/// to a thread of its own.
pub fn react(app: &AppHandle, line: &str) {
    let Some(signal) = classify(line) else {
        return;
    };
    report_first(signal.kind());
    let scanner = app.try_state::<AutoScanState>();
    match signal {
        GameSignal::InventorySynced => {
            if let Some(scanner) = scanner {
                scanner.note(Nudge::InventorySynced);
            }
        }
        GameSignal::ReturningToShip => {
            if let Some(scanner) = scanner {
                scanner.note(Nudge::ReturningToShip);
            }
        }
        GameSignal::FusionConfirmed | GameSignal::ModStationClosed => {
            RANKS_CHANGED_AT.store(crate::services::unix_now(), Ordering::SeqCst);
            if let Some(scanner) = scanner {
                scanner.note(Nudge::Fusion);
            }
        }
        GameSignal::TradeWindow(open) | GameSignal::TradingPost(open) => {
            if let Some(scanner) = scanner {
                scanner.trade_activity(match open {
                    true => TradeActivity::Opened,
                    false => TradeActivity::Closed,
                });
            }
            if open {
                crate::services::trading::trade_check::trade_starting(app);
            }
        }
        GameSignal::SquadMemberLeft => {
            if let Some(scanner) = scanner {
                scanner.trade_activity(TradeActivity::PartnerLeft);
            }
        }
        GameSignal::LoggedIn(name) => logged_in(app, name),
        // The tailer reads the language for trade recording, and the overlay
        // reads focus for its cards.
        GameSignal::Language(_) | GameSignal::GameFocus(_) => {}
    }
}

/// Whether a login is a different account from the one before it. The first
/// login this app ever sees is not a switch.
fn switched(previous: Option<&str>, current: &str) -> bool {
    previous.is_some_and(|previous| previous != current)
}

/// The game logged in. On a different account than last time, what the app
/// knows about the last one no longer applies: its trades left today are
/// dropped at once, and the inventory scan that follows the login replaces
/// its inventory. Without automatic scanning the player is asked to scan.
fn logged_in(app: &AppHandle, name: &str) {
    *crate::poison::guard(&PLAYING_AS) = Some(account_key(name));
    let Some(db) = app.try_state::<Db>() else {
        return;
    };
    let current = wfm_trading::identity::local_fingerprint(
        "tennoworth-game-login-v1",
        name.to_lowercase().as_bytes(),
    );
    let previous = db.get_setting(LAST_LOGIN).ok().flatten();
    if let Err(e) = db.set_setting(LAST_LOGIN, &current) {
        eprintln!("tennoworth: could not remember the game login: {e}");
    }
    if !switched(previous.as_deref(), &current) {
        return;
    }
    if let Err(e) = db.clear_allowance() {
        eprintln!("tennoworth: could not drop the last account's trades left: {e}");
    }
    let _ = tauri::Emitter::emit(app, super::allowance::EVENT_ALLOWANCE_CHANGED, ());
    let scanning = app
        .try_state::<AutoScanState>()
        .is_some_and(|scanner| scanner.settings().enabled);
    if !scanning {
        let now = crate::services::unix_now();
        crate::services::notifications::send(
            app,
            crate::services::notifications::Candidate::once(
                format!("account-switch:{now}"),
                "trades",
                "Logged in to another account".into(),
                "Sell still shows the last account's inventory. Scan the game to see this one."
                    .into(),
                "sell",
                now,
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_different_account_after_a_known_one_is_a_switch() {
        assert!(!switched(None, "a"));
        assert!(!switched(Some("a"), "a"));
        assert!(switched(Some("a"), "b"));
    }

    #[test]
    fn a_game_name_matches_the_market_slug_made_from_it() {
        assert_eq!(account_key("Tenno-One_2"), account_key("tenno_one_2"));
        assert_eq!(account_key("TennoOne\u{e000}"), account_key("tennoone"));
        assert_ne!(account_key("TennoOne"), account_key("TennoTwo"));
    }
}
