//! What the listing review says about the batch it is about to send: each
//! row's price against what was suggested for it and against the live book,
//! and whether the batch can be sent at all. The review calls them through
//! `market-domain-web` on every edit; the page only renders them.
//!
//! The live verdict judges a row's price against the player's own price rule
//! and tolerance, the same target My orders' health check uses, so the price
//! "Use live" sets is never the price the live verdict flags, and a listing
//! sent at it is not flagged by the health check the moment it lands.
//!
//! The price-off warning is a typo check, not a market check. It judges the
//! price against the row's own suggested price, so it never flags what the
//! rule produced, whatever its basis. Only a row with no rule of its own (the
//! default lowest ask, or a Trade Session row) is also held to the 48-hour
//! average, as the review always did. A price "Use live" sets can still be
//! warned about when the live ask has moved more than the band from the
//! suggestion: the market moved, and that is worth a second look.
use crate::limits::{max_lot, MAX_PLAN_ITEMS, MAX_PLATINUM, MIN_PLATINUM, SLUG_MISMATCH_RATIO};
use crate::listing::{
    bulk_lot, crowd_ask, listing_price, price_before_minimum, reasonable_lowest_ask,
    worth_repricing, ListingPriceRequest, LiveAskRead, LiveBook, PriceBasis, PriceEvidence,
    PriceRule,
};
use crate::math::avg_is_90d_median;
use crate::math::sell_priority::{clearing_price, PricedEntry, TROLL_UNDERCUT_RATIO};
use crate::page::{self, deserialize_by_reading};
use crate::trade_session::{session_added, valid_session_lot, SessionAdded};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use ts_rs::TS;

/// How far, as a share of the price a row was judged against, its price may
/// sit from it before the review asks for a second look.
pub const PRICE_OFF_BAND: f64 = 0.3;

/// The snapshot figures a Trade Session row's clearing price reads.
#[derive(Debug, Clone, Default, TS)]
#[ts(optional_fields = nullable)]
pub struct SessionMarket {
    pub vol: Option<f64>,
    pub avg: Option<f64>,
    pub median_now: Option<f64>,
    pub median_90d: Option<f64>,
    pub thin_median: Option<f64>,
}

impl SessionMarket {
    fn read(v: &Value) -> Self {
        Self {
            vol: page::number(v, "vol"),
            avg: page::number(v, "avg"),
            median_now: page::number(v, "median_now"),
            median_90d: page::number(v, "median_90d"),
            thin_median: page::number(v, "thin_median"),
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
    /// The price the review suggested when it opened: what the rule produced.
    #[ts(type = "number")]
    pub prefill: Option<f64>,
    /// The 48-hour average, or the 90-day median when `vol` is 0; `0` when
    /// unknown.
    #[ts(type = "number")]
    pub avg: Option<f64>,
    /// The 48-hour volume of the entry `avg` comes from (its rank or size):
    /// 0 means `avg` is the 90-day median.
    pub vol: Option<f64>,
    /// The clearing price the suggestion was worked out from.
    #[ts(type = "number")]
    pub clearing_price: Option<f64>,
    /// The snapshot's lowest ask at the row's rank or size, compared with until
    /// a live check answers.
    #[ts(type = "number")]
    pub low_sell: Option<f64>,
    /// The snapshot figures of the row's rank the rule can start from.
    pub evidence: Option<PriceEvidence>,
    /// What the live-ask read judges a troll undercut against.
    pub median: Option<f64>,
    /// The asks in the snapshot's book at the row's rank or size.
    pub sells: Option<f64>,
    /// The row's live check; `null` before one.
    pub live: Option<LiveBook>,
    /// A Trade Session row: its plan priced it, so the rule does not move it.
    #[ts(optional, as = "Option<bool>")]
    pub session: bool,
    /// A Trade Session row's snapshot figures: its plan priced it from the
    /// clearing price, so a live ask re-prices it the same way.
    pub session_market: Option<SessionMarket>,
    /// The copies the row would list.
    #[ts(type = "number")]
    pub quantity: Option<f64>,
    /// Bulk-tradable: the copies go in lots sized by their price.
    #[ts(optional, as = "Option<bool>")]
    pub bulk: bool,
    /// Raw snapshot entry to resolve `evidence`, `median` and `sells` from.
    #[ts(optional, type = "unknown")]
    pub item: Option<Value>,
    #[ts(optional)]
    pub apply_variant: Option<bool>,
    #[ts(optional)]
    pub subtype: Option<String>,
    #[ts(optional, type = "number")]
    pub rank: Option<f64>,
}

impl VerdictRow {
    fn read(v: &Value) -> Self {
        let bulk = page::flag(v, "bulk").unwrap_or(false);
        let apply_variant = page::flag(v, "apply_variant").unwrap_or(false);
        let rank = page::number(v, "rank");
        let subtype = page::text(v, "subtype");
        let (evidence, median, sells) = if let Some(item) = v.get("item") {
            let base = if apply_variant {
                crate::tiers::variant_entry(Some(item), subtype.as_deref())
            } else {
                (!item.is_null()).then(|| item.clone())
            };
            let resolved = crate::tiers::rank_evidence(base.as_ref(), rank, bulk);
            let median = resolved.get("median").and_then(Value::as_f64);
            let sells = crate::tiers::market_at_rank(base.as_ref(), rank)
                .and_then(|tier| page::number(&tier, "sells"));
            (Some(PriceEvidence::read(&resolved)), median, sells)
        } else {
            (
                page::object(v, "evidence").map(PriceEvidence::read),
                page::number(v, "median"),
                page::number(v, "sells"),
            )
        };
        Self {
            platinum: page::number(v, "platinum"),
            prefill: page::number(v, "prefill"),
            avg: page::number(v, "avg"),
            vol: page::number(v, "vol"),
            clearing_price: page::number(v, "clearing_price"),
            low_sell: page::number(v, "low_sell"),
            evidence,
            median,
            sells,
            live: page::object(v, "live").map(LiveBook::read),
            session: page::flag(v, "session").unwrap_or(false),
            session_market: page::object(v, "session_market").map(SessionMarket::read),
            quantity: page::number(v, "quantity"),
            bulk,
            item: v.get("item").cloned(),
            apply_variant: page::flag(v, "apply_variant"),
            subtype,
            rank,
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

/// What a price that looks wrong was judged against.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum PriceAnchor {
    /// The price the review suggested for the row.
    Suggested,
    /// The 48-hour average, for a row with no rule of its own.
    Average,
    /// The 90-day median, which the snapshot gives as `avg` for an item with
    /// no trade in the last 48 hours; the player is told which one it is.
    #[serde(rename = "median-90d")]
    #[ts(rename = "median-90d")]
    Median90d,
}

/// What `avg` is for a row: the 48-hour average, or the 90-day median that
/// stands in for an item with no trade in the last 48 hours. The same rule
/// marks the price in the tables, so the caution and the asterisk agree.
fn average_anchor(avg: f64, vol: Option<f64>) -> PriceAnchor {
    if vol.is_some_and(|v| avg_is_90d_median(avg, v)) {
        PriceAnchor::Median90d
    } else {
        PriceAnchor::Average
    }
}

/// A price further than the band from what it was judged against.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
pub struct PriceOff {
    pub anchor: PriceAnchor,
    pub reference: f64,
    /// The band, in percent, for the message.
    pub percent: f64,
    /// How far the price is from the reference, in signed whole percent
    /// (negative under it), for a short marker beside the price. Rounded
    /// away from the band, so a price just past it never reads as the band
    /// itself ("30%") while the message says "more than 30%". Set where the
    /// marker is shown: on a Trade Session row.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub off: Option<f64>,
}

/// The cheapest seller above a price, beside what the item has sold for: a
/// lone ask may be a wish, and the player weighs the two.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct UnderAsk {
    pub ask: f64,
    /// The figure the row shows as its average; `null` when it has none.
    pub sold: Option<f64>,
    /// What `sold` is: the 48-hour average or the 90-day median.
    pub anchor: PriceAnchor,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct RowVerdict {
    /// The price is further than the band from the suggestion, or, on a row
    /// with no rule of its own, from the 48-hour average; `null` otherwise.
    pub price_off: Option<PriceOff>,
    /// The cheapest seller's ask, when the price sits far enough under it for
    /// My orders to call a listing underpriced; `null` otherwise. The
    /// suggestion follows what an item has sold for, so it can be the lowest
    /// price on offer by a distance, and only the player can say whether to
    /// ask for more. It never refuses the send.
    pub under_ask: Option<UnderAsk>,
    /// The lowest ask to match, when the price sits above it in a crowded
    /// book: buyers take the cheapest of 20 near-equal sellers. `null` while
    /// `under_ask` says the opposite, which a rule that asks for more than the
    /// lowest ask can bring about.
    pub crowd_ask: Option<f64>,
    /// The live asks as read: the one worth competing with, and a skipped
    /// troll undercut. `null` before a check or when it failed.
    pub ask: Option<LiveAskRead>,
    /// What "Use live" sets: the rule applied to the live ask (the clearing
    /// price for a Trade Session row), never under the minimum listing price.
    pub live_price: Option<f64>,
    pub live: Option<LiveVerdict>,
}

/// A rule the player chose: anything but matching the lowest ask. A basis
/// this build does not know prices nothing, so the ask stands.
fn own_rule(rule: Option<&PriceRule>) -> bool {
    rule.is_some_and(|r| {
        r.basis.is_some_and(|b| {
            b != PriceBasis::LowestAsk || (r.offset.is_finite() && r.offset != 0.0)
        })
    })
}

fn off_band(platinum: f64, reference: f64) -> bool {
    reference > 0.0 && (platinum - reference).abs() > reference * PRICE_OFF_BAND
}

/// The lowest ask, when it is a price the item might fetch: at most
/// [`TROLL_UNDERCUT_RATIO`] times the suggested one. Meso C9 had one 180p ask
/// over a 6p quarter; counted, it called a 9p suggestion cheap and excused
/// 9p typed as 90p.
fn believable_ask(ask: Option<f64>, suggested: f64) -> Option<f64> {
    ask.filter(|ask| *ask > 0.0 && *ask <= suggested * TROLL_UNDERCUT_RATIO)
}

/// Whether a caution would argue a price down that is already the cheapest on
/// offer, or the lowest a listing may ask. The review and the Trade Session
/// plan both leave such a one out.
fn argues_down(off: &PriceOff, platinum: f64, cheapest: Option<f64>) -> bool {
    off.reference < platinum
        && (platinum <= f64::from(MIN_PLATINUM) || cheapest.is_some_and(|ask| platinum < ask))
}

/// The caution on a price far from the 48h average (or the 90-day median that
/// stands in for it), as a review row with no
/// rule of its own shows it on the price a plan suggests.
pub(crate) fn off_average(platinum: f64, avg: f64, vol: f64, low_sell: f64) -> Option<PriceOff> {
    let caution = off_band(platinum, avg).then(|| {
        let off = (platinum - avg) / avg * 100.0;
        PriceOff {
            anchor: average_anchor(avg, Some(vol)),
            reference: avg,
            percent: (PRICE_OFF_BAND * 100.0).round(),
            off: Some(off.signum() * off.abs().ceil()),
        }
    });
    let cheapest = believable_ask(Some(low_sell), platinum);
    caution.filter(|off| !argues_down(off, platinum, cheapest))
}

fn price_off(
    platinum: f64,
    prefill: f64,
    (avg, vol): (f64, Option<f64>),
    own_rule: bool,
) -> Option<PriceOff> {
    let anchor = if off_band(platinum, prefill) {
        (PriceAnchor::Suggested, prefill)
    } else if !own_rule && off_band(platinum, avg) {
        (average_anchor(avg, vol), avg)
    } else {
        return None;
    };
    Some(PriceOff {
        anchor: anchor.0,
        reference: anchor.1,
        percent: (PRICE_OFF_BAND * 100.0).round(),
        off: None,
    })
}

fn verdict(row: &VerdictRow, rule: Option<&PriceRule>, tolerance: f64) -> RowVerdict {
    let platinum = row.platinum.unwrap_or(f64::NAN);
    // A Trade Session row was priced by its plan, so the rule does not move it.
    let rule = rule.filter(|_| !row.session);
    let from_ask = |ask: f64| ListingPriceRequest {
        ask,
        rule: rule.copied(),
        evidence: row.evidence.clone(),
        session: row.session || row.session_market.is_some(),
        bulk: row.bulk,
        quantity: row.quantity,
        item: None,
        apply_variant: None,
        subtype: None,
        rank: None,
    };
    let rule_price = |ask: f64| listing_price(&from_ask(ask));
    let live = row
        .live
        .as_ref()
        .filter(|live| live.error.as_deref().is_none_or(str::is_empty));
    let read = live.map(|live| {
        if live.sells.is_empty() {
            LiveAskRead {
                ask: live.low_sell,
                ignored: None,
            }
        } else {
            reasonable_lowest_ask(&live.sells, row.median)
        }
    });
    let lowest = read.map_or(row.low_sell, |read| read.ask);
    // Neo C6 clears at 1.5p and lists at the 5p minimum: a 10p ask is six times
    // what it fetches, not twice.
    let prefill = row.prefill.unwrap_or(0.0);
    let suggested = row
        .clearing_price
        .filter(|price| *price > 0.0 && prefill <= f64::from(MIN_PLATINUM))
        .map_or(prefill, |price| price_before_minimum(&from_ask(price)));
    let cheapest = believable_ask(lowest, suggested);
    // A rule of the player's own may undercut on purpose, so the gap is
    // measured from the price that rule asks for.
    let under_ask = cheapest.filter(|ask| {
        let target = if own_rule(rule) {
            rule_price(*ask)
        } else {
            *ask
        };
        worth_repricing(target - platinum, platinum)
    });
    let under_ask = under_ask.map(|ask| {
        let avg = row.avg.filter(|avg| *avg > 0.0);
        UnderAsk {
            ask,
            sold: avg,
            anchor: average_anchor(avg.unwrap_or(0.0), row.vol),
        }
    });
    let crowd_ask = lowest
        .zip(row.evidence.as_ref())
        .filter(|_| under_ask.is_none())
        .and_then(|(ask, book)| {
            let figure = |value: Option<f64>| value.unwrap_or(0.0);
            crowd_ask(
                platinum,
                1.0,
                ask,
                figure(book.low5_avg),
                figure(book.low20_avg),
                figure(row.sells),
            )
        });
    // A blank price is a refusal of its own, not a price to second-guess.
    let price_off = Some(platinum)
        .filter(|p| p.is_finite())
        .and_then(|p| {
            price_off(
                p,
                row.prefill.unwrap_or(0.0),
                (row.avg.unwrap_or(0.0), row.vol),
                own_rule(rule),
            )
        })
        .filter(|off| !argues_down(off, platinum, cheapest));
    let (Some(live), Some(read)) = (live, read) else {
        return RowVerdict {
            price_off,
            under_ask,
            crowd_ask,
            ask: None,
            live_price: None,
            live: None,
        };
    };
    let live_price = read.ask.map(|ask| {
        // The Trade Session planner prices from its clearing price, so the
        // review must too, or it flags the planner's own price.
        rule_price(row.session_market.as_ref().map_or(ask, |m| {
            clearing_price(&PricedEntry {
                vol: m.vol.unwrap_or(0.0),
                low_sell: live.low_sell.unwrap_or(ask),
                avg: m.avg.unwrap_or(0.0),
                median_now: m.median_now.unwrap_or(0.0),
                median_90d: m.median_90d.unwrap_or(0.0),
                thin_median: m.thin_median.unwrap_or(0.0),
            })
        }))
    });
    let verdict = match (live_price, live.top_buy) {
        (Some(target), _) if platinum > target + tolerance => LiveVerdict::Above,
        (_, Some(bid)) if platinum < bid => LiveVerdict::BelowBid,
        _ => LiveVerdict::Ok,
    };
    RowVerdict {
        price_off,
        under_ask,
        crowd_ask,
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
    /// The snapshot's clearing price for the row.
    pub clearing_price: Option<f64>,
    /// The average of its five cheapest asks; `0` when the snapshot has none.
    pub low5_avg: Option<f64>,
    /// How many asks that book holds, at the row's own rank or size; absent
    /// when the snapshot does not say.
    pub sells: Option<f64>,
    /// The rank the copies are listed at.
    #[ts(type = "number")]
    pub rank: Option<f64>,
    /// warframe.market's top rank for the item; `null` when it is not listed
    /// by rank or the snapshot does not say.
    pub max_rank: Option<f64>,
    /// Copies on the open order the row replaces. A Trade Session's offer
    /// leaves them out, so its row keeps them and adds its own on top.
    #[ts(type = "number")]
    pub listed: Option<f64>,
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
            clearing_price: page::number(v, "clearing_price"),
            low5_avg: page::number(v, "low5_avg"),
            sells: page::number(v, "sells"),
            rank: page::number(v, "rank"),
            max_rank: page::number(v, "max_rank"),
            listed: page::number(v, "listed"),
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

/// Why the batch cannot be sent: the refusals the page can see. Each mirrors
/// one the send would meet in the desktop or in `wfm-trading`. Refusals that
/// depend on the database or the order book (the protection checks, a Trade
/// Session's identity and scanned quantities) are still only met on send.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum PlanProblem {
    NothingSelected,
    /// More rows than one batch takes.
    TooManyItems,
    /// A price that is not a whole number within the listing caps.
    Price,
    /// A price so far under the item's clearing price that the send would refuse
    /// it as a likely wrong item.
    UnderReference,
    /// A lot whose total passes the price cap.
    LotTotal,
    /// A quantity that is not a whole number of at least one.
    Quantity,
    /// More copies than the row may list.
    OverSellable,
    /// A Trade Session row below the copies already on the order it
    /// replaces: the send would lower a live listing.
    BelowListed,
    /// Units per trade the item cannot trade, or that do not divide the quantity.
    Lot,
    /// A rank that is not a whole number from 0 to the item's top rank.
    Rank,
    /// Set and part rows that together need more of a part than there is.
    ComponentsOver,
    OverBudget,
    /// More trades than the game allows today, or an allowance not known.
    OverAllowance,
}

/// The bounds a row's fields are held to, so a refusal can say what passes.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct RowBounds {
    /// The price the send checks the row's against, in whole platinum; sent
    /// with the item. `null` when the snapshot has none.
    pub reference: Option<f64>,
    /// The lowest price the send takes: the minimum listing price, or a third
    /// of `reference` when that is higher.
    pub min_price: f64,
    /// The highest per-copy price the row's lot allows.
    pub max_price: f64,
    /// The copies the row may list; `null` when not known.
    pub max_quantity: Option<f64>,
    /// The most units one trade of the item moves.
    pub max_lot: f64,
    /// The item's top rank; `null` when it is not known.
    pub max_rank: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ReviewPlan {
    pub selected: usize,
    /// The selected rows' price times quantity; a Trade Session row counts
    /// only the copies it adds to its order.
    pub total: f64,
    /// Each row's share of `total`, in row order, whether or not it is
    /// selected, so a row's subtotal sums to the total.
    pub subtotals: Vec<f64>,
    /// A Trade Session's new trades, or `null` when a lot does not fit (and
    /// on any other review).
    pub trades: Option<f64>,
    /// The rest of a Trade Session's trades: those of the copies its rows
    /// already list, which today's trades left also count. `null` as
    /// `trades` is.
    pub listed_trades: Option<f64>,
    /// Each row's units per trade as sent: the session's lot, or the lot a
    /// bulk listing divides into; one otherwise.
    pub lots: Vec<f64>,
    /// Each row's own problems; empty for a row left out.
    pub row_problems: Vec<Vec<PlanProblem>>,
    /// Each row's bounds, in row order.
    pub bounds: Vec<RowBounds>,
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
        row.per_trade.unwrap_or(f64::NAN)
    } else if row.bulk {
        bulk_lot(quantity, platinum)
    } else {
        1.0
    }
}

/// The asks a book needs before its average can lower the wrong-item check.
const FULL_BOOK_ASKS: f64 = 5.0;

/// What a send compares a row's price with to catch a wrong item or a dropped
/// digit, in the whole platinum it is sent as: the clearing price, unless five
/// sellers or more ask less between them. Warm Coat had sold near 45p while
/// its five cheapest of seven asks averaged 5.2p, and 5p there is the market,
/// not a mistake. The snapshot's average covers however many asks there are,
/// so in a thinner book one player's 1p listing could be all of it and let a
/// dropped digit through; there, or without a count, the clearing price stands.
fn slug_reference(row: &PlanRow) -> Option<f64> {
    let known = |price: Option<f64>| price.filter(|p| p.is_finite() && *p > 0.0);
    let clearing = known(row.clearing_price)?;
    let book = known(row.low5_avg).filter(|_| row.sells.is_some_and(|n| n >= FULL_BOOK_ASKS));
    Some(book.map_or(clearing, |book| book.min(clearing)).ceil())
}

fn bounds(row: &PlanRow, lot: f64) -> RowBounds {
    let min = f64::from(MIN_PLATINUM);
    let reference = slug_reference(row);
    let max = f64::from(MAX_PLATINUM);
    RowBounds {
        reference,
        min_price: reference.map_or(min, |price| {
            min.max((price / f64::from(SLUG_MISMATCH_RATIO)).ceil())
        }),
        max_price: if safe(lot) && lot >= 1.0 {
            (max / lot).floor()
        } else {
            max
        },
        max_quantity: row.sellable.filter(|n| n.is_finite()),
        max_lot: f64::from(max_lot(row.bulk)),
        max_rank: row.max_rank.filter(|n| safe(*n) && *n >= 0.0),
    }
}

fn row_problems(
    row: &PlanRow,
    platinum: f64,
    quantity: f64,
    lot: f64,
    added: Option<SessionAdded>,
) -> Vec<PlanProblem> {
    let mut out = Vec::new();
    if !safe(platinum) || platinum < f64::from(MIN_PLATINUM) || platinum > f64::from(MAX_PLATINUM) {
        out.push(PlanProblem::Price);
    }
    if slug_reference(row).is_some_and(|price| price > platinum * f64::from(SLUG_MISMATCH_RATIO)) {
        out.push(PlanProblem::UnderReference);
    }
    if !at_most(platinum * lot, f64::from(MAX_PLATINUM)) {
        out.push(PlanProblem::LotTotal);
    }
    if !safe(quantity) || quantity < 1.0 {
        out.push(PlanProblem::Quantity);
    } else if !at_most(quantity, row.sellable.unwrap_or(f64::NAN)) {
        out.push(PlanProblem::OverSellable);
    } else if added.is_none() {
        out.push(PlanProblem::BelowListed);
    }
    if row.session && !valid_session_lot(quantity, lot, row.bulk) {
        out.push(PlanProblem::Lot);
    }
    // The send reads the rank as a whole number, and warframe.market refuses
    // one past the item's top rank.
    let rank = row.rank.unwrap_or(0.0);
    let top = row
        .max_rank
        .filter(|n| safe(*n) && *n >= 0.0)
        .unwrap_or(f64::from(u32::MAX));
    if !safe(rank) || rank < 0.0 || rank > top {
        out.push(PlanProblem::Rank);
    }
    out
}

/// Set and part rows of a Trade Session share parts: every selected row
/// draws its parts (or its own item) from the fewest copies any row may use.
/// The limits are the copies left after every listing, so the copies on the
/// orders these rows replace go back into the pool.
fn components_over(rows: &[&PlanRow]) -> bool {
    let mut used = BTreeMap::<&str, f64>::new();
    let mut limits = BTreeMap::<&str, f64>::new();
    let mut kept = BTreeMap::<&str, f64>::new();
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
            *kept.entry(slug).or_insert(0.0) += count * listed(row);
            let limit = row_limits.get(slug).copied().unwrap_or(0.0);
            let entry = limits.entry(slug).or_insert(f64::INFINITY);
            *entry = entry.min(limit);
        }
    }
    used.iter().any(|(slug, n)| {
        let pool =
            limits.get(slug).copied().unwrap_or(0.0) + kept.get(slug).copied().unwrap_or(0.0);
        !safe(*n) || *n > pool
    })
}

fn listed(row: &PlanRow) -> f64 {
    row.listed
        .filter(|n| n.is_finite() && *n > 0.0)
        .unwrap_or(0.0)
}

/// The copies a row sends that are not on its order already, and their
/// trades: a Trade Session counts only these against its trades and total.
/// A Sell row replaces its order whatever its quantity, so all its copies
/// count. `None` when a Trade Session send would lower the live listing.
fn added(row: &PlanRow, quantity: f64, per_trade: f64) -> Option<SessionAdded> {
    if row.session {
        session_added(quantity, listed(row), per_trade)
    } else {
        Some(SessionAdded {
            copies: quantity,
            trades: (quantity / per_trade).ceil(),
        })
    }
}

/// Whether the review can send its batch, and why not.
pub fn review_plan(request: &PlanRequest) -> ReviewPlan {
    let mut lots = Vec::with_capacity(request.rows.len());
    let mut subtotals = Vec::with_capacity(request.rows.len());
    let mut row_bounds = Vec::with_capacity(request.rows.len());
    let mut each = Vec::with_capacity(request.rows.len());
    let mut problems = Vec::new();
    let mut total = 0.0;
    let mut trades = Some(0.0);
    let mut listed_trades = Some(0.0);
    let selected: Vec<&PlanRow> = request.rows.iter().filter(|r| r.include).collect();
    for row in &request.rows {
        let platinum = row.platinum.unwrap_or(f64::NAN);
        let quantity = row.quantity.unwrap_or(f64::NAN);
        let row_lot = lot(row, platinum, quantity);
        lots.push(row_lot);
        row_bounds.push(bounds(row, row_lot));
        let per_trade = row.per_trade.unwrap_or(f64::NAN);
        let added = added(row, quantity, per_trade);
        // A send refused for lowering its listing sends nothing.
        let subtotal = platinum * added.map_or(0.0, |a| a.copies);
        subtotals.push(subtotal);
        if !row.include {
            each.push(Vec::new());
            continue;
        }
        total += subtotal;
        let whole = valid_session_lot(quantity, per_trade, row.bulk);
        trades = trades
            .filter(|_| whole)
            .and_then(|t| Some(t + added?.trades));
        listed_trades = listed_trades
            .filter(|_| whole)
            .and_then(|t| Some(t + quantity / per_trade - added?.trades));
        let found = row_problems(row, platinum, quantity, row_lot, added);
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
    let listed_trades = trades.and(listed_trades);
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
        subtotals,
        trades,
        listed_trades,
        lots,
        row_problems: each,
        bounds: row_bounds,
        problems,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::limits::MAX_PER_TRADE;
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
    fn a_bulk_lot_sent_at_the_use_live_price_is_not_flagged_by_the_health_check() {
        use crate::listing::{assess_listing, HealthInput, HealthKind, HealthPrefs, HealthStats};
        use crate::orders::OrderSide;
        // A fractional basis, 3 copies a trade: the health check's target is
        // a 101p lot, and 34p a copy (102p) would be flagged the moment it
        // lands. 33p a copy (99p) is the highest whole price within it.
        let rule = json!({ "basis": "median-90d", "offset": 0 });
        let row = |platinum: f64, bulk: bool| {
            json!({ "platinum": platinum, "evidence": { "median90d": 33.4 }, "median": 33.4,
                    "live": live(30.0, None), "quantity": 9, "bulk": bulk })
        };
        let set = one(row(0.0, true), rule.clone(), 0.0).live_price.unwrap();
        assert_eq!(set, 33.0);
        // The review's own verdict agrees with the health check's.
        assert_eq!(
            one(row(33.0, true), rule.clone(), 0.0).live,
            Some(LiveVerdict::Ok)
        );
        assert_eq!(
            one(row(34.0, true), rule.clone(), 0.0).live,
            Some(LiveVerdict::Above)
        );
        // One copy a trade rounds up, as the health check does.
        assert_eq!(
            one(row(0.0, false), rule.clone(), 0.0).live_price,
            Some(34.0)
        );
        let listing = |platinum: f64| HealthInput {
            id: "o1".into(),
            slug: "x".into(),
            name: "X".into(),
            platinum: Some(platinum),
            quantity: Some(9.0),
            side: Some(OrderSide::Sell),
            per_trade: Some(3.0),
            vol: None,
            live: Some(LiveBook::read(&live(30.0, None))),
            stats: Some(HealthStats {
                median_90d: Some(33.4),
                median: Some(33.4),
                ..HealthStats::default()
            }),
            verdict: None,
            item: None,
            rank: None,
            subtype: None,
        };
        let prefs = HealthPrefs {
            rule: PriceRule::read(&rule),
            tolerance: 0.0,
            muted: vec![],
        };
        let flagged = |platinum| {
            assess_listing(&listing(platinum), &prefs)
                .iter()
                .any(|i| i.kind == HealthKind::Overpriced)
        };
        assert!(!flagged(set));
        assert!(flagged(set + 1.0));
        // Nor is the lot under the target called underpriced.
        assert!(assess_listing(&listing(set), &prefs).is_empty());
    }

    #[test]
    fn a_bulk_row_is_judged_in_the_lot_its_target_price_sends() {
        // Six copies at 400p go six a trade, but at the rule's 600.75p a lot
        // of six would pass 3000p, so they go three a trade. A 1803p lot of
        // three allows 601p a copy; a 3605p lot of six would allow only 600p.
        let rule = json!({ "basis": "median-90d", "offset": 0 });
        let row = |platinum: f64| {
            json!({ "platinum": platinum, "evidence": { "median90d": 600.75 }, "median": 600.75,
                    "live": live(590.0, None), "quantity": 6, "bulk": true })
        };
        assert_eq!(one(row(400.0), rule.clone(), 0.0).live_price, Some(601.0));
        assert_eq!(one(row(601.0), rule, 0.0).live, Some(LiveVerdict::Ok));
    }

    #[test]
    fn use_live_prices_each_listing_price_case() {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/listing-price/cases.json"
        ))
        .unwrap();
        for case in cases["cases"].as_array().unwrap() {
            // A live ask is whole platinum.
            let ask = case["ask"].as_f64().unwrap().ceil();
            let row = json!({ "platinum": 0, "evidence": case["evidence"], "live": { "sells": [ask], "low_sell": ask, "top_buy": null },
                              "session": case["session"], "bulk": case["bulk"], "quantity": case["quantity"] });
            assert_eq!(
                one(row, case["rule"].clone(), 0.0).live_price,
                case["expect"].as_f64(),
                "{}",
                case["name"]
            );
        }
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
    fn a_session_lot_is_judged_by_the_price_its_planner_set() {
        // A thin market (vol 2) clears at 1.5 x the 20.3p median, 30.45p, and
        // the planner sends 31p a copy in lots of 3. Unchanged live, the
        // review must agree with it rather than flag it against a per-lot floor.
        let row = json!({ "platinum": 31, "avg": 20.3, "median": 20.3, "quantity": 3, "bulk": true,
                          "live": live(40.0, None), "session": true,
                          "session_market": { "vol": 2, "avg": 20.3, "median_now": 20.3, "median_90d": 20.3 } });
        let verdict = one(row, Value::Null, 0.0);
        assert_eq!(verdict.live_price, Some(31.0));
        assert_eq!(verdict.live, Some(LiveVerdict::Ok));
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

    /// Athodai Receiver on 22 December: 21 sales averaging 19.8p, the cheapest
    /// seller at 50p, 30p suggested. The review said only that 30p was far off
    /// the average, which argues for asking less of a price already the lowest.
    #[test]
    fn a_price_well_under_the_cheapest_seller_says_so_and_never_argues_it_down() {
        let row = |platinum: f64| {
            json!({ "platinum": platinum, "prefill": 30, "avg": 19.8, "vol": 21, "low_sell": 50,
                    "median": 20, "live": live(50.0, None) })
        };
        let cautions = |row: Value, rule: Value| {
            let v = one(row, rule, 0.0);
            (
                v.under_ask.map(|under| under.ask),
                v.price_off.map(|off| off.anchor),
            )
        };
        assert_eq!(cautions(row(30.0), Value::Null), (Some(50.0), None));
        // The snapshot's ask stands in until the live check answers.
        let mut unchecked = row(30.0);
        unchecked["live"] = Value::Null;
        assert_eq!(cautions(unchecked, Value::Null), (Some(50.0), None));
        // A dropped digit is still named as one.
        assert_eq!(
            cautions(row(3.0), Value::Null),
            (Some(50.0), Some(PriceAnchor::Suggested))
        );
        // My orders' gates: 3p and a fifth of the price.
        assert_eq!(cautions(row(42.0), Value::Null).0, None);
        assert_eq!(cautions(row(41.0), Value::Null).0, Some(50.0));
        // Under the ask by less than the gates, nothing argues it down either.
        assert_eq!(cautions(row(42.0), Value::Null).1, None);
        // From the ask up, the price is judged by its suggestion again.
        assert_eq!(
            cautions(row(50.0), Value::Null),
            (None, Some(PriceAnchor::Suggested))
        );
        // Live, nobody sells: no ask to compare, whatever the snapshot held.
        let mut empty = row(30.0);
        empty["live"] = json!({ "sells": [], "low_sell": null, "top_buy": null });
        assert_eq!(
            cautions(empty, Value::Null),
            (None, Some(PriceAnchor::Average))
        );
        // A 1p undercut below the live wall is not the cheapest real seller.
        let mut troll = row(30.0);
        troll["live"] = json!({ "sells": [1, 50, 52], "low_sell": 1, "top_buy": null });
        assert_eq!(cautions(troll, Value::Null).0, Some(50.0));
        // The player's own rule put the price under the asks on purpose.
        let under = json!({ "basis": "lowest-ask", "offset": -20 });
        assert_eq!(cautions(row(30.0), under.clone()).0, None);
        assert_eq!(cautions(row(20.0), under).0, Some(50.0));
        // A Trade Session row is priced by its plan, not the rule.
        let mut session = row(30.0);
        session["session"] = json!(true);
        let minus = json!({ "basis": "lowest-ask", "offset": -20 });
        assert_eq!(cautions(session, minus).0, Some(50.0));
        // The figure to weigh the ask against, by name; none without a sale.
        let sold = |avg: f64, vol: f64| {
            let mut r = row(30.0);
            r["avg"] = json!(avg);
            r["vol"] = json!(vol);
            let under = one(r, Value::Null, 0.0).under_ask.unwrap();
            (under.sold, under.anchor)
        };
        assert_eq!(sold(19.8, 21.0), (Some(19.8), PriceAnchor::Average));
        assert_eq!(sold(19.8, 0.0), (Some(19.8), PriceAnchor::Median90d));
        assert_eq!(sold(0.0, 0.0).0, None);
    }

    /// Wisp Prime Set on 27 December: 72 sellers, 59p lowest, 60p to 62p after.
    #[test]
    fn a_price_above_a_crowded_book_is_told_the_ask_to_match() {
        let row = |platinum: f64, live: Value| {
            json!({ "platinum": platinum, "prefill": 59, "avg": 60, "vol": 265, "low_sell": 59, "live": live,
                    "item": { "low_sell": 59, "low5_avg": 59.8, "low20_avg": 62.2, "sells": 72, "vol": 265,
                              "median_now": 60, "median_90d": 60, "price_basis": "unit" } })
        };
        let ask = |row: Value| one(row, Value::Null, 0.0).crowd_ask;
        assert_eq!(ask(row(62.0, Value::Null)), Some(59.0));
        assert_eq!(ask(row(59.0, Value::Null)), None);
        assert_eq!(ask(row(50.0, Value::Null)), None);
        // The live ask replaces the snapshot's, a troll undercut aside.
        assert_eq!(ask(row(62.0, live(61.0, None))), Some(61.0));
        assert_eq!(ask(row(61.0, live(61.0, None))), None);
        let troll = json!({ "sells": [1, 60, 61], "low_sell": 1, "top_buy": null });
        assert_eq!(ask(row(62.0, troll)), Some(60.0));
        let nobody = json!({ "sells": [], "low_sell": null, "top_buy": null });
        assert_eq!(ask(row(62.0, nobody)), None);
        // A maxed copy is judged by its own book, not the unranked one.
        let mut maxed = row(62.0, Value::Null);
        maxed["rank"] = json!(10);
        assert_eq!(ask(maxed.clone()), None);
        maxed["item"]["ranked"] =
            json!({ "rank": 10, "low_sell": 59, "low5_avg": 59.8, "low20_avg": 62.2, "sells": 30 });
        assert_eq!(ask(maxed.clone()), Some(59.0));
        maxed["item"]["ranked"]["sells"] = json!(12);
        assert_eq!(ask(maxed), None);
        // A rule that asks for far more than the lowest ask gets one line, not two.
        let rule = json!({ "basis": "lowest-ask", "offset": 40 });
        let v = one(row(62.0, Value::Null), rule, 0.0);
        assert_eq!((v.under_ask.is_some(), v.crowd_ask), (true, None));
    }

    /// Meso C9 on 24 December: one 180p ask over a 6p quarter, 9p suggested.
    /// An ask past three times the suggestion is a wish: it neither excuses a
    /// typing mistake below it nor says to ask for more.
    #[test]
    fn an_unbelievable_ask_hides_no_typing_mistake_and_invites_none() {
        let row = |platinum: f64, live: Value| {
            json!({ "platinum": platinum, "prefill": 9, "avg": 6, "vol": 0, "low_sell": 180,
                    "median": 6, "live": live })
        };
        for live in [Value::Null, live(180.0, None)] {
            for (price, anchor) in [
                (9.0, PriceAnchor::Median90d),
                (90.0, PriceAnchor::Suggested),
                (170.0, PriceAnchor::Suggested),
            ] {
                let v = one(row(price, live.clone()), Value::Null, 0.0);
                assert_eq!(
                    (v.under_ask, v.price_off.map(|off| off.anchor)),
                    (None, Some(anchor)),
                    "{price}p"
                );
            }
        }
        let at = |ask: f64| {
            let row =
                json!({ "platinum": 30, "prefill": 30, "avg": 30, "vol": 9, "low_sell": ask });
            one(row, Value::Null, 0.0).under_ask.is_some()
        };
        assert!(at(90.0), "three times the suggestion still counts");
        assert!(!at(91.0));
    }

    /// This app lists nothing under 5p, so a Neo C6 listed at that price has
    /// no lower price to be sent to, whatever its median and its asks.
    #[test]
    fn no_caution_argues_the_lowest_allowed_price_down() {
        let off = |platinum: f64, prefill: f64| {
            let row = json!({ "platinum": platinum, "prefill": prefill, "clearing_price": 1.5, "avg": 1.5,
                              "vol": 0, "low_sell": 100 });
            one(row, Value::Null, 0.0).price_off.map(|off| off.anchor)
        };
        assert_eq!(off(5.0, 5.0), None);
        assert_eq!(off(6.0, 6.0), Some(PriceAnchor::Median90d));
        assert_eq!(
            off(5.0, 20.0),
            Some(PriceAnchor::Suggested),
            "too low is still said"
        );
        assert_eq!(off_average(5.0, 1.5, 0.0, 20.0), None);
        assert!(off_average(6.0, 1.5, 0.0, 20.0).is_some());
        assert!(off_average(5.0, 20.0, 0.0, 20.0).is_some());
    }

    /// Neo C6 on 22 December clears at 1.5p, is listed at the 5p minimum and
    /// had one 10p ask. Ten is six times what it fetches, whatever the minimum.
    #[test]
    fn the_minimum_price_makes_no_ask_believable() {
        let under = |clearing: f64, ask: f64, rule: Value, session: bool| {
            let row = json!({ "platinum": 5, "prefill": 5, "clearing_price": clearing, "avg": 1.5,
                              "vol": 0, "low_sell": ask, "session": session });
            one(row, rule, 0.0).under_ask.map(|under| under.ask)
        };
        assert_eq!(under(1.5, 10.0, Value::Null, false), None);
        assert_eq!(under(1.5, 10.0, Value::Null, true), None);
        // Three times the whole price it would have been, as elsewhere.
        assert_eq!(under(3.2, 12.0, Value::Null, false), Some(12.0));
        assert_eq!(under(3.2, 13.0, Value::Null, false), None);
        // The price the player's own rule would have set decides for them.
        let rule = json!({ "basis": "lowest-ask", "offset": -2 });
        assert_eq!(under(6.0, 12.0, rule.clone(), false), Some(12.0));
        assert_eq!(under(6.0, 13.0, rule, false), None);
    }

    fn off(platinum: f64, prefill: f64, avg: f64, rule: Value, tolerance: f64) -> Option<PriceOff> {
        let row = json!({ "platinum": platinum, "prefill": prefill, "avg": avg });
        one(row, rule, tolerance).price_off
    }

    #[test]
    fn a_typo_is_flagged_against_the_suggestion_whatever_the_tolerance() {
        let max = f64::from(crate::listing::MAX_HEALTH_TOLERANCE);
        // A 10p part typed as 100p.
        let typo = off(100.0, 10.0, 10.0, Value::Null, max).unwrap();
        assert_eq!(
            (typo.anchor, typo.reference, typo.percent),
            (PriceAnchor::Suggested, 10.0, 30.0)
        );
        let rule = json!({ "basis": "median-90d", "offset": 5 });
        assert!(off(100.0, 10.0, 10.0, rule.clone(), max).is_some());
        assert!(off(13.0, 10.0, 10.0, rule.clone(), max).is_none());
        assert!(off(14.0, 10.0, 10.0, rule.clone(), 0.0).is_some());
        assert!(off(7.0, 10.0, 10.0, rule.clone(), 0.0).is_none());
        assert!(off(6.0, 10.0, 10.0, rule, 0.0).is_some());
    }

    #[test]
    fn the_rules_own_price_is_never_flagged_for_any_basis() {
        for basis in [
            "lowest-ask",
            "low5-avg",
            "low20-avg",
            "avg-48h",
            "median-90d",
        ] {
            for offset in [-50, -5, 0, 5, 50] {
                if basis == "lowest-ask" && offset == 0 {
                    continue;
                }
                let rule = json!({ "basis": basis, "offset": offset });
                // A rising median puts the rule well over the 48-hour average.
                for (prefill, avg) in [(30.0, 20.0), (10.0, 40.0), (5.0, 300.0), (900.0, 100.0)] {
                    assert_eq!(
                        off(prefill, prefill, avg, rule.clone(), 0.0),
                        None,
                        "{basis} {offset:+}: {prefill}p on a {avg}p average"
                    );
                }
            }
        }
    }

    #[test]
    fn an_item_with_no_48h_trade_is_held_to_its_90_day_median_by_name() {
        // The row's own volume decides, not its base item's: a ranked or
        // sized row's avg is that tier's, and so is its volume.
        let row = |vol: f64| json!({ "platinum": 14, "prefill": 14, "avg": 10, "vol": vol, "item": { "vol": 8, "avg": 30 } });
        let anchor = |vol: f64| one(row(vol), Value::Null, 0.0).price_off.unwrap().anchor;
        assert_eq!(anchor(0.0), PriceAnchor::Median90d);
        assert_eq!(anchor(3.0), PriceAnchor::Average);
        assert_eq!(
            crate::review::off_average(14.0, 10.0, 0.0, 0.0)
                .unwrap()
                .anchor,
            PriceAnchor::Median90d
        );
        assert_eq!(
            serde_json::to_value(PriceAnchor::Median90d).unwrap(),
            json!("median-90d")
        );
    }

    #[test]
    fn a_row_with_no_rule_of_its_own_is_also_held_to_the_average() {
        let default = json!({ "basis": "lowest-ask", "offset": 0 });
        for rule in [Value::Null, default] {
            let far = off(14.0, 14.0, 10.0, rule.clone(), 0.0).unwrap();
            assert_eq!((far.anchor, far.reference), (PriceAnchor::Average, 10.0));
            assert!(off(13.0, 13.0, 10.0, rule.clone(), 0.0).is_none());
            assert!(off(7.0, 7.0, 10.0, rule.clone(), 0.0).is_none());
            assert!(off(6.0, 6.0, 10.0, rule, 0.0).is_some());
        }
        // A Trade Session row was priced by its plan, not the player's rule.
        let session = json!({ "platinum": 14, "prefill": 14, "avg": 10, "session": true });
        let rule = json!({ "basis": "median-90d", "offset": 5 });
        assert!(one(session, rule, 0.0).price_off.is_some());
        // Nothing to judge against, and a blank price is a refusal instead.
        assert!(off(1000.0, 0.0, 0.0, Value::Null, 0.0).is_none());
        let blank = json!({ "platinum": null, "prefill": 10, "avg": 10 });
        assert!(one(blank, Value::Null, 0.0).price_off.is_none());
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
            one(json!({ "platinum": 5, "clearing_price": 16 })),
            [UnderReference]
        );
        assert_eq!(one(json!({ "platinum": 5, "clearing_price": 15 })), []);
    }

    #[test]
    fn a_rank_must_be_whole_and_within_the_items_top_rank() {
        let one = |over: Value| plan(json!([row(over)]), Value::Null).row_problems.remove(0);
        assert_eq!(one(json!({ "rank": 10, "max_rank": 10 })), []);
        assert_eq!(one(json!({ "rank": 11, "max_rank": 10 })), [Rank]);
        assert_eq!(one(json!({ "rank": 2.5, "max_rank": 10 })), [Rank]);
        assert_eq!(one(json!({ "rank": -1 })), [Rank]);
        assert_eq!(one(json!({ "rank": 2.5 })), [Rank]);
        // Not known to be ranked: warframe.market ignores a whole rank.
        assert_eq!(one(json!({ "rank": 3 })), []);
        assert_eq!(one(json!({ "rank": null })), []);
    }

    #[test]
    fn each_row_says_what_its_fields_may_hold() {
        let bounds = |over: Value| plan(json!([row(over)]), Value::Null).bounds[0];
        let plain = bounds(json!({ "max_rank": 5 }));
        assert_eq!(
            plain,
            RowBounds {
                reference: None,
                min_price: f64::from(MIN_PLATINUM),
                max_price: f64::from(MAX_PLATINUM),
                max_quantity: Some(2.0),
                max_lot: 1.0,
                max_rank: Some(5.0),
            }
        );
        // A third of a 30p ask, rounded up, is what the slug check passes.
        assert_eq!(bounds(json!({ "clearing_price": 30 })).min_price, 10.0);
        assert_eq!(bounds(json!({ "clearing_price": 31 })).min_price, 11.0);
        assert_eq!(bounds(json!({ "clearing_price": 6 })).min_price, 5.0);
        // Warm Coat on 22 December: it had sold near 45p, but the five
        // cheapest sellers average 5.2p, so 5p is no wrong item.
        let dropped = bounds(json!({ "clearing_price": 45, "low5_avg": 5.2, "sells": 7 }));
        assert_eq!((dropped.reference, dropped.min_price), (Some(6.0), 5.0));
        // A book dearer than the clearing price does not raise the check.
        let fantasy = bounds(json!({ "clearing_price": 22.5, "low5_avg": 400, "sells": 9 }));
        assert_eq!((fantasy.reference, fantasy.min_price), (Some(23.0), 8.0));
        let unlisted = bounds(json!({ "clearing_price": 30, "low5_avg": 0, "sells": 5 }));
        assert_eq!(unlisted.min_price, 10.0);
        let lot = bounds(json!({ "session": true, "bulk": true, "per_trade": 4 }));
        assert_eq!(
            (lot.max_price, lot.max_lot),
            (750.0, f64::from(MAX_PER_TRADE))
        );
        for (price, problems) in [(10.0, vec![]), (9.0, vec![UnderReference])] {
            let over = json!({ "platinum": price, "clearing_price": 30 });
            assert_eq!(
                plan(json!([row(over)]), Value::Null).row_problems[0],
                problems
            );
        }
    }

    /// The snapshot gives the average of however many asks there are, so one
    /// player's 1p listing is the whole average of a book of one. Only a book
    /// of five can outvote what the item has sold for.
    #[test]
    fn a_thin_book_never_lowers_the_wrong_item_check() {
        let reference = |low5_avg: f64, sells: Value| {
            let over = json!({ "clearing_price": 100, "low5_avg": low5_avg, "sells": sells });
            plan(json!([row(over)]), Value::Null).bounds[0].reference
        };
        assert_eq!(reference(1.0, json!(1)), Some(100.0), "one ask at 1p");
        assert_eq!(reference(1.0, json!(2)), Some(100.0), "two asks at 1p");
        assert_eq!(reference(1.0, json!(4)), Some(100.0));
        assert_eq!(reference(1.0, Value::Null), Some(100.0), "no count");
        // Four at 100p and one at 1p: a dropped digit is still refused.
        assert_eq!(reference(80.2, json!(5)), Some(81.0));
        let typo = json!({ "platinum": 10, "clearing_price": 100, "low5_avg": 80.2, "sells": 5 });
        assert_eq!(
            plan(json!([row(typo)]), Value::Null).row_problems[0],
            [UnderReference]
        );
        assert_eq!(reference(5.2, json!(7)), Some(6.0));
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

    /// The shared added-copies cases, which the desktop's send check also
    /// reads.
    #[test]
    fn a_session_row_keeps_the_listed_copies_and_counts_only_the_ones_it_adds() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/added-copies.json"
        ))
        .unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let quantity = &case["quantity"];
            let session = row(json!({ "session": true, "bulk": true, "quantity": quantity,
                "sellable": quantity, "listed": case["listed"], "per_trade": case["per_trade"],
                "component_limits": { "x": quantity } }));
            let review = plan(json!([session]), json!({ "remaining": 8, "budget": 8 }));
            match case["added"].as_f64() {
                Some(added) => {
                    assert_eq!(review.problems, [], "{name}");
                    assert_eq!(review.trades, case["trades"].as_f64(), "{name}");
                    assert_eq!(review.subtotals, [20.0 * added], "{name}");
                }
                None => assert_eq!(review.row_problems[0], [BelowListed], "{name}"),
            }
        }
        // A Sell row replaces its order whatever its quantity.
        let sell = row(json!({ "listed": 2, "quantity": 1 }));
        assert_eq!(plan(json!([sell]), Value::Null).problems, []);
    }

    /// The whole-listing sends, which the desktop's send check also reads:
    /// only added copies are new trades, so a reprice at the listed quantity
    /// goes with no trades left.
    #[test]
    fn a_session_send_counts_its_listed_trades_apart() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/whole-listings.json"
        ))
        .unwrap();
        for case in fixture["sends"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let r = &case["row"];
            let session = row(
                json!({ "session": true, "bulk": r["bulk"], "slug": r["slug"],
                "quantity": r["quantity"], "sellable": r["quantity"], "listed": r["listed"],
                "per_trade": r["per_trade"], "platinum": r["platinum"],
                "component_limits": { r["slug"].as_str().unwrap(): r["quantity"] } }),
            );
            let review = plan(
                json!([session]),
                json!({ "remaining": case["remaining"], "budget": case["budget"] }),
            );
            assert_eq!(
                review.problems.is_empty(),
                case["sendable"].as_bool().unwrap(),
                "{name}: {:?}",
                review.problems
            );
            assert_eq!(review.trades, case["trades"].as_f64(), "{name}");
            assert_eq!(
                review.listed_trades,
                case["listed_trades"].as_f64(),
                "{name}"
            );
        }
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
