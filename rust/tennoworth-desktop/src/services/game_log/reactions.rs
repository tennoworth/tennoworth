//! What the app does the moment the game log reports something
//! ([`super::signals`]). Each reaction only reads the game and the app's own
//! state; nothing here sends input to the game.

use std::collections::BTreeSet;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Mutex;

use tauri::{AppHandle, Manager};

use super::eelog::Earlier;
use super::signals::{classify, GameSignal};
use crate::persistence::Db;
use crate::services::inventory::auto_scan::{AutoScanState, Nudge, TradeActivity};

/// Setting key: a fingerprint of the account the game last logged in to.
/// Never the name itself.
const LAST_LOGIN: &str = "game-login-v1";

/// The account the game is logged in to this run, as [`account_key`] of its
/// name; `None` until the log names one.
static PLAYING_AS: Mutex<Option<String>> = Mutex::new(None);

/// When the log last showed a fusion confirmed, in unix seconds; 0 when it has
/// not this run.
static FUSED_AT: AtomicI64 = AtomicI64::new(0);

/// When the log last said the inventory changed outside a trade, in unix
/// seconds; 0 when it has not this run.
static INVENTORY_CHANGED_AT: AtomicI64 = AtomicI64::new(0);

/// When the latest scan this run began its walk, unix seconds; 0 before one.
static WALK_BEGAN: AtomicI64 = AtomicI64::new(0);

/// A scan began walking memory at `started_at` (unix seconds): the next
/// inventory change is the one that ends what it vouches for.
pub fn note_scan_walk(started_at: i64) {
    WALK_BEGAN.fetch_max(started_at, Ordering::SeqCst);
}

/// The log said the inventory changed outside a trade, so the latest scan no
/// longer vouches for what the player holds (no payload).
pub const EVENT_INVENTORY_CHANGED: &str = "inventory-changed";

/// When the log last said the inventory changed outside a trade: it loaded,
/// the player returned to the ship (from a mission, where relics crack and
/// drops land, or from a relay, where Baro sells), or a fusion was
/// confirmed. Unix seconds; 0 when it has not this run. A scan from before
/// then no longer says what the player owns.
pub fn inventory_changed_at() -> i64 {
    INVENTORY_CHANGED_AT.load(Ordering::SeqCst)
}

/// Note when `signal` says the inventory changed outside a trade. Whether
/// to announce it: only the first change since the walk that began at
/// `walk_began` (or this run's first) moves what the scan vouches for, and
/// each announcement costs a read of the orders.
fn note_inventory_change(signal: &GameSignal<'_>, now: i64, walk_began: i64) -> bool {
    if !matches!(
        signal,
        GameSignal::InventorySynced | GameSignal::ReturningToShip | GameSignal::FusionConfirmed
    ) {
        return false;
    }
    let before = INVENTORY_CHANGED_AT.fetch_max(now, Ordering::SeqCst);
    before == 0 || before < walk_began
}

/// A fingerprint of an in-game name: only its letters and digits, lowercased,
/// so the platform glyph the game appends to a name drops out.
fn account_key(name: &str) -> String {
    let core: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect();
    wfm_trading::identity::local_fingerprint("tennoworth-game-account-v1", core.as_bytes())
}

/// Whether the game is logged in to the account `market` signs in to, by the
/// in-game name warframe.market has for it. Without one, the market's slug
/// stands in, which only differs from the name in letter case and
/// punctuation. `None` when the log has not named an account this run.
pub fn playing_as(market: &wfm_trading::orders::listing::Unlocked) -> Option<bool> {
    let name = market.ingame_name.as_deref().unwrap_or(&market.username);
    crate::poison::guard(&PLAYING_AS)
        .as_deref()
        .map(|playing| playing == account_key(name))
}

/// When the log last showed a fusion confirmed, in unix seconds; 0 when it has
/// not this run. Only a fusion moves a copy between ranks: closing the mod
/// station, the commonest visit, often fuses nothing, and treating it as a
/// rank change would hold back every rank-less sale until the next scan.
pub fn fused_at() -> i64 {
    FUSED_AT.load(Ordering::SeqCst)
}

/// Note when `signal` shows a fusion.
fn note_fusion(signal: &GameSignal<'_>, now: i64) {
    if matches!(signal, GameSignal::FusionConfirmed) {
        FUSED_AT.store(now, Ordering::SeqCst);
    }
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
    if note_inventory_change(
        &signal,
        crate::services::unix_now(),
        WALK_BEGAN.load(Ordering::SeqCst),
    ) {
        let _ = tauri::Emitter::emit(app, EVENT_INVENTORY_CHANGED, ());
    }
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
            note_fusion(&signal, crate::services::unix_now());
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

/// Hand on what the log said before the app started ([`Earlier`]). A fusion
/// then still makes an older scan's ranks doubtful. The login and the
/// trade dialog still open are news only while the game runs: a log from a
/// session that already ended names the account it was, which must not read
/// as a switch away from the one the player went back to, nor check a trade
/// nobody is making. `live_line` takes a line as if it had just been read, and
/// `offer` the trade on offer.
pub fn earlier(
    earlier: Earlier,
    game_running: bool,
    mut live_line: impl FnMut(&str),
    offer: impl FnOnce(crate::contracts::trading::TradeEvent),
) {
    if let Some(at) = earlier.fused_at {
        FUSED_AT.fetch_max(at, Ordering::SeqCst);
    }
    if game_running {
        if let Some(line) = &earlier.login {
            live_line(line);
        }
        if let Some(trade) = earlier.offer {
            offer(trade);
        }
        return;
    }
    if let Some(GameSignal::LoggedIn(name)) = earlier.login.as_deref().and_then(classify) {
        *crate::poison::guard(&PLAYING_AS) = Some(account_key(name));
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

    /// Held by every test that sets the account or the fusion time, which the
    /// whole process shares.
    static SHARED: Mutex<()> = Mutex::new(());

    fn market(username: &str, ingame_name: Option<&str>) -> wfm_trading::orders::listing::Unlocked {
        wfm_trading::orders::listing::Unlocked {
            jwt: String::new(),
            username: username.into(),
            ingame_name: ingame_name.map(str::to_string),
            platform: "pc".into(),
            catalog: Default::default(),
            id_to_item: Default::default(),
        }
    }

    #[test]
    fn only_a_different_account_after_a_known_one_is_a_switch() {
        assert!(!switched(None, "a"));
        assert!(!switched(Some("a"), "a"));
        assert!(switched(Some("a"), "b"));
    }

    /// A log from a game session that already ended names the account it was
    /// played on, and nothing more: no switch, and no trade check.
    #[test]
    fn an_earlier_login_is_news_only_while_the_game_runs() {
        let _shared = crate::poison::guard(&SHARED);
        let logged_in = "13.580 Sys [Info]: Logged in Earlier_Alt";
        let earlier = || Earlier {
            login: Some(logged_in.into()),
            fused_at: None,
            offer: Some(crate::contracts::trading::TradeEvent {
                partner: "Buyer".into(),
                kind: "sale".into(),
                plat: 45,
                items: Vec::new(),
                log_stamp: None,
            }),
        };
        super::earlier(
            earlier(),
            false,
            |line| panic!("{line} handled as live"),
            |_| panic!("a closed game's dialog offered"),
        );
        assert_eq!(playing_as(&market("earlier_alt", None)), Some(true));

        let mut lines = Vec::new();
        let mut offered = Vec::new();
        super::earlier(
            earlier(),
            true,
            |line| lines.push(line.to_string()),
            |trade| offered.push(trade.partner),
        );
        assert_eq!(lines, [logged_in]);
        assert_eq!(offered, ["Buyer"]);
    }

    /// A fusion before the app started still makes an older scan's ranks
    /// doubtful, whether or not the game still runs.
    #[test]
    fn an_earlier_fusion_counts() {
        let _shared = crate::poison::guard(&SHARED);
        let at = 4_000_000_000;
        super::earlier(
            Earlier {
                fused_at: Some(at),
                ..Earlier::default()
            },
            false,
            |_| {},
            |_| {},
        );
        assert_eq!(fused_at(), at);
    }

    #[test]
    fn only_a_confirmed_fusion_counts_as_ranks_changing() {
        let _shared = crate::poison::guard(&SHARED);
        note_fusion(&GameSignal::ModStationClosed, 1_000);
        assert_ne!(fused_at(), 1_000);
        note_fusion(&GameSignal::FusionConfirmed, 2_000);
        assert_eq!(fused_at(), 2_000);
    }

    #[test]
    fn an_inventory_load_a_return_to_ship_or_a_fusion_marks_the_inventory_changed() {
        let _shared = crate::poison::guard(&SHARED);
        let base = inventory_changed_at() + 1_000;
        for (i, signal) in [
            GameSignal::InventorySynced,
            GameSignal::ReturningToShip,
            GameSignal::FusionConfirmed,
        ]
        .iter()
        .enumerate()
        {
            let at = base + i as i64;
            // A scan walked in the same second as each: its first change is announced.
            assert!(
                note_inventory_change(signal, at, at),
                "{} is announced",
                signal.kind()
            );
            assert_eq!(inventory_changed_at(), at, "{}", signal.kind());
            assert!(
                !note_inventory_change(signal, at, at),
                "{} again before the next scan changes nothing",
                signal.kind()
            );
        }
        // Nothing moves copies here, and a late note never moves the time back.
        let last = inventory_changed_at();
        for signal in [
            GameSignal::ModStationClosed,
            GameSignal::TradeWindow(true),
            GameSignal::GameFocus(true),
        ] {
            assert!(
                !note_inventory_change(&signal, last + 10, last + 5),
                "{}",
                signal.kind()
            );
        }
        note_inventory_change(&GameSignal::InventorySynced, last - 10, 0);
        assert_eq!(inventory_changed_at(), last);
    }

    #[test]
    fn the_game_account_is_matched_by_the_markets_in_game_name() {
        let _shared = crate::poison::guard(&SHARED);
        // The game appends a platform glyph to the name it logs.
        *crate::poison::guard(&PLAYING_AS) = Some(account_key("Tenno-One\u{e000}"));
        assert_eq!(
            playing_as(&market("tenno_one", Some("Tenno-One"))),
            Some(true)
        );
        // A slug kept from an earlier name does not hide the account.
        assert_eq!(
            playing_as(&market("old_name", Some("Tenno-One"))),
            Some(true)
        );
        assert_eq!(
            playing_as(&market("tenno_one", Some("TennoTwo"))),
            Some(false)
        );
        // Without an in-game name, the slug stands in.
        assert_eq!(playing_as(&market("tenno_one", None)), Some(true));
        assert_eq!(playing_as(&market("tenno_two", None)), Some(false));
    }
}
