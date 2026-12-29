//! Listing caps. One definition for every place that enforces them: the listing
//! plan and order edits in `wfm-trading`, the desktop's own pre-checks, and trade
//! session selection here. The web bindings carry the values to
//! `frontend/src/domain/limits.ts`, so the UI can refuse an out-of-range value
//! before the round trip; both sides assert `tests/fixtures/limits.json`.

/// Items in one listing batch.
pub const MAX_PLAN_ITEMS: usize = 50;

/// Items per single in-game trade: six slots per side in Warframe's trade
/// window. WFM rejects a larger `perTrade` with `app.field.tooBig` (verified on
/// a real relic listing, May 2026).
pub const MAX_PER_TRADE: u32 = 6;

/// Most copies one trade of an item may move: a bulk-tradable item fills the
/// trade window, any other goes one at a time.
pub const fn max_lot(bulk: bool) -> u32 {
    if bulk {
        MAX_PER_TRADE
    } else {
        1
    }
}

/// A sell priced this many times under the item's clearing price is refused as a
/// likely wrong item: a slug that resolved to a cheaper item than the one the
/// player meant.
pub const SLUG_MISMATCH_RATIO: u32 = 3;

/// Lowest price a listing may ask, per unit.
pub const MIN_PLATINUM: u32 = 5;

/// Highest price, per unit and per lot. Matches WFM's own UI cap. It was 999
/// once, which silently blocked maxed Arcanes and Galvanized mods that really
/// sell for 1500-2500p.
pub const MAX_PLATINUM: u32 = 3000;

/// Most copies a protection can hold back: the global keep-copies setting and
/// each per-item reserve.
pub const MAX_PROTECTED: u32 = 1_000_000;

/// Prices one live check reads from WFM per call, at its three requests a
/// second. Checking every price in the game is the market snapshot's job; a
/// player with more listings than this has them read in turns.
pub const MAX_LIVE_QUERIES: usize = 100;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn listing_limits_match_the_shared_fixture() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/limits.json"))
                .expect("parse the limits fixture");
        assert_eq!(fixture["max_plan_items"], MAX_PLAN_ITEMS);
        assert_eq!(fixture["max_per_trade"], MAX_PER_TRADE);
        assert_eq!(fixture["min_platinum"], MIN_PLATINUM);
        assert_eq!(fixture["max_platinum"], MAX_PLATINUM);
        assert_eq!(fixture["max_protected"], MAX_PROTECTED);
        assert_eq!(fixture["max_live_queries"], MAX_LIVE_QUERIES);
        assert_eq!(fixture["max_lot"]["bulk"], max_lot(true));
        assert_eq!(fixture["max_lot"]["single"], max_lot(false));
    }
}
