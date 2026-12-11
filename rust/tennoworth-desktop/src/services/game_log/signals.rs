//! What EE.log says about the game beyond trades, as signals the app can act
//! on the moment they happen instead of on its next scheduled scan.
//!
//! Every pattern below was read from a real log. Several are the game's debug
//! output (`DBG: HudVis`), which an update can drop or reword, so most
//! consumers treat a missing signal as "nothing happened": the scheduled scan
//! and the user's own actions still cover it. One consumer depends on them for
//! safety: the scan evidence (`inventory::evidence::facts`) vouches for a scan
//! only while no signal says the inventory changed since it, and the order
//! verdicts offer "not owned" and quantity fixes on that trust. A pattern that stops
//! matching there leaves stale evidence in force, so an edit to the
//! inventory-change patterns (return to ship, inventory sync, fusion) needs
//! that check's tests run too.
//! Matching is by substring, because the game sometimes glues several
//! timestamps to the front of one line.

/// One thing the game reported.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GameSignal<'a> {
    /// The player's account logged in, under this name.
    LoggedIn(&'a str),
    /// The game's interface language, as the log names it (`_en`, `_de`, …).
    Language(&'a str),
    /// The game finished loading the account inventory from the server: at
    /// login, and again on returning to the ship. A scan now reads it whole.
    InventorySynced,
    /// The player is returning to the ship, from a mission or a hub. The
    /// inventory load usually follows; this stands in when it does not.
    ReturningToShip,
    /// The mod station closed: ranks may have changed through a fusion the
    /// log did not name, and equipping changes which copies are free to sell.
    ModStationClosed,
    /// The game asked to confirm a fusion: a mod or arcane is being ranked up,
    /// which changes which ranks are owned. The dialog names no item.
    FusionConfirmed,
    /// The trade window opened (`true`) or closed.
    TradeWindow(bool),
    /// The dojo's trading post opened (`true`) to pick a partner, or closed.
    /// It closes as the trade window opens.
    TradingPost(bool),
    /// Someone left the squad. After a trade, the buyer leaving; who it was
    /// is not kept.
    SquadMemberLeft,
    /// The game window gained (`true`) or lost focus.
    GameFocus(bool),
}

/// The signal a line carries, if any.
pub fn classify(line: &str) -> Option<GameSignal<'_>> {
    if let Some(name) = after(line, "Sys [Info]: Logged in ") {
        return non_empty(name.trim()).map(GameSignal::LoggedIn);
    }
    if let Some(language) = after(line, "Sys [Info]: Using language: ") {
        return non_empty(language.trim()).map(GameSignal::Language);
    }
    if line.contains("Sys [Info]: OnInventoryResults completed in") {
        return Some(GameSignal::InventorySynced);
    }
    if line.contains("Background.lua: return to ship") {
        return Some(GameSignal::ReturningToShip);
    }
    if line.contains("DiegeticArtifactCards.lua: DBG: HudVis 0") {
        return Some(GameSignal::ModStationClosed);
    }
    if line.contains("Dialog::CreateOkCancel(description=Applying this fusion will cost") {
        return Some(GameSignal::FusionConfirmed);
    }
    if let Some(shown) = after(line, "Trade.lua: DBG: HudVis ") {
        return flag(shown).map(GameSignal::TradeWindow);
    }
    if let Some(shown) = after(line, "TradingPost.lua: DBG: HudVis ") {
        return flag(shown).map(GameSignal::TradingPost);
    }
    if line.contains("Net [Info]: RemoveSquadMember: ") {
        return Some(GameSignal::SquadMemberLeft);
    }
    if let Some(active) = after(line, "WM_ACTIVATEAPP ") {
        return flag(active).map(GameSignal::GameFocus);
    }
    None
}

impl GameSignal<'_> {
    /// The signal's kind, without the names some carry.
    pub fn kind(&self) -> &'static str {
        match self {
            GameSignal::LoggedIn(_) => "logged in",
            GameSignal::Language(_) => "language",
            GameSignal::InventorySynced => "inventory loaded",
            GameSignal::ReturningToShip => "returning to ship",
            GameSignal::ModStationClosed => "mod station closed",
            GameSignal::FusionConfirmed => "fusion confirmed",
            GameSignal::TradeWindow(true) => "trade window opened",
            GameSignal::TradeWindow(false) => "trade window closed",
            GameSignal::TradingPost(true) => "trading post opened",
            GameSignal::TradingPost(false) => "trading post closed",
            GameSignal::SquadMemberLeft => "squad member left",
            GameSignal::GameFocus(_) => "game focus",
        }
    }
}

/// Whether trades can be read from a game in this language. The trade reader
/// matches the game's English dialog text, and no other language has been
/// sampled.
pub fn trades_readable_in(language: &str) -> bool {
    language == "_en"
}

#[allow(
    clippy::string_slice,
    reason = "the index comes from find on the same string and the marker is ASCII"
)]
fn after<'a>(line: &'a str, marker: &str) -> Option<&'a str> {
    line.find(marker).map(|i| &line[i + marker.len()..])
}

fn non_empty(s: &str) -> Option<&str> {
    (!s.is_empty()).then_some(s)
}

fn flag(s: &str) -> Option<bool> {
    match s.trim() {
        "1" => Some(true),
        "0" => Some(false),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Line shapes from a real session, with player names replaced.
    #[test]
    fn real_lines_classify() {
        let cases = [
            (
                "13.580 Sys [Info]: Logged in Tenno123",
                Some(GameSignal::LoggedIn("Tenno123")),
            ),
            (
                "2.195 Sys [Info]: Using language: _en",
                Some(GameSignal::Language("_en")),
            ),
            (
                "14.505 Sys [Info]: OnInventoryResults completed in 324ms",
                Some(GameSignal::InventorySynced),
            ),
            (
                "14.181 Sys [Info]: OnInventoryResults, body size=1445912",
                None,
            ),
            (
                "8609.308 Script [Info]: Dialog.lua: Dialog::CreateOkCancel(description=Applying this fusion will cost:",
                Some(GameSignal::FusionConfirmed),
            ),
            (
                "9778.970 Script [Info]: Trade.lua: DBG: HudVis 1",
                Some(GameSignal::TradeWindow(true)),
            ),
            (
                "9800.640 Script [Info]: Trade.lua: DBG: HudVis 0",
                Some(GameSignal::TradeWindow(false)),
            ),
            (
                "9775.406 Script [Info]: TradingPost.lua: DBG: HudVis 1",
                Some(GameSignal::TradingPost(true)),
            ),
            (
                "9778.969 Script [Info]: TradingPost.lua: DBG: HudVis 0",
                Some(GameSignal::TradingPost(false)),
            ),
            (
                "9827.266 Net [Info]: RemoveSquadMember: Buyer_1\u{e000}, squadCount=1",
                Some(GameSignal::SquadMemberLeft),
            ),
            // Chat and squad joins are not read: who the buyer is changes
            // nothing the app checks.
            (
                "9648.481 Script [Info]: ChatRedux.lua: Chat: Filters for FBuyer_1:",
                None,
            ),
            (
                "9755.653 Net [Info]: AddSquadMember: Buyer_1\u{e000}, mm=97CF994AB4B63C37FBFE154F, squadCount=2",
                None,
            ),
            (
                "445.102 Sys [Info]: WM_ACTIVATEAPP 0",
                Some(GameSignal::GameFocus(false)),
            ),
            (
                "9650.742 Net [Info]: 9660.456 Net [Info]: WM_ACTIVATEAPP 1",
                Some(GameSignal::GameFocus(true)),
            ),
            (
                "8561.371 Script [Info]: DiegeticArtifactCards.lua: DBG: HudVis 1",
                None,
            ),
            (
                "8628.035 Script [Info]: DiegeticArtifactCards.lua: DBG: HudVis 0",
                Some(GameSignal::ModStationClosed),
            ),
            (
                "9741.539 Script [Info]: Background.lua: return to ship: initial sync",
                Some(GameSignal::ReturningToShip),
            ),
            ("Sys [Info]: Logged in ", None),
            ("Trade.lua: DBG: HudVis 2", None),
        ];
        for (line, expected) in cases {
            assert_eq!(classify(line), expected, "{line}");
        }
    }

    #[test]
    fn only_an_english_game_has_readable_trades() {
        assert!(trades_readable_in("_en"));
        assert!(!trades_readable_in("_de"));
        assert!(!trades_readable_in(""));
    }
}
