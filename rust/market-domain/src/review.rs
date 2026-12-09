//! What the listing review says about the batch it is about to send: each
//! row's price against the 48-hour average and the live book, and whether the
//! batch can be sent at all. The review calls them through `market-domain-web`
//! on every edit; the page only renders them.
//!
//! A row's price is judged against the player's own price rule and tolerance,
//! the same target My orders' health check uses, so the price "Use live" sets
//! is never the price the review flags, and a listing sent at it is not
//! flagged by the health check the moment it lands.

use crate::limits::{MAX_PLAN_ITEMS, MAX_PLATINUM, MIN_PLATINUM, SLUG_MISMATCH_RATIO};
use crate::listing::{
    price_from_rule, reasonable_lowest_ask, LiveAskRead, LiveBook, PriceEvidence, PriceRule,
};
use crate::math::sell_priority::{clearing_price, PricedEntry};
use crate::page::{self, deserialize_by_reading};
use crate::trade_session::{listing_trades, valid_session_lot};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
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

deserialize_by_reading!(VerdictRequest, PlanRequest);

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

/// One review row as the batch would send it.
#[derive(Debug, Clone, TS)]
#[ts(optional_fields = nullable)]
pub struct PlanRow {
    pub include: bool,
    /// The per-copy price.
    #[ts(type = "number")]
    pub platinum: Option<f64>,
    #[ts(type = "number")]
    pub quantity: Option<f64>,
    /// Copies the row may list.
    #[ts(type = "number")]
    pub sellable: Option<f64>,
    /// A Trade Session row's units per trade.
    #[ts(type = "number")]
    pub per_trade: Option<f64>,
    pub bulk: bool,
    /// A Trade Session row, sent in its own lot.
    pub session: bool,
    pub slug: String,
    /// A set row's parts and how many of each it takes.
    pub components: Option<BTreeMap<String, f64>>,
    /// The copies of each part (or of the row's own item) the session can use.
    pub component_limits: Option<BTreeMap<String, f64>>,
    /// The snapshot's lowest ask, sent with the item for the slug check.
    pub reference_low_sell: Option<f64>,
}

fn counts(v: &Value, key: &str) -> Option<BTreeMap<String, f64>> {
    page::object(v, key).and_then(Value::as_object).map(|map| {
        map.iter()
            .map(|(slug, n)| (slug.clone(), n.as_f64().unwrap_or(f64::NAN)))
            .collect()
    })
}

impl PlanRow {
    fn read(v: &Value) -> Self {
        Self {
            include: page::flag(v, "include").unwrap_or(false),
            platinum: page::number(v, "platinum"),
            quantity: page::number(v, "quantity"),
            sellable: page::number(v, "sellable"),
            per_trade: page::number(v, "per_trade"),
            bulk: page::flag(v, "bulk").unwrap_or(false),
            session: page::flag(v, "session").unwrap_or(false),
            slug: page::text(v, "slug").unwrap_or_default(),
            components: counts(v, "components"),
            component_limits: counts(v, "component_limits"),
            reference_low_sell: page::number(v, "reference_low_sell"),
        }
    }
}

/// What a Trade Session review is held to.
#[derive(Debug, Clone, TS)]
#[ts(optional_fields = nullable)]
pub struct SessionLimits {
    /// Trades the game allows today; `null` when not known.
    pub remaining: Option<f64>,
    /// The trades the session was planned for.
    #[ts(type = "number")]
    pub budget: Option<f64>,
}

#[derive(Debug, Clone, TS)]
#[ts(optional_fields = nullable)]
pub struct PlanRequest {
    pub rows: Vec<PlanRow>,
    /// Set on a Trade Session review.
    pub session: Option<SessionLimits>,
}

impl PlanRequest {
    fn read(v: &Value) -> Self {
        Self {
            rows: page::list(v, "rows")
                .unwrap_or_default()
                .iter()
                .map(PlanRow::read)
                .collect(),
            session: page::object(v, "session").map(|s| SessionLimits {
                remaining: page::number(s, "remaining"),
                budget: page::number(s, "budget"),
            }),
        }
    }
}

/// Why the batch cannot be sent. Each mirrors a refusal the send would meet
/// in the desktop or in `wfm-trading`, so Send is never offered for a batch
/// that would be turned back.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum PlanProblem {
    NothingSelected,
    /// More rows than one batch takes.
    TooManyItems,
    /// A price that is not a whole number within the listing caps.
    Price,
    /// A price so far under the item's lowest ask that the send would refuse
    /// it as a likely wrong item.
    UnderReference,
    /// A lot whose total passes the price cap.
    LotTotal,
    /// A quantity that is not a whole number of at least one.
    Quantity,
    /// More copies than the row may list.
    OverSellable,
    /// Units per trade the item cannot trade, or that do not divide the quantity.
    Lot,
    /// Set and part rows that together need more of a part than there is.
    ComponentsOver,
    OverBudget,
    /// More trades than the game allows today, or an allowance not known.
    OverAllowance,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ReviewPlan {
    pub selected: usize,
    /// The selected rows' price times quantity.
    pub total: f64,
    /// A Trade Session's trades, or `null` when a lot does not fit (and on
    /// any other review).
    pub trades: Option<f64>,
    /// Each row's units per trade as sent: the session's lot, or the lot a
    /// bulk listing divides into; one otherwise.
    pub lots: Vec<f64>,
    /// Each row's own problems; empty for a row left out.
    pub row_problems: Vec<Vec<PlanProblem>>,
    /// Every problem, once each, in this order; empty when Send can go.
    pub problems: Vec<PlanProblem>,
}

fn safe(n: f64) -> bool {
    n.is_finite() && n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0
}

/// `value <= cap`, which a `NaN` on either side fails.
fn at_most(value: f64, cap: f64) -> bool {
    value <= cap
}

fn lot(row: &PlanRow, platinum: f64, quantity: f64) -> f64 {
    if row.session {
        return row.per_trade.unwrap_or(f64::NAN);
    }
    let trades = if row.bulk {
        listing_trades(quantity, true, platinum)
    } else {
        0.0
    };
    if trades > 0.0 {
        quantity / trades
    } else {
        1.0
    }
}

fn row_problems(row: &PlanRow, platinum: f64, quantity: f64, lot: f64) -> Vec<PlanProblem> {
    let mut out = Vec::new();
    if !safe(platinum) || platinum < f64::from(MIN_PLATINUM) || platinum > f64::from(MAX_PLATINUM) {
        out.push(PlanProblem::Price);
    }
    if row
        .reference_low_sell
        .is_some_and(|low| low > 0.0 && low > platinum * f64::from(SLUG_MISMATCH_RATIO))
    {
        out.push(PlanProblem::UnderReference);
    }
    if !at_most(platinum * lot, f64::from(MAX_PLATINUM)) {
        out.push(PlanProblem::LotTotal);
    }
    if !safe(quantity) || quantity < 1.0 {
        out.push(PlanProblem::Quantity);
    } else if !at_most(quantity, row.sellable.unwrap_or(f64::NAN)) {
        out.push(PlanProblem::OverSellable);
    }
    if row.session && !valid_session_lot(quantity, lot, row.bulk) {
        out.push(PlanProblem::Lot);
    }
    out
}

/// Set and part rows of a Trade Session share parts: every selected row
/// draws its parts (or its own item) from the fewest copies any row may use.
fn components_over(rows: &[&PlanRow]) -> bool {
    let mut used = BTreeMap::<&str, f64>::new();
    let mut limits = BTreeMap::<&str, f64>::new();
    for row in rows {
        let Some(row_limits) = &row.component_limits else {
            continue;
        };
        let quantity = row.quantity.unwrap_or(f64::NAN);
        let own = [(row.slug.as_str(), 1.0)];
        let parts: Vec<(&str, f64)> = match &row.components {
            Some(parts) => parts.iter().map(|(s, n)| (s.as_str(), *n)).collect(),
            None => own.to_vec(),
        };
        for (slug, count) in parts {
            *used.entry(slug).or_insert(0.0) += count * quantity;
            let limit = row_limits.get(slug).copied().unwrap_or(0.0);
            let entry = limits.entry(slug).or_insert(f64::INFINITY);
            *entry = entry.min(limit);
        }
    }
    used.iter()
        .any(|(slug, n)| !safe(*n) || *n > limits.get(slug).copied().unwrap_or(0.0))
}

/// Whether the review can send its batch, and why not.
pub fn review_plan(request: &PlanRequest) -> ReviewPlan {
    let mut lots = Vec::with_capacity(request.rows.len());
    let mut each = Vec::with_capacity(request.rows.len());
    let mut problems = Vec::new();
    let mut total = 0.0;
    let mut trades = Some(0.0);
    let selected: Vec<&PlanRow> = request.rows.iter().filter(|r| r.include).collect();
    for row in &request.rows {
        let platinum = row.platinum.unwrap_or(f64::NAN);
        let quantity = row.quantity.unwrap_or(f64::NAN);
        let row_lot = lot(row, platinum, quantity);
        lots.push(row_lot);
        if !row.include {
            each.push(Vec::new());
            continue;
        }
        total += platinum * quantity;
        let per_trade = row.per_trade.unwrap_or(f64::NAN);
        trades = trades
            .filter(|_| valid_session_lot(quantity, per_trade, row.bulk))
            .map(|t| t + quantity / per_trade);
        let found = row_problems(row, platinum, quantity, row_lot);
        problems.extend(found.iter().copied());
        each.push(found);
    }
    if selected.is_empty() {
        problems.push(PlanProblem::NothingSelected);
    }
    if selected.len() > MAX_PLAN_ITEMS {
        problems.push(PlanProblem::TooManyItems);
    }
    if components_over(&selected) {
        problems.push(PlanProblem::ComponentsOver);
    }
    let trades = request.session.as_ref().and(trades);
    if let Some(session) = &request.session {
        match trades {
            // A lot that does not fit is already a row's problem.
            None => {}
            Some(trades) => {
                if !at_most(trades, session.budget.unwrap_or(0.0)) {
                    problems.push(PlanProblem::OverBudget);
                }
                if !at_most(trades, session.remaining.unwrap_or(0.0)) {
                    problems.push(PlanProblem::OverAllowance);
                }
            }
        }
    }
    problems.sort_unstable();
    problems.dedup();
    ReviewPlan {
        selected: selected.len(),
        total,
        trades,
        lots,
        row_problems: each,
        problems,
    }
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
    fn plan(rows: Value, session: Value) -> ReviewPlan {
        review_plan(&PlanRequest::read(
            &json!({ "rows": rows, "session": session }),
        ))
    }

    fn row(over: Value) -> Value {
        let mut base = json!({ "include": true, "platinum": 20, "quantity": 2, "sellable": 2,
                               "per_trade": 1, "bulk": false, "session": false, "slug": "x" });
        for (k, v) in over.as_object().unwrap() {
            base[k] = v.clone();
        }
        base
    }

    use PlanProblem::*;

    #[test]
    fn a_clean_batch_can_go_and_counts_what_it_sends() {
        let review = plan(
            json!([
                row(json!({})),
                row(json!({ "include": false, "platinum": 1 }))
            ]),
            Value::Null,
        );
        assert_eq!(review.problems, []);
        assert_eq!(
            (review.selected, review.total, review.trades),
            (1, 40.0, None)
        );
        assert_eq!(review.row_problems, [vec![], vec![]]);
        assert_eq!(
            plan(json!([row(json!({ "include": false }))]), Value::Null).problems,
            [NothingSelected]
        );
    }

    #[test]
    fn each_row_refusal_is_named_on_its_row() {
        let one = |over: Value| plan(json!([row(over)]), Value::Null).row_problems.remove(0);
        assert_eq!(one(json!({ "platinum": 4 })), [Price]);
        assert_eq!(one(json!({ "platinum": 3001 })), [Price, LotTotal]);
        assert_eq!(one(json!({ "platinum": null })), [Price, LotTotal]);
        assert_eq!(one(json!({ "platinum": 5.5 })), [Price]);
        assert_eq!(one(json!({ "quantity": 0 })), [Quantity]);
        assert_eq!(one(json!({ "quantity": 3 })), [OverSellable]);
        // The send refuses a sell under a third of the item's lowest ask.
        assert_eq!(
            one(json!({ "platinum": 5, "reference_low_sell": 16 })),
            [UnderReference]
        );
        assert_eq!(one(json!({ "platinum": 5, "reference_low_sell": 15 })), []);
    }

    #[test]
    fn a_bulk_listing_goes_out_in_the_lot_its_quantity_divides_into() {
        let review = plan(
            json!([row(json!({ "bulk": true, "quantity": 9, "sellable": 9 }))]),
            Value::Null,
        );
        assert_eq!(review.lots, [3.0]);
        let dear = plan(
            json!([row(
                json!({ "bulk": true, "quantity": 6, "sellable": 6, "platinum": 600 })
            )]),
            Value::Null,
        );
        assert_eq!((dear.lots.clone(), dear.problems), (vec![3.0], vec![]));
    }

    #[test]
    fn a_session_is_held_to_its_lots_budget_and_allowance() {
        let session = |mut over: Value| {
            over["session"] = json!(true);
            row(over)
        };
        let limits = json!({ "remaining": 10, "budget": 10 });
        let review = plan(
            json!([session(
                json!({ "bulk": true, "quantity": 6, "sellable": 6, "per_trade": 3 })
            )]),
            limits.clone(),
        );
        assert_eq!(
            (review.trades, review.lots.clone(), review.problems),
            (Some(2.0), vec![3.0], vec![])
        );
        let uneven = plan(
            json!([session(
                json!({ "bulk": true, "quantity": 4, "sellable": 4, "per_trade": 3 })
            )]),
            limits.clone(),
        );
        assert_eq!((uneven.trades, uneven.problems), (None, vec![Lot]));
        let single = plan(
            json!([session(json!({ "quantity": 2, "per_trade": 2 }))]),
            limits,
        );
        assert_eq!(single.problems, [Lot]);
        let two = json!([session(json!({})), session(json!({ "slug": "y" }))]);
        assert_eq!(
            plan(two.clone(), json!({ "remaining": 10, "budget": 3 })).problems,
            [OverBudget]
        );
        assert_eq!(
            plan(two.clone(), json!({ "remaining": 3, "budget": 10 })).problems,
            [OverAllowance]
        );
        assert_eq!(
            plan(two, json!({ "remaining": null, "budget": 10 })).problems,
            [OverAllowance]
        );
    }

    #[test]
    fn set_and_part_rows_cannot_spend_the_same_part_twice() {
        let set = row(
            json!({ "slug": "s", "quantity": 1, "sellable": 1, "components": { "a": 1, "b": 1 },
                              "component_limits": { "a": 1, "b": 1 } }),
        );
        let part = row(
            json!({ "slug": "a", "quantity": 1, "sellable": 1, "component_limits": { "a": 1 } }),
        );
        assert_eq!(plan(json!([set.clone()]), Value::Null).problems, []);
        assert_eq!(
            plan(json!([set.clone(), part.clone()]), Value::Null).problems,
            [ComponentsOver]
        );
        let mut spare = part;
        spare["component_limits"] = json!({ "a": 2 });
        // The fewest copies any row may use is the limit.
        assert_eq!(
            plan(json!([set, spare]), Value::Null).problems,
            [ComponentsOver]
        );
    }

    #[test]
    fn a_batch_past_the_cap_cannot_go() {
        let rows: Vec<Value> = (0..=MAX_PLAN_ITEMS)
            .map(|i| row(json!({ "slug": format!("x{i}") })))
            .collect();
        assert_eq!(plan(json!(rows), Value::Null).problems, [TooManyItems]);
    }
}
