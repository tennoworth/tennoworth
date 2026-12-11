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
use crate::inventory::absent_means_none;
use crate::limits::{MAX_PER_TRADE, MIN_PLATINUM};
use crate::math::sell_priority::{self, PricedEntry, LIQUID_VOL, TROLL_UNDERCUT_RATIO};
use crate::orders::OrderSide;
use crate::page::{self, deserialize_by_reading};
use crate::stamp::{freshness, Clock, Freshness};
use crate::trade_session::listing_trades;
use serde::Serialize;
use serde_json::Value;
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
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
    (platinum.is_finite() && platinum > 0.0 && lot_ok(lot)).then(|| platinum / lot)
}

/// The whole-platinum lot total for a per-unit price.
pub fn lot_price(unit: f64, lot: f64) -> Option<f64> {
    (unit.is_finite() && unit > 0.0 && lot_ok(lot)).then(|| (unit * lot).ceil())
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
}

impl ListingPriceRequest {
    fn read(v: &Value) -> Self {
        Self {
            ask: page::number(v, "ask").unwrap_or(f64::NAN),
            rule: page::object(v, "rule").map(PriceRule::read),
            evidence: page::object(v, "evidence").map(PriceEvidence::read),
            session: page::flag(v, "session").unwrap_or(false),
            bulk: page::flag(v, "bulk").unwrap_or(false),
            quantity: page::number(v, "quantity"),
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
    let ask = request.ask.ceil();
    let price = match request.rule.filter(|_| !request.session) {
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
    };
    price.max(f64::from(MIN_PLATINUM))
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
    /// online ask: it won't sell first.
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
}

impl HealthKind {
    /// How the health check names a native quantity verdict; `None` for a
    /// kind it does not show yet (a ranked listing short of its rank).
    pub fn of_quantity(kind: QuantityKind) -> Option<Self> {
        match kind {
            QuantityKind::NotOwned => Some(Self::NotOwned),
            QuantityKind::Excess => Some(Self::ExcessQty),
            QuantityKind::Kept => Some(Self::KeptQty),
            QuantityKind::OverListed => Some(Self::OverListed),
            QuantityKind::RankShort => None,
        }
    }
}

impl HealthKind {
    fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "overpriced" => Self::Overpriced,
            "underbid" => Self::Underbid,
            "underpriced" => Self::Underpriced,
            "excess-qty" => Self::ExcessQty,
            "not-owned" => Self::NotOwned,
            "kept-qty" => Self::KeptQty,
            "over-listed" => Self::OverListed,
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
    /// Snapshot 48-hour volume of the listing's rank, for the thin-book mark;
    /// `null` when the snapshot does not describe that rank.
    pub vol: Option<f64>,
    /// Live top-of-book for this listing's tier; `null` = not checked.
    pub live: Option<LiveBook>,
    /// The listing's rank, set for a mod or arcane; a scan cannot count every
    /// copy of one, so its quantity gets no verdict.
    pub rank: Option<f64>,
    /// The listing's variant, such as a relic's refinement.
    pub subtype: Option<String>,
    /// Tradeable copies the player owns, `None` when nothing says. Never read
    /// from the page: [`assess_against_scan`] measures it from the scan, and
    /// a native caller with its own count sets it.
    #[ts(skip)]
    pub owned: Option<f64>,
    /// The most this listing can hold and leave every kept copy alone, from
    /// native holdings (`KeptListing::fits`); `null` when it lists no kept
    /// copy or nothing says.
    #[ts(optional)]
    pub kept_fits: Option<f64>,
    /// What this listing can hold beside the account's other listings of the
    /// same copies, from native holdings (`KeptListing::fits` of an
    /// `overlisted` one); `null` when they do not list more than owned.
    #[ts(optional)]
    pub overlisted_fits: Option<f64>,
    pub stats: Option<HealthStats>,
    /// The item's market tags, which say whether the scan reads the section
    /// the game keeps it in ([`absent_means_none`]).
    #[ts(as = "Option<Vec<String>>", optional = nullable)]
    pub tags: Vec<String>,
    /// When the order was created, epoch ms: copies bought in ways no log
    /// records (standing, packs, refinement) and listed after the scan are not
    /// in its counts. Not when it last changed: every reprice moves that, and
    /// would silence a listing that was already wrong.
    pub created_at: Option<f64>,
    /// The native per-order verdict (`holdings::Holdings::orders`). When set,
    /// it alone decides the quantity kinds, and `owned`, `kept_fits` and
    /// `overlisted_fits` are not read.
    #[ts(optional)]
    pub verdict: Option<OrderQuantity>,
}

impl HealthInput {
    fn read(v: &Value) -> Self {
        Self {
            id: page::text(v, "id").unwrap_or_default(),
            slug: page::text(v, "slug").unwrap_or_default(),
            name: page::text(v, "name").unwrap_or_default(),
            platinum: page::number(v, "platinum"),
            quantity: page::number(v, "quantity"),
            side: side(v),
            per_trade: page::number(v, "perTrade"),
            vol: page::number(v, "vol"),
            live: page::object(v, "live").map(LiveBook::read),
            rank: page::number(v, "rank"),
            subtype: page::text(v, "subtype"),
            owned: None,
            kept_fits: page::number(v, "keptFits"),
            overlisted_fits: page::number(v, "overlistedFits"),
            stats: page::object(v, "stats").map(HealthStats::read),
            tags: page::list(v, "tags")
                .unwrap_or_default()
                .iter()
                .filter_map(|tag| tag.as_str().map(String::from))
                .collect(),
            created_at: page::number(v, "createdAt"),
            verdict: v
                .get("verdict")
                .filter(|verdict| !verdict.is_null())
                .and_then(|verdict| serde_json::from_value(verdict.clone()).ok()),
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
    /// `underpriced` only: the book is too thin for the target to be firm.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub thin: Option<bool>,
    /// `overpriced` only: the cheapest live ask, skipped as an outlier.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ignored_ask: Option<f64>,
    /// Quantity kinds from a native verdict only: whether a fix may be
    /// offered in one click. A verdict the app cannot vouch for, an
    /// `over-listed`, and a `kept-qty` that leaves no copy are advice only.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub fixable: Option<bool>,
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
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct HealthReport {
    pub issues: Vec<HealthIssue>,
    pub summary: HealthSummary,
    /// Whether any sell listing was measured against what the player owns.
    pub owned_checked: bool,
}

/// The relic refinements a scan counts apart. Every other warframe.market
/// variant (fish sizes, veiled rivens, ...) is one item in its counts.
const SCANNED_SUBTYPES: [&str; 4] = ["intact", "exceptional", "flawless", "radiant"];

/// One part of a set and how many of it the set takes.
#[derive(Debug, Clone, TS)]
#[ts(optional_fields = nullable)]
pub struct SetPart {
    pub slug: String,
    /// Absent means one.
    pub quantity: Option<f64>,
}

/// A scan's stamp is written when its memory walk ends, and the walk takes
/// a while: when nothing kept when the walk began, it began at most this many
/// seconds before the stamp.
pub const SCAN_WALK_SECS: i64 = 5 * 60;

/// [`SCAN_WALK_SECS`] against the epoch-ms stamps a request carries.
const SCAN_WALK_MS: f64 = (SCAN_WALK_SECS * 1000) as f64;

/// [`crate::holdings::ORDER_CLOCK_SKEW_MS`] as the page's numbers carry it.
const ORDER_CLOCK_SKEW_MS: f64 = crate::holdings::ORDER_CLOCK_SKEW_MS as f64;

/// An item that changed hands in a trade the ledger recorded.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[ts(optional_fields = nullable)]
pub struct TradedItem {
    /// `None` when the catalogue does not name the item.
    pub slug: Option<String>,
    /// When the trade was recorded, epoch ms; the desktop's window, not
    /// this time, decides whether the trade counts.
    pub at: f64,
}

/// A set as the snapshot's `set_to_parts` describes it.
#[derive(Debug, Clone, TS)]
pub struct SetParts {
    pub parts: Vec<SetPart>,
}

/// What the player's last scan can say about what they own.
#[derive(Debug, Clone, Default, TS)]
#[ts(rename_all = "camelCase", optional_fields = nullable)]
pub struct OwnershipScan {
    /// Tradeable unranked copies by `slug|refinement`, as `ownedKey` builds it.
    pub owned: BTreeMap<String, f64>,
    /// When the scan was taken, epoch ms.
    pub taken_at: Option<f64>,
    /// The latest scan attempt failed, so the player may hold something this
    /// scan never saw.
    pub failed: bool,
    /// Inventory entries the scan saw but could not name; `null` when that
    /// is unknown, as for a scan restored from disk, which keeps no count.
    #[ts(type = "number | null")]
    pub unresolved: f64,
    /// Items in the trades since the scan, as the desktop's one window
    /// counts them (`Db::trades_since_scan`), each counted whatever its
    /// time; `null` while they are unread or could not be read.
    pub traded: Option<Vec<TradedItem>>,
    /// The snapshot's `set_to_parts`; `null` until the snapshot loads.
    #[ts(as = "Option<BTreeMap<String, SetParts>>")]
    pub sets: Option<BTreeMap<String, Vec<SetPart>>>,
    /// The slugs the snapshot's `path_to_info` names: what the scan can put
    /// a count against. `null` until the snapshot loads, when it names none.
    #[ts(as = "Option<Vec<String>>")]
    pub named: Option<BTreeSet<String>>,
}

impl OwnershipScan {
    fn read(v: &Value) -> Self {
        let counts = |v: &Value| -> BTreeMap<String, f64> {
            v.as_object()
                .into_iter()
                .flatten()
                .filter_map(|(key, n)| Some((key.clone(), n.as_f64()?)))
                .collect()
        };
        let parts = |v: &Value| -> Vec<SetPart> {
            page::list(v, "parts")
                .unwrap_or_default()
                .iter()
                .filter_map(|p| {
                    Some(SetPart {
                        slug: page::text(p, "slug")?,
                        quantity: page::number(p, "quantity"),
                    })
                })
                .collect()
        };
        Self {
            owned: v.get("owned").map(counts).unwrap_or_default(),
            taken_at: page::number(v, "takenAt"),
            failed: page::flag(v, "failed").unwrap_or(false),
            unresolved: page::number(v, "unresolved").unwrap_or(f64::NAN),
            traded: page::list(v, "traded").map(|items| {
                items
                    .iter()
                    .map(|item| TradedItem {
                        slug: page::text(item, "slug"),
                        at: page::number(item, "at").unwrap_or(f64::NAN),
                    })
                    .collect()
            }),
            sets: page::object(v, "sets")
                .and_then(Value::as_object)
                .map(|sets| {
                    sets.iter()
                        .map(|(slug, set)| (slug.clone(), parts(set)))
                        .collect()
                }),
            named: page::list(v, "named").map(|slugs| {
                slugs
                    .iter()
                    .filter_map(|slug| slug.as_str().map(String::from))
                    .collect()
            }),
        }
    }

    /// Whether the scan still says what the player owns at `now` (epoch ms):
    /// taken inside the inventory clock's fresh window, not followed by a
    /// scan attempt that failed (the status strip shows both as a scan to
    /// replace), and with the trades since it known. A stamp after `now`
    /// means a clock moved, so nothing says how old the scan is.
    fn current(&self, now: f64) -> bool {
        !self.failed
            && self.traded.is_some()
            && self.taken_at.is_some_and(|at| {
                at.is_finite()
                    && at <= now
                    && freshness(Clock::Inventory, at, now) == Freshness::Fresh
            })
    }

    /// Whether an order created at `at` (epoch ms, the market's clock) may
    /// list copies the scan never saw: created after the scan or during its
    /// walk ([`SCAN_WALK_MS`]), or at an unknown time. The stamp is compared
    /// with the local clock's scan stamp, so the margin widens by
    /// [`ORDER_CLOCK_SKEW_MS`].
    fn created_since(&self, at: f64) -> bool {
        let began = self.taken_at.unwrap_or(f64::NAN) - SCAN_WALK_MS;
        !matches!(
            (at + ORDER_CLOCK_SKEW_MS).partial_cmp(&began),
            Some(Ordering::Less | Ordering::Equal)
        )
    }

    /// Whether the snapshot names `slug` by a DE path.
    fn named(&self, slug: &str) -> bool {
        self.named
            .as_ref()
            .is_some_and(|named| named.contains(slug))
    }

    /// Whether this complete scan without a count of `slug` says the player
    /// has none; `tags` are the listed item's.
    fn found_none(&self, slug: &str, subtype: Option<&str>, tags: &[String]) -> bool {
        self.complete() && absent_means_none(slug, subtype, tags, |slug| self.named(slug))
    }

    /// Whether a trade since the scan moved copies of `slug`: its count is
    /// then out of date in either direction.
    fn traded(&self, slug: &str) -> bool {
        self.traded
            .iter()
            .flatten()
            .any(|item| item.slug.as_deref() == Some(slug))
    }

    /// Whether everything the scan saw has a name, so an item it does not
    /// list is one the player does not have.
    fn complete(&self) -> bool {
        self.unresolved == 0.0
    }

    /// Whether a trade since the scan moved an item nothing names: it may be
    /// any item, counted or not.
    fn unnamed_trade(&self) -> bool {
        self.traded.iter().flatten().any(|item| item.slug.is_none())
    }

    /// Copies of an unranked, unvaried item or a relic refinement, whose
    /// market tags are `tags`.
    fn copies(&self, slug: &str, subtype: Option<&str>, tags: &[String]) -> Option<f64> {
        if self.traded(slug) || self.unnamed_trade() {
            return None;
        }
        let counted = self.owned.get(&owned_key(slug, subtype)).copied();
        // Until the snapshot says which items are sets, an item without a
        // count may be one.
        let Some(sets) = &self.sets else {
            return counted;
        };
        match sets.get(slug) {
            // A scan never reports a set, only its parts: the player owns the
            // sets the parts complete.
            Some(parts) => match (counted, self.buildable(parts, sets, tags)) {
                (Some(a), Some(b)) => Some(a.max(b)),
                (a, b) => a.or(b),
            },
            None => counted.or_else(|| self.found_none(slug, subtype, tags).then_some(0.0)),
        }
    }

    fn buildable(
        &self,
        parts: &[SetPart],
        sets: &BTreeMap<String, Vec<SetPart>>,
        tags: &[String],
    ) -> Option<f64> {
        if parts.is_empty() {
            return None;
        }
        parts.iter().try_fold(f64::INFINITY, |least, part| {
            let need = part.quantity.filter(|q| *q >= 1.0).unwrap_or(1.0);
            if self.traded(&part.slug) {
                return None;
            }
            let have = match self.owned.get(&owned_key(&part.slug, None)) {
                Some(n) => *n,
                // A part is kept where its set's tags say the set is.
                None if !sets.contains_key(&part.slug)
                    && self.found_none(&part.slug, None, tags) =>
                {
                    0.0
                }
                None => return None,
            };
            Some(least.min((have / need).floor()))
        })
    }

    /// Copies the scan says the player owns for listing `o`, `None` when the
    /// scan cannot say: a variant it does not tell apart, an item traded
    /// since, one it has no count for and might have missed, or a listing
    /// created since the scan's walk began, whose copies may have arrived
    /// after it.
    ///
    /// A listing with a rank (a mod or arcane) gets no verdict at all. The
    /// scan drops every copy at rank 0 kept in `Upgrades`, and every copy
    /// whose rank it cannot read, so it can say neither that the player owns
    /// none nor how many: "not owned" or "over quantity" would offer to
    /// delete or shrink a live listing on a count that leaves copies out.
    fn owned_for(&self, o: &HealthInput) -> Option<f64> {
        if o.rank.is_some() {
            return None;
        }
        let subtype = o.subtype.as_deref().filter(|s| !s.is_empty());
        if subtype.is_some_and(|s| !SCANNED_SUBTYPES.contains(&s)) {
            return None;
        }
        if o.created_at.is_some_and(|at| self.created_since(at)) {
            return None;
        }
        self.copies(&o.slug, subtype, &o.tags)
    }
}

fn owned_key(slug: &str, subtype: Option<&str>) -> String {
    format!("{slug}|{}", subtype.unwrap_or_default())
}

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
        thin: None,
        ignored_ask: None,
        fixable: None,
    };

    if let Some(t) = o
        .live
        .as_ref()
        .filter(|t| t.error.as_deref().is_none_or(str::is_empty))
    {
        let stats = o.stats.clone().unwrap_or_default();
        let lot = lot_size(o.per_trade);
        let listed_lot = js_round(platinum * lot);
        let sells = t.sells.as_slice();
        let read = if sells.is_empty() {
            LiveAskRead {
                ask: t.low_sell,
                ignored: None,
            }
        } else {
            reasonable_lowest_ask(sells, stats.median)
        };
        let believable: &[f64] = match read.ask {
            None => &[],
            Some(ask) => {
                let from = sells.iter().position(|s| *s == ask).unwrap_or(0);
                sells.get(from..).unwrap_or_default()
            }
        };
        let live_low5 = (!believable.is_empty())
            .then(|| believable.iter().fold(0.0, |a, b| a + b) / believable.len() as f64);
        let evidence = PriceEvidence {
            lowest_ask: read.ask,
            low5_avg: match stats.low5_avg {
                Stated::Absent => live_low5,
                Stated::Given(value) => value,
            },
            low20_avg: stats.low20_avg,
            avg_48h: stats.avg_48h,
            median_90d: stats.median_90d,
        };
        // A market lot is whole platinum: comparing against the fractional
        // target flagged a 16p ask against 15.4p, and Reprice then sent 16p.
        let target_lot =
            price_from_rule(prefs.rule, &evidence).map(|target| whole_lot(target, lot));
        let priced = |kind, lot_price: f64| HealthIssue {
            suggested_lot: Some(lot_price),
            ..issue(kind, platinum, lot_price / lot)
        };
        match (target_lot, t.top_buy) {
            (Some(target), _) if listed_lot > target + prefs.tolerance * lot => {
                out.push(HealthIssue {
                    ignored_ask: read.ignored,
                    ..priced(HealthKind::Overpriced, target)
                })
            }
            (_, Some(bid)) if platinum < bid => {
                out.push(priced(HealthKind::Underbid, whole_lot(bid, lot)))
            }
            (Some(target), _) => {
                let gap = target / lot - platinum;
                if gap >= MIN_DRIFT_PLAT && gap / platinum >= DRIFT_PCT {
                    out.push(HealthIssue {
                        thin: o.vol.is_some_and(|vol| vol < LIQUID_VOL).then_some(true),
                        ..priced(HealthKind::Underpriced, target)
                    });
                }
            }
            _ => {}
        }
    }

    if let Some(verdict) = &o.verdict {
        if let Some((kind, health)) = verdict
            .kind
            .and_then(|kind| Some((kind, HealthKind::of_quantity(kind)?)))
        {
            let fits = verdict.fits.unwrap_or(0);
            let one_click = match kind {
                QuantityKind::NotOwned | QuantityKind::Excess => true,
                QuantityKind::Kept => fits > 0,
                QuantityKind::OverListed | QuantityKind::RankShort => false,
            };
            out.push(HealthIssue {
                fixable: Some(verdict.certain && one_click),
                ..issue(health, f64::from(verdict.listed), f64::from(fits))
            });
        }
        out.retain(|i| !prefs.muted.contains(&i.kind));
        return out;
    }
    if let Some(owned) = o.owned {
        let quantity = o.quantity.unwrap_or(f64::NAN);
        if owned <= 0.0 {
            out.push(issue(HealthKind::NotOwned, quantity, 0.0));
        } else if quantity > owned {
            out.push(issue(HealthKind::ExcessQty, quantity, owned));
        }
    }
    // Holdings count a rank-0 listing's copies from the scan too, and the
    // scan misses rank-0 copies kept in Upgrades: a listing with a rank gets
    // no quantity verdict at all, as in `owned_for`.
    if o.rank.is_none() {
        let quantity = o.quantity.unwrap_or(f64::NAN);
        let counted = out
            .iter()
            .any(|i| matches!(i.kind, HealthKind::ExcessQty | HealthKind::NotOwned));
        if let (false, Some(fits)) = (counted, o.overlisted_fits) {
            if quantity > fits {
                out.push(issue(HealthKind::OverListed, quantity, fits));
            }
        } else if let (false, Some(fits)) = (counted, o.kept_fits) {
            if quantity > fits {
                out.push(issue(HealthKind::KeptQty, quantity, fits));
            }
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
}

/// The trade check's lines for `listings` judged by `verdicts` (by order id),
/// in listing order, one per listing, the kinds the player muted left out.
pub fn check_lines(
    listings: &[Listing],
    verdicts: &BTreeMap<String, OrderQuantity>,
    muted: &[HealthKind],
) -> Vec<CheckLine> {
    let mut lines = Vec::new();
    let mut may = 0_u32;
    for listing in listings {
        // A kind the health check does not show stays out of the trade
        // check too, so both count the same listings.
        let Some((verdict, kind, health)) = verdicts
            .get(&listing.id)
            .and_then(|v| Some((v, v.kind?, HealthKind::of_quantity(v.kind?)?)))
        else {
            continue;
        };
        if muted.contains(&health) {
            continue;
        }
        if verdict.certain {
            lines.push(CheckLine::Item {
                id: listing.id.clone(),
                kind,
            });
        } else {
            may = may.saturating_add(1);
        }
    }
    if may > 0 {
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
    HealthReport {
        summary: summarize(&issues),
        issues,
        owned_checked: orders.iter().any(|o| {
            o.side == Some(OrderSide::Sell)
                && (o.owned.is_some() || o.verdict.as_ref().is_some_and(|v| v.scanned.is_some()))
        }),
    }
}

/// [`assess_listings`] with what each listing's player owns read from their
/// last scan. A "not owned" verdict offers to delete a live listing, so the
/// scan counts only when it is evidence: no scan, one past the inventory
/// clock's fresh window, followed by a failed attempt, or with the trades
/// since it unknown, says nothing about any listing; an item traded since
/// says nothing about itself; and entries the scan or a trade could not name
/// say nothing about an item the scan has no count for.
pub fn assess_against_scan(
    orders: &[HealthInput],
    prefs: &HealthPrefs,
    scan: Option<&OwnershipScan>,
    now: f64,
) -> HealthReport {
    let scan = scan.filter(|scan| scan.current(now));
    let measured: Vec<HealthInput> = orders
        .iter()
        .map(|o| HealthInput {
            owned: scan.and_then(|scan| scan.owned_for(o)),
            ..o.clone()
        })
        .collect();
    assess_listings(&measured, prefs)
}

/// The snapshot fields the clearing price reads.
#[derive(Debug, Clone, Default, TS)]
#[ts(optional_fields = nullable)]
pub struct DriftMarket {
    pub vol: Option<f64>,
    pub low_sell: Option<f64>,
    pub avg: Option<f64>,
    pub median_now: Option<f64>,
    pub median_90d: Option<f64>,
    pub thin_median: Option<f64>,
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
}

impl DriftInput {
    fn read(v: &Value) -> Self {
        Self {
            id: page::text(v, "id").unwrap_or_default(),
            slug: page::text(v, "slug").unwrap_or_default(),
            name: page::text(v, "name").unwrap_or_default(),
            platinum: page::number(v, "platinum"),
            side: side(v),
            m: page::object(v, "m").map(|m| DriftMarket {
                vol: page::number(m, "vol"),
                low_sell: page::number(m, "low_sell"),
                avg: page::number(m, "avg"),
                median_now: page::number(m, "median_now"),
                median_90d: page::number(m, "median_90d"),
                thin_median: page::number(m, "thin_median"),
            }),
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
    /// Below the liquidity floor the book is thin enough that the suggestion
    /// is weak evidence: the view de-emphasises rather than hides, as the sell
    /// picks treat the same threshold.
    pub thin: bool,
}

/// Listings whose price has drifted far enough from the snapshot to be worth
/// repricing, biggest platinum swing first, which is the order in which
/// repricing pays.
///
/// The reference is the clearing price, the same clamp the sell score uses,
/// so drift inherits its refusal to chase a troll 1p ask or trust a lone
/// aspirational one on a thin book. The snapshot cannot tell whose order is
/// whose, so `low_sell` includes the listing itself: the lowest ask reports no
/// drift, which is right, but as a consequence of the data. Buy orders are
/// skipped rather than inverted: every reference here describes what a SELLER
/// clears at.
pub fn select_drifted(orders: &[DriftInput], limit: usize) -> Vec<DriftRow> {
    let mut rows: Vec<DriftRow> = orders
        .iter()
        .filter(|o| o.side != Some(OrderSide::Buy))
        .filter_map(|o| {
            let listed = num(o.platinum);
            let m = o.m.as_ref().filter(|_| listed > 0.0)?;
            let suggested = sell_priority::clearing_price(&PricedEntry {
                vol: num(m.vol),
                low_sell: num(m.low_sell),
                avg: num(m.avg),
                median_now: num(m.median_now),
                median_90d: num(m.median_90d),
                thin_median: num(m.thin_median),
            })
            .ceil();
            if suggested <= 0.0 {
                return None;
            }
            let delta = suggested - listed;
            let delta_pct = delta.abs() / listed;
            // Written as the negated pass test so a NaN share passes, as it did.
            if delta.abs() < MIN_DRIFT_PLAT || delta_pct < DRIFT_PCT {
                return None;
            }
            Some(DriftRow {
                id: o.id.clone(),
                slug: o.slug.clone(),
                name: o.name.clone(),
                listed,
                suggested,
                delta,
                delta_pct,
                kind: if delta < 0.0 {
                    DriftKind::Overpriced
                } else {
                    DriftKind::Underpriced
                },
                thin: num(m.vol) < LIQUID_VOL,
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
    /// The player's last scan; absent before any.
    #[ts(optional = nullable)]
    pub scan: Option<OwnershipScan>,
    /// Epoch ms the scan's age is judged at.
    pub now: f64,
}

impl HealthRequest {
    fn read(v: &Value) -> Self {
        Self {
            orders: each(v, "orders", HealthInput::read),
            prefs: HealthPrefs::read(v.get("prefs").unwrap_or(&Value::Null)),
            scan: page::object(v, "scan").map(OwnershipScan::read),
            now: page::number(v, "now").unwrap_or(f64::NAN),
        }
    }
}

#[derive(Debug, Clone, TS)]
pub struct DriftRequest {
    pub orders: Vec<DriftInput>,
    /// Defaults to [`DRIFT_LIMIT`].
    #[ts(optional)]
    pub limit: Option<usize>,
}

impl DriftRequest {
    fn read(v: &Value) -> Self {
        Self {
            orders: each(v, "orders", DriftInput::read),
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
            let listing = HealthInput::read(&json!({
                "id": "o", "slug": "x", "name": "X", "type": "sell",
                "platinum": price, "quantity": quantity, "perTrade": lot,
                "live": { "sells": [ask], "low_sell": ask, "top_buy": null },
                "stats": { "low5Avg": evidence["low5Avg"], "low20Avg": evidence["low20Avg"],
                           "avg48h": evidence["avg48h"], "median90d": evidence["median90d"] },
            }));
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
        // Tagged as an item the scan reads, so a count it lacks is a verdict.
        let mut base = json!({ "id": "o1", "slug": "x", "name": "X", "platinum": 20, "quantity": 1, "type": "sell", "live": null, "owned": null, "tags": ["prime", "component"] });
        for (k, v) in over.as_object().unwrap() {
            base[k] = v.clone();
        }
        // A native caller's own count; the page never sends one.
        HealthInput {
            owned: base["owned"].as_f64(),
            ..HealthInput::read(&base)
        }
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
    fn health_checks_quantity_against_the_scan() {
        let q = assess(json!({ "quantity": 5, "owned": 2 }));
        assert_eq!(
            (q[0]["kind"].as_str(), q[0]["suggested"].as_f64()),
            (Some("excess-qty"), Some(2.0))
        );
        let g = assess(json!({ "quantity": 1, "owned": 0 }));
        assert_eq!(
            (g[0]["kind"].as_str(), g[0]["suggested"].as_f64()),
            (Some("not-owned"), Some(0.0))
        );
        assert_eq!(g[0].get("suggestedLot"), None);
        assert_eq!(assess(json!({ "quantity": 1, "owned": null })), json!([]));
        assert_eq!(assess(json!({ "quantity": 2, "owned": 2 })), json!([]));
        let both = assess(
            json!({ "platinum": 20, "quantity": 3, "owned": 1, "live": live(json!({ "low_sell": 15 })) }),
        );
        assert_eq!(kinds(&both), ["overpriced", "excess-qty"]);
    }

    /// A rank-0 listing gets no kept verdict: the scan misses rank-0 copies
    /// kept in Upgrades, so 5 Serration the scan counts as 2, keep 1, listed
    /// x2 must not be cut to x1.
    #[test]
    fn health_gives_a_ranked_listing_no_kept_or_overlisted_verdict() {
        assert_eq!(
            assess(json!({ "quantity": 2, "rank": 0, "keptFits": 1 })),
            json!([])
        );
        assert_eq!(
            assess(json!({ "quantity": 2, "rank": 0, "overlistedFits": 0 })),
            json!([])
        );
        assert_eq!(
            kinds(&assess(json!({ "quantity": 2, "keptFits": 1 }))),
            ["kept-qty"]
        );
    }

    /// Own 1 barrel and 1 receiver, the set x1 and the barrel x1 listed:
    /// each fits alone, together they list a barrel too many. Flagged, with
    /// what fits beside the other listing, and said once.
    #[test]
    fn health_flags_listings_that_together_list_more_than_owned() {
        let over = assess(json!({ "quantity": 1, "owned": 1, "overlistedFits": 0, "keptFits": 0 }));
        assert_eq!(
            (
                over[0]["kind"].as_str(),
                over[0]["current"].as_f64(),
                over[0]["suggested"].as_f64()
            ),
            (Some("over-listed"), Some(1.0), Some(0.0))
        );
        assert_eq!(over.as_array().unwrap().len(), 1);
        assert_eq!(
            kinds(&assess(
                json!({ "quantity": 3, "owned": 1, "overlistedFits": 0 })
            )),
            ["excess-qty"]
        );
        let report = assess_listings(
            &[listing(json!({ "quantity": 1, "overlistedFits": 0 }))],
            &prefs(json!({})),
        );
        assert_eq!(report.summary.over_listed, 1);
        let muted = assess_listings(
            &[listing(json!({ "quantity": 1, "overlistedFits": 0 }))],
            &prefs(json!({ "muted": ["over-listed"] })),
        );
        assert!(muted.issues.is_empty());
    }

    /// Own 3, keep 2, listed 3: the scan holds the copies, but selling all
    /// three sells the two kept. Native holdings say one fits.
    #[test]
    fn health_flags_a_listing_that_sells_kept_copies() {
        let kept = assess(json!({ "quantity": 3, "owned": 3, "keptFits": 1 }));
        assert_eq!(
            (
                kept[0]["kind"].as_str(),
                kept[0]["current"].as_f64(),
                kept[0]["suggested"].as_f64()
            ),
            (Some("kept-qty"), Some(3.0), Some(1.0))
        );
        assert_eq!(assess(json!({ "quantity": 1, "keptFits": 1 })), json!([]));
        // More than owned is said once, as more than owned.
        assert_eq!(
            kinds(&assess(json!({ "quantity": 5, "owned": 2, "keptFits": 0 }))),
            ["excess-qty"]
        );
        assert_eq!(
            kinds(&assess(json!({ "quantity": 2, "owned": 0, "keptFits": 0 }))),
            ["not-owned"]
        );
        let report = assess_listings(
            &[listing(json!({ "quantity": 3, "keptFits": 0 }))],
            &prefs(json!({})),
        );
        assert_eq!(report.summary.kept_qty, 1);
        let muted = assess_listings(
            &[listing(json!({ "quantity": 3, "keptFits": 0 }))],
            &prefs(json!({ "muted": ["kept-qty"] })),
        );
        assert!(muted.issues.is_empty());
    }

    const HOUR: f64 = 3_600_000.0;
    const NOW: f64 = 1_000.0 * HOUR;

    /// A scan taken an hour ago that named everything it saw.
    fn scan(over: Value) -> OwnershipScan {
        let mut base = json!({
            "owned": { "primed_flow|": 3, "lith_c5_relic|intact": 2, "ash_prime_blueprint|": 1,
                       "ash_prime_chassis_blueprint|": 1, "ash_prime_neuroptics_blueprint|": 1,
                       "ash_prime_systems_blueprint|": 1, "ember_prime_blueprint|": 0 },
            "takenAt": NOW - HOUR, "failed": false, "unresolved": 0, "traded": [],
            "named": ["x", "primed_flow", "primed_chamber", "nikana_prime_blade", "ember_prime_blueprint",
                      "ash_prime_blueprint", "ash_prime_chassis_blueprint", "ash_prime_neuroptics_blueprint",
                      "ash_prime_systems_blueprint", "dual_kamas_prime_blueprint", "dual_kamas_prime_blade"],
            "sets": {
                "ash_prime_set": { "parts": [
                    { "slug": "ash_prime_blueprint" }, { "slug": "ash_prime_chassis_blueprint" },
                    { "slug": "ash_prime_neuroptics_blueprint" }, { "slug": "ash_prime_systems_blueprint" } ] },
                "dual_kamas_prime_set": { "parts": [
                    { "slug": "dual_kamas_prime_blueprint", "quantity": 1 },
                    { "slug": "dual_kamas_prime_blade", "quantity": 2 } ] }
            }
        });
        for (k, v) in over.as_object().unwrap() {
            base[k] = v.clone();
        }
        OwnershipScan::read(&base)
    }

    /// The ownership verdicts on one listing against `scan`.
    fn ownership(over: Value, scan: Option<&OwnershipScan>) -> Vec<String> {
        let report = assess_against_scan(&[listing(over)], &prefs(json!({})), scan, NOW);
        report
            .issues
            .iter()
            .map(|i| {
                format!(
                    "{}:{}",
                    serde_json::to_value(i.kind).unwrap().as_str().unwrap(),
                    i.suggested
                )
            })
            .collect()
    }

    #[test]
    fn ownership_without_a_scan_says_nothing() {
        let report = assess_against_scan(
            &[listing(json!({ "slug": "primed_flow", "quantity": 1 }))],
            &prefs(json!({})),
            None,
            NOW,
        );
        assert_eq!(report.issues, []);
        assert!(!report.owned_checked);
        // A count that came with the listing is not believed either.
        let counted = listing(json!({ "slug": "x", "quantity": 1, "owned": 0 }));
        let report = assess_against_scan(&[counted], &prefs(json!({})), None, NOW);
        assert_eq!(report.issues, []);
        let page = HealthRequest::read(&json!({
            "orders": [{ "id": "o", "slug": "x", "name": "X", "quantity": 1, "type": "sell", "owned": 0 }],
            "prefs": {}, "now": NOW
        }));
        assert_eq!(page.orders[0].owned, None);
    }

    #[test]
    fn ownership_calls_an_item_the_scan_lacks_or_counts_at_zero_not_owned() {
        let fresh = scan(json!({}));
        assert_eq!(
            ownership(
                json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
                Some(&fresh)
            ),
            ["not-owned:0"]
        );
        // Every copy leveled: counted, and none tradeable.
        assert_eq!(
            ownership(
                json!({ "slug": "ember_prime_blueprint", "quantity": 2 }),
                Some(&fresh)
            ),
            ["not-owned:0"]
        );
        assert_eq!(
            ownership(
                json!({ "slug": "primed_flow", "quantity": 5 }),
                Some(&fresh)
            ),
            ["excess-qty:3"]
        );
        assert_eq!(
            ownership(
                json!({ "slug": "primed_flow", "quantity": 3 }),
                Some(&fresh)
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            ownership(
                json!({ "slug": "lith_c5_relic", "subtype": "radiant", "quantity": 1 }),
                Some(&fresh)
            ),
            ["not-owned:0"]
        );
        assert_eq!(
            ownership(
                json!({ "slug": "lith_c5_relic", "subtype": "intact", "quantity": 2 }),
                Some(&fresh)
            ),
            Vec::<String>::new()
        );
        let report = assess_against_scan(
            &[listing(json!({ "slug": "primed_flow" }))],
            &prefs(json!({})),
            Some(&fresh),
            NOW,
        );
        assert!(report.owned_checked);
    }

    #[test]
    fn ownership_of_a_set_is_the_sets_its_parts_complete() {
        let fresh = scan(json!({}));
        assert_eq!(
            ownership(
                json!({ "slug": "ash_prime_set", "quantity": 1 }),
                Some(&fresh)
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            ownership(
                json!({ "slug": "ash_prime_set", "quantity": 2 }),
                Some(&fresh)
            ),
            ["excess-qty:1"]
        );
        // A set takes two blades: one blade builds nothing.
        let one_blade = scan(
            json!({ "owned": { "dual_kamas_prime_blueprint|": 3, "dual_kamas_prime_blade|": 1 } }),
        );
        assert_eq!(
            ownership(
                json!({ "slug": "dual_kamas_prime_set", "quantity": 1 }),
                Some(&one_blade)
            ),
            ["not-owned:0"]
        );
        let blades = scan(
            json!({ "owned": { "dual_kamas_prime_blueprint|": 3, "dual_kamas_prime_blade|": 4 } }),
        );
        assert_eq!(
            ownership(
                json!({ "slug": "dual_kamas_prime_set", "quantity": 2 }),
                Some(&blades)
            ),
            Vec::<String>::new()
        );
        // A count of the set itself is not outvoted down by its parts.
        let counted = scan(
            json!({ "owned": { "ash_prime_set|": 0, "ash_prime_blueprint|": 1, "ash_prime_chassis_blueprint|": 1,
            "ash_prime_neuroptics_blueprint|": 1, "ash_prime_systems_blueprint|": 1 } }),
        );
        assert_eq!(
            ownership(
                json!({ "slug": "ash_prime_set", "quantity": 1 }),
                Some(&counted)
            ),
            Vec::<String>::new()
        );
        // Before the snapshot says which items are sets, an uncounted item may be one.
        let marketless = scan(json!({ "sets": null }));
        assert_eq!(
            ownership(
                json!({ "slug": "ash_prime_set", "quantity": 1 }),
                Some(&marketless)
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            ownership(
                json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
                Some(&marketless)
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            ownership(
                json!({ "slug": "primed_flow", "quantity": 5 }),
                Some(&marketless)
            ),
            ["excess-qty:3"]
        );
    }

    #[test]
    fn ownership_from_a_stale_scan_says_nothing() {
        let day_old = scan(json!({ "takenAt": NOW - 24.0 * HOUR }));
        assert_eq!(
            ownership(
                json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
                Some(&day_old)
            ),
            ["not-owned:0"]
        );
        let older = scan(json!({ "takenAt": NOW - 24.5 * HOUR }));
        assert_eq!(
            ownership(
                json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
                Some(&older)
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            ownership(
                json!({ "slug": "primed_flow", "quantity": 5 }),
                Some(&older)
            ),
            Vec::<String>::new()
        );
        let ahead = scan(json!({ "takenAt": NOW + HOUR }));
        assert_eq!(
            ownership(
                json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
                Some(&ahead)
            ),
            Vec::<String>::new()
        );
        for unknown in [json!(null), json!("yesterday")] {
            let undated = scan(json!({ "takenAt": unknown }));
            assert_eq!(
                ownership(
                    json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
                    Some(&undated)
                ),
                Vec::<String>::new()
            );
        }
        let report = assess_against_scan(
            &[listing(json!({ "slug": "primed_flow" }))],
            &prefs(json!({})),
            Some(&older),
            NOW,
        );
        assert!(!report.owned_checked);
    }

    #[test]
    fn ownership_after_a_failed_or_partial_scan_says_only_what_it_counted() {
        // A failed attempt: the player scanned for a reason this scan predates.
        let failed = scan(json!({ "failed": true }));
        assert_eq!(
            ownership(
                json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
                Some(&failed)
            ),
            Vec::<String>::new()
        );
        assert_eq!(
            ownership(
                json!({ "slug": "primed_flow", "quantity": 5 }),
                Some(&failed)
            ),
            Vec::<String>::new()
        );
        // Entries the scan could not name may be the listed item.
        for unresolved in [json!(2), json!(null)] {
            let partial = scan(json!({ "unresolved": unresolved }));
            assert_eq!(
                ownership(
                    json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
                    Some(&partial)
                ),
                Vec::<String>::new()
            );
            assert_eq!(
                ownership(
                    json!({ "slug": "lith_c5_relic", "subtype": "radiant", "quantity": 1 }),
                    Some(&partial)
                ),
                Vec::<String>::new()
            );
            assert_eq!(
                ownership(
                    json!({ "slug": "dual_kamas_prime_set", "quantity": 1 }),
                    Some(&partial)
                ),
                Vec::<String>::new()
            );
            assert_eq!(
                ownership(
                    json!({ "slug": "primed_flow", "quantity": 5 }),
                    Some(&partial)
                ),
                ["excess-qty:3"]
            );
            assert_eq!(
                ownership(
                    json!({ "slug": "ember_prime_blueprint", "quantity": 1 }),
                    Some(&partial)
                ),
                ["not-owned:0"]
            );
        }
    }

    #[test]
    fn a_listing_with_a_rank_gets_no_quantity_verdict() {
        // 1 Primed Flow in RawUpgrades; 2 more at rank 0 in Upgrades, which
        // the scan does not count. Its count says neither "over quantity"
        // nor "not owned".
        let fresh = scan(json!({ "owned": { "primed_flow|": 1 } }));
        let verdicts = |over: Value| ownership(over, Some(&fresh));
        for rank in [0, 3, 10] {
            assert_eq!(
                verdicts(json!({ "slug": "primed_flow", "rank": rank, "quantity": 3 })),
                Vec::<String>::new()
            );
            assert_eq!(
                verdicts(json!({ "slug": "primed_chamber", "rank": rank, "quantity": 1 })),
                Vec::<String>::new()
            );
        }
        // An item without ranks is still judged.
        assert_eq!(
            verdicts(json!({ "slug": "nikana_prime_blade", "quantity": 1 })),
            ["not-owned:0"]
        );
    }

    #[test]
    fn ownership_of_an_item_traded_since_the_scan_is_unknown() {
        let after = |slug: Value| json!([{ "slug": slug, "at": NOW - HOUR / 2.0 }]);
        // Copies given or received since: the count is out of date either way.
        let traded = scan(json!({ "traded": after(json!("nikana_prime_blade")) }));
        assert_eq!(
            ownership(
                json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
                Some(&traded)
            ),
            Vec::<String>::new()
        );
        let sold = scan(json!({ "traded": after(json!("ember_prime_blueprint")) }));
        assert_eq!(
            ownership(
                json!({ "slug": "ember_prime_blueprint", "quantity": 1 }),
                Some(&sold)
            ),
            Vec::<String>::new()
        );
        let part = scan(json!({ "traded": after(json!("ash_prime_systems_blueprint")) }));
        assert_eq!(
            ownership(
                json!({ "slug": "ash_prime_set", "quantity": 2 }),
                Some(&part)
            ),
            Vec::<String>::new()
        );
        // Other items keep their evidence.
        assert_eq!(
            ownership(
                json!({ "slug": "primed_flow", "quantity": 5 }),
                Some(&traded)
            ),
            ["excess-qty:3"]
        );
        assert_eq!(
            ownership(
                json!({ "slug": "lith_c4_relic", "subtype": "intact", "quantity": 1 }),
                Some(&traded)
            ),
            ["not-owned:0"]
        );
        // An item a trade could not name may be any item, counted or not.
        let unnamed = scan(json!({ "traded": after(json!(null)) }));
        for over in [
            json!({ "slug": "nikana_prime_blade", "quantity": 1 }),
            json!({ "slug": "primed_flow", "quantity": 5 }),
            json!({ "slug": "ash_prime_set", "quantity": 3 }),
        ] {
            assert_eq!(ownership(over, Some(&unnamed)), Vec::<String>::new());
        }
        // Trades not yet read: nothing is known.
        let unread = scan(json!({ "traded": null }));
        assert_eq!(
            ownership(
                json!({ "slug": "primed_flow", "quantity": 5 }),
                Some(&unread)
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn ownership_skips_variants_the_scan_does_not_count() {
        let fresh = scan(json!({ "owned": { "mawfish|": 4 } }));
        for size in [
            "small",
            "medium",
            "large",
            "basic",
            "adorned",
            "magnificent",
        ] {
            assert_eq!(
                ownership(
                    json!({ "slug": "mawfish", "subtype": size, "quantity": 9 }),
                    Some(&fresh)
                ),
                Vec::<String>::new()
            );
        }
        for variant in ["revealed", "unrevealed", "blueprint", "crafted"] {
            assert_eq!(
                ownership(
                    json!({ "slug": "x", "subtype": variant, "quantity": 1 }),
                    Some(&fresh)
                ),
                Vec::<String>::new()
            );
        }
    }

    #[test]
    fn ownership_needs_a_scan_that_reads_the_item_and_predates_the_order() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/listing-health-scan.json"
        ))
        .unwrap();
        let mut wrong = Vec::new();
        for case in fixture["cases"].as_array().unwrap() {
            let mut order = json!({ "id": "o", "name": "X", "platinum": 10, "type": "sell" });
            for (k, v) in case["order"].as_object().unwrap() {
                order[k] = v.clone();
            }
            let mut scan = fixture["scan"].clone();
            if let Some(traded) = case.get("traded") {
                scan["traded"] = traded.clone();
            }
            let request = HealthRequest::read(&json!({
                "orders": [order], "prefs": {}, "scan": scan, "now": fixture["now"]
            }));
            let report = assess_against_scan(
                &request.orders,
                &request.prefs,
                request.scan.as_ref(),
                request.now,
            );
            let kinds: Vec<Value> = report
                .issues
                .iter()
                .map(|i| serde_json::to_value(i.kind).unwrap())
                .collect();
            if kinds != *case["kinds"].as_array().unwrap() {
                wrong.push(format!("{}: {kinds:?}", case["name"]));
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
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
            json!({ "id": "c", "quantity": 3, "owned": 0 }),
        ]
        .into_iter()
        .map(listing)
        .collect();
        let report = assess_listings(&orders, &prefs(json!({})));
        assert_eq!(
            serde_json::to_value(report.summary).unwrap(),
            json!({ "overpriced": 1, "underbid": 1, "underpriced": 0, "excessQty": 0, "notOwned": 1, "keptQty": 0, "overListed": 0, "total": 3 })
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
        let both = json!({ "quantity": 5, "owned": 2, "platinum": 20, "live": live(json!({ "low_sell": 15 })) });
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
        // (2.2 - 1) x 5 is 6.000000000000001 in floating point.
        let noisy = json!({ "rule": { "basis": "low5-avg", "offset": -1 } });
        let k = assess_with(
            json!({ "platinum": 7.0 / 5.0, "perTrade": 5, "stats": { "low5Avg": 2.2 }, "live": live(json!({ "low_sell": 2, "sells": [2] })) }),
            noisy,
        );
        assert_eq!(
            (k[0]["kind"].as_str(), k[0]["suggestedLot"].as_f64()),
            (Some("overpriced"), Some(6.0))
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
            assess(json!({ "platinum": 10, "vol": 2, "live": book(25.0, Value::Null) }))[0]["thin"],
            true
        );
        assert_eq!(
            assess(json!({ "platinum": 10, "vol": null, "live": book(25.0, Value::Null) }))[0]
                .get("thin"),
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
        select_drifted(&orders, limit)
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
    fn drift_marks_a_thin_book_and_sorts_by_the_platinum_swing() {
        let thin =
            json!({ "vol": 1, "low_sell": 60, "avg": 60, "median_now": 60, "median_90d": 60 });
        assert!(drift(&[json!({ "m": thin })], DRIFT_LIMIT)[0].thin);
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
