use crate::js::JsNumber;
use crate::limits::{max_lot, MAX_PER_TRADE, MAX_PLAN_ITEMS, MAX_PLATINUM, MIN_PLATINUM};
use crate::math::sell_priority::{clearing_price, PricedEntry, LIQUID_VOL};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, TS, PartialEq)]
#[serde(rename_all = "kebab-case")]
pub enum SessionMode {
    Fast,
    PerTrade,
    Clear,
    Max,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct SessionCandidate {
    pub key: String,
    pub slug: String,
    pub name: String,
    pub owned: f64,
    pub sellable: f64,
    pub leveled: f64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub subtype: Option<String>,
    #[serde(rename = "type")]
    pub item_type: String,
    pub hold: bool,
    pub bulk: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub supported: Option<bool>,
    #[ts(type = "unknown")]
    pub market: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub components: Option<BTreeMap<String, f64>>,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct SessionRequest {
    pub candidates: Vec<SessionCandidate>,
    pub mode: SessionMode,
    pub budget: f64,
    pub target: Option<f64>,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct SessionRow {
    #[serde(flatten)]
    pub candidate: SessionCandidate,
    pub component_limits: BTreeMap<String, f64>,
    pub quantity: f64,
    pub per_trade: f64,
    pub platinum: f64,
    pub trades: u32,
    pub reason: String,
    pub bid: Option<f64>,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct SessionExclusion {
    pub name: String,
    pub reason: String,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, TS, PartialEq)]
pub struct SessionPlan {
    pub rows: Vec<SessionRow>,
    pub trades: u32,
    pub total: f64,
    pub excluded: Vec<SessionExclusion>,
    pub target: Option<f64>,
    pub shortfall: Option<f64>,
}
fn number(v: &Value, key: &str) -> f64 {
    v.get(key)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite())
        .unwrap_or(0.0)
}
fn safe(n: f64) -> bool {
    n.is_finite() && n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_991.0
}
pub fn valid_session_lot(quantity: f64, lot: f64, bulk: bool) -> bool {
    safe(quantity)
        && quantity > 0.0
        && safe(lot)
        && (1.0..=f64::from(max_lot(bulk))).contains(&lot)
        && quantity % lot == 0.0
}
/// What a Trade Session send adds to the order it replaces.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SessionAdded {
    pub copies: f64,
    /// The trades the added copies take, `per_trade` to a lot.
    pub trades: f64,
}

/// A send replaces its order's quantity, so only the copies past the
/// `listed` ones are new: they alone count against a Trade Session's trades
/// and total. `None` when the send would lower the live listing.
pub fn session_added(quantity: f64, listed: f64, per_trade: f64) -> Option<SessionAdded> {
    (quantity >= listed).then(|| {
        let copies = quantity - listed;
        SessionAdded {
            copies,
            trades: (copies / per_trade).ceil(),
        }
    })
}

/// The copies a trade of a bulk-tradable listing outside a Trade Session
/// moves: the largest divisor of `quantity` up to `MAX_PER_TRADE`, since
/// warframe.market rejects a `perTrade` that does not divide the quantity
/// (27 copies go 3 a trade, 10 go 5, 7 go 1). A lot's price may not pass
/// `MAX_PLATINUM` either, so a dear item goes in smaller lots instead of
/// being refused after it is sent (6 at 600p go 3 a trade). The order planner
/// sends it when the review names no lot, and the Sell pane counts trades
/// with it.
pub fn listing_lot(quantity: u32, unit_price: u32) -> u32 {
    let cap = MAX_PER_TRADE.min(
        MAX_PLATINUM
            .checked_div(unit_price)
            .unwrap_or(MAX_PER_TRADE)
            .max(1),
    );
    (1..=quantity.clamp(1, cap))
        .rev()
        .find(|lot| quantity.is_multiple_of(*lot))
        .unwrap_or(1)
}

/// The trades one listing of `quantity` copies takes: `quantity` over its
/// [`listing_lot`] when bulk-tradable, one a copy otherwise. Not a whole
/// number of copies is 0.
pub fn listing_trades(quantity: f64, bulk: bool, unit_price: f64) -> f64 {
    if !safe(quantity) || quantity <= 0.0 || quantity > f64::from(u32::MAX) {
        return 0.0;
    }
    if bulk {
        let price = if safe(unit_price) && unit_price <= f64::from(u32::MAX) {
            unit_price as u32
        } else {
            0
        };
        quantity / f64::from(listing_lot(quantity as u32, price))
    } else {
        quantity
    }
}

#[derive(Clone, Debug, Deserialize, TS)]
pub struct TradeSplitRequest {
    /// Each row's trades, best row first.
    pub trades: Vec<JsNumber>,
    /// Trades left today; `null` (or not finite) is unknown.
    pub remaining: Option<JsNumber>,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct TradeSplit {
    /// Rows before this index fit today.
    pub cut: usize,
    pub used: f64,
    pub later_trades: f64,
}

/// Splits a best-first list at today's trades left. Rows stay in rank order:
/// the first row that no longer fits starts the after-the-reset part, even
/// when a smaller row further down would still fit, so the list never
/// reorders. An unknown allowance is not treated as zero or as unlimited:
/// nothing splits.
pub fn split_by_trades(request: &TradeSplitRequest) -> TradeSplit {
    let total = request.trades.iter().fold(0.0, |sum, t| sum + t.0);
    let Some(remaining) = request.remaining.map(|r| r.0).filter(|r| r.is_finite()) else {
        return TradeSplit {
            cut: request.trades.len(),
            used: total,
            later_trades: 0.0,
        };
    };
    let mut used = 0.0;
    let mut cut = request.trades.len();
    for (i, need) in request.trades.iter().enumerate() {
        if used + need.0 > remaining {
            cut = i;
            break;
        }
        used += need.0;
    }
    TradeSplit {
        cut,
        used,
        later_trades: total - used,
    }
}

/// The budget a Trade Session starts with: a few trades, so a first batch
/// is small enough to review.
pub const DEFAULT_SESSION_BUDGET: f64 = 8.0;

#[derive(Clone, Debug, Deserialize, TS)]
pub struct SessionBudgetRequest {
    /// The budget field; null when empty.
    pub budget: Option<JsNumber>,
    /// The last budget above 0, which a field left at 0 returns to.
    pub last_positive: Option<JsNumber>,
    /// Trades left today; null (or not finite) is unknown.
    pub remaining: Option<JsNumber>,
    /// Whether the field has had its default yet.
    pub initialized: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, TS)]
pub struct SessionBudget {
    pub budget: Option<f64>,
    /// The most trades one batch may plan: today's trades left, up to
    /// `MAX_PLAN_ITEMS`; 0 when the allowance is unknown.
    pub cap: f64,
    pub last_positive: f64,
    pub initialized: bool,
}

/// The budget once today's allowance is read again. The first allowance
/// that leaves any trades sets the default; after that the player's budget
/// stays, cut to the new cap, and a budget left at 0 returns to the last one
/// above it.
pub fn session_budget(request: &SessionBudgetRequest) -> SessionBudget {
    let finite = |n: Option<JsNumber>| n.map(|n| n.0).filter(|n| n.is_finite());
    let cap = finite(request.remaining)
        .unwrap_or(0.0)
        .clamp(0.0, MAX_PLAN_ITEMS as f64);
    let mut last_positive = finite(request.last_positive)
        .filter(|n| *n > 0.0)
        .unwrap_or(DEFAULT_SESSION_BUDGET);
    let mut initialized = request.initialized;
    let mut budget = finite(request.budget);
    if !initialized && cap > 0.0 {
        budget = Some(DEFAULT_SESSION_BUDGET.min(cap));
        initialized = true;
    } else if let Some(current) = budget {
        budget = Some(
            if current == 0.0 {
                last_positive
            } else {
                current
            }
            .min(cap),
        );
    }
    if let Some(positive) = budget.filter(|n| *n > 0.0) {
        last_positive = positive;
    }
    SessionBudget {
        budget,
        cap,
        last_positive,
        initialized,
    }
}

/// Whether a budget can be planned: at least one trade, and no more than the
/// batch cap.
pub fn budget_fits(budget: f64, cap: f64) -> bool {
    budget.is_finite() && budget >= 1.0 && budget <= cap
}

/// A budget the player typed, as the field keeps it: a whole number of
/// trades from 1 to the cap. Left as typed while nothing can be planned.
pub fn clamp_budget(budget: f64, cap: f64) -> f64 {
    if budget.is_finite() && cap >= 1.0 {
        budget.round().clamp(1.0, cap)
    } else {
        budget
    }
}

pub fn select_session(request: SessionRequest) -> SessionPlan {
    let maximum = f64::from(MAX_PLATINUM);
    let cap = if safe(request.budget) {
        request.budget.clamp(0.0, MAX_PLAN_ITEMS as f64) as u32
    } else {
        0
    };
    let goal = request.target.filter(|n| n.is_finite() && *n > 0.0);
    let mut result = SessionPlan {
        target: goal,
        ..Default::default()
    };
    let mut counts = BTreeMap::new();
    for row in &request.candidates {
        *counts.entry(row.slug.clone()).or_insert(0_u32) += 1;
    }
    let mut available: BTreeMap<String, f64> = request
        .candidates
        .iter()
        .filter(|row| {
            row.components.is_none()
                && row.subtype.as_ref().is_none_or(|s| s.is_empty())
                && !row.slug.ends_with("_set")
                && counts.get(&row.slug) == Some(&1)
        })
        .map(|row| {
            (
                row.slug.clone(),
                if safe(row.sellable) && row.sellable >= 0.0 {
                    row.sellable
                } else {
                    0.0
                },
            )
        })
        .collect();
    let component_limits = available.clone();
    let mut eligible = Vec::new();
    for candidate in request.candidates {
        let m = &candidate.market;
        let priced = PricedEntry {
            vol: number(m, "vol"),
            low_sell: number(m, "low_sell"),
            avg: number(m, "avg"),
            median_now: number(m, "median_now"),
            median_90d: number(m, "median_90d"),
            thin_median: number(m, "thin_median"),
        };
        let price = clearing_price(&priced).ceil();
        let volume = priced.vol.max(0.0);
        let valid_set = candidate.slug.ends_with("_set")
            && candidate.components.as_ref().is_some_and(|parts| {
                !parts.is_empty()
                    && parts.iter().all(|(slug, count)| {
                        slug != &candidate.slug && safe(*count) && *count > 0.0
                    })
                    && parts.values().sum::<f64>() <= f64::from(MAX_PER_TRADE)
            });
        let reason = if candidate.supported == Some(false)
            || candidate.subtype.as_ref().is_some_and(|s| !s.is_empty())
            || ((candidate.components.is_some() || candidate.slug.ends_with("_set")) && !valid_set)
            || candidate.item_type.to_lowercase().contains("riven")
            || counts.get(&candidate.slug) != Some(&1)
        {
            Some("This item identity is not supported in Trade Session yet.")
        } else if !safe(candidate.sellable)
            || candidate.sellable <= 0.0
            || !safe(candidate.owned)
            || candidate.sellable > candidate.owned
        {
            Some("No confirmed sellable copies after protection and trade checks.")
        } else if ![
            priced.low_sell,
            priced.avg,
            priced.median_now,
            priced.median_90d,
        ]
        .iter()
        .any(|n| *n > 0.0)
            || !price.is_finite()
            || price < f64::from(MIN_PLATINUM)
            || price > maximum
        {
            Some("No credible price within the listing limits.")
        } else if candidate.hold
            && matches!(request.mode, SessionMode::Fast | SessionMode::PerTrade)
        {
            // Sell advice says this price sits near its 90-day low. The two
            // modes that pick "best sells now" leave it out, as Top Picks
            // does; Clear and Max keep it at the reduced weight below,
            // because emptying the inventory or the plat total accepts that.
            Some("Near its 90-day low, so this mode waits for a recovery. Clear Inventory and Max Value can still include it.")
        } else if matches!(request.mode, SessionMode::Fast | SessionMode::Clear)
            && volume < LIQUID_VOL
        {
            Some("Not enough reported trading volume for this mode.")
        } else {
            None
        };
        if let Some(reason) = reason {
            result.excluded.push(SessionExclusion {
                name: candidate.name,
                reason: reason.into(),
            });
            continue;
        }
        let mut lot = if valid_set || request.mode == SessionMode::Fast || !candidate.bulk {
            1.0
        } else {
            f64::from(MAX_PER_TRADE)
                .min(candidate.sellable)
                .min((maximum / price).floor())
        };
        if request.mode == SessionMode::Clear {
            while candidate.sellable % lot != 0.0 {
                lot -= 1.0;
            }
        }
        let bid = Some(number(m, "top_buy")).filter(|n| *n > 0.0);
        let weight = if candidate.hold { 0.6 } else { 1.0 };
        let value = price * lot;
        let score = match request.mode {
            SessionMode::Fast => vec![
                volume
                    * (1.0
                        + bid
                            .filter(|n| *n <= price)
                            .map(|n| n / price)
                            .unwrap_or(0.0))
                    * weight,
                price,
            ],
            SessionMode::Clear => vec![
                f64::from(u8::from(candidate.sellable / lot <= f64::from(cap))) * weight,
                lot * weight,
                volume,
            ],
            SessionMode::Max => vec![
                value * f64::from(cap).min((candidate.sellable / lot).floor()) * weight,
                volume,
            ],
            SessionMode::PerTrade => vec![value * weight, volume],
        };
        eligible.push((
            SessionRow {
                component_limits: candidate
                    .components
                    .as_ref()
                    .map(|parts| {
                        parts
                            .keys()
                            .map(|slug| {
                                (
                                    slug.clone(),
                                    component_limits.get(slug).copied().unwrap_or(0.0),
                                )
                            })
                            .collect()
                    })
                    .unwrap_or_else(|| {
                        BTreeMap::from([(
                            candidate.slug.clone(),
                            component_limits
                                .get(&candidate.slug)
                                .copied()
                                .unwrap_or(0.0),
                        )])
                    }),
                candidate,
                quantity: 0.0,
                per_trade: lot,
                platinum: price,
                trades: 0,
                reason: String::new(),
                bid,
            },
            score,
            volume,
        ));
    }
    eligible.sort_by(|a, b| {
        b.1.partial_cmp(&a.1)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| {
                a.0.candidate
                    .key
                    .encode_utf16()
                    .cmp(b.0.candidate.key.encode_utf16())
            })
    });
    let mut add = |row: &mut SessionRow, result: &mut SessionPlan| {
        if result.trades >= cap
            || goal.is_some_and(|g| result.total >= g)
            || row.quantity + row.per_trade > row.candidate.sellable
        {
            return false;
        }
        let components = row
            .candidate
            .components
            .clone()
            .unwrap_or_else(|| BTreeMap::from([(row.candidate.slug.clone(), 1.0)]));
        if components.iter().any(|(slug, count)| {
            available.get(slug).copied().unwrap_or(0.0) < count * row.per_trade
        }) {
            return false;
        }
        for (slug, count) in components {
            if let Some(left) = available.get_mut(&slug) {
                *left -= count * row.per_trade;
            }
        }
        row.quantity += row.per_trade;
        row.trades += 1;
        result.trades += 1;
        result.total += row.platinum * row.per_trade;
        true
    };
    if matches!(request.mode, SessionMode::PerTrade | SessionMode::Fast) {
        loop {
            let mut changed = false;
            for (row, _, _) in &mut eligible {
                changed |= add(row, &mut result);
            }
            if !changed {
                break;
            }
        }
    } else {
        for (row, _, _) in &mut eligible {
            while add(row, &mut result) {}
        }
    }
    for (mut row, _, volume) in eligible {
        if row.quantity == 0.0 {
            continue;
        }
        let mut reasons = vec![match request.mode {
            SessionMode::Fast => "Liquid singles; match credible asks.".into(),
            SessionMode::PerTrade => {
                format!("{}p per suggested exchange.", row.platinum * row.per_trade)
            }
            SessionMode::Clear if row.quantity == row.candidate.sellable => {
                "Clears this safe spare stack.".into()
            }
            _ => "Prioritizes listing value within the budget.".into(),
        }];
        if volume < LIQUID_VOL {
            reasons.push("Thin market: patience may be needed.".into());
        }
        if row.candidate.hold {
            reasons.push("Hold advice lowers priority; protected copies remain excluded.".into());
        }
        if row.candidate.components.is_some() {
            reasons
                .push("Complete owned set; its components are allocated within this batch.".into());
        }
        row.reason = reasons.join(" ");
        result.rows.push(row);
    }
    result.shortfall = goal.map(|g| (g - result.total).max(0.0));
    result
}

/// Reject malformed snapshot numbers instead of changing their legacy coerced price.
pub fn validate_session_request(request: &SessionRequest) -> Result<(), String> {
    for row in &request.candidates {
        if !row.market.is_object() {
            return Err("Trade Session market data must be an object.".into());
        }
        for key in [
            "avg",
            "low_sell",
            "median_now",
            "median_90d",
            "vol",
            "top_buy",
        ] {
            if row
                .market
                .get(key)
                .is_some_and(|n| !n.is_null() && !n.is_number())
            {
                return Err(
                    "Trade Session market prices and volumes must be numbers or null.".into(),
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_budget_is_kept_within_the_cap_and_only_then_planned() {
        assert_eq!(clamp_budget(2.6, 10.0), 3.0);
        assert_eq!(clamp_budget(0.0, 10.0), 1.0);
        assert_eq!(clamp_budget(40.0, 10.0), 10.0);
        assert_eq!(clamp_budget(4.0, 0.0), 4.0);
        assert!(clamp_budget(f64::NAN, 10.0).is_nan());
        assert!(budget_fits(1.0, 1.0) && budget_fits(10.0, 10.0));
        assert!(!budget_fits(0.0, 10.0) && !budget_fits(11.0, 10.0));
        assert!(!budget_fits(f64::NAN, 10.0) && !budget_fits(1.0, 0.0));
    }

    #[test]
    fn the_budget_starts_at_the_default_and_keeps_the_players_choice() {
        let budget =
            |budget: Option<f64>, last: Option<f64>, remaining: Option<f64>, initialized: bool| {
                let got = session_budget(&SessionBudgetRequest {
                    budget: budget.map(JsNumber),
                    last_positive: last.map(JsNumber),
                    remaining: remaining.map(JsNumber),
                    initialized,
                });
                (got.budget, got.cap, got.last_positive, got.initialized)
            };
        // No allowance yet: no default, nothing to plan.
        assert_eq!(budget(None, None, None, false), (None, 0.0, 8.0, false));
        assert_eq!(
            budget(None, None, Some(0.0), false),
            (None, 0.0, 8.0, false)
        );
        // The first allowance sets the default, under the cap.
        assert_eq!(
            budget(None, None, Some(30.0), false),
            (Some(8.0), 30.0, 8.0, true)
        );
        assert_eq!(
            budget(None, None, Some(3.0), false),
            (Some(3.0), 3.0, 3.0, true)
        );
        // The cap is the per-batch limit when more trades are left.
        assert_eq!(
            budget(Some(20.0), Some(20.0), Some(80.0), true),
            (Some(20.0), 50.0, 20.0, true)
        );
        // A smaller allowance cuts the budget; a budget at 0 returns to the last one.
        assert_eq!(
            budget(Some(20.0), Some(20.0), Some(4.0), true),
            (Some(4.0), 4.0, 4.0, true)
        );
        assert_eq!(
            budget(Some(0.0), Some(6.0), Some(10.0), true),
            (Some(6.0), 10.0, 6.0, true)
        );
        assert_eq!(
            budget(Some(5.0), Some(5.0), Some(0.0), true),
            (Some(0.0), 0.0, 5.0, true)
        );
        // An empty field stays empty.
        assert_eq!(
            budget(None, Some(5.0), Some(10.0), true),
            (None, 10.0, 5.0, true)
        );
    }
    #[test]
    fn selector_shared_contract() {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/selector.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            let request: SessionRequest = serde_json::from_value(case["request"].clone()).unwrap();
            validate_session_request(&request).unwrap();
            let actual = select_session(request);
            let expected: SessionPlan = serde_json::from_value(case["expected"].clone()).unwrap();
            assert_eq!(actual, expected, "{}", case["name"]);
        }
    }
    #[test]
    fn sets_share_the_component_pool() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/sets.json"
        ))
        .unwrap();
        let mut candidates: Vec<SessionCandidate> = fixture["owned"].as_object().unwrap().iter().map(|(slug, count)| {
            serde_json::from_value(serde_json::json!({"key":slug,"slug":slug,"name":slug,"owned":count,"sellable":count,
                "leveled":0,"type":"Prime","hold":false,"bulk":false,
                "market":{"low_sell":fixture["part_prices"][slug],"median_now":fixture["part_prices"][slug],"vol":30}})).unwrap()
        }).collect();
        let set: SessionCandidate = serde_json::from_value(serde_json::json!({"key":"example_set","slug":"example_set","name":"Example Set",
            "owned":2,"sellable":2,"leveled":0,"type":"Set","hold":false,"bulk":true,"components":fixture["parts"],
            "market":{"low_sell":fixture["set_price"],"median_now":fixture["set_price"],"vol":30}})).unwrap();
        candidates.push(set);
        for mode in [
            SessionMode::Fast,
            SessionMode::PerTrade,
            SessionMode::Clear,
            SessionMode::Max,
        ] {
            let plan = select_session(SessionRequest {
                candidates: candidates.clone(),
                mode,
                budget: 2.0,
                target: None,
            });
            let mut consumed = BTreeMap::<String, f64>::new();
            for row in &plan.rows {
                for (slug, count) in row
                    .candidate
                    .components
                    .clone()
                    .unwrap_or_else(|| BTreeMap::from([(row.candidate.slug.clone(), 1.0)]))
                {
                    *consumed.entry(slug).or_default() += count * row.quantity;
                }
                if row.candidate.components.is_some() {
                    assert_eq!(row.per_trade, 1.0);
                }
            }
            for (slug, count) in consumed {
                assert!(count <= fixture["owned"][slug].as_f64().unwrap());
            }
            if mode == SessionMode::Max {
                assert_eq!(plan.rows.len(), 1);
                assert_eq!(plan.rows[0].candidate.slug, "example_set");
                assert_eq!(
                    plan.rows[0].quantity,
                    fixture["expected_sets"].as_f64().unwrap()
                );
                // A bulk-flagged set still trades one set per exchange.
                assert_eq!(plan.rows[0].per_trade, 1.0);
            }
            if mode == SessionMode::PerTrade {
                assert_eq!(plan.rows[0].candidate.slug, "example_set");
                assert_eq!(plan.trades, 2);
            }
        }
        candidates.last_mut().unwrap().components = Some(BTreeMap::from([("barrel".into(), 7.0)]));
        assert!(select_session(SessionRequest {
            candidates,
            mode: SessionMode::Max,
            budget: 2.0,
            target: None
        })
        .rows
        .iter()
        .all(|row| row.candidate.components.is_none()));
    }
    #[test]
    fn lot_shared_contract() {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/lots.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            if let Some(lot) = case["per_trade"].as_f64() {
                assert_eq!(
                    valid_session_lot(
                        case["quantity"].as_f64().unwrap(),
                        lot,
                        case["bulk_tradable"].as_bool().unwrap()
                    ),
                    case["valid"].as_bool().unwrap()
                );
            }
        }
    }
    /// The `modes.json` inventory as candidates, in fixture order.
    fn mode_inventory() -> (Value, Vec<SessionCandidate>) {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/modes.json"
        ))
        .unwrap();
        let candidates = fixture["inventory"].as_array().unwrap().iter().map(|r| {
            serde_json::from_value(serde_json::json!({
                "key": r["slug"], "slug": r["slug"], "name": r["slug"], "owned": r["quantity"],
                "sellable": r["quantity"], "leveled": 0, "type": "Mod", "hold": false, "bulk": r["bulk"],
                "market": {"avg": r["price"], "low_sell": r["price"], "median_now": r["price"],
                    "vol": r["volume"], "top_buy": 0}
            }))
            .unwrap()
        }).collect();
        (fixture, candidates)
    }
    fn plan(
        candidates: Vec<SessionCandidate>,
        mode: SessionMode,
        budget: f64,
        target: Option<f64>,
    ) -> SessionPlan {
        select_session(SessionRequest {
            candidates,
            mode,
            budget,
            target,
        })
    }
    #[test]
    fn each_mode_has_its_documented_selection_behavior() {
        let (fixture, inventory) = mode_inventory();
        for case in fixture["cases"].as_array().unwrap() {
            let mode: SessionMode = serde_json::from_value(case["mode"].clone()).unwrap();
            let budget = case["budget"].as_f64().unwrap();
            let chosen = plan(inventory.clone(), mode, budget, None);
            let rows: Vec<Value> = chosen
                .rows
                .iter()
                .map(|r| serde_json::json!([r.candidate.slug, r.quantity, r.per_trade]))
                .collect();
            let expected: Vec<Value> = case["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| serde_json::json!([r[0], r[1].as_f64(), r[2].as_f64()]))
                .collect();
            assert_eq!(rows, expected, "{}", case["mode"]);
            assert_eq!(
                Some(chosen.total),
                case["total"].as_f64(),
                "{}",
                case["mode"]
            );
            assert_eq!(f64::from(chosen.trades), budget, "{}", case["mode"]);
            let reversed = inventory.iter().rev().cloned().collect();
            assert_eq!(
                plan(reversed, mode, budget, None),
                chosen,
                "{} is order independent",
                case["mode"]
            );
        }
    }
    #[test]
    fn protected_copies_bound_the_lot_and_hold_advice_is_not_a_prohibition() {
        let (_, inventory) = mode_inventory();
        let mut held = inventory[1].clone();
        held.sellable = 3.0;
        held.hold = true;
        let chosen = plan(vec![held.clone()], SessionMode::Max, 8.0, None);
        assert_eq!(chosen.rows[0].quantity, 3.0);
        assert!(chosen.rows[0].reason.contains("Hold advice"));
        held.sellable = 0.0;
        assert!(plan(vec![held], SessionMode::Max, 8.0, None)
            .rows
            .is_empty());
    }
    #[test]
    fn best_sells_now_modes_leave_held_items_for_later() {
        let (_, inventory) = mode_inventory();
        let mut held = inventory[1].clone();
        held.hold = true;
        for mode in [SessionMode::Fast, SessionMode::PerTrade] {
            let chosen = plan(vec![held.clone()], mode, 8.0, None);
            assert!(chosen.rows.is_empty(), "{mode:?} lists a held item");
            let says_why = chosen
                .excluded
                .iter()
                .any(|e| e.reason.contains("90-day low"));
            assert!(says_why, "{mode:?} does not say why");
        }
        for mode in [SessionMode::Clear, SessionMode::Max] {
            let chosen = plan(vec![held.clone()], mode, 8.0, None);
            let dropped = chosen
                .excluded
                .iter()
                .any(|e| e.reason.contains("90-day low"));
            assert!(!dropped, "{mode:?} drops a held item");
        }
    }
    #[test]
    fn a_target_stops_selection_allows_a_bundle_overshoot_and_reports_shortfall() {
        let (_, inventory) = mode_inventory();
        let covered = plan(inventory.clone(), SessionMode::Max, 3.0, Some(500.0));
        assert_eq!(
            (covered.trades, covered.total, covered.shortfall),
            (1, 600.0, Some(0.0))
        );
        assert_eq!(
            plan(inventory, SessionMode::Max, 1.0, Some(1000.0)).shortfall,
            Some(400.0)
        );
    }
    #[test]
    fn unpriced_refined_synthetic_and_ambiguous_rows_are_excluded() {
        let (_, inventory) = mode_inventory();
        let mut unpriced = inventory[0].clone();
        unpriced.market = serde_json::json!({"avg": 0, "low_sell": 0, "median_now": 0, "vol": 300});
        let mut refined = inventory[1].clone();
        refined.subtype = Some("radiant".into());
        let mut synthetic = inventory[2].clone();
        synthetic.slug = "example_set".into();
        let rows = vec![
            unpriced,
            refined,
            synthetic,
            inventory[3].clone(),
            inventory[3].clone(),
        ];
        assert!(plan(rows, SessionMode::Max, 50.0, None).rows.is_empty());
    }
    #[test]
    fn a_missing_bid_stays_unknown_and_a_thin_aspirational_ask_is_clamped() {
        let (_, inventory) = mode_inventory();
        let mut thin = inventory[2].clone();
        thin.market["low_sell"] = serde_json::json!(2000);
        thin.market["median_now"] = serde_json::json!(20);
        let chosen = plan(vec![thin], SessionMode::Max, 1.0, None);
        assert_eq!(chosen.rows[0].bid, None);
        assert_eq!(chosen.rows[0].platinum, 30.0);
        assert!(chosen.rows[0].reason.contains("Thin market"));
    }
    #[test]
    fn invalid_budgets_allocate_nothing() {
        let (_, inventory) = mode_inventory();
        for budget in [0.0, -1.0, 1.5] {
            assert!(
                plan(inventory.clone(), SessionMode::Max, budget, None)
                    .rows
                    .is_empty(),
                "{budget}"
            );
        }
    }
    #[test]
    fn nonfinite_budget_cannot_allocate() {
        for budget in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let request = SessionRequest {
                candidates: vec![],
                mode: SessionMode::Max,
                budget,
                target: Some(f64::NAN),
            };
            let plan = select_session(request);
            assert_eq!(plan.trades, 0);
            assert_eq!(plan.target, None);
        }
    }

    #[test]
    fn a_listing_goes_out_in_the_largest_lot_that_divides_it() {
        for (quantity, lot) in [
            (27, 3),
            (10, 5),
            (12, 6),
            (6, 6),
            (7, 1),
            (11, 1),
            (1, 1),
            (0, 1),
        ] {
            assert_eq!(listing_lot(quantity, 20), lot, "{quantity}");
        }
        // No lot passes the lot limit: 6 at 600p go 3 a trade, at 1500p 2.
        assert_eq!(listing_lot(6, 600), 3);
        assert_eq!(listing_lot(6, 1500), 2);
        assert_eq!(listing_lot(6, 3000), 1);
        assert_eq!(listing_lot(6, 0), 6);
        assert_eq!(listing_trades(6.0, true, 600.0), 2.0);
        assert_eq!(listing_trades(9.0, true, 20.0), 3.0);
        assert_eq!(listing_trades(7.0, true, 20.0), 7.0);
        assert_eq!(listing_trades(12.0, true, 20.0), 2.0);
        assert_eq!(listing_trades(9.0, false, 20.0), 9.0);
        for bad in [0.0, -1.0, 2.5, f64::NAN] {
            assert_eq!(listing_trades(bad, true, 20.0), 0.0, "{bad}");
        }
    }

    #[test]
    fn every_listing_lot_is_one_the_planner_accepts() {
        for quantity in 1..=60u32 {
            for price in [MIN_PLATINUM, 20, 499, 501, 1000, 2999, MAX_PLATINUM] {
                let lot = listing_lot(quantity, price);
                assert!(
                    valid_session_lot(f64::from(quantity), f64::from(lot), true),
                    "{quantity} at {price}"
                );
                assert!(lot * price <= MAX_PLATINUM, "{quantity} at {price}");
                assert_eq!(
                    listing_trades(f64::from(quantity), true, f64::from(price)) * f64::from(lot),
                    f64::from(quantity)
                );
            }
        }
    }
    #[test]
    fn splits_at_the_trades_left_without_reordering() {
        let split = |remaining: Option<f64>| {
            split_by_trades(&TradeSplitRequest {
                trades: [2.0, 3.0, 1.0].map(JsNumber).to_vec(),
                remaining: remaining.map(JsNumber),
            })
        };
        assert_eq!(
            split(Some(4.0)),
            TradeSplit {
                cut: 1,
                used: 2.0,
                later_trades: 4.0
            }
        );
        assert_eq!(
            split(Some(6.0)),
            TradeSplit {
                cut: 3,
                used: 6.0,
                later_trades: 0.0
            }
        );
        assert_eq!(split(Some(0.0)).cut, 0);
        assert_eq!(
            split(None),
            TradeSplit {
                cut: 3,
                used: 6.0,
                later_trades: 0.0
            }
        );
        assert_eq!(
            split(Some(f64::INFINITY)),
            TradeSplit {
                cut: 3,
                used: 6.0,
                later_trades: 0.0
            }
        );
    }
}
