//! The rules My orders and the listing review apply to the account's own sell
//! listings: lot and unit prices, the player's price rule, the live-ask read
//! that skips a troll undercut, listing health against the live book and the
//! last scan, snapshot drift, and what an interrupted batch has left. The
//! views call them synchronously through `market-domain-web`; the
//! TypeScript in `frontend/src/domain/` keeps the call shape.
//!
//! Inputs arrive as the page holds them, so a number can be absent, `null`
//! (JSON's spelling of `NaN`) or fractional where an integer is expected;
//! each rule reads them as the page always did.

use crate::holdings::{Listing, OrderQuantity, QuantityKind};
use crate::limits::{MAX_PER_TRADE, MIN_PLATINUM};
use crate::math::book_depth::{crowded_book, CROWDED_SPREAD};
use crate::math::sell_priority::{self, slow_to_sell, PricedEntry, TROLL_UNDERCUT_RATIO};
use crate::orders::OrderSide;
use crate::page::{self, deserialize_by_reading};
use crate::trade_session::listing_trades;
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashSet};
use ts_rs::TS;

/// How far off the reference price a listing must be before it is worth a
/// reprice. Below this, repricing costs a market write and a trip through the
/// rate limiter to chase noise.
pub const DRIFT_PCT: f64 = 0.2;

/// ...and it must also move by at least this much platinum: 20% of a 5p item
/// is 1p, which is churn, not advice. Both gates must pass.
pub const MIN_DRIFT_PLAT: f64 = 3.0;

/// How many drifted listings My orders shows by default.
pub const DRIFT_LIMIT: usize = 25;

/// The platinum a price rule may take off its basis, and add to it. A stored
/// rule past either end reads as that end.
pub const MIN_PRICE_OFFSET: i32 = -50;
pub const MAX_PRICE_OFFSET: i32 = 50;

/// Most platinum per unit the health check lets an ask sit above the rule's
/// target before it is flagged; a larger stored value reads as this.
pub const MAX_HEALTH_TOLERANCE: u32 = 100;

const MAX_SAFE_INTEGER: f64 = 9_007_199_254_740_991.0;

fn is_safe_integer(x: f64) -> bool {
    x.is_finite() && x.trunc() == x && x.abs() <= MAX_SAFE_INTEGER
}

/// `Math.max`: unlike `f64::max`, a `NaN` operand wins.
fn js_max(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.max(b)
    }
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

/// `Math.round`: halves round up, toward +inf, where `f64::round` rounds
/// them away from zero.
fn js_round(x: f64) -> f64 {
    let floor = x.floor();
    if x - floor >= 0.5 {
        floor + 1.0
    } else {
        floor
    }
}

/// `Number(x) || 0`.
fn num(x: Option<f64>) -> f64 {
    x.filter(|v| v.is_finite() && *v != 0.0).unwrap_or(0.0)
}

/// A figure a rule may use: snapshots write `0` for a statistic they do not
/// carry, so `0`, `null` and absence all mean "unknown".
fn known(value: Option<f64>) -> Option<f64> {
    value.filter(|v| v.is_finite() && *v > 0.0)
}

/// A stable insertion sort: `before(a, b)` puts `a` ahead of `b`, and equal
/// rows keep their order, as `Array.prototype.sort` keeps them. The lists are
/// a book's few buyers or an account's listings; std's sorts each cost the
/// view module several kilobytes per element type.
pub(crate) fn sort_stably<T>(rows: &mut [T], before: impl Fn(&T, &T) -> bool) {
    for i in 1..rows.len() {
        let mut j = i;
        while j > 0
            && rows
                .get(j)
                .zip(rows.get(j - 1))
                .is_some_and(|(a, b)| before(a, b))
        {
            rows.swap(j, j - 1);
            j -= 1;
        }
    }
}

fn lot_ok(lot: f64) -> bool {
    is_safe_integer(lot) && lot >= 1.0 && lot <= f64::from(MAX_PER_TRADE)
}

/// The lot a WFM order's `perTrade` field names: absent or null is one, and
/// anything but a number is no lot, which [`unit_price`] refuses.
pub fn per_trade_lot(per_trade: Option<&Value>) -> f64 {
    match per_trade {
        None | Some(Value::Null) => 1.0,
        Some(value) => value.as_f64().unwrap_or(f64::NAN),
    }
}

/// `lot` as a whole lot size WFM accepts (1..=MAX_PER_TRADE), so every
/// reader of `perTrade` takes the same values: `3.0` is 3, `2.5` is none.
pub fn per_trade_size(lot: f64) -> Option<u32> {
    #[allow(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "lot_ok admits only a whole number in 1..=MAX_PER_TRADE"
    )]
    lot_ok(lot).then_some(lot as u32)
}

/// The per-unit price of a listing whose `platinum` buys one lot of `lot`.
pub fn unit_price(platinum: f64, lot: f64) -> Option<f64> {
    (platinum.is_finite() && platinum > 0.0 && lot_ok(lot)).then_some(platinum / lot)
}

/// The whole-platinum lot total for a per-unit price.
pub fn lot_price(unit: f64, lot: f64) -> Option<f64> {
    (unit.is_finite() && unit > 0.0 && lot_ok(lot)).then(|| (unit * lot).ceil())
}

/// The price to match when a listing stands above the lowest ask of a crowded
/// book, as the total for a lot of `lot`; `None` when there is nothing to act
/// on. `ask` and the book are per unit, `price` buys one lot.
///
/// It speaks only of an ask that belongs to the crowd: Primed Flow asked 80p
/// under a crowd at 93p to 100p on 27 December, and matching that one seller
/// gives away what the other twenty ask. An ask the player cannot type, a
/// fraction of a platinum or one under the 5p minimum, is not one to match.
pub fn crowd_ask(price: f64, lot: f64, ask: f64, low5: f64, low20: f64, sells: f64) -> Option<f64> {
    let band = 1.0 + CROWDED_SPREAD;
    if !lot_ok(lot) || !crowded_book(low5, low20, sells) || low5 > ask * band || ask > low20 * band
    {
        return None;
    }
    let total = ask * lot;
    let whole = total.round();
    let typeable = (total - whole).abs() < 1e-6 && ask >= f64::from(MIN_PLATINUM);
    (typeable && price > whole).then_some(whole)
}

/// Which market figure a suggested ask starts from.
#[derive(Debug, Clone, Copy, PartialEq, Eq, TS)]
pub enum PriceBasis {
    #[ts(rename = "lowest-ask")]
    LowestAsk,
    #[ts(rename = "low5-avg")]
    Low5Avg,
    #[ts(rename = "low20-avg")]
    Low20Avg,
    #[ts(rename = "avg-48h")]
    Avg48h,
    #[ts(rename = "median-90d")]
    Median90d,
}

impl PriceBasis {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "lowest-ask" => Self::LowestAsk,
            "low5-avg" => Self::Low5Avg,
            "low20-avg" => Self::Low20Avg,
            "avg-48h" => Self::Avg48h,
            "median-90d" => Self::Median90d,
            _ => return None,
        })
    }
}

/// A player's pricing rule: a basis plus a platinum offset. It only changes
/// what is suggested; nothing reprices on its own.
#[derive(Debug, Clone, Copy, PartialEq, TS)]
pub struct PriceRule {
    /// `None` for a basis this build does not know, which prices nothing.
    #[ts(as = "PriceBasis")]
    pub basis: Option<PriceBasis>,
    pub offset: f64,
}

impl PriceRule {
    pub(crate) fn read(v: &Value) -> Self {
        Self {
            basis: v
                .get("basis")
                .and_then(Value::as_str)
                .and_then(PriceBasis::parse),
            offset: page::number(v, "offset").map_or(f64::NAN, |offset| {
                offset.clamp(f64::from(MIN_PRICE_OFFSET), f64::from(MAX_PRICE_OFFSET))
            }),
        }
    }
}

/// The figures a basis can read.
#[derive(Debug, Clone, Default, PartialEq, TS)]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct PriceEvidence {
    /// Lowest other online ask (own order excluded), or the troll-clamped
    /// clearing price when no live check has run.
    pub lowest_ask: Option<f64>,
    pub low5_avg: Option<f64>,
    /// Snapshot only: a live check returns at most five asks.
    pub low20_avg: Option<f64>,
    #[ts(rename = "avg48h")]
    pub avg_48h: Option<f64>,
    #[ts(rename = "median90d")]
    pub median_90d: Option<f64>,
}

impl PriceEvidence {
    pub(crate) fn read(v: &Value) -> Self {
        Self {
            lowest_ask: page::number(v, "lowestAsk"),
            low5_avg: page::number(v, "low5Avg"),
            low20_avg: page::number(v, "low20Avg"),
            avg_48h: page::number(v, "avg48h"),
            median_90d: page::number(v, "median90d"),
        }
    }
}

/// The suggested per-unit ask, or `None` when the rule's basis is unknown for
/// this item: an absent statistic must not turn into a plausible-looking price.
///
/// Not rounded: bulk listings compare fractional unit prices, and rounding here
/// hid a real overpricing (6.66p against a 6.5p ask became "fine" against 7p).
/// Callers round when they build the lot total. A negative offset cannot take
/// the price below 1p, or below the basis itself when that is already under 1p.
pub fn price_from_rule(rule: PriceRule, evidence: &PriceEvidence) -> Option<f64> {
    let base = known(match rule.basis? {
        PriceBasis::LowestAsk => evidence.lowest_ask,
        PriceBasis::Low5Avg => evidence.low5_avg,
        PriceBasis::Low20Avg => evidence.low20_avg,
        PriceBasis::Avg48h => evidence.avg_48h,
        PriceBasis::Median90d => evidence.median_90d,
    })?;
    Some(js_max(js_min(base, 1.0), base + rule.offset))
}

/// What a listing's per-copy price is worked out from.
#[derive(Debug, Clone, Default, TS)]
#[ts(optional_fields = nullable)]
pub struct ListingPriceRequest {
    /// The ask the price starts from: the clearing price for a new listing,
    /// the live ask when it is priced from the book.
    #[ts(type = "number")]
    pub ask: f64,
    /// The player's price rule; `null` matches the ask.
    pub rule: Option<PriceRule>,
    /// The rule's other bases, for the row's rank.
    pub evidence: Option<PriceEvidence>,
    /// A Trade Session row: its plan priced it, so the rule does not move it.
    #[ts(optional, as = "Option<bool>")]
    pub session: bool,
    /// Bulk-tradable: the copies go in lots sized by their price.
    #[ts(optional, as = "Option<bool>")]
    pub bulk: bool,
    /// The copies the listing holds, which decide a bulk lot; without them
    /// one copy a trade.
    pub quantity: Option<f64>,
    /// Raw snapshot entry to resolve the rule's evidence from; present when
    /// the page sent the tier instead of precomputed evidence.
    #[ts(optional, type = "unknown")]
    pub item: Option<Value>,
    /// Apply the subtype variant before the rank/evidence selection.
    #[ts(optional)]
    pub apply_variant: Option<bool>,
    #[ts(optional)]
    pub subtype: Option<String>,
    #[ts(optional, type = "number")]
    pub rank: Option<f64>,
}

impl ListingPriceRequest {
    fn read(v: &Value) -> Self {
        let bulk = page::flag(v, "bulk").unwrap_or(false);
        let apply_variant = page::flag(v, "apply_variant").unwrap_or(false);
        let rank = page::number(v, "rank");
        let subtype = page::text(v, "subtype");
        let evidence = if let Some(item) = v.get("item") {
            let base = if apply_variant {
                crate::tiers::variant_entry(Some(item), subtype.as_deref())
            } else {
                (!item.is_null()).then(|| item.clone())
            };
            let resolved = crate::tiers::rank_evidence(base.as_ref(), rank, bulk);
            Some(PriceEvidence::read(&resolved))
        } else {
            page::object(v, "evidence").map(PriceEvidence::read)
        };
        Self {
            ask: page::number(v, "ask").unwrap_or(f64::NAN),
            rule: page::object(v, "rule").map(PriceRule::read),
            evidence,
            session: page::flag(v, "session").unwrap_or(false),
            bulk,
            quantity: page::number(v, "quantity"),
            item: v.get("item").cloned(),
            apply_variant: page::flag(v, "apply_variant"),
            subtype,
            rank,
        }
    }
}

/// The copies one trade of a bulk-tradable listing moves at `platinum` a
/// copy; one when the quantity is not a whole number of copies.
pub(crate) fn bulk_lot(quantity: f64, platinum: f64) -> f64 {
    let trades = listing_trades(quantity, true, platinum);
    if trades > 0.0 {
        quantity / trades
    } else {
        1.0
    }
}

/// The whole per-copy price a listing goes out at, which the listing review
/// prefills, "Use live" sets and the Sell views quote. The ask is whole
/// platinum, as an order's is. A rule prices a lot as the health check does,
/// the whole platinum nearest the target for the lot, and a send prices each
/// copy, so a rule row takes the highest whole per-copy price whose lot stays
/// within it: listed at that, it is not flagged the moment it lands. The lot
/// is the one the copies go in at the target price, not at the row's current
/// one: past 500p a copy, six go three a trade instead of six. Never under
/// `MIN_PLATINUM`; the cases are `tests/fixtures/listing-price/cases.json`.
pub fn listing_price(request: &ListingPriceRequest) -> f64 {
    price_before_minimum(request).max(f64::from(MIN_PLATINUM))
}

/// What [`listing_price`] would ask if warframe.market took any price.
pub(crate) fn price_before_minimum(request: &ListingPriceRequest) -> f64 {
    let ask = request.ask.ceil();
    match request.rule.filter(|_| !request.session) {
        None => ask,
        Some(rule) => {
            let evidence = PriceEvidence {
                lowest_ask: Some(ask),
                ..request.evidence.clone().unwrap_or_default()
            };
            let target = price_from_rule(rule, &evidence).unwrap_or(ask);
            let lot = if request.bulk {
                bulk_lot(request.quantity.unwrap_or(f64::NAN), target.ceil())
            } else {
                1.0
            };
            (whole_lot(target, lot) / lot).floor()
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct LiveAskRead {
    /// The cheapest ask worth competing with, or `null` with no asks.
    pub ask: Option<f64>,
    /// The cheapest ask, when it was skipped as an outlier.
    pub ignored: Option<f64>,
}

/// The cheapest live ask "within reason". Any account can list for 1p, so an
/// ask under [`TROLL_UNDERCUT_RATIO`] times below the median is skipped for the
/// next one, as the snapshot's clearing price does. When every ask is that low
/// the book has moved, not been trolled (a live check returns five asks at
/// most), so the cheapest stands; without a median there is nothing to judge
/// against. `asks` is the live check's list, cheapest first.
pub fn reasonable_lowest_ask(asks: &[f64], median: Option<f64>) -> LiveAskRead {
    let cheapest = asks.first().copied();
    let (Some(lowest), Some(baseline)) = (cheapest, known(median)) else {
        return LiveAskRead {
            ask: cheapest,
            ignored: None,
        };
    };
    match asks
        .iter()
        .position(|ask| ask * TROLL_UNDERCUT_RATIO >= baseline)
    {
        Some(first) if first > 0 => LiveAskRead {
            ask: asks.get(first).copied(),
            ignored: Some(lowest),
        },
        _ => LiveAskRead {
            ask: Some(lowest),
            ignored: None,
        },
    }
}

/// A field whose presence matters even when its value is unknown, as it does
/// under object spread: `Given(None)` is a key holding `null`.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub enum Stated {
    #[default]
    Absent,
    Given(Option<f64>),
}

/// What a health verdict says about one sell listing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum HealthKind {
    /// The ask is above the price rule's target, by default the lowest OTHER
    /// online ask, and above `MIN_PLATINUM` a copy: it won't sell first.
    Overpriced,
    /// A live buyer bids MORE than the ask: platinum left on the table.
    Underbid,
    /// The ask sits well under the price rule's target. It still sells, for
    /// less than it could; the gap must clear the drift gates, because a small
    /// undercut is how most players sell.
    Underpriced,
    /// The listing's quantity exceeds what the last scan says is owned.
    ExcessQty,
    /// The last scan says none is owned: the listing is a ghost.
    NotOwned,
    /// The listing fits the copies the scan can trade, but not the ones the
    /// keep rules leave: selling it sells copies the player keeps.
    KeptQty,
    /// The listing fits the copies the scan can trade on its own, but the
    /// item's other listings (a set listing's parts among them) already take
    /// some: together they list more than the player owns. Which to lower is
    /// the player's call, so no fix is offered.
    OverListed,
    /// A ranked listing above the copies the scan found at its rank and not
    /// in use. The scan may miss ranked copies, so it is advice only.
    RankShort,
}

impl HealthKind {
    /// How the health check names a native quantity verdict.
    pub fn of_quantity(kind: QuantityKind) -> Self {
        match kind {
            QuantityKind::NotOwned => Self::NotOwned,
            QuantityKind::Excess => Self::ExcessQty,
            QuantityKind::Kept => Self::KeptQty,
            QuantityKind::OverListed => Self::OverListed,
            QuantityKind::RankShort => Self::RankShort,
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "overpriced" => Self::Overpriced,
            "underbid" => Self::Underbid,
            "underpriced" => Self::Underpriced,
            "excess-qty" => Self::ExcessQty,
            "not-owned" => Self::NotOwned,
            "kept-qty" => Self::KeptQty,
            "over-listed" => Self::OverListed,
            "rank-short" => Self::RankShort,
            _ => return None,
        })
    }
}

fn side(v: &Value) -> Option<OrderSide> {
    match v.get("type").and_then(Value::as_str) {
        Some("sell") => Some(OrderSide::Sell),
        Some("buy") => Some(OrderSide::Buy),
        _ => None,
    }
}

/// The live top-of-book of one listing's tier, as a live check reports it.
#[derive(Debug, Clone, Default, TS)]
#[ts(optional_fields = nullable)]
pub struct LiveBook {
    /// The best online asks, cheapest first, the listing's own excluded.
    #[ts(as = "Option<Vec<Option<f64>>>", optional = nullable)]
    pub sells: Vec<f64>,
    pub low_sell: Option<f64>,
    pub top_buy: Option<f64>,
    /// Set when this lookup failed; the row has no live data.
    pub error: Option<String>,
}

impl LiveBook {
    pub(crate) fn read(v: &Value) -> Self {
        Self {
            sells: page::numbers(v, "sells"),
            low_sell: page::number(v, "low_sell"),
            top_buy: page::number(v, "top_buy"),
            error: page::text(v, "error"),
        }
    }
}

/// Snapshot statistics of the listing's rank, for the rule bases a live check
/// does not report.
#[derive(Debug, Clone, Default, TS)]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct HealthStats {
    /// A key that is present stands even when it is `null`; only an absent one
    /// lets the live asks stand in, on a rank the snapshot does not describe.
    #[ts(as = "Option<f64>", optional = nullable)]
    pub low5_avg: Stated,
    pub low20_avg: Option<f64>,
    #[ts(rename = "avg48h")]
    pub avg_48h: Option<f64>,
    #[ts(rename = "median90d")]
    pub median_90d: Option<f64>,
    /// Today's median, else the 90-day baseline: what the live-ask read
    /// judges outliers against.
    pub median: Option<f64>,
}

impl HealthStats {
    fn read(v: &Value) -> Self {
        Self {
            low5_avg: v
                .get("low5Avg")
                .map_or(Stated::Absent, |avg| Stated::Given(avg.as_f64())),
            low20_avg: page::number(v, "low20Avg"),
            avg_48h: page::number(v, "avg48h"),
            median_90d: page::number(v, "median90d"),
            median: page::number(v, "median"),
        }
    }
}

/// One of the account's live listings, with what the panel knows about it.
#[derive(Debug, Clone, TS)]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct HealthInput {
    pub id: String,
    pub slug: String,
    pub name: String,
    /// The per-unit price of the listing's lot.
    #[ts(type = "number")]
    pub platinum: Option<f64>,
    #[ts(type = "number")]
    pub quantity: Option<f64>,
    /// Only a sell listing is assessed.
    #[ts(rename = "type", as = "OrderSide")]
    pub side: Option<OrderSide>,
    /// Items per trade.
    pub per_trade: Option<f64>,
    /// Snapshot 48-hour volume of the listing's rank, for the slow to sell label;
    /// `null` when the snapshot does not describe that rank.
    pub vol: Option<f64>,
    /// Live top-of-book for this listing's tier; `null` = not checked.
    pub live: Option<LiveBook>,
    pub stats: Option<HealthStats>,
    /// The native per-order verdict (`holdings::Holdings::orders`), the only
    /// source of the quantity kinds; `null` when the listing was not judged.
    #[ts(optional)]
    pub verdict: Option<OrderQuantity>,
    /// Raw snapshot entry the stats and volume of the listing's own version
    /// are resolved from.
    #[ts(optional, type = "unknown")]
    pub item: Option<Value>,
    #[ts(optional, type = "number")]
    pub rank: Option<f64>,
    /// The version the listing names: a relic's refinement, a fish's size,
    /// blueprint or crafted.
    #[ts(optional = nullable)]
    pub subtype: Option<String>,
}

impl HealthInput {
    /// A verdict present but unreadable is left out and its error pushed to
    /// `unreadable`: the request then fails rather than showing a listing as
    /// unjudged.
    fn read(v: &Value, unreadable: &mut Vec<String>) -> Self {
        let per_trade = page::number(v, "perTrade");
        let rank = page::number(v, "rank");
        let subtype = page::text(v, "subtype");
        let (stats, vol) = if let Some(item) = v.get("item") {
            if item.is_object() {
                let bulk = per_trade.unwrap_or(1.0) > 1.0;
                let evidence =
                    crate::tiers::order_evidence(Some(item), rank, subtype.as_deref(), bulk);
                let vol = crate::tiers::market_for_order(Some(item), rank, subtype.as_deref())
                    .and_then(|tier| page::number(&tier, "vol"));
                (Some(HealthStats::read(&evidence)), vol)
            } else {
                (None, None)
            }
        } else {
            (
                page::object(v, "stats").map(HealthStats::read),
                page::number(v, "vol"),
            )
        };
        Self {
            id: page::text(v, "id").unwrap_or_default(),
            slug: page::text(v, "slug").unwrap_or_default(),
            name: page::text(v, "name").unwrap_or_default(),
            platinum: page::number(v, "platinum"),
            quantity: page::number(v, "quantity"),
            side: side(v),
            per_trade,
            vol,
            live: page::object(v, "live").map(LiveBook::read),
            stats,
            verdict: v
                .get("verdict")
                .filter(|verdict| !verdict.is_null())
                .map(|verdict| serde_json::from_value(verdict.clone()).map_err(|e| e.to_string()))
                .transpose()
                .unwrap_or_else(|error| {
                    unreadable.push(error);
                    None
                }),
            item: v.get("item").cloned(),
            rank,
            subtype,
        }
    }
}

/// What the player asked the health check to flag.
#[derive(Debug, Clone, TS)]
pub struct HealthPrefs {
    pub rule: PriceRule,
    /// Platinum an ask may sit above the rule's target before it is flagged.
    pub tolerance: f64,
    /// A kind this build does not know mutes nothing.
    #[ts(as = "Vec<HealthKind>")]
    pub muted: Vec<HealthKind>,
}

impl HealthPrefs {
    fn read(v: &Value) -> Self {
        Self {
            rule: PriceRule::read(v.get("rule").unwrap_or(&Value::Null)),
            tolerance: page::number(v, "tolerance").map_or(f64::NAN, |tolerance| {
                tolerance.clamp(0.0, f64::from(MAX_HEALTH_TOLERANCE))
            }),
            muted: page::list(v, "muted")
                .unwrap_or_default()
                .iter()
                .filter_map(|kind| kind.as_str().and_then(HealthKind::parse))
                .collect(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HealthIssue {
    pub id: String,
    pub slug: String,
    pub name: String,
    pub kind: HealthKind,
    /// What the listing says now: the unit price for price kinds, the
    /// quantity for quantity kinds.
    pub current: f64,
    /// What to change it to. `0` on `not-owned` means "delete". Price kinds
    /// give the per-unit price of `suggestedLot`.
    pub suggested: f64,
    /// Price kinds only: the whole-platinum lot price a reprice sends.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub suggested_lot: Option<f64>,
    /// `underpriced` only: the item's sales in 48 hours when it is slow to
    /// sell, so the target is not firm.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub slow_vol: Option<f64>,
    /// `overpriced` only: the cheapest live ask, skipped as an outlier.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ignored_ask: Option<f64>,
    /// `overpriced` only: the rule's target sits under `MIN_PLATINUM` a copy,
    /// so the suggestion is that minimum rather than the target.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub floored: Option<bool>,
    /// Quantity kinds only: whether a fix may be offered in one click. A
    /// verdict the app cannot vouch for, an `over-listed`, a `rank-short`
    /// and a `kept-qty` that leaves no copy are advice only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fixable: Option<bool>,
    /// Quantity kinds only: whether the app can vouch for the verdict. One
    /// it cannot is worded as one the player may want to check.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub certain: Option<bool>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HealthSummary {
    pub overpriced: usize,
    pub underbid: usize,
    pub underpriced: usize,
    pub excess_qty: usize,
    pub not_owned: usize,
    pub kept_qty: usize,
    pub over_listed: usize,
    pub rank_short: usize,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub issues: Vec<HealthIssue>,
    pub summary: HealthSummary,
    /// Whether any sell listing was measured against what the player owns.
    pub owned_checked: bool,
    /// Ids of the sell listings a live check answered for whose price stayed unjudged:
    /// the rule starts from an average or median nobody has for that version.
    /// A rule on the lowest ask with nobody else selling is no such gap.
    pub unjudged: Vec<String>,
}

/// A scan's stamp is written when its memory walk ends, and the walk takes
/// a while: when nothing kept when the walk began, it began at most this many
/// seconds before the stamp.
pub const SCAN_WALK_SECS: i64 = 5 * 60;

fn lot_size(per_trade: Option<f64>) -> f64 {
    per_trade
        .filter(|lot| is_safe_integer(*lot) && *lot >= 1.0)
        .unwrap_or(1.0)
}

/// Whole platinum per lot, after rounding to six places as the page did
/// (`Number((unit * lot).toFixed(6))`), so float noise
/// (6.5 x 6 = 39.000000000000004) cannot add a platinum. Only a fraction of at
/// most half a millionth rounds down to the whole number, and no double sits
/// exactly at half, so comparing the fraction against the nearest double to
/// 5e-7 (just under it) decides the ceiling as the rounding would, without
/// formatting a float. The review prices a lot by the same rounding.
pub(crate) fn whole_lot(unit: f64, lot: f64) -> f64 {
    const HALF_MILLIONTH: f64 = 5e-7;
    let x = unit * lot;
    let floor = x.floor();
    let fraction = x - floor;
    let ceiling = if !x.is_finite() || fraction > HALF_MILLIONTH {
        x.ceil()
    } else if fraction == 0.0 {
        x
    } else {
        floor
    };
    js_max(1.0, ceiling)
}

/// Where a price rule puts one lot of a listing: whole platinum, and never
/// under the least this app lists at.
struct LotTarget {
    lot_price: f64,
    /// The rule's own figure sits under that minimum.
    under_floor: bool,
}

impl LotTarget {
    /// `None` when the rule's basis is unknown for the item. A market lot is
    /// whole platinum: comparing against the fractional target flagged a 16p
    /// ask against 15.4p, and Reprice then sent 16p. The app's own send refuses
    /// a lot under the minimum per copy, so a book below it flagged a listing
    /// already there and Reprice failed.
    fn of(rule: PriceRule, evidence: &PriceEvidence, lot: f64) -> Option<Self> {
        let market = whole_lot(price_from_rule(rule, evidence)?, lot);
        let floor = f64::from(MIN_PLATINUM) * lot;
        Some(Self {
            lot_price: js_max(market, floor),
            under_floor: market < floor,
        })
    }
}

/// Whether an ask `gap` platinum a copy away from its target is worth a
/// reprice: both drift gates must pass.
pub(crate) fn worth_repricing(gap: f64, listed: f64) -> bool {
    gap >= MIN_DRIFT_PLAT && gap / listed >= DRIFT_PCT
}

/// What a live check that answered says of a listing's price.
struct LiveRead<'a> {
    book: &'a LiveBook,
    ask: LiveAskRead,
    /// Where the player's rule puts the lot; `None` when nothing gives the
    /// rule a figure to start from.
    target: Option<LotTarget>,
}

fn live_read<'a>(o: &'a HealthInput, rule: PriceRule) -> Option<LiveRead<'a>> {
    let book = o
        .live
        .as_ref()
        .filter(|t| t.error.as_deref().is_none_or(str::is_empty))?;
    let stats = o.stats.clone().unwrap_or_default();
    let sells = book.sells.as_slice();
    let ask = if sells.is_empty() {
        LiveAskRead {
            ask: book.low_sell,
            ignored: None,
        }
    } else {
        reasonable_lowest_ask(sells, stats.median)
    };
    let believable: &[f64] = match ask.ask {
        None => &[],
        Some(ask) => {
            let from = sells.iter().position(|s| *s == ask).unwrap_or(0);
            sells.get(from..).unwrap_or_default()
        }
    };
    let live_low5 = (!believable.is_empty())
        .then(|| believable.iter().fold(0.0, |a, b| a + b) / believable.len() as f64);
    let evidence = PriceEvidence {
        lowest_ask: ask.ask,
        low5_avg: match stats.low5_avg {
            Stated::Absent => live_low5,
            Stated::Given(value) => value,
        },
        low20_avg: stats.low20_avg,
        avg_48h: stats.avg_48h,
        median_90d: stats.median_90d,
    };
    Some(LiveRead {
        target: LotTarget::of(rule, &evidence, lot_size(o.per_trade)),
        book,
        ask,
    })
}

/// The health verdicts for one listing. Only sell listings are assessed: a buy
/// order is the player's own bid, and "someone asks less than your bid" is a
/// purchase, not a problem.
pub fn assess_listing(o: &HealthInput, prefs: &HealthPrefs) -> Vec<HealthIssue> {
    let mut out = Vec::new();
    if o.side != Some(OrderSide::Sell) {
        return out;
    }
    let platinum = o.platinum.unwrap_or(f64::NAN);
    let issue = |kind, current, suggested| HealthIssue {
        id: o.id.clone(),
        slug: o.slug.clone(),
        name: o.name.clone(),
        kind,
        current,
        suggested,
        suggested_lot: None,
        slow_vol: None,
        ignored_ask: None,
        floored: None,
        fixable: None,
        certain: None,
    };

    if let Some(LiveRead {
        book: t,
        ask: read,
        target,
    }) = live_read(o, prefs.rule)
    {
        let lot = lot_size(o.per_trade);
        let listed_lot = js_round(platinum * lot);
        let priced = |kind, lot_price: f64| HealthIssue {
            suggested_lot: Some(lot_price),
            ..issue(kind, platinum, lot_price / lot)
        };
        match (target, t.top_buy) {
            (Some(target), _) if listed_lot > target.lot_price + prefs.tolerance * lot => {
                out.push(HealthIssue {
                    ignored_ask: read.ignored,
                    floored: target.under_floor.then_some(true),
                    ..priced(HealthKind::Overpriced, target.lot_price)
                })
            }
            (_, Some(bid)) if platinum < bid => {
                out.push(priced(HealthKind::Underbid, whole_lot(bid, lot)))
            }
            // Raising an ask to a minimum the market itself sits under leaves
            // no platinum on the table.
            (Some(target), _)
                if !target.under_floor
                    && worth_repricing(target.lot_price / lot - platinum, platinum) =>
            {
                out.push(HealthIssue {
                    slow_vol: o.vol.filter(|vol| slow_to_sell(*vol)),
                    ..priced(HealthKind::Underpriced, target.lot_price)
                });
            }
            _ => {}
        }
    }

    if let Some(verdict) = &o.verdict {
        if let Some(kind) = verdict.kind {
            let fits = verdict.fits.unwrap_or(0);
            let one_click = match kind {
                QuantityKind::NotOwned | QuantityKind::Excess => true,
                QuantityKind::Kept => fits > 0,
                QuantityKind::OverListed | QuantityKind::RankShort => false,
            };
            out.push(HealthIssue {
                fixable: Some(verdict.certain && one_click),
                certain: Some(verdict.certain),
                ..issue(
                    HealthKind::of_quantity(kind),
                    f64::from(verdict.listed),
                    f64::from(fits),
                )
            });
        }
    }
    out.retain(|i| !prefs.muted.contains(&i.kind));
    out
}

pub fn summarize(issues: &[HealthIssue]) -> HealthSummary {
    let mut s = HealthSummary {
        total: issues.len(),
        ..HealthSummary::default()
    };
    for i in issues {
        let count = match i.kind {
            HealthKind::Overpriced => &mut s.overpriced,
            HealthKind::Underbid => &mut s.underbid,
            HealthKind::Underpriced => &mut s.underpriced,
            HealthKind::ExcessQty => &mut s.excess_qty,
            HealthKind::NotOwned => &mut s.not_owned,
            HealthKind::KeptQty => &mut s.kept_qty,
            HealthKind::OverListed => &mut s.over_listed,
            HealthKind::RankShort => &mut s.rank_short,
        };
        *count += 1;
    }
    s
}

/// The verdicts the stored `listing-health` setting mutes, for a check that
/// reads the setting itself rather than receiving the webview's preferences.
/// A value that is absent or does not parse mutes nothing, as in the webview.
pub fn muted_in_setting(raw: Option<&str>) -> Vec<HealthKind> {
    raw.and_then(|raw| serde_json::from_str::<Value>(raw).ok())
        .map(|value| HealthPrefs::read(&value).muted)
        .unwrap_or_default()
}

/// One line of the trade check's listing problems.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "line", rename_all = "snake_case")]
pub enum CheckLine {
    /// A verdict the app can vouch for, named on a line of its own.
    Item { id: String, kind: QuantityKind },
    /// Every verdict the player may want to check, together: one line, so a
    /// scan the app cannot vouch for never floods the check.
    MayBeOff { count: u32 },
    /// Past [`CHECK_ITEM_LINES`], every other listing with a verdict, sure
    /// or not, on one line that points to My orders.
    More { count: u32 },
}

/// The most listings the trade check names one by one; the rest go on one
/// line that points to My orders.
pub const CHECK_ITEM_LINES: usize = 3;

/// The trade check's lines for `listings` judged by `verdicts` (by order id),
/// in listing order, the kinds the player muted left out. Each verdict the app
/// can vouch for is a line of its own, up to [`CHECK_ITEM_LINES`]; the others
/// share one line, a ranked listing short of its rank among them: the scan
/// may miss ranked copies, so it is never one the app vouches for.
pub fn check_lines(
    listings: &[Listing],
    verdicts: &BTreeMap<String, OrderQuantity>,
    muted: &[HealthKind],
) -> Vec<CheckLine> {
    let mut lines = Vec::new();
    let (mut may, mut more) = (0_u32, 0_u32);
    for listing in listings {
        let Some((verdict, kind)) = verdicts.get(&listing.id).and_then(|v| Some((v, v.kind?)))
        else {
            continue;
        };
        if muted.contains(&HealthKind::of_quantity(kind)) {
            continue;
        }
        if !verdict.certain {
            may = may.saturating_add(1);
        } else if lines.len() < CHECK_ITEM_LINES {
            lines.push(CheckLine::Item {
                id: listing.id.clone(),
                kind,
            });
        } else {
            more = more.saturating_add(1);
        }
    }
    if more > 0 {
        lines.push(CheckLine::More {
            count: more.saturating_add(may),
        });
    } else if may > 0 {
        lines.push(CheckLine::MayBeOff { count: may });
    }
    lines
}

/// Every listing's verdicts, in listing order, and their tally.
pub fn assess_listings(orders: &[HealthInput], prefs: &HealthPrefs) -> HealthReport {
    let issues: Vec<HealthIssue> = orders
        .iter()
        .flat_map(|o| assess_listing(o, prefs))
        .collect();
    // A live bid above the ask judges the price without the rule's figure.
    let underbid: HashSet<&str> = issues
        .iter()
        .filter(|issue| issue.kind == HealthKind::Underbid)
        .map(|issue| issue.id.as_str())
        .collect();
    let unjudged = orders
        .iter()
        .filter(|o| o.side == Some(OrderSide::Sell))
        .filter(|_| prefs.rule.basis != Some(PriceBasis::LowestAsk))
        .filter(|o| !underbid.contains(o.id.as_str()))
        .filter(|o| live_read(o, prefs.rule).is_some_and(|read| read.target.is_none()))
        .map(|o| o.id.clone())
        .collect();
    HealthReport {
        summary: summarize(&issues),
        issues,
        unjudged,
        owned_checked: orders.iter().any(|o| {
            o.side == Some(OrderSide::Sell)
                && o.verdict.as_ref().is_some_and(|v| v.scanned.is_some())
        }),
    }
}

/// The snapshot fields the clearing price and the price rule's bases read.
#[derive(Debug, Clone, Default, TS)]
#[ts(optional_fields = nullable)]
pub struct DriftMarket {
    pub vol: Option<f64>,
    pub low_sell: Option<f64>,
    pub avg: Option<f64>,
    pub median_now: Option<f64>,
    pub median_90d: Option<f64>,
    pub thin_median: Option<f64>,
    pub low5_avg: Option<f64>,
    pub low20_avg: Option<f64>,
}

impl DriftMarket {
    fn read(v: &Value) -> Self {
        Self {
            vol: page::number(v, "vol"),
            low_sell: page::number(v, "low_sell"),
            avg: page::number(v, "avg"),
            median_now: page::number(v, "median_now"),
            median_90d: page::number(v, "median_90d"),
            thin_median: page::number(v, "thin_median"),
            low5_avg: page::number(v, "low5_avg"),
            low20_avg: page::number(v, "low20_avg"),
        }
    }

    /// What a price rule reads from the snapshot: the clearing price stands
    /// in for the lowest other ask, since the snapshot cannot tell whose
    /// order is whose.
    fn evidence(&self) -> PriceEvidence {
        PriceEvidence {
            lowest_ask: Some(sell_priority::clearing_price(&PricedEntry {
                vol: num(self.vol),
                low_sell: num(self.low_sell),
                avg: num(self.avg),
                median_now: num(self.median_now),
                median_90d: num(self.median_90d),
                thin_median: num(self.thin_median),
            })),
            low5_avg: self.low5_avg,
            low20_avg: self.low20_avg,
            avg_48h: self.avg,
            median_90d: self.median_90d,
        }
    }
}

#[derive(Debug, Clone, TS)]
#[ts(optional_fields = nullable)]
pub struct DriftInput {
    pub id: String,
    pub slug: String,
    pub name: String,
    #[ts(type = "number")]
    pub platinum: Option<f64>,
    /// Only sell listings are analysed; see [`select_drifted`].
    #[ts(rename = "type")]
    pub side: Option<OrderSide>,
    pub m: Option<DriftMarket>,
    /// Raw snapshot entry, rank and version to resolve `m` from. A version
    /// the snapshot does not price leaves `m` empty, and the listing alone.
    #[ts(optional, type = "unknown")]
    pub item: Option<Value>,
    #[ts(optional, type = "number")]
    pub rank: Option<f64>,
    #[ts(optional = nullable)]
    pub subtype: Option<String>,
    /// Items per trade; `platinum` is one copy's share of the lot.
    #[ts(optional, type = "number | null")]
    pub per_trade: Option<f64>,
}

impl DriftInput {
    fn read(v: &Value) -> Self {
        let rank = page::number(v, "rank");
        let per_trade = page::number(v, "per_trade");
        let subtype = page::text(v, "subtype");
        let m = match v.get("item") {
            Some(item) if item.is_object() => {
                crate::tiers::market_for_order(Some(item), rank, subtype.as_deref())
                    .map(|tier| crate::tiers::cached_unit(tier, per_trade.unwrap_or(1.0) > 1.0))
                    .map(|tier| DriftMarket::read(&tier))
            }
            Some(_) => None,
            None => page::object(v, "m").map(DriftMarket::read),
        };
        Self {
            id: page::text(v, "id").unwrap_or_default(),
            slug: page::text(v, "slug").unwrap_or_default(),
            name: page::text(v, "name").unwrap_or_default(),
            platinum: page::number(v, "platinum"),
            side: side(v),
            m,
            item: v.get("item").cloned(),
            rank,
            subtype,
            per_trade,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum DriftKind {
    Overpriced,
    Underpriced,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct DriftRow {
    pub id: String,
    pub slug: String,
    pub name: String,
    /// What the listing asks now.
    pub listed: f64,
    /// What it would be repriced to.
    pub suggested: f64,
    /// Signed difference, suggested - listed.
    pub delta: f64,
    /// Magnitude of the move as a fraction of the listed price.
    pub delta_pct: f64,
    pub kind: DriftKind,
    /// The item's sales in 48 hours when it is slow to sell. The suggestion
    /// is weak evidence then, so the view says so rather than hiding it.
    pub slow_vol: Option<f64>,
    /// The rule's figure sits under `MIN_PLATINUM`, so the suggestion is
    /// that minimum rather than the market.
    pub floored: bool,
}

/// Listings whose price has drifted far enough from the snapshot to be worth
/// repricing, biggest platinum swing first, which is the order in which
/// repricing pays.
///
/// Judged by the player's price rule, tolerance and muted checks, as a live
/// check judges, so a price their own rule set is never questioned here and
/// then passed there. A rule on the lowest ask starts from the clearing price,
/// the same clamp the sell score uses, so drift inherits its refusal to chase
/// a troll 1p ask or trust a lone aspirational one on a thin book. The
/// snapshot cannot tell whose order is whose, so `low_sell` includes the
/// listing itself: the lowest ask reports no drift, which is right, but as a
/// consequence of the data. A snapshot is weaker evidence than a live book, so
/// an ask above the rule must also clear the drift gates. A target under
/// `MIN_PLATINUM` suggests that minimum, the least this app lists at.
/// Buy orders are skipped rather than inverted: every reference here describes
/// what a SELLER clears at.
pub fn select_drifted(orders: &[DriftInput], prefs: &HealthPrefs, limit: usize) -> Vec<DriftRow> {
    let mut rows: Vec<DriftRow> = orders
        .iter()
        .filter(|o| o.side != Some(OrderSide::Buy))
        .filter_map(|o| {
            let listed = num(o.platinum);
            let m = o.m.as_ref().filter(|_| listed > 0.0)?;
            let lot = lot_size(o.per_trade);
            let target = LotTarget::of(prefs.rule, &m.evidence(), lot)?;
            let suggested = target.lot_price / lot;
            let delta = suggested - listed;
            let (kind, muted) = if delta < 0.0 {
                (DriftKind::Overpriced, HealthKind::Overpriced)
            } else {
                (DriftKind::Underpriced, HealthKind::Underpriced)
            };
            if prefs.muted.contains(&muted)
                || (kind == DriftKind::Underpriced && target.under_floor)
                || (kind == DriftKind::Overpriced
                    && js_round(listed * lot) <= target.lot_price + prefs.tolerance * lot)
                || !worth_repricing(delta.abs(), listed)
            {
                return None;
            }
            Some(DriftRow {
                id: o.id.clone(),
                slug: o.slug.clone(),
                name: o.name.clone(),
                listed,
                suggested,
                delta,
                delta_pct: delta.abs() / listed,
                kind,
                slow_vol: Some(num(m.vol)).filter(|vol| slow_to_sell(*vol)),
                floored: target.under_floor,
            })
        })
        .collect();
    sort_stably(&mut rows, |a, b| a.delta.abs() > b.delta.abs());
    rows.truncate(limit);
    rows
}

/// What an interrupted listing batch should say for itself. A `pending` item
/// was never sent, so Resume sends it; an `uncertain_mutation` item may already
/// have reached the market, so Resume checks current orders before it does
/// anything with one. A batch can hold both, and says so.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct InterruptedBatch {
    pub pending: usize,
    pub uncertain: usize,
    pub done: usize,
    /// Whether Resume may be offered: unsent work, or an unknown outcome a
    /// check of current orders may resolve.
    pub resumable: bool,
}

/// The batch's leftovers, or `None` when nothing needs saying: a plan whose
/// items all finished has no interrupted work, and an empty banner is worse
/// than none. A status this build does not know counts as nothing.
pub fn interrupted_batch<S: AsRef<str>>(statuses: &[S]) -> Option<InterruptedBatch> {
    let count = |wanted: &str| statuses.iter().filter(|s| s.as_ref() == wanted).count();
    let (pending, uncertain) = (count("pending"), count("uncertain_mutation"));
    (pending > 0 || uncertain > 0).then(|| InterruptedBatch {
        pending,
        uncertain,
        done: count("ok"),
        resumable: pending > 0 || uncertain > 0,
    })
}

fn each<T>(v: &Value, key: &str, read: impl Fn(&Value) -> T) -> Vec<T> {
    page::list(v, key)
        .unwrap_or_default()
        .iter()
        .map(read)
        .collect()
}

#[derive(Debug, Clone, TS)]
pub struct PriceRuleRequest {
    pub rule: PriceRule,
    pub evidence: PriceEvidence,
}

impl PriceRuleRequest {
    fn read(v: &Value) -> Self {
        Self {
            rule: PriceRule::read(v.get("rule").unwrap_or(&Value::Null)),
            evidence: PriceEvidence::read(v.get("evidence").unwrap_or(&Value::Null)),
        }
    }
}

#[derive(Debug, Clone, TS)]
pub struct HealthRequest {
    pub orders: Vec<HealthInput>,
    pub prefs: HealthPrefs,
    /// Why a verdict the page sent could not be read; empty when every one
    /// could.
    #[ts(skip)]
    pub unreadable: Vec<String>,
}

impl HealthRequest {
    fn read(v: &Value) -> Self {
        let mut unreadable = Vec::new();
        let orders = page::list(v, "orders")
            .unwrap_or_default()
            .iter()
            .map(|order| HealthInput::read(order, &mut unreadable))
            .collect();
        Self {
            orders,
            prefs: HealthPrefs::read(v.get("prefs").unwrap_or(&Value::Null)),
            unreadable,
        }
    }

    /// [`assess_listings`] over the request, or why a verdict it carries
    /// could not be read: shown without it, a listing would read as checked
    /// and fine.
    pub fn assess(&self) -> Result<HealthReport, String> {
        match self.unreadable.first() {
            Some(error) => Err(format!("A listing verdict could not be read: {error}")),
            None => Ok(assess_listings(&self.orders, &self.prefs)),
        }
    }
}

#[derive(Debug, Clone, TS)]
pub struct DriftRequest {
    pub orders: Vec<DriftInput>,
    pub prefs: HealthPrefs,
    /// Defaults to [`DRIFT_LIMIT`].
    #[ts(optional)]
    pub limit: Option<usize>,
}

impl DriftRequest {
    fn read(v: &Value) -> Self {
        Self {
            orders: each(v, "orders", DriftInput::read),
            prefs: HealthPrefs::read(v.get("prefs").unwrap_or(&Value::Null)),
            limit: v
                .get("limit")
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok()),
        }
    }
}

#[derive(Debug, Clone, TS)]
pub struct BatchRequest {
    /// Each item's journal status; a status this build does not know counts
    /// as nothing.
    pub statuses: Vec<String>,
}

impl BatchRequest {
    fn read(v: &Value) -> Self {
        Self {
            statuses: each(v, "statuses", |s| s.as_str().unwrap_or_default().to_owned()),
        }
    }
}

deserialize_by_reading!(
    PriceRuleRequest,
    ListingPriceRequest,
    HealthRequest,
    DriftRequest,
    BatchRequest
);

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    /// Wisp Prime Set on 27 December: 72 sellers, 59p lowest, 60p to 62p after.
    #[test]
    fn a_price_above_a_crowd_is_told_the_ask_to_match() {
        let wisp = |price: f64, ask: f64| crowd_ask(price, 1.0, ask, 59.8, 62.2, 72.0);
        assert_eq!(wisp(60.0, 59.0), Some(59.0));
        assert_eq!(wisp(90.0, 59.0), Some(59.0));
        assert_eq!(wisp(59.0, 59.0), None, "already matched");
        assert_eq!(wisp(55.0, 59.0), None, "already under");
        assert_eq!(wisp(f64::NAN, 59.0), None, "no price typed");
        assert_eq!(wisp(60.0, 0.0), None, "no ask known");
        assert_eq!(wisp(60.0, 50.0), None, "a lone ask under the crowd");
        assert_eq!(wisp(90.0, 80.0), None, "the crowd has gone since");
        assert_eq!(crowd_ask(60.0, 1.0, 59.0, 59.8, 62.2, 19.0), None);
        assert_eq!(crowd_ask(60.0, 1.0, 59.0, 59.8, 70.0, 72.0), None);
    }

    #[test]
    fn an_ask_that_cannot_be_typed_is_not_one_to_match() {
        // Six for 45p: 7.5p each is no price for one copy, but it is for a lot.
        assert_eq!(crowd_ask(9.0, 1.0, 7.5, 7.6, 8.0, 40.0), None);
        assert_eq!(crowd_ask(48.0, 6.0, 7.5, 7.6, 8.0, 40.0), Some(45.0));
        assert_eq!(crowd_ask(45.0, 6.0, 7.5, 7.6, 8.0, 40.0), None);
        // This app lists nothing under 5p.
        assert_eq!(crowd_ask(5.0, 1.0, 4.0, 4.0, 4.0, 40.0), None);
        assert_eq!(crowd_ask(9.0, 1.0, 5.0, 5.0, 5.0, 40.0), Some(5.0));
    }

    fn listing_price_cases() -> Vec<Value> {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/listing-price/cases.json"
        ))
        .unwrap();
        cases["cases"].as_array().unwrap().clone()
    }

    #[test]
    fn listing_price_shared_contract() {
        for case in listing_price_cases() {
            assert_eq!(
                listing_price(&ListingPriceRequest::read(&case)),
                case["expect"].as_f64().unwrap(),
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn a_listing_sent_at_its_listing_price_is_not_flagged_when_it_lands() {
        for case in listing_price_cases() {
            let request = ListingPriceRequest::read(&case);
            let price = listing_price(&request);
            // The planner prices a Trade Session row, and the floor can lift a
            // price over any target.
            if request.session || price == f64::from(MIN_PLATINUM) {
                continue;
            }
            let Some(quantity) = request.quantity else {
                continue;
            };
            let lot = if request.bulk {
                bulk_lot(quantity, price)
            } else {
                1.0
            };
            let ask = request.ask.ceil();
            let evidence = &case["evidence"];
            let listing = HealthInput::read(
                &json!({
                    "id": "o", "slug": "x", "name": "X", "type": "sell",
                    "platinum": price, "quantity": quantity, "perTrade": lot,
                    "live": { "sells": [ask], "low_sell": ask, "top_buy": null },
                    "stats": { "low5Avg": evidence["low5Avg"], "low20Avg": evidence["low20Avg"],
                               "avg48h": evidence["avg48h"], "median90d": evidence["median90d"] },
                }),
                &mut Vec::new(),
            );
            // With no rule of its own a listing matches the ask, the default rule.
            let rule = if case["rule"].is_null() {
                json!({ "basis": "lowest-ask", "offset": 0 })
            } else {
                case["rule"].clone()
            };
            let prefs = HealthPrefs::read(&json!({ "rule": rule, "tolerance": 0 }));
            assert_eq!(assess_listing(&listing, &prefs), vec![], "{}", case["name"]);
        }
    }

    #[test]
    fn unit_and_lot_prices_match_the_shared_fixture() {
        let cases: Vec<Value> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/prices.json"
        ))
        .unwrap();
        for case in cases {
            let lot = per_trade_lot(case.get("per_trade"));
            let platinum = case["platinum"].as_f64().unwrap();
            assert_eq!(unit_price(platinum, lot), case["unit"].as_f64(), "{case}");
            if let Some(unit) = case["unit"].as_f64() {
                assert_eq!(lot_price(unit, lot), Some(platinum), "{case}");
            }
        }
        assert_eq!(lot_price(6.5, 6.0), Some(39.0));
        assert_eq!(lot_price(f64::NAN, 1.0), None);
        assert_eq!(unit_price(f64::INFINITY, 1.0), None);
        assert_eq!(per_trade_lot(None), 1.0);
        assert_eq!(per_trade_lot(Some(&json!(3.0))), 3.0);
    }

    #[test]
    fn js_rounding_rounds_halves_up() {
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_round(0.499_999_999_999_999_94), 0.0);
        assert!(js_round(f64::NAN).is_nan());
        assert!(js_max(1.0, f64::NAN).is_nan());
    }

    #[test]
    fn a_whole_lot_rounds_to_six_places_before_the_ceiling() {
        assert_eq!(whole_lot(6.5, 6.0), 39.0);
        assert_eq!(whole_lot(2.2 - 1.0, 5.0), 6.0);
        assert_eq!(whole_lot(15.4, 1.0), 16.0);
        assert_eq!(whole_lot(1.000_000_4, 1.0), 1.0);
        assert_eq!(whole_lot(2.000_000_6, 1.0), 3.0);
        assert_eq!(whole_lot(0.2, 1.0), 1.0);
        assert!(whole_lot(f64::NAN, 1.0).is_nan());
        assert_eq!(whole_lot(f64::INFINITY, 1.0), f64::INFINITY);
    }

    fn rule(basis: PriceBasis, offset: f64) -> PriceRule {
        PriceRule {
            basis: Some(basis),
            offset,
        }
    }

    fn evidence() -> PriceEvidence {
        PriceEvidence {
            lowest_ask: Some(20.0),
            low5_avg: Some(22.4),
            low20_avg: Some(27.0),
            avg_48h: Some(25.2),
            median_90d: Some(30.0),
        }
    }

    #[test]
    fn a_rule_adds_its_offset_to_the_basis_unrounded() {
        use PriceBasis::*;
        assert_eq!(
            price_from_rule(rule(Low20Avg, 1.0), &evidence()),
            Some(28.0)
        );
        assert_eq!(
            price_from_rule(rule(LowestAsk, 0.0), &evidence()),
            Some(20.0)
        );
        assert!((price_from_rule(rule(Low5Avg, 1.0), &evidence()).unwrap() - 23.4).abs() < 1e-9);
        assert!((price_from_rule(rule(Avg48h, -2.0), &evidence()).unwrap() - 23.2).abs() < 1e-9);
        assert_eq!(
            price_from_rule(rule(Median90d, 1.0), &evidence()),
            Some(31.0)
        );
    }

    #[test]
    fn a_rule_never_goes_under_1p_or_under_a_sub_1p_basis() {
        let ask = |v| PriceEvidence {
            lowest_ask: Some(v),
            ..PriceEvidence::default()
        };
        assert_eq!(
            price_from_rule(rule(PriceBasis::LowestAsk, -50.0), &ask(3.0)),
            Some(1.0)
        );
        assert_eq!(
            price_from_rule(rule(PriceBasis::LowestAsk, -2.0), &ask(0.5)),
            Some(0.5)
        );
    }

    #[test]
    fn a_rule_suggests_nothing_on_an_unknown_basis() {
        let only_ask = PriceEvidence {
            lowest_ask: Some(20.0),
            ..PriceEvidence::default()
        };
        assert_eq!(
            price_from_rule(rule(PriceBasis::Median90d, 1.0), &only_ask),
            None
        );
        let zero = PriceEvidence {
            low5_avg: Some(0.0),
            ..PriceEvidence::default()
        };
        assert_eq!(price_from_rule(rule(PriceBasis::Low5Avg, 1.0), &zero), None);
        let nan = PriceEvidence {
            avg_48h: Some(f64::NAN),
            ..PriceEvidence::default()
        };
        assert_eq!(price_from_rule(rule(PriceBasis::Avg48h, 0.0), &nan), None);
        assert_eq!(
            price_from_rule(rule(PriceBasis::LowestAsk, 0.0), &PriceEvidence::default()),
            None
        );
    }

    fn read(ask: Option<f64>, ignored: Option<f64>) -> LiveAskRead {
        LiveAskRead { ask, ignored }
    }

    #[test]
    fn the_live_ask_read_skips_a_troll_undercut() {
        assert_eq!(
            reasonable_lowest_ask(&[2.0, 14.0, 15.0], Some(18.0)),
            read(Some(14.0), Some(2.0))
        );
        assert_eq!(
            reasonable_lowest_ask(&[1.0, 2.0, 14.0], Some(18.0)),
            read(Some(14.0), Some(1.0))
        );
        // Believable, at the third exactly too.
        assert_eq!(
            reasonable_lowest_ask(&[12.0, 14.0], Some(18.0)),
            read(Some(12.0), None)
        );
        assert_eq!(
            reasonable_lowest_ask(&[6.0, 14.0], Some(18.0)),
            read(Some(6.0), None)
        );
        // Low all the way up is a move, not a troll.
        assert_eq!(
            reasonable_lowest_ask(&[3.0, 4.0, 5.0], Some(30.0)),
            read(Some(3.0), None)
        );
        assert_eq!(
            reasonable_lowest_ask(&[1.0, 14.0], None),
            read(Some(1.0), None)
        );
        assert_eq!(
            reasonable_lowest_ask(&[1.0, 14.0], Some(0.0)),
            read(Some(1.0), None)
        );
        assert_eq!(reasonable_lowest_ask(&[], Some(18.0)), read(None, None));
    }

    // The listing-health cases are the page's own tests, in its JSON shapes,
    // so they also cover how each field is read off the wire.
    fn listing(over: Value) -> HealthInput {
        let mut base = json!({ "id": "o1", "slug": "x", "name": "X", "platinum": 20, "quantity": 1, "type": "sell", "live": null });
        for (k, v) in over.as_object().unwrap() {
            base[k] = v.clone();
        }
        HealthInput::read(&base, &mut Vec::new())
    }

    fn live(over: Value) -> Value {
        let mut base = json!({ "slug": "x", "sells": [], "buys": [], "low_sell": null, "top_buy": null, "own_ask": null, "own_bid": null, "error": null });
        for (k, v) in over.as_object().unwrap() {
            base[k] = v.clone();
        }
        base
    }

    fn prefs(value: Value) -> HealthPrefs {
        let mut base =
            json!({ "rule": { "basis": "lowest-ask", "offset": 0 }, "tolerance": 0, "muted": [] });
        for (k, v) in value.as_object().unwrap() {
            base[k] = v.clone();
        }
        HealthPrefs::read(&base)
    }

    fn assess(over: Value) -> Value {
        assess_with(over, json!({}))
    }

    fn assess_with(over: Value, p: Value) -> Value {
        serde_json::to_value(assess_listing(&listing(over), &prefs(p))).unwrap()
    }

    fn kinds(issues: &Value) -> Vec<&str> {
        issues
            .as_array()
            .unwrap()
            .iter()
            .map(|i| i["kind"].as_str().unwrap())
            .collect()
    }

    #[test]
    fn health_flags_an_ask_above_the_lowest_other_ask_and_matches_it() {
        let issues = assess(
            json!({ "platinum": 20, "live": live(json!({ "low_sell": 15, "sells": [15, 18] })) }),
        );
        assert_eq!(issues[0]["kind"], "overpriced");
        assert_eq!(issues[0]["suggested"], 15.0);
    }

    #[test]
    fn health_flags_a_bid_above_the_ask() {
        let issues = assess(
            json!({ "platinum": 10, "live": live(json!({ "low_sell": 12, "top_buy": 11 })) }),
        );
        assert_eq!(issues[0]["kind"], "underbid");
        assert_eq!(issues[0]["suggested"], 11.0);
    }

    #[test]
    fn health_is_quiet_on_a_competitive_ask_a_failed_check_and_a_buy_order() {
        assert_eq!(
            assess(
                json!({ "platinum": 12, "live": live(json!({ "low_sell": 12, "top_buy": 9 })) })
            ),
            json!([])
        );
        assert_eq!(
            assess(
                json!({ "platinum": 12, "live": live(json!({ "low_sell": 14, "top_buy": 9 })) })
            ),
            json!([])
        );
        assert_eq!(
            assess(
                json!({ "platinum": 99, "live": live(json!({ "low_sell": 1, "error": "HTTP 404" })) })
            ),
            json!([])
        );
        assert_eq!(
            assess(
                json!({ "type": "buy", "platinum": 1, "live": live(json!({ "low_sell": 5, "top_buy": 4 })) })
            ),
            json!([])
        );
    }

    #[test]
    fn a_price_the_rule_has_no_figure_for_is_counted_apart_from_a_fair_one() {
        let unjudged = |basis: &str, live: Value, item: Value| {
            HealthRequest::read(&json!({
                "orders": [{ "id": "o", "slug": "x", "name": "X", "platinum": 40, "quantity": 1, "type": "sell",
                    "live": live, "item": item, "subtype": "radiant" }],
                "prefs": { "rule": { "basis": basis, "offset": 0 }, "tolerance": 0, "muted": [] },
            }))
            .assess()
            .unwrap()
            .unjudged
            .len()
        };
        let relic = json!({ "median_90d": 20, "vol": 9, "tags": ["relic"] });
        let book = json!({ "low_sell": 40, "sells": [40] });
        assert_eq!(unjudged("median-90d", book.clone(), relic.clone()), 1);
        assert_eq!(unjudged("low5-avg", book.clone(), relic.clone()), 0);
        assert_eq!(unjudged("lowest-ask", book, relic.clone()), 0);
        // Nobody else sells it, and a check that failed is no answer.
        assert_eq!(
            unjudged("lowest-ask", json!({ "sells": [] }), relic.clone()),
            0
        );
        let failed = json!({ "sells": [], "error": "timed out" });
        assert_eq!(unjudged("median-90d", failed, relic.clone()), 0);
        // A buyer bidding more than the ask says the price is too low.
        let bid = json!({ "low_sell": 60, "sells": [60], "top_buy": 55 });
        assert_eq!(unjudged("median-90d", bid, relic), 0);
    }

    #[test]
    fn a_verdict_the_page_cannot_read_fails_the_check() {
        let request = HealthRequest::read(&json!({
            "orders": [
                { "id": "o1", "slug": "x", "name": "X", "platinum": 20, "quantity": 1, "type": "sell",
                  "verdict": { "kind": "not_owned", "listed": 1 } },
                { "id": "o2", "slug": "y", "name": "Y", "platinum": 20, "quantity": 1, "type": "sell",
                  "verdict": null },
            ],
            "prefs": {},
        }));
        assert!(request.assess().is_err(), "a verdict with fields missing");
        let fine = HealthRequest::read(&json!({
            "orders": [{ "id": "o2", "slug": "y", "name": "Y", "platinum": 20, "quantity": 1, "type": "sell", "verdict": null }],
            "prefs": {},
        }));
        assert!(fine.assess().is_ok());
    }

    #[test]
    fn the_stored_setting_mutes_what_the_webview_mutes() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/listing-health-setting.json"
        ))
        .unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let muted: Vec<Value> = muted_in_setting(case["raw"].as_str())
                .into_iter()
                .map(|kind| serde_json::to_value(kind).unwrap())
                .collect();
            assert_eq!(muted, case["muted"].as_array().unwrap().clone(), "{case}");
        }
    }

    #[test]
    fn health_summary_counts_by_kind() {
        let orders: Vec<HealthInput> = [
            json!({ "id": "a", "platinum": 20, "live": live(json!({ "low_sell": 15 })) }),
            json!({ "id": "b", "platinum": 5, "live": live(json!({ "low_sell": 9, "top_buy": 7 })) }),
            json!({ "id": "c", "quantity": 3, "verdict": { "kind": "not_owned", "listed": 3, "fits": 0, "scanned": 0, "given": 0, "unsure": 0, "certain": true } }),
        ]
        .into_iter()
        .map(listing)
        .collect();
        let report = assess_listings(&orders, &prefs(json!({})));
        assert_eq!(
            serde_json::to_value(report.summary).unwrap(),
            json!({ "overpriced": 1, "underbid": 1, "underpriced": 0, "excessQty": 0, "notOwned": 1, "keptQty": 0, "overListed": 0, "rankShort": 0, "total": 3 })
        );
    }

    #[test]
    fn health_targets_the_players_rule() {
        let median = json!({ "rule": { "basis": "median-90d", "offset": 1 } });
        let issues = assess_with(
            json!({ "platinum": 40, "live": live(json!({ "low_sell": 30 })), "stats": { "median90d": 34 } }),
            median.clone(),
        );
        assert_eq!(
            (issues[0]["kind"].as_str(), issues[0]["suggested"].as_f64()),
            (Some("overpriced"), Some(35.0))
        );
        assert_eq!(
            assess_with(
                json!({ "platinum": 35, "live": live(json!({ "low_sell": 30 })), "stats": { "median90d": 34 } }),
                median.clone()
            ),
            json!([])
        );
        assert_eq!(
            assess_with(
                json!({ "platinum": 99, "live": live(json!({ "low_sell": 30 })), "stats": {} }),
                median
            ),
            json!([])
        );
    }

    #[test]
    fn health_tolerance_and_mutes() {
        let o = json!({ "platinum": 17, "live": live(json!({ "low_sell": 15 })) });
        assert_eq!(assess_with(o.clone(), json!({ "tolerance": 2 })), json!([]));
        assert_eq!(
            assess_with(o, json!({ "tolerance": 1 }))[0]["kind"],
            "overpriced"
        );
        // A stored tolerance past the setting's bound reads as the bound.
        let at_bound = json!({ "platinum": 115, "live": live(json!({ "low_sell": 15 })) });
        assert_eq!(
            assess_with(at_bound, json!({ "tolerance": 100 })),
            json!([])
        );
        let past_bound = json!({ "platinum": 116, "live": live(json!({ "low_sell": 15 })) });
        assert_eq!(
            assess_with(past_bound, json!({ "tolerance": 500 }))[0]["kind"],
            "overpriced"
        );
        let rule =
            |offset: i32| PriceRule::read(&json!({ "basis": "lowest-ask", "offset": offset }));
        assert_eq!(rule(80).offset, f64::from(MAX_PRICE_OFFSET));
        assert_eq!(rule(-80).offset, f64::from(MIN_PRICE_OFFSET));
        assert_eq!(rule(-7).offset, -7.0);
        let both = json!({ "quantity": 5, "platinum": 20, "live": live(json!({ "low_sell": 15 })),
            "verdict": { "kind": "excess", "listed": 5, "fits": 2, "scanned": 2, "given": 0, "unsure": 0, "certain": true } });
        assert_eq!(
            kinds(&assess_with(both, json!({ "muted": ["overpriced"] }))),
            ["excess-qty"]
        );
    }

    #[test]
    fn health_skips_a_troll_undercut_on_the_live_book() {
        let troll = live(json!({ "low_sell": 2, "sells": [2, 14, 15] }));
        let issues = assess(json!({ "platinum": 20, "stats": { "median": 18 }, "live": troll }));
        assert_eq!(
            (
                issues[0]["kind"].as_str(),
                issues[0]["suggested"].as_f64(),
                issues[0]["ignoredAsk"].as_f64()
            ),
            (Some("overpriced"), Some(14.0), Some(2.0))
        );
        let above = live(json!({ "low_sell": 2, "sells": [2, 14] }));
        assert_eq!(
            assess(json!({ "platinum": 14, "stats": { "median": 18 }, "live": above.clone() })),
            json!([])
        );
        let under = assess_with(
            json!({ "platinum": 20, "stats": { "median": 18 }, "live": above }),
            json!({ "rule": { "basis": "lowest-ask", "offset": -1 } }),
        );
        assert_eq!(
            (
                under[0]["suggested"].as_f64(),
                under[0]["ignoredAsk"].as_f64()
            ),
            (Some(13.0), Some(2.0))
        );
    }

    #[test]
    fn health_compares_whole_platinum_lots() {
        let low5 = json!({ "rule": { "basis": "low5-avg", "offset": 0 } });
        let book = live(json!({ "low_sell": 15, "sells": [15, 16] }));
        assert_eq!(
            assess_with(
                json!({ "platinum": 16, "stats": { "low5Avg": 15.4 }, "live": book.clone() }),
                low5.clone()
            ),
            json!([])
        );
        let i = assess_with(
            json!({ "platinum": 17, "stats": { "low5Avg": 15.4 }, "live": book }),
            low5,
        );
        assert_eq!(
            (
                i[0]["kind"].as_str(),
                i[0]["suggested"].as_f64(),
                i[0]["suggestedLot"].as_f64()
            ),
            (Some("overpriced"), Some(16.0), Some(16.0))
        );
        let bulk = live(json!({ "low_sell": 6.5, "sells": [6.5] }));
        let j = assess(json!({ "platinum": 40.0 / 6.0, "perTrade": 6, "live": bulk.clone() }));
        assert_eq!(
            (
                j[0]["kind"].as_str(),
                j[0]["suggestedLot"].as_f64(),
                j[0]["suggested"].as_f64()
            ),
            (Some("overpriced"), Some(39.0), Some(6.5))
        );
        assert_eq!(
            assess(json!({ "platinum": 39.0 / 6.0, "perTrade": 6, "live": bulk })),
            json!([])
        );
        // (8.8 - 3) x 5 is 29.000000000000004 in floating point.
        let noisy = json!({ "rule": { "basis": "low5-avg", "offset": -3 } });
        let k = assess_with(
            json!({ "platinum": 7, "perTrade": 5, "stats": { "low5Avg": 8.8 }, "live": live(json!({ "low_sell": 8, "sells": [8] })) }),
            noisy,
        );
        assert_eq!(
            (k[0]["kind"].as_str(), k[0]["suggestedLot"].as_f64()),
            (Some("overpriced"), Some(29.0))
        );
    }

    #[test]
    fn health_on_a_rank_the_snapshot_does_not_describe() {
        let arcane = |platinum: f64, stats: Value| json!({ "platinum": platinum, "stats": stats, "live": live(json!({ "low_sell": 20, "sells": [20, 22, 24] })) });
        let low5 = json!({ "rule": { "basis": "low5-avg", "offset": 0 } });
        assert_eq!(
            assess_with(arcane(21.0, json!({ "median": 2 })), low5.clone()),
            json!([])
        );
        let i = assess_with(arcane(30.0, json!({ "median": 2 })), low5.clone());
        assert_eq!(
            (i[0]["kind"].as_str(), i[0]["suggested"].as_f64()),
            (Some("overpriced"), Some(22.0))
        );
        let median = json!({ "rule": { "basis": "median-90d", "offset": 0 } });
        assert_eq!(
            assess_with(arcane(21.0, json!({ "median": 2 })), median.clone()),
            json!([])
        );
        let described = json!({ "low5Avg": 26, "median90d": 27, "median": 25 });
        let j = assess_with(arcane(21.0, described.clone()), low5);
        assert_eq!(
            (j[0]["kind"].as_str(), j[0]["suggested"].as_f64()),
            (Some("underpriced"), Some(26.0))
        );
        let k = assess_with(arcane(21.0, described), median);
        assert_eq!(
            (k[0]["kind"].as_str(), k[0]["suggested"].as_f64()),
            (Some("underpriced"), Some(27.0))
        );
    }

    #[test]
    fn health_keeps_a_present_but_unknown_snapshot_average() {
        // Object spread: a stats key that is there, even unknown, replaces the
        // live average; only an absent one lets the live asks stand in.
        let low5 = json!({ "rule": { "basis": "low5-avg", "offset": 0 } });
        let book = live(json!({ "low_sell": 20, "sells": [20, 22, 24] }));
        assert_eq!(
            assess_with(
                json!({ "platinum": 30, "stats": { "low5Avg": null }, "live": book.clone() }),
                low5.clone()
            ),
            json!([])
        );
        assert_eq!(
            kinds(&assess_with(
                json!({ "platinum": 30, "stats": {}, "live": book }),
                low5
            )),
            ["overpriced"]
        );
    }

    #[test]
    fn health_flags_an_ask_well_under_the_target() {
        let book =
            |low: f64, bid: Value| live(json!({ "low_sell": low, "sells": [low], "top_buy": bid }));
        let i = assess(json!({ "platinum": 10, "live": book(25.0, Value::Null) }));
        assert_eq!(
            i,
            json!([{ "id": "o1", "slug": "x", "name": "X", "kind": "underpriced", "current": 10.0, "suggested": 25.0, "suggestedLot": 25.0 }])
        );
        assert_eq!(
            assess(json!({ "platinum": 23, "live": book(25.0, Value::Null) })),
            json!([])
        );
        assert_eq!(
            assess(json!({ "platinum": 100, "live": book(110.0, Value::Null) })),
            json!([])
        );
        assert_eq!(
            kinds(&assess(
                json!({ "platinum": 10, "live": book(25.0, json!(12)) })
            )),
            ["underbid"]
        );
        assert_eq!(
            assess(json!({ "platinum": 10, "vol": 2, "live": book(25.0, Value::Null) }))[0]
                ["slowVol"],
            2.0
        );
        assert_eq!(
            assess(json!({ "platinum": 10, "vol": null, "live": book(25.0, Value::Null) }))[0]
                .get("slowVol"),
            None
        );
        assert_eq!(
            assess_with(
                json!({ "platinum": 10, "live": book(25.0, Value::Null) }),
                json!({ "muted": ["underpriced"] })
            ),
            json!([])
        );
    }

    fn liquid(price: f64) -> Value {
        json!({ "vol": 20, "low_sell": price, "avg": price, "median_now": price, "median_90d": price })
    }

    fn drift(orders: &[Value], limit: usize) -> Vec<DriftRow> {
        let orders: Vec<DriftInput> = orders
            .iter()
            .map(|over| {
                let mut base = json!({ "id": "o1", "slug": "mag_prime_set", "name": "Mag Prime Set", "platinum": 100, "type": "sell", "m": liquid(100.0) });
                for (k, v) in over.as_object().unwrap() {
                    base[k] = v.clone();
                }
                DriftInput::read(&base)
            })
            .collect();
        let prefs =
            json!({ "rule": { "basis": "lowest-ask", "offset": 0 }, "tolerance": 0, "muted": [] });
        select_drifted(&orders, &HealthPrefs::read(&prefs), limit)
    }

    /// The hint and a live check on the same book: whatever the hint questions,
    /// the check flags too, at the same price.
    #[test]
    fn the_snapshot_hint_never_questions_a_price_a_live_check_accepts() {
        let stats = json!({ "vol": 20, "low_sell": 30, "avg": 26, "median_now": 30, "median_90d": 22, "low5_avg": 33.4, "low20_avg": 41 });
        let mut hints = 0;
        for basis in [
            "lowest-ask",
            "low5-avg",
            "low20-avg",
            "avg-48h",
            "median-90d",
        ] {
            for (offset, tolerance, lot) in [
                (0, 0, 1),
                (10, 0, 1),
                (-20, 0, 1),
                (0, 15, 1),
                (0, 0, 6),
                (1, 4, 3),
            ] {
                for muted in [json!([]), json!(["overpriced"]), json!(["underpriced"])] {
                    let prefs = HealthPrefs::read(&json!({
                        "rule": { "basis": basis, "offset": offset }, "tolerance": tolerance, "muted": muted,
                    }));
                    for lot_price in (5 * lot..=90 * lot).step_by(lot as usize) {
                        let platinum = f64::from(lot_price) / f64::from(lot);
                        let order = json!({
                            "id": "o", "slug": "x", "name": "X", "type": "sell", "platinum": platinum, "quantity": 6,
                            "m": stats, "per_trade": lot, "perTrade": lot,
                            "live": { "sells": [30], "low_sell": 30, "top_buy": null },
                            "stats": { "low5Avg": 33.4, "low20Avg": 41, "avg48h": 26, "median90d": 22, "median": 30 },
                        });
                        let hint = select_drifted(&[DriftInput::read(&order)], &prefs, 1);
                        let checked =
                            assess_listing(&HealthInput::read(&order, &mut Vec::new()), &prefs);
                        let Some(hint) = hint.first() else { continue };
                        hints += 1;
                        assert_eq!(
                            checked
                                .iter()
                                .map(|i| (i.kind, i.suggested))
                                .collect::<Vec<_>>(),
                            [(
                                match hint.kind {
                                    DriftKind::Overpriced => HealthKind::Overpriced,
                                    DriftKind::Underpriced => HealthKind::Underpriced,
                                },
                                hint.suggested
                            )],
                            "{basis} {offset} ±{tolerance} lot {lot} at {platinum}"
                        );
                    }
                }
            }
        }
        assert!(hints > 1000, "{hints}");
    }

    fn floor_cases() -> Value {
        serde_json::from_str(include_str!(
            "../../../tests/fixtures/listing-health/floor.json"
        ))
        .unwrap()
    }

    fn projected(rows: &Value, keys: &[&str]) -> Value {
        rows.as_array()
            .unwrap()
            .iter()
            .map(|row| {
                keys.iter()
                    .filter(|k| !row[**k].is_null() && row[**k] != json!(false))
                    .map(|k| {
                        let value = row[*k].as_f64().map_or(row[*k].clone(), |n| json!(n));
                        ((*k).to_owned(), value)
                    })
                    .collect::<serde_json::Map<_, _>>()
            })
            .collect()
    }

    #[test]
    fn no_price_fix_goes_under_the_market_minimum() {
        let cases = floor_cases();
        for case in cases["health"].as_array().unwrap() {
            let mut order = case["order"].clone();
            order["live"] = live(order["live"].clone());
            let issues = assess_with(order, case["prefs"].clone());
            assert_eq!(
                projected(&issues, &["kind", "suggested", "suggestedLot", "floored"]),
                projected(
                    &case["expect"],
                    &["kind", "suggested", "suggestedLot", "floored"]
                ),
                "{}",
                case["name"]
            );
        }
        for case in cases["drift"].as_array().unwrap() {
            let rows = drift(
                &[
                    json!({ "platinum": case["listed"], "m": liquid(case["market"].as_f64().unwrap()) }),
                ],
                DRIFT_LIMIT,
            );
            assert_eq!(
                projected(
                    &serde_json::to_value(rows).unwrap(),
                    &["kind", "suggested", "floored"]
                ),
                projected(&case["expect"], &["kind", "suggested", "floored"]),
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn drift_reports_a_listing_the_market_moved_away_from() {
        assert_eq!(drift(&[json!({})], DRIFT_LIMIT), []);
        let over = drift(&[json!({ "m": liquid(60.0) })], DRIFT_LIMIT);
        assert_eq!(
            (
                over[0].kind,
                over[0].listed,
                over[0].suggested,
                over[0].delta
            ),
            (DriftKind::Overpriced, 100.0, 60.0, -40.0)
        );
        assert!((over[0].delta_pct - 0.4).abs() < 1e-9);
        let under = drift(&[json!({ "platinum": 50 })], DRIFT_LIMIT);
        assert_eq!(
            (under[0].kind, under[0].suggested, under[0].delta),
            (DriftKind::Underpriced, 100.0, 50.0)
        );
    }

    #[test]
    fn drift_needs_both_gates() {
        assert_eq!(drift(&[json!({ "m": liquid(110.0) })], DRIFT_LIMIT), []);
        assert_eq!(
            drift(&[json!({ "platinum": 5, "m": liquid(7.0) })], DRIFT_LIMIT),
            []
        );
    }

    #[test]
    fn drift_skips_buy_orders_trolls_and_nonsense() {
        assert_eq!(
            drift(&[json!({ "type": "buy", "m": liquid(60.0) })], DRIFT_LIMIT),
            []
        );
        let troll =
            json!({ "vol": 20, "low_sell": 1, "avg": 38, "median_now": 38, "median_90d": 38 });
        assert_eq!(
            drift(&[json!({ "platinum": 40, "m": troll })], DRIFT_LIMIT),
            []
        );
        assert_eq!(drift(&[json!({ "m": null })], DRIFT_LIMIT), []);
        assert_eq!(drift(&[json!({ "platinum": 0 })], DRIFT_LIMIT), []);
        assert_eq!(
            drift(
                &[json!({ "platinum": null, "m": liquid(60.0) })],
                DRIFT_LIMIT
            ),
            []
        );
        assert_eq!(drift(&[], DRIFT_LIMIT), []);
    }

    #[test]
    fn drift_gives_a_slow_items_sales_and_sorts_by_the_platinum_swing() {
        let slow =
            json!({ "vol": 1, "low_sell": 60, "avg": 60, "median_now": 60, "median_90d": 60 });
        assert_eq!(
            drift(&[json!({ "m": slow })], DRIFT_LIMIT)[0].slow_vol,
            Some(1.0)
        );
        let rows = drift(
            &[
                json!({ "id": "small", "platinum": 10, "m": liquid(20.0) }),
                json!({ "id": "big", "platinum": 400, "m": liquid(200.0) }),
            ],
            DRIFT_LIMIT,
        );
        assert_eq!(
            rows.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["big", "small"]
        );
        let many: Vec<Value> = (0..10)
            .map(|i| json!({ "id": format!("o{i}"), "m": liquid(50.0) }))
            .collect();
        let first = drift(&many, 3);
        assert_eq!(
            first.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["o0", "o1", "o2"]
        );
    }

    #[test]
    fn an_interrupted_batch_reports_what_is_left() {
        assert_eq!(interrupted_batch::<&str>(&[]), None);
        assert_eq!(interrupted_batch(&["ok", "ok"]), None);
        assert_eq!(interrupted_batch(&["unexpected"]), None);
        assert_eq!(
            interrupted_batch(&["ok", "pending"]),
            Some(InterruptedBatch {
                pending: 1,
                uncertain: 0,
                done: 1,
                resumable: true
            })
        );
        assert_eq!(
            interrupted_batch(&["ok", "uncertain_mutation", "uncertain_mutation"]),
            Some(InterruptedBatch {
                pending: 0,
                uncertain: 2,
                done: 1,
                resumable: true
            })
        );
        assert_eq!(
            interrupted_batch(&["pending", "uncertain_mutation"]),
            Some(InterruptedBatch {
                pending: 1,
                uncertain: 1,
                done: 0,
                resumable: true
            })
        );
    }
}
