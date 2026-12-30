use crate::js::JsNumber;
use crate::limits::{max_lot, MAX_PER_TRADE, MAX_PLAN_ITEMS, MAX_PLATINUM, MIN_PLATINUM};
use crate::math::sell_priority::{clearing_price, slow_to_sell, PricedEntry, LIQUID_VOL};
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
    /// Copies on the item's own live order. A send replaces that order, so
    /// its row starts from them and `sellable` adds to them. 0 when nothing
    /// is listed or the orders are unread.
    #[serde(default)]
    #[ts(optional, as = "Option<f64>")]
    pub listed: f64,
    /// The copies one trade of that order moves; 0 when nothing is listed.
    #[serde(default)]
    #[ts(optional, as = "Option<f64>")]
    pub listed_per_trade: f64,
    /// The most copies the item's own order can list: the copies the scan
    /// holds that can trade, or for a set what its parts make once kept
    /// copies and other listings are set aside. Null when the orders are
    /// unread.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub holds: Option<f64>,
    /// The verdict on the item's own live order (`holdings::Holdings::orders`)
    /// when it has a kind: an order My orders flags, sure or not, is left
    /// for the player to fix there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub verdict: Option<crate::holdings::OrderQuantity>,
    /// Whether that order is hidden. Nobody can buy from a hidden order, so
    /// it takes no trades today, and the plan leaves its item out: a send
    /// keeps it hidden.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub listed_hidden: bool,
    /// Whether the item waits in an interrupted batch. That batch is still
    /// to be resumed or discarded, and listing the item again beside it
    /// would send it twice.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[ts(optional, as = "Option<bool>")]
    pub waiting: bool,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct SessionRequest {
    pub candidates: Vec<SessionCandidate>,
    pub mode: SessionMode,
    /// The trades this batch may add: new trades only.
    pub budget: f64,
    pub target: Option<f64>,
    /// Today's trades left, which new trades and the trades of copies
    /// already listed on the plan's rows share. Null when unknown: the
    /// budget then caps both.
    #[serde(default)]
    #[ts(optional)]
    pub remaining: Option<f64>,
    /// The account's live sell orders; null when unread.
    #[serde(default)]
    #[ts(optional)]
    pub listings: Option<f64>,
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
    /// The listing review's caution, when the row's price is more than the
    /// band off the 48h average, under or over it (over it only when some
    /// seller asks no more than that price). The row lists at the
    /// market's price either way and says so before the review does; the
    /// player decides.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub price_off: Option<crate::review::PriceOff>,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct SessionExclusion {
    pub name: String,
    pub reason: String,
}
#[derive(Clone, Debug, Default, Deserialize, Serialize, TS, PartialEq)]
pub struct SessionPlan {
    pub rows: Vec<SessionRow>,
    /// New trades: the trades the rows' added copies take.
    pub trades: u32,
    /// The rest of the rows' trades, for the copies already listed on them.
    #[serde(default)]
    pub listed_trades: u32,
    /// Live listings that are on no row: they reserve nothing, but may also
    /// use trades today. Null when the orders are unread.
    #[serde(default)]
    pub other_listings: Option<u32>,
    /// What the added copies ask.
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
#[derive(Clone, Copy, Debug, PartialEq)]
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

/// A whole count from a request field: anything else is 0.
fn count(n: f64) -> f64 {
    if safe(n) && n > 0.0 {
        n
    } else {
        0.0
    }
}

/// The copies a row of `candidate` starts from: those on its live order.
fn listed_copies(candidate: &SessionCandidate) -> f64 {
    count(candidate.listed)
}

/// The lot a row of `listed + free` copies goes out in. The mode's lot over
/// the whole row, or the live order's own when that is larger, searched down
/// to the first lot that fits: within the lot limits, reaching the next
/// multiple of the lot above the listed copies (a send must add a copy), in
/// Clear dividing the whole row, and never costing more than one trade per
/// copy it adds over what the live order already takes: one free copy must
/// not turn x12 at 6 a trade into 13 trades. `None` when no lot fits. With
/// nothing listed this is the mode's lot over the free copies.
fn whole_row_lot(
    candidate: &SessionCandidate,
    mode: SessionMode,
    set: bool,
    price: f64,
) -> Option<f64> {
    let single = set || mode == SessionMode::Fast || !candidate.bulk;
    let listed = listed_copies(candidate);
    let total = listed + count(candidate.sellable);
    let live = if listed > 0.0 {
        count(candidate.listed_per_trade).max(1.0)
    } else {
        0.0
    };
    let maximum = f64::from(MAX_PLATINUM);
    let mode_lot = if single {
        1.0
    } else {
        f64::from(MAX_PER_TRADE)
            .min(total)
            .min((maximum / price).floor())
    };
    let limit = f64::from(max_lot(candidate.bulk && !set));
    let mut lot = mode_lot.max(live).floor();
    while lot >= 1.0 {
        if lot <= limit
            && price * lot <= maximum
            && ((listed / lot).floor() + 1.0) * lot <= total
            && relist_trades(listed, live, lot)
            && (mode != SessionMode::Clear || total % lot == 0.0)
        {
            return Some(lot);
        }
        lot -= 1.0;
    }
    None
}

/// Whether a first add at `lot` costs no more than one trade per copy it
/// adds over the trades the live order (`listed` at `live` a trade) takes.
fn relist_trades(listed: f64, live: f64, lot: f64) -> bool {
    if listed <= 0.0 {
        return true;
    }
    let next = ((listed / lot).floor() + 1.0) * lot;
    next / lot <= (listed / live).ceil() + (next - listed)
}

/// The copies a row's first add carries, and those every later add within
/// `budget` new trades carries, over its free copies: what the batch adds of
/// it, which is all it earns from it.
fn added_within(candidate: &SessionCandidate, lot: f64, budget: u32) -> (f64, f64) {
    let listed = listed_copies(candidate);
    let total = listed + count(candidate.sellable);
    let next = ((listed / lot).floor() + 1.0) * lot;
    let Some(first) = session_added(next, listed, lot).filter(|_| next <= total) else {
        return (0.0, 0.0);
    };
    if first.trades > f64::from(budget) {
        return (first.copies, 0.0);
    }
    let later = ((total - next) / lot)
        .floor()
        .min(f64::from(budget) - first.trades)
        .max(0.0);
    (first.copies, first.copies + later * lot)
}

/// Why a row of `candidate` cannot take part in the plan because of the
/// listing it already has, or `None`. `first` is the lot the row would go out
/// in and the trades today it may use: a row's first add relists every
/// listed copy, so a listing that already takes those trades leaves no room
/// for one added copy, and the row would otherwise vanish without a word.
pub fn listing_exclusion(
    candidate: &SessionCandidate,
    first: Option<(f64, TradeCap)>,
) -> Option<String> {
    let listed = listed_copies(candidate);
    if let Some((verdict, kind)) = candidate
        .verdict
        .as_ref()
        .and_then(|verdict| Some((verdict, verdict.kind?)))
    {
        use crate::holdings::QuantityKind;
        let fits = verdict.fits.unwrap_or(0);
        return Some(match (kind, verdict.certain) {
            (QuantityKind::NotOwned | QuantityKind::Excess, true) => {
                format!("Listed x{listed}, you hold {fits} - fix it in My orders.")
            }
            (QuantityKind::Kept, true) => {
                format!("Listed x{listed} sells copies you keep - fix it in My orders.")
            }
            (QuantityKind::OverListed, true) => format!(
                "Listed x{listed}, and your other listings share its copies - fix it in My orders."
            ),
            _ => format!("Listed x{listed} may be more than you can sell - check it in My orders."),
        });
    }
    // No verdict judges it - the scan vouches for nothing, or the listing
    // changed since - yet a plan never builds on a listing past what the
    // last scan leaves for it. Without a verdict the cause is unknown (kept
    // copies, a trade since), so it is advice, as an unsure verdict is.
    if let Some(holds) = candidate.holds.filter(|n| n.is_finite()) {
        if listed > holds.max(0.0) {
            return Some(format!(
                "Listed x{listed} may be more than you can sell - check it in My orders."
            ));
        }
    }
    let (lot, cap) = first?;
    let taken = (listed / lot).floor();
    if listed > 0.0 && count(candidate.sellable) >= 1.0 && taken + 1.0 > f64::from(cap.trades) {
        return Some(match cap.kind {
            CapKind::Today => format!(
                "Your x{listed} listing already takes {taken} of the {} trades left today.",
                cap.trades
            ),
            CapKind::Budget => format!(
                "Your x{listed} listing already takes {taken} of the {} trades in this batch.",
                cap.trades
            ),
        });
    }
    None
}

/// The trades a plan's rows may use in all, new and listed together.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TradeCap {
    pub trades: u32,
    pub kind: CapKind,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CapKind {
    /// Today's trades left.
    Today,
    /// The budget, when today's trades left are unknown.
    Budget,
}

fn valid_set(candidate: &SessionCandidate) -> bool {
    candidate.slug.ends_with("_set")
        && candidate.components.as_ref().is_some_and(|parts| {
            !parts.is_empty()
                && parts
                    .iter()
                    .all(|(slug, count)| slug != &candidate.slug && safe(*count) && *count > 0.0)
                && parts.values().sum::<f64>() <= f64::from(MAX_PER_TRADE)
        })
}

/// A set in the batch takes its parts' copies first, as Sell's set rows do
/// (`planners::allocate_sets`): a part copy that makes an offered set is not
/// offered again as a part, so the batch never breaks up a set Sell would
/// sell whole. The pane offers only sets that sell better than their parts
/// (`planners::sells_as_set`). `pool` is each part's sellable copies.
fn reserve_set_copies(
    candidates: &mut [SessionCandidate],
    pool: &BTreeMap<String, f64>,
) -> BTreeMap<String, String> {
    use crate::planners::{allocate_sets, AllocateSetsRequest, PartStock, SetToAllocate};
    let sets: Vec<SetToAllocate> = candidates
        .iter()
        .filter(|candidate| valid_set(candidate))
        .filter_map(|candidate| {
            Some(SetToAllocate {
                slug: candidate.slug.clone(),
                parts: candidate.components.clone()?,
                takes_copies: true,
                market: None,
            })
        })
        .collect();
    if sets.is_empty() {
        return BTreeMap::new();
    }
    let allocation = allocate_sets(&AllocateSetsRequest {
        sets,
        parts: pool
            .iter()
            .map(|(slug, copies)| PartStock {
                slug: slug.clone(),
                owned: *copies,
                available: *copies,
                market: None,
            })
            .collect(),
    });
    let set_names: BTreeMap<&str, &str> = candidates
        .iter()
        .map(|c| (c.slug.as_str(), c.name.as_str()))
        .collect();
    // The set each part gives copies to.
    let mut absorbed = BTreeMap::new();
    for set in allocation.sets.iter().filter(|set| set.copies > 0.0) {
        for part in allocation.available.keys() {
            let used = allocation.in_sets.get(part).copied().unwrap_or(0.0);
            let in_this = candidates.iter().any(|c| {
                c.slug == set.slug
                    && c.components
                        .as_ref()
                        .is_some_and(|parts| parts.contains_key(part))
            });
            if used > 0.0 && in_this {
                if let Some(name) = set_names.get(set.slug.as_str()) {
                    absorbed
                        .entry(part.clone())
                        .or_insert_with(|| (*name).to_owned());
                }
            }
        }
    }
    for candidate in candidates.iter_mut() {
        if let Some(set) = allocation
            .sets
            .iter()
            .find(|set| set.slug == candidate.slug)
        {
            if valid_set(candidate) {
                candidate.sellable = count(candidate.sellable).min(set.copies);
            }
        } else if let Some(left) = allocation.available.get(&candidate.slug) {
            if candidate.components.is_none() && pool.contains_key(&candidate.slug) {
                candidate.sellable = *left;
            }
        }
    }
    absorbed
}

pub fn select_session(request: SessionRequest) -> SessionPlan {
    let maximum = f64::from(MAX_PLATINUM);
    let cap = if safe(request.budget) {
        request.budget.clamp(0.0, MAX_PLAN_ITEMS as f64) as u32
    } else {
        0
    };
    let whole = match request.remaining.filter(|n| n.is_finite()) {
        Some(remaining) => TradeCap {
            trades: remaining.clamp(0.0, f64::from(u32::MAX)).floor() as u32,
            kind: CapKind::Today,
        },
        None => TradeCap {
            trades: cap,
            kind: CapKind::Budget,
        },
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
    let listings = request.listings.filter(|n| safe(*n) && *n >= 0.0);
    let mut candidates = request.candidates;
    let in_sets = reserve_set_copies(&mut candidates, &available);
    let names: BTreeMap<String, String> = candidates
        .iter()
        .map(|c| (c.slug.clone(), c.name.clone()))
        .collect();
    let mut eligible = Vec::new();
    for candidate in candidates {
        let m = &crate::tiers::cached_unit(candidate.market.clone(), candidate.bulk);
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
        let valid_set = valid_set(&candidate);
        let unsupported = candidate.supported == Some(false)
            || candidate.subtype.as_ref().is_some_and(|s| !s.is_empty())
            || ((candidate.components.is_some() || candidate.slug.ends_with("_set")) && !valid_set)
            || candidate.item_type.to_lowercase().contains("riven")
            || counts.get(&candidate.slug) != Some(&1);
        let reason = if unsupported {
            Some("This item identity is not supported in Trade Session yet.".to_owned())
        } else if candidate.waiting {
            Some("Waiting in an interrupted batch - resume or discard that batch first.".to_owned())
        } else if let Some(reason) = listing_exclusion(&candidate, None) {
            Some(reason)
        } else if candidate.listed_hidden && listed_copies(&candidate) > 0.0 {
            // A send keeps an order's visibility, so copies added to a
            // hidden one would spend trades on a listing nobody can buy from.
            Some("Hidden on warframe.market - show it in My orders.".to_owned())
        } else if in_sets.contains_key(&candidate.slug)
            && count(candidate.sellable) <= 0.0
            && listed_copies(&candidate) <= 0.0
        {
            // Every copy went to the set: its row, or its line among the
            // exclusions, names this part.
            continue;
        } else if !safe(candidate.sellable)
            || candidate.sellable <= 0.0
            || !safe(candidate.owned)
            || candidate.sellable > candidate.owned
        {
            Some("No confirmed sellable copies after protection and trade checks.".to_owned())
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
            Some("No credible price within the listing limits.".to_owned())
        } else if candidate.hold
            && matches!(request.mode, SessionMode::Fast | SessionMode::PerTrade)
        {
            // Sell advice says this price sits near its 90-day low. The two
            // modes that pick "best sells now" leave it out, as Top Picks
            // does; Clear and Max keep it at the reduced weight below,
            // because emptying the inventory or the plat total accepts that.
            Some("Near its 90-day low, so this mode waits for a recovery. Clear Inventory and Max Value can still include it.".to_owned())
        } else if matches!(request.mode, SessionMode::Fast | SessionMode::Clear)
            && slow_to_sell(volume)
        {
            Some(format!(
                "Slow to sell: under {LIQUID_VOL} sales in 48 hours, so this mode leaves it out."
            ))
        } else {
            None
        };
        let lot = if reason.is_none() {
            whole_row_lot(&candidate, request.mode, valid_set, price)
        } else {
            None
        };
        let reason = reason.or_else(|| match lot {
            Some(lot) => listing_exclusion(&candidate, Some((lot, whole))),
            None if listed_copies(&candidate) > 0.0 => {
                let free = count(candidate.sellable);
                Some(format!(
                    "Listed in lots of {} - {free} free {} for a whole lot.",
                    count(candidate.listed_per_trade).max(1.0),
                    if free == 1.0 {
                        "copy waits"
                    } else {
                        "copies wait"
                    }
                ))
            }
            None => Some("No confirmed sellable copies after protection and trade checks.".into()),
        });
        let (Some(lot), None) = (lot, reason.clone()) else {
            let mut reason = reason.unwrap_or_default();
            // A set left out keeps the part copies it took, so they are
            // named here rather than vanishing from the batch.
            let held: Vec<&str> = in_sets
                .iter()
                .filter(|(_, set)| **set == candidate.name)
                .map(|(part, _)| names.get(part).map_or(part.as_str(), String::as_str))
                .collect();
            if !held.is_empty() {
                reason = format!("{reason} Its parts wait with it: {}.", held.join(", "));
            }
            result.excluded.push(SessionExclusion {
                name: candidate.name,
                reason,
            });
            continue;
        };
        let total = listed_copies(&candidate) + count(candidate.sellable);
        let bid = Some(number(m, "top_buy")).filter(|n| *n > 0.0);
        let weight = if candidate.hold { 0.6 } else { 1.0 };
        // Max and Per Trade weigh what the batch adds: a listed copy is
        // relisted, not sold again.
        let (first_added, added) = added_within(&candidate, lot, cap);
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
            SessionMode::Clear => {
                let clears = ((total - listed_copies(&candidate)) / lot).ceil() <= f64::from(cap)
                    && total / lot <= f64::from(whole.trades);
                vec![f64::from(u8::from(clears)) * weight, lot * weight, volume]
            }
            SessionMode::Max => vec![price * added * weight, volume],
            SessionMode::PerTrade => vec![price * first_added * weight, volume],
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
                price_off: crate::review::off_average(
                    price,
                    priced.avg,
                    priced.vol,
                    priced.low_sell,
                ),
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
    // A row's first add relists its listed copies with the added ones, up to
    // the next whole lot, and charges the row's trades; later adds step by
    // the lot. Only added copies are new trades, which the budget caps; the
    // listed copies' trades count against today's trades left with them.
    let mut add = |row: &mut SessionRow, result: &mut SessionPlan| {
        if goal.is_some_and(|g| result.total >= g) {
            return false;
        }
        let listed = listed_copies(&row.candidate);
        let lot = row.per_trade;
        let next = if row.quantity == 0.0 {
            ((listed / lot).floor() + 1.0) * lot
        } else {
            row.quantity + lot
        };
        if next > listed + count(row.candidate.sellable) {
            return false;
        }
        let Some(after) = session_added(next, listed, lot) else {
            return false;
        };
        let before =
            session_added(row.quantity.max(listed), listed, lot).map_or(0.0, |added| added.trades);
        let new_trades = (after.trades - before) as u32;
        let row_listed = (next / lot) as u32 - after.trades as u32;
        let listed_trades = row_listed.saturating_sub(row.trades.saturating_sub(before as u32));
        if result.trades + new_trades > cap
            || result.trades + result.listed_trades + new_trades + listed_trades > whole.trades
        {
            return false;
        }
        let fresh = next - row.quantity.max(listed);
        let components = row
            .candidate
            .components
            .clone()
            .unwrap_or_else(|| BTreeMap::from([(row.candidate.slug.clone(), 1.0)]));
        if components
            .iter()
            .any(|(slug, count)| available.get(slug).copied().unwrap_or(0.0) < count * fresh)
        {
            return false;
        }
        for (slug, count) in components {
            if let Some(left) = available.get_mut(&slug) {
                *left -= count * fresh;
            }
        }
        row.quantity = next;
        row.trades = (next / lot) as u32;
        result.trades += new_trades;
        result.listed_trades += listed_trades;
        result.total += row.platinum * fresh;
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
            SessionMode::Fast if row.per_trade > 1.0 => format!(
                "Relists in its live lots of {}; match credible asks.",
                row.per_trade
            ),
            SessionMode::Fast => "Liquid singles; match credible asks.".into(),
            SessionMode::PerTrade => {
                format!("{}p per suggested exchange.", row.platinum * row.per_trade)
            }
            SessionMode::Clear
                if row.quantity == listed_copies(&row.candidate) + row.candidate.sellable =>
            {
                "Clears this safe spare stack.".into()
            }
            _ => "Prioritizes listing value within the budget.".into(),
        }];
        if slow_to_sell(volume) {
            let sales = match volume {
                0.0 => "no sales".to_owned(),
                1.0 => "1 sale".to_owned(),
                n => format!("{n} sales"),
            };
            reasons.push(format!(
                "Slow to sell: {sales} in 48 hours, so expect to wait for a buyer."
            ));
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
    result.other_listings = listings.map(|listings| {
        let on_rows = result
            .rows
            .iter()
            .filter(|row| listed_copies(&row.candidate) > 0.0)
            .count();
        (listings as u32).saturating_sub(u32::try_from(on_rows).unwrap_or(u32::MAX))
    });
    result.shortfall = goal.map(|g| (g - result.total).max(0.0));
    result
}

/// One item's copies as a Trade Session counts them.
#[derive(Clone, Debug, Default, Deserialize, Serialize, TS, PartialEq)]
pub struct SessionCopies {
    /// Copies a send may add to the item's own order; for a set, the whole
    /// sets its parts' free copies make. Null when the orders are unread.
    pub free: Option<u32>,
    /// Owned less what the keep rules hold, listed copies included: all a
    /// plan can go on while the orders are unread.
    pub estimated: u32,
    /// Copies on the item's own order. Null when the orders are unread.
    pub listed: Option<u32>,
    /// The copies one trade of that order moves; null when nothing is listed.
    pub listed_per_trade: Option<u32>,
    /// That order's price per copy, when one is listed: WFM prices a lot,
    /// so a lot of 6 at 48p lists each copy at 8p.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub listed_platinum: Option<f64>,
    /// The most the item's own order can list (see
    /// [`SessionCandidate::holds`]). Null when the orders are unread.
    pub holds: Option<u32>,
    /// The verdict on the item's own order when it has a kind (see
    /// [`SessionCandidate::verdict`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub verdict: Option<crate::holdings::OrderQuantity>,
    /// Whether that order is hidden.
    #[serde(default)]
    pub hidden: bool,
    /// The most copies a Trade Session send may list of the item: its free
    /// copies and the ones its order already lists, or the estimate while
    /// the orders are unread, which is what the planner went on then. The
    /// send check caps with it, and the review caps each row with it.
    #[serde(default)]
    pub cap: u32,
}

impl SessionCopies {
    fn with_cap(mut self) -> Self {
        self.cap = match (self.free, self.listed) {
            (Some(free), Some(listed)) => {
                free.saturating_add(listed.min(self.holds.unwrap_or(listed)))
            }
            _ => self.estimated,
        };
        self
    }
}

/// An own live order as a Trade Session reads it: its lot and whether
/// buyers can see it.
#[derive(Clone, Copy, Debug, Deserialize, Serialize, TS, PartialEq, Eq)]
pub struct LiveLot {
    pub per_trade: u32,
    pub visible: bool,
    /// The order's price for one whole lot, as WFM stores it, so a batch
    /// row can show what a relist moves it from.
    #[serde(default)]
    pub platinum: Option<u32>,
}

impl LiveLot {
    fn unit_price(&self) -> Option<f64> {
        crate::listing::unit_price(f64::from(self.platinum?), f64::from(self.per_trade))
    }
}

/// A Trade Session's copies of each unranked item and each set in `recipes`
/// (set slug to part slug to copies), from holdings read with the account's
/// orders when `input` has them. `lots` is each own unranked order's lot and
/// visibility, by slug. A set's free and estimated copies are the whole sets
/// its parts' make; its live order counts as listed, and it holds what
/// holdings lets that order keep (`own_sets`), or with no order the sets its
/// parts' tradeable copies make.
pub fn session_copies(
    input: &crate::holdings::HoldingsInput,
    lots: &BTreeMap<String, LiveLot>,
    recipes: &BTreeMap<String, BTreeMap<String, u32>>,
) -> BTreeMap<String, SessionCopies> {
    use crate::holdings::{holdings, Identity, Issue};
    let held = holdings(input);
    let read = input.orders.is_some()
        && !held
            .issues
            .iter()
            .any(|issue| matches!(issue, Issue::Orders { .. }));
    let own = |slug: &str| {
        input
            .orders
            .iter()
            .flatten()
            .filter(|order| order.slug == slug && order.rank.is_none() && order.subtype.is_none())
            .fold(0_u32, |sum, order| sum.saturating_add(order.quantity))
    };
    let verdict = |slug: &str| {
        input
            .orders
            .iter()
            .flatten()
            .filter(|order| order.slug == slug && order.rank.is_none() && order.subtype.is_none())
            .find_map(|order| held.orders.get(&order.id))
            .filter(|verdict| verdict.kind.is_some())
            .cloned()
    };
    let mut out = BTreeMap::<String, SessionCopies>::new();
    for row in held
        .rows
        .values()
        .filter(|row| row.rank.is_none() && row.identity == Identity::Listable)
    {
        let entry = out.entry(row.slug.clone()).or_default();
        entry.estimated = entry.estimated.saturating_add(row.estimated.unwrap_or(0));
        if read {
            entry.free = Some(
                entry
                    .free
                    .unwrap_or(0)
                    .saturating_add(row.free.unwrap_or(0)),
            );
        }
    }
    for (slug, entry) in &mut out {
        if !read {
            continue;
        }
        let listed = own(slug);
        entry.listed = Some(listed);
        entry.listed_per_trade =
            (listed > 0).then(|| lots.get(slug).map_or(1, |lot| lot.per_trade));
        entry.hidden = listed > 0 && lots.get(slug).is_some_and(|lot| !lot.visible);
        entry.listed_platinum = lots
            .get(slug)
            .filter(|_| listed > 0)
            .and_then(LiveLot::unit_price);
        entry.verdict = verdict(slug);
        entry.holds = Some(
            input
                .rows
                .iter()
                .filter(|row| &row.slug == slug && row.rank.is_none() && row.subtype.is_none())
                .fold(0_u32, |sum, row| {
                    sum.saturating_add(row.count.saturating_sub(row.leveled))
                }),
        );
    }
    out.retain(|_, copies| copies.estimated > 0 || copies.listed.unwrap_or(0) > 0);
    let parts = out.clone();
    for (set, recipe) in recipes {
        let whole = |copies: &dyn Fn(&SessionCopies) -> Option<u32>| {
            recipe
                .iter()
                .map(|(part, required)| {
                    let have = parts.get(part).and_then(copies).unwrap_or(0);
                    have.checked_div(*required).unwrap_or(0)
                })
                .min()
                .unwrap_or(0)
        };
        let estimated = whole(&|c| Some(c.estimated));
        let live = if read { own(set) } else { 0 };
        if recipe.is_empty() || (estimated == 0 && live == 0) {
            continue;
        }
        out.insert(
            set.clone(),
            SessionCopies {
                free: read.then(|| whole(&|c| c.free)),
                estimated,
                listed: read.then_some(live),
                listed_per_trade: (live > 0).then_some(1),
                listed_platinum: lots
                    .get(set)
                    .filter(|_| live > 0)
                    .and_then(LiveLot::unit_price),
                holds: read.then(|| match held.own_sets.get(set) {
                    Some(fits) if live > 0 => *fits,
                    _ => whole(&|c| c.holds),
                }),
                hidden: live > 0 && lots.get(set).is_some_and(|lot| !lot.visible),
                verdict: if read { verdict(set) } else { None },
                cap: 0,
            },
        );
    }
    out.into_iter()
        .map(|(slug, copies)| (slug, copies.with_cap()))
        .collect()
}

/// What the review plans a batch again from (see [`refresh_candidates`]).
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct RefreshRequest {
    pub candidates: Vec<SessionCandidate>,
    /// The session's copies, by slug, as `trade_session_state` counted them.
    pub copies: BTreeMap<String, SessionCopies>,
    /// The account's sell orders the review just read.
    pub orders: Vec<ReadOrder>,
}

/// One of the account's sell orders as the review read it.
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct ReadOrder {
    pub slug: String,
    #[serde(default)]
    pub rank: Option<u64>,
    #[serde(default)]
    pub subtype: Option<String>,
    pub quantity: u32,
    #[serde(default)]
    pub per_trade: Option<u32>,
    pub visible: bool,
}

/// A plan's candidates again, with the listings the review just read and
/// the copies counted with them. A listing is the order's own, since a send
/// replaces that order; when the copies were counted without the orders,
/// the free ones are the estimate less that listing. A row never offers
/// more than it did, listed copies included.
pub fn refresh_candidates(request: RefreshRequest) -> Vec<SessionCandidate> {
    request
        .candidates
        .into_iter()
        .map(|mut candidate| {
            let copies = candidate
                .subtype
                .as_ref()
                .is_none_or(|s| s.is_empty())
                .then(|| request.copies.get(&candidate.slug))
                .flatten();
            let Some(copies) = copies else {
                candidate.listed = 0.0;
                candidate.listed_per_trade = 0.0;
                candidate.holds = None;
                candidate.verdict = None;
                candidate.listed_hidden = false;
                candidate.sellable = 0.0;
                return candidate;
            };
            let live = request.orders.iter().find(|order| {
                order.slug == candidate.slug
                    && order.rank.unwrap_or(0) == 0
                    && crate::orders::row_version(order.rank.is_some(), order.subtype.as_deref())
                        .is_none_or(str::is_empty)
            });
            let listed = live.map_or(0, |order| order.quantity);
            let free = copies
                .free
                .unwrap_or_else(|| copies.estimated.saturating_sub(listed));
            candidate.sellable =
                f64::from(free).min(count(candidate.sellable) + listed_copies(&candidate));
            candidate.listed = f64::from(listed);
            candidate.listed_per_trade =
                live.map_or(0.0, |order| f64::from(order.per_trade.unwrap_or(1).max(1)));
            candidate.listed_hidden = live.is_some_and(|order| !order.visible);
            candidate.holds = copies.holds.map(f64::from);
            candidate.verdict.clone_from(&copies.verdict);
            candidate
        })
        .collect()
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
    fn whole_listings() -> Value {
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/whole-listings.json"
        ))
        .unwrap()
    }

    /// A review row for each planned row, as the listing review opens it.
    fn review_rows(plan: &SessionPlan) -> Value {
        Value::Array(
            plan.rows
                .iter()
                .map(|row| {
                    serde_json::json!({
                        "include": true, "platinum": row.platinum, "quantity": row.quantity,
                        "sellable": row.candidate.listed + row.candidate.sellable,
                        "per_trade": row.per_trade, "bulk": row.candidate.bulk, "session": true,
                        "slug": row.candidate.slug, "components": row.candidate.components,
                        "component_limits": row.component_limits, "listed": row.candidate.listed,
                    })
                })
                .collect(),
        )
    }

    #[test]
    fn a_row_plans_its_whole_listing() {
        use crate::review::{review_plan, PlanProblem, PlanRequest};
        for case in whole_listings()["planner"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let request: SessionRequest = serde_json::from_value(case["request"].clone()).unwrap();
            validate_session_request(&request).unwrap();
            let plan = select_session(request.clone());
            let rows: Vec<Value> = plan
                .rows
                .iter()
                .map(|r| serde_json::json!([r.candidate.key, r.quantity, r.per_trade, r.trades]))
                .collect();
            let expected: Vec<Value> = case["rows"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| serde_json::json!([r[0], r[1].as_f64(), r[2].as_f64(), r[3]]))
                .collect();
            assert_eq!(rows, expected, "{name}");
            assert_eq!(Value::from(plan.trades), case["trades"], "{name}");
            assert_eq!(
                Value::from(plan.listed_trades),
                case["listed_trades"],
                "{name}"
            );
            assert_eq!(
                serde_json::to_value(plan.other_listings).unwrap(),
                case["other_listings"],
                "{name}"
            );
            let excluded: Vec<Value> = plan
                .excluded
                .iter()
                .map(|e| serde_json::json!([e.name, e.reason]))
                .collect();
            assert_eq!(Value::Array(excluded), case["excluded"], "{name}");
            // The review opens the plan as planned: sendable, with the same
            // new and listed trades.
            let review: PlanRequest = serde_json::from_value(serde_json::json!({
                "rows": review_rows(&plan),
                "session": { "remaining": request.remaining, "budget": request.budget },
            }))
            .unwrap();
            let review = review_plan(&review);
            for problem in [
                PlanProblem::BelowListed,
                PlanProblem::Lot,
                PlanProblem::OverSellable,
                PlanProblem::ComponentsOver,
            ] {
                assert!(!review.problems.contains(&problem), "{name}: {problem:?}");
            }
            if !plan.rows.is_empty() {
                assert_eq!(review.trades, Some(f64::from(plan.trades)), "{name}");
                assert_eq!(
                    review.listed_trades,
                    Some(f64::from(plan.listed_trades)),
                    "{name}"
                );
                assert_eq!(review.total, plan.total, "{name}");
            }
        }
    }

    #[test]
    fn every_planned_row_is_one_the_review_sends_as_planned() {
        let (_, inventory) = mode_inventory();
        for listed in 0..=7u32 {
            for lot in 1..=6u32 {
                for free in 0..=7u32 {
                    let candidates: Vec<SessionCandidate> = inventory
                        .iter()
                        .cloned()
                        .map(|mut c| {
                            c.listed = f64::from(listed);
                            c.listed_per_trade = f64::from(if listed > 0 { lot } else { 0 });
                            c.sellable = f64::from(free);
                            c.owned = f64::from(listed + free);
                            c
                        })
                        .collect();
                    for mode in [
                        SessionMode::Fast,
                        SessionMode::PerTrade,
                        SessionMode::Clear,
                        SessionMode::Max,
                    ] {
                        let request = SessionRequest {
                            candidates: candidates.clone(),
                            mode,
                            budget: 8.0,
                            target: None,
                            remaining: Some(30.0),
                            listings: None,
                        };
                        let plan = select_session(request);
                        let review: crate::review::PlanRequest =
                            serde_json::from_value(serde_json::json!({
                                "rows": review_rows(&plan),
                                "session": { "remaining": 30, "budget": 8 },
                            }))
                            .unwrap();
                        let review = crate::review::review_plan(&review);
                        let at = format!("{mode:?} listed {listed} at {lot}, {free} free");
                        assert!(
                            review.problems.is_empty() || plan.rows.is_empty(),
                            "{at}: {:?}",
                            review.problems
                        );
                        assert!(
                            plan.trades <= 8 && plan.trades + plan.listed_trades <= 30,
                            "{at}"
                        );
                        for row in &plan.rows {
                            assert!(row.quantity > row.candidate.listed, "{at}");
                            // A relist never costs more than one trade per copy it adds.
                            if listed > 0 {
                                assert!(
                                    f64::from(row.trades)
                                        <= (f64::from(listed) / f64::from(lot)).ceil()
                                            + (row.quantity - f64::from(listed)),
                                    "{at}: {} trades for x{}",
                                    row.trades,
                                    row.quantity
                                );
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn a_relist_reads_the_lot_price_per_copy() {
        // WFM prices a lot: 48p for a lot of 6 is 8p a copy, the unit the
        // batch row compares it with.
        let case = whole_listings()["copies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["lots"].as_object().is_some_and(|l| !l.is_empty()))
            .unwrap()
            .clone();
        let input: crate::holdings::HoldingsInput =
            serde_json::from_value(case["input"].clone()).unwrap();
        let slug = "braton_prime_barrel".to_owned();
        let lots = BTreeMap::from([(
            slug.clone(),
            LiveLot {
                per_trade: 6,
                visible: true,
                platinum: Some(48),
            },
        )]);
        let copies = session_copies(&input, &lots, &BTreeMap::new());
        assert_eq!(copies[&slug].listed_platinum, Some(8.0));
    }
    #[test]
    fn a_sessions_copies_are_counted_from_holdings() {
        for case in whole_listings()["copies"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let input: crate::holdings::HoldingsInput =
                serde_json::from_value(case["input"].clone()).unwrap();
            let lots: BTreeMap<String, LiveLot> =
                serde_json::from_value(case["lots"].clone()).unwrap();
            let recipes: BTreeMap<String, BTreeMap<String, u32>> =
                serde_json::from_value(case["recipes"].clone()).unwrap();
            let copies = session_copies(&input, &lots, &recipes);
            let actual: BTreeMap<String, Value> = copies
                .iter()
                .map(|(slug, c)| (slug.clone(), serde_json::to_value(c).unwrap()))
                .collect();
            let expected: BTreeMap<String, Value> =
                serde_json::from_value(case["expect"].clone()).unwrap();
            assert_eq!(actual, expected, "{name}");
        }
    }

    #[test]
    fn a_review_refreshes_its_candidates_with_the_orders_it_read() {
        for case in whole_listings()["refresh"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let request: RefreshRequest = serde_json::from_value(case["request"].clone()).unwrap();
            let actual: Vec<Value> = refresh_candidates(request)
                .iter()
                .map(|c| {
                    serde_json::json!([
                        c.key,
                        c.sellable,
                        c.listed,
                        c.listed_per_trade,
                        c.listed_hidden,
                        c.holds
                    ])
                })
                .collect();
            let expected: Vec<Value> = case["expect"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| {
                    serde_json::json!([
                        r[0],
                        r[1].as_f64(),
                        r[2].as_f64(),
                        r[3].as_f64(),
                        r[4],
                        r[5].as_f64()
                    ])
                })
                .collect();
            assert_eq!(actual, expected, "{name}");
        }
    }

    #[test]
    fn a_fast_row_that_keeps_its_live_lot_says_so() {
        let case = whole_listings()["planner"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| {
                c["name"]
                    .as_str()
                    .unwrap()
                    .starts_with("x6 at 6 a trade and 6 free, Fast")
            })
            .cloned()
            .unwrap();
        let plan = select_session(serde_json::from_value(case["request"].clone()).unwrap());
        assert_eq!(plan.rows[0].per_trade, 6.0);
        assert!(
            plan.rows[0]
                .reason
                .starts_with("Relists in its live lots of 6;"),
            "{}",
            plan.rows[0].reason
        );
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
                remaining: None,
                listings: None,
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
            target: None,
            remaining: None,
            listings: None,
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
            remaining: None,
            listings: None,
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
        assert!(chosen.rows[0]
            .reason
            .contains("Slow to sell: 1 sale in 48 hours"));
    }
    fn single(slug: &str, market: Value) -> SessionCandidate {
        serde_json::from_value(serde_json::json!({
            "key": slug, "slug": slug, "name": slug, "owned": 4, "sellable": 4, "leveled": 0,
            "type": "Mod", "hold": false, "bulk": false, "market": market,
        }))
        .unwrap()
    }
    #[test]
    fn a_batch_lists_at_the_market_price_and_cautions_far_from_the_average() {
        // A crash: asks at 40p under a 100p average. The row lists at the
        // clearing price, as Sell and My orders price it, and carries the
        // review's caution so the player decides before sending.
        let crash = single(
            "crash",
            serde_json::json!({"avg": 100, "low_sell": 40, "median_now": 40, "vol": 300, "top_buy": 0}),
        );
        let row = &plan(vec![crash], SessionMode::Fast, 1.0, None).rows[0];
        assert_eq!(row.platinum, 40.0);
        assert_eq!(
            row.price_off
                .as_ref()
                .map(|off| (off.reference, off.percent, off.off)),
            Some((100.0, 30.0, Some(-60.0)))
        );
        // Just past the band (7p against 10.02p is 30.14% under), the
        // marker rounds away from it: "30%" would contradict "more than 30%".
        let edge = crate::review::off_average(7.0, 10.02, 5.0, 0.0).unwrap();
        assert_eq!(edge.off, Some(-31.0));
        assert_eq!(
            crate::review::off_average(13.1, 10.0, 5.0, 0.0)
                .unwrap()
                .off,
            Some(31.0)
        );
        // Far above the average the same caution shows.
        let above = single(
            "above",
            serde_json::json!({"avg": 30, "low_sell": 60, "median_now": 60, "vol": 300, "top_buy": 0}),
        );
        let row = &plan(vec![above], SessionMode::Fast, 1.0, None).rows[0];
        assert_eq!(row.platinum, 60.0);
        assert!(row.price_off.is_some());
        // Athodai Receiver: 30p is over its 19.8p average but under every
        // seller, so the plan does not argue it down, as the review does not.
        let cheapest = single(
            "cheapest",
            serde_json::json!({"avg": 19.8, "low_sell": 50, "median_now": 20, "median_90d": 20, "vol": 21, "top_buy": 0}),
        );
        let row = &plan(vec![cheapest], SessionMode::Fast, 1.0, None).rows[0];
        assert_eq!((row.platinum, row.price_off), (30.0, None));
        // Meso C9: the one 180p ask is no market to sit under.
        let wish = single(
            "wish",
            serde_json::json!({"avg": 6, "low_sell": 180, "median_now": 6, "median_90d": 6, "vol": 6, "top_buy": 0}),
        );
        let row = &plan(vec![wish], SessionMode::Fast, 1.0, None).rows[0];
        assert_eq!(row.platinum, 9.0);
        assert!(row.price_off.is_some());
        // Within the band there is nothing to say.
        let steady = single(
            "steady",
            serde_json::json!({"avg": 30, "low_sell": 28, "median_now": 28, "vol": 300, "top_buy": 0}),
        );
        assert!(plan(vec![steady], SessionMode::Fast, 1.0, None).rows[0]
            .price_off
            .is_none());
    }
    #[test]
    fn an_item_waiting_in_an_interrupted_batch_is_not_planned_again() {
        let mut waiting = single(
            "waiting",
            serde_json::json!({"avg": 30, "low_sell": 30, "median_now": 30, "vol": 300, "top_buy": 0}),
        );
        waiting.waiting = true;
        let chosen = plan(vec![waiting], SessionMode::Fast, 4.0, None);
        assert!(chosen.rows.is_empty());
        assert!(chosen.excluded[0].reason.contains("interrupted batch"));
    }
    #[test]
    fn a_set_in_the_batch_keeps_its_parts_copies() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/sets.json"
        ))
        .unwrap();
        let mut candidates: Vec<SessionCandidate> = fixture["owned"].as_object().unwrap().iter().map(|(slug, count)| {
            serde_json::from_value(serde_json::json!({"key":slug,"slug":slug,"name":slug,"owned":count,"sellable":count,
                "leveled":0,"type":"Prime","hold":false,"bulk":false,
                "market":{"low_sell":fixture["part_prices"][slug],"median_now":fixture["part_prices"][slug],"vol":30}})).unwrap()
        }).collect();
        candidates.push(serde_json::from_value(serde_json::json!({"key":"example_set","slug":"example_set","name":"Example Set",
            "owned":2,"sellable":2,"leveled":0,"type":"Set","hold":false,"bulk":false,"components":fixture["parts"],
            "market":{"low_sell":fixture["set_price"],"median_now":fixture["set_price"],"vol":30}})).unwrap());
        for mode in [
            SessionMode::Fast,
            SessionMode::PerTrade,
            SessionMode::Clear,
            SessionMode::Max,
        ] {
            let chosen = plan(candidates.clone(), mode, 20.0, None);
            let set = chosen
                .rows
                .iter()
                .find(|r| r.candidate.slug == "example_set");
            assert_eq!(
                set.map(|r| r.quantity),
                fixture["expected_sets"].as_f64(),
                "{mode:?}"
            );
            for row in chosen
                .rows
                .iter()
                .filter(|r| r.candidate.components.is_none())
            {
                assert!(
                    row.quantity
                        <= fixture["expected_left"][&row.candidate.slug]
                            .as_f64()
                            .unwrap(),
                    "{mode:?}: {} sells a copy its set needs",
                    row.candidate.slug
                );
            }
        }
        // A set held back keeps its parts' copies, and says which.
        candidates.last_mut().unwrap().hold = true;
        let chosen = plan(candidates, SessionMode::Fast, 20.0, None);
        let set = chosen
            .excluded
            .iter()
            .find(|e| e.name == "Example Set")
            .unwrap();
        assert!(
            set.reason
                .contains("Its parts wait with it: barrel, blueprint, receiver."),
            "{}",
            set.reason
        );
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
                remaining: None,
                listings: None,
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
