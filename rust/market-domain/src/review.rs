//! What the listing review says about the batch it is about to send: each
//! row's price against the 48-hour average and the live book. The review calls
//! it through `market-domain-web` on every edit; the page only renders it.
//!
//! A row's price is judged against the player's own price rule and tolerance,
//! the same target My orders' health check uses, so the price "Use live" sets
//! is never the price the review flags, and a listing sent at it is not
//! flagged by the health check the moment it lands.

use crate::limits::MIN_PLATINUM;
use crate::listing::{
    price_from_rule, reasonable_lowest_ask, LiveAskRead, LiveBook, PriceEvidence, PriceRule,
};
use crate::math::sell_priority::{clearing_price, PricedEntry};
use crate::page::{self, deserialize_by_reading};
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

/// How far, as a share of the 48-hour average, a price may sit from it before
/// the review asks for a second look.
pub const PRICE_OFF_BAND: f64 = 0.3;

/// The snapshot figures a Trade Session row's clearing price reads.
#[derive(Debug, Clone, Default, TS)]
#[ts(optional_fields = nullable)]
pub struct SessionMarket {
    pub vol: Option<f64>,
    pub avg: Option<f64>,
    pub median_now: Option<f64>,
    pub median_90d: Option<f64>,
}

impl SessionMarket {
    fn read(v: &Value) -> Self {
        Self {
            vol: page::number(v, "vol"),
            avg: page::number(v, "avg"),
            median_now: page::number(v, "median_now"),
            median_90d: page::number(v, "median_90d"),
        }
    }
}

/// One review row's price and what is known about its market.
#[derive(Debug, Clone, TS)]
#[ts(optional_fields = nullable)]
pub struct VerdictRow {
    /// The per-copy price the row would list at.
    #[ts(type = "number")]
    pub platinum: Option<f64>,
    /// The 48-hour average, `0` when unknown.
    #[ts(type = "number")]
    pub avg: Option<f64>,
    /// The snapshot figures of the row's rank the rule can start from.
    pub evidence: Option<PriceEvidence>,
    /// What the live-ask read judges a troll undercut against.
    pub median: Option<f64>,
    /// The row's live check; `null` before one.
    pub live: Option<LiveBook>,
    /// A Trade Session row: its plan priced it, so the rule does not move it.
    #[ts(optional, as = "Option<bool>")]
    pub session: bool,
    /// A Trade Session row's snapshot figures: its plan priced it from the
    /// clearing price, so a live ask re-prices it the same way.
    pub session_market: Option<SessionMarket>,
}

impl VerdictRow {
    fn read(v: &Value) -> Self {
        Self {
            platinum: page::number(v, "platinum"),
            avg: page::number(v, "avg"),
            evidence: page::object(v, "evidence").map(PriceEvidence::read),
            median: page::number(v, "median"),
            live: page::object(v, "live").map(LiveBook::read),
            session: page::flag(v, "session").unwrap_or(false),
            session_market: page::object(v, "session_market").map(SessionMarket::read),
        }
    }
}

#[derive(Debug, Clone, TS)]
#[ts(optional_fields = nullable)]
pub struct VerdictRequest {
    pub rows: Vec<VerdictRow>,
    /// The player's price rule; `null` matches the lowest ask.
    pub rule: Option<PriceRule>,
    /// Platinum a price may sit above the rule's target before it is flagged.
    #[ts(type = "number")]
    pub tolerance: Option<f64>,
}

impl VerdictRequest {
    fn read(v: &Value) -> Self {
        Self {
            rows: page::list(v, "rows")
                .unwrap_or_default()
                .iter()
                .map(VerdictRow::read)
                .collect(),
            rule: page::object(v, "rule").map(PriceRule::read),
            tolerance: page::number(v, "tolerance"),
        }
    }
}

deserialize_by_reading!(VerdictRequest);

/// How a row's price sits against the live book.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum LiveVerdict {
    /// Above the price the rule takes from the live asks, past the tolerance:
    /// it won't sell first.
    Above,
    /// Under the top live bid: platinum left on the table.
    BelowBid,
    Ok,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct RowVerdict {
    /// Further from the 48-hour average than the band, past what the rule's
    /// own offset and the tolerance account for.
    pub price_off: bool,
    /// The live asks as read: the one worth competing with, and a skipped
    /// troll undercut. `null` before a check or when it failed.
    pub ask: Option<LiveAskRead>,
    /// What "Use live" sets: the rule applied to the live ask (the clearing
    /// price for a Trade Session row), never under the minimum listing price.
    pub live_price: Option<f64>,
    pub live: Option<LiveVerdict>,
}

/// The rule's offset, or none for the default rule and an unreadable one.
fn offset(rule: Option<&PriceRule>) -> f64 {
    rule.map(|r| r.offset)
        .filter(|o| o.is_finite())
        .unwrap_or(0.0)
}

fn price_off(platinum: f64, avg: f64, offset: f64, tolerance: f64) -> bool {
    avg > 0.0
        && (platinum > avg * (1.0 + PRICE_OFF_BAND) + offset.max(0.0) + tolerance
            || platinum < avg * (1.0 - PRICE_OFF_BAND) + offset.min(0.0))
}

fn verdict(row: &VerdictRow, rule: Option<&PriceRule>, tolerance: f64) -> RowVerdict {
    let platinum = row.platinum.unwrap_or(f64::NAN);
    // A Trade Session row was priced by its plan, so the rule does not move it.
    let rule = rule.filter(|_| !row.session);
    let price_off = price_off(platinum, row.avg.unwrap_or(0.0), offset(rule), tolerance);
    let Some(live) = row
        .live
        .as_ref()
        .filter(|live| live.error.as_deref().is_none_or(str::is_empty))
    else {
        return RowVerdict {
            price_off,
            ask: None,
            live_price: None,
            live: None,
        };
    };
    let read = if live.sells.is_empty() {
        LiveAskRead {
            ask: live.low_sell,
            ignored: None,
        }
    } else {
        reasonable_lowest_ask(&live.sells, row.median)
    };
    let live_price = read.ask.map(|ask| {
        let price = match (&row.session_market, rule) {
            (Some(m), _) => clearing_price(&PricedEntry {
                vol: m.vol.unwrap_or(0.0),
                low_sell: live.low_sell.unwrap_or(ask),
                avg: m.avg.unwrap_or(0.0),
                median_now: m.median_now.unwrap_or(0.0),
                median_90d: m.median_90d.unwrap_or(0.0),
            }),
            (None, Some(rule)) => {
                let evidence = PriceEvidence {
                    lowest_ask: Some(ask),
                    ..row.evidence.clone().unwrap_or_default()
                };
                price_from_rule(*rule, &evidence).unwrap_or(ask)
            }
            (None, None) => ask,
        };
        price.ceil().max(f64::from(MIN_PLATINUM))
    });
    let verdict = match (live_price, live.top_buy) {
        (Some(target), _) if platinum > target + tolerance => LiveVerdict::Above,
        (_, Some(bid)) if platinum < bid => LiveVerdict::BelowBid,
        _ => LiveVerdict::Ok,
    };
    RowVerdict {
        price_off,
        ask: Some(read),
        live_price,
        live: Some(verdict),
    }
}

/// Every row's verdict, in row order.
pub fn review_verdicts(request: &VerdictRequest) -> Vec<RowVerdict> {
    let tolerance = request
        .tolerance
        .filter(|t| t.is_finite())
        .unwrap_or(0.0)
        .clamp(0.0, f64::from(crate::listing::MAX_HEALTH_TOLERANCE));
    request
        .rows
        .iter()
        .map(|row| verdict(row, request.rule.as_ref(), tolerance))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn one(row: Value, rule: Value, tolerance: f64) -> RowVerdict {
        let request =
            VerdictRequest::read(&json!({ "rows": [row], "rule": rule, "tolerance": tolerance }));
        review_verdicts(&request).remove(0)
    }

    fn live(low: f64, bid: Option<f64>) -> Value {
        json!({ "sells": [low, low + 1.0], "low_sell": low, "top_buy": bid, "error": null })
    }

    #[test]
    fn use_live_is_never_flagged_above_by_its_own_rule() {
        let rule = json!({ "basis": "median-90d", "offset": 5 });
        let row = |platinum: f64| {
            json!({ "platinum": platinum, "avg": 30, "evidence": { "median90d": 30 }, "median": 30,
                    "live": live(25.0, None) })
        };
        let set = one(row(0.0), rule.clone(), 0.0).live_price.unwrap();
        assert_eq!(set, 35.0);
        // Above the lowest ask, but exactly what the rule asks for.
        assert_eq!(one(row(set), rule.clone(), 0.0).live, Some(LiveVerdict::Ok));
        assert_eq!(
            one(row(36.0), rule.clone(), 0.0).live,
            Some(LiveVerdict::Above)
        );
        assert_eq!(one(row(36.0), rule, 1.0).live, Some(LiveVerdict::Ok));
    }

    #[test]
    fn without_a_rule_the_live_ask_is_the_target() {
        let row = |platinum: f64, bid: Option<f64>| json!({ "platinum": platinum, "avg": 20, "live": live(20.0, bid) });
        assert_eq!(
            one(row(20.0, None), Value::Null, 0.0).live,
            Some(LiveVerdict::Ok)
        );
        assert_eq!(
            one(row(21.0, None), Value::Null, 0.0).live,
            Some(LiveVerdict::Above)
        );
        assert_eq!(
            one(row(18.0, Some(19.0)), Value::Null, 0.0).live,
            Some(LiveVerdict::BelowBid)
        );
        // A 2p ask cannot be matched below the minimum listing price.
        let cheap = json!({ "platinum": 5, "avg": 3, "live": live(2.0, None) });
        let cheap = one(cheap, Value::Null, 0.0);
        assert_eq!(cheap.live_price, Some(f64::from(MIN_PLATINUM)));
        assert_eq!(cheap.live, Some(LiveVerdict::Ok));
    }

    #[test]
    fn a_troll_undercut_is_skipped_and_reported() {
        let row = json!({ "platinum": 30, "avg": 30, "median": 30,
                          "live": { "sells": [1, 29, 30], "low_sell": 1, "top_buy": null } });
        let verdict = one(row, Value::Null, 0.0);
        assert_eq!(
            verdict.ask,
            Some(LiveAskRead {
                ask: Some(29.0),
                ignored: Some(1.0)
            })
        );
        assert_eq!(verdict.live_price, Some(29.0));
        assert_eq!(verdict.live, Some(LiveVerdict::Above));
    }

    #[test]
    fn a_session_row_reprices_from_its_clearing_price_not_the_rule() {
        let rule = json!({ "basis": "lowest-ask", "offset": 10 });
        let row = json!({ "platinum": 40, "avg": 40, "live": live(1.0, None), "session": true,
                          "session_market": { "vol": 20, "avg": 40, "median_now": 40, "median_90d": 40 } });
        let verdict = one(row, rule, 0.0);
        // The 1p ask is a troll under the 40p median: the clearing price holds.
        assert_eq!(verdict.live_price, Some(40.0));
        assert_eq!(verdict.live, Some(LiveVerdict::Ok));
        // Without its snapshot figures it matches the believable ask, still by no rule.
        let bare = json!({ "platinum": 40, "avg": 40, "live": live(30.0, None), "session": true });
        assert_eq!(
            one(bare, json!({ "basis": "lowest-ask", "offset": 10 }), 0.0).live_price,
            Some(30.0)
        );
    }

    #[test]
    fn no_live_verdict_before_a_check_or_after_a_failed_one() {
        let failed = json!({ "platinum": 20, "avg": 20,
                             "live": { "sells": [], "low_sell": null, "top_buy": null, "error": "timeout" } });
        let verdict = one(failed, Value::Null, 0.0);
        assert_eq!(
            (verdict.ask, verdict.live_price, verdict.live),
            (None, None, None)
        );
        let unchecked = one(json!({ "platinum": 20, "avg": 20 }), Value::Null, 0.0);
        assert_eq!(unchecked.live, None);
        let no_asks = json!({ "platinum": 20, "avg": 20,
                              "live": { "sells": [], "low_sell": null, "top_buy": 25 } });
        let verdict = one(no_asks, Value::Null, 0.0);
        assert_eq!(verdict.live_price, None);
        assert_eq!(verdict.live, Some(LiveVerdict::BelowBid));
    }

    #[test]
    fn the_price_off_band_makes_room_for_the_rule_and_tolerance() {
        let row = |platinum: f64| json!({ "platinum": platinum, "avg": 100 });
        let off = |platinum: f64, rule: Value, tolerance: f64| {
            one(row(platinum), rule, tolerance).price_off
        };
        assert!(!off(130.0, Value::Null, 0.0));
        assert!(off(131.0, Value::Null, 0.0));
        assert!(!off(70.0, Value::Null, 0.0));
        assert!(off(69.0, Value::Null, 0.0));
        let up = json!({ "basis": "avg-48h", "offset": 20 });
        assert!(!off(150.0, up.clone(), 0.0));
        assert!(off(151.0, up.clone(), 0.0));
        assert!(!off(151.0, up, 1.0));
        let down = json!({ "basis": "avg-48h", "offset": -20 });
        assert!(!off(50.0, down.clone(), 0.0));
        assert!(off(49.0, down, 0.0));
        assert!(!one(json!({ "platinum": 1000, "avg": 0 }), Value::Null, 0.0).price_off);
    }
}
