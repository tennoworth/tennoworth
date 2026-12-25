//! The Sell view's filter cascade: price / owned / type / kept-level / tag
//! chips, and the clauses only a preset sets (vault-only, ducats-only,
//! min-volume, min-median, types-any, spares, advice). The table's rows, the
//! tag chips' counts and the empty-state diagnosis are three ways of combining
//! the same clauses, so each clause exists once, here. The table's rows come
//! back in the order the table shows them, which is also the order "List on
//! WFM" stages them in, so the batch is the top of what the player sees.
//!
//! The page sends each owned record already joined to its market entry and
//! its `score_inventory` fact, with numbers as `Number(x)` reads them
//! ([`JsNumber`]): the clauses compare them as the views did, including a
//! missing field failing every comparison.

use crate::advisor::{Advice, Cause, Verdict};
use crate::js::{self, JsNumber};
use crate::math::sell_priority::{self, PricedEntry};
use crate::scoring::{self, ScoringMarketEntry, Timing};
use crate::tags::{self, TagGroup};
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::HashMap;
use ts_rs::TS;

/// The `hide_at_lvl` that hides no ranked copy: no mod or arcane ranks past
/// 10, so every kept level sits under it. The Sell filter's input tops out here.
pub const HIDE_RANKED_OFF: u32 = 11;

/// The default preset's `min_price`: Sell's table, and so its Top picks, leave
/// out a row whose copies would sell for less. The tray and the evening digest
/// apply it too, so they cannot name a row Top picks never show.
pub const DEFAULT_MIN_PRICE: u32 = 5;

#[derive(Debug, Clone, Deserialize, TS)]
pub struct SellFilters {
    pub min_price: JsNumber,
    pub min_owned: JsNumber,
    pub type_filter: String,
    pub hide_at_lvl: JsNumber,
    pub active_tags: Vec<String>,
    pub vault_only: bool,
    pub ducats_only: bool,
    pub min_vol: JsNumber,
    pub min_median: JsNumber,
    /// Any of these row types; empty restricts nothing.
    pub types_any: Vec<String>,
    pub spares_only: bool,
    /// Only rows the advisor has a verdict for whose Advice cell says
    /// something.
    pub advice_only: bool,
}

/// What the table keeps of a row's `score_inventory` fact.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct SellFilterFact {
    pub sellable: JsNumber,
    pub sell_score: JsNumber,
    pub timing: Timing,
    pub ducats: Option<JsNumber>,
    pub plat_per_100d: Option<JsNumber>,
    pub delta_90d_pct: Option<JsNumber>,
}

/// One owned record that has a market entry.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct SellFilterRow {
    pub name: String,
    pub count: JsNumber,
    #[serde(rename = "type")]
    pub item_type: Option<String>,
    /// `null` is no individual copy at all, which always shows.
    pub kept_lvl: Option<JsNumber>,
    pub leveled: JsNumber,
    pub subtype: Option<String>,
    pub avg: JsNumber,
    pub low_sell: JsNumber,
    pub top_buy: JsNumber,
    pub ratio: JsNumber,
    pub vol: JsNumber,
    /// With `median_90d` and `thin_median`, what the clearing price checks the
    /// ask against. Absent reads as no figure.
    #[serde(default)]
    #[ts(optional)]
    pub median_now: Option<JsNumber>,
    pub median_90d: JsNumber,
    #[serde(default)]
    #[ts(optional)]
    pub thin_median: Option<JsNumber>,
    pub low5_avg: JsNumber,
    pub ducats: Option<JsNumber>,
    /// Indices into the request's `tags`.
    pub tags: Vec<usize>,
    pub vault: Option<String>,
    pub advice: Option<Advice>,
    /// What decided `advice`; absent with it.
    #[serde(default)]
    #[ts(optional)]
    pub cause: Option<Cause>,
    /// Absent when the native scorer has not answered for the row.
    #[serde(default)]
    #[ts(optional)]
    pub fact: Option<SellFilterFact>,
    /// The protected allocation capping the fact's quantity; absent is uncapped.
    #[serde(default)]
    #[ts(optional)]
    pub allocation: Option<JsNumber>,
    /// No allocation places the row's copies, so its priority and values are
    /// unknown, not the 0 the empty allocation would make them.
    #[serde(default)]
    #[ts(optional)]
    pub quantity_unknown: Option<bool>,
}

impl SellFilterRow {
    /// What one copy would sell for ([`sell_priority::sale_value`]): the row's
    /// stack value and the price floor read this, so a row is hidden or valued
    /// on the price it would list near, never on past sales alone.
    fn sale_value(&self) -> Option<f64> {
        let optional = |n: Option<JsNumber>| n.map_or(0.0, |n| n.0);
        sell_priority::sale_value(&PricedEntry {
            vol: self.vol.0,
            low_sell: self.low_sell.0,
            avg: self.avg.0,
            median_now: optional(self.median_now),
            median_90d: self.median_90d.0,
            thin_median: optional(self.thin_median),
        })
    }
}

/// The rows the filters run over, with their market tags each once: an
/// inventory shares a few hundred tags across its rows, so each is sent and
/// folded once. The rows change with the inventory, the market or the scores;
/// the filters change on every keystroke, so they travel separately.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct SellRowSet {
    pub tags: Vec<String>,
    pub rows: Vec<SellFilterRow>,
}

/// A Sell table column the rows can be ordered by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
pub enum SellSortKey {
    #[serde(rename = "name")]
    Name,
    #[serde(rename = "owned")]
    Owned,
    /// The change in count since the previous scan.
    #[serde(rename = "delta")]
    Delta,
    #[serde(rename = "sell_score")]
    SellScore,
    #[serde(rename = "avg_price")]
    AvgPrice,
    #[serde(rename = "low_sell")]
    LowSell,
    #[serde(rename = "top_buy")]
    TopBuy,
    #[serde(rename = "delta_90d_pct")]
    Delta90dPct,
    #[serde(rename = "volume_48h")]
    Volume48h,
    #[serde(rename = "ratio")]
    Ratio,
    #[serde(rename = "advice")]
    Advice,
    #[serde(rename = "ducats")]
    Ducats,
    #[serde(rename = "plat_per_100d")]
    PlatPer100d,
    #[serde(rename = "raw_value")]
    RawValue,
    #[serde(rename = "potential_plat")]
    PotentialPlat,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
pub struct SellSort {
    pub key: SellSortKey,
    pub descending: bool,
}

/// The default order: best native score first.
pub const BEST_FIRST: SellSort = SellSort {
    key: SellSortKey::SellScore,
    descending: true,
};

/// What a Sell row tells the player to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Act {
    SellNow,
    Wait,
}

/// Who answered for a row: the prime calendar, or where today's price sits in
/// its 90-day channel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum Basis {
    Calendar,
    Price,
}

/// The one answer a Sell row gives. The table, its Advice sort, the Sell /
/// Wait preset, the listing review and Set picks all read this, so none of
/// them can say something the Advice cell does not.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct RowAdvice {
    /// `None` is a note without an order: a Resurgence reprint while the
    /// price holds, or a price falling on heavy selling.
    pub act: Option<Act>,
    pub basis: Basis,
    /// The calendar decided against selling, and the price alone would say
    /// sell now.
    pub overruled: bool,
}

impl RowAdvice {
    /// Sell now, then wait, then a note; the calendar before the price within
    /// each, since it knows about supply that today's price does not show yet.
    fn rank(self) -> f64 {
        let act = match self.act {
            Some(Act::SellNow) => 3.0,
            Some(Act::Wait) => 2.0,
            None => 1.0,
        };
        act + if self.basis == Basis::Calendar {
            0.5
        } else {
            0.0
        }
    }
}

fn reprinting(cause: Option<&Cause>) -> bool {
    matches!(
        cause,
        Some(Cause::Reprint { .. } | Cause::RelicReprint { .. })
    )
}

/// A row's one answer from the calendar advisor's verdict and the price
/// position. The calendar speaks first because it knows about coming supply.
/// A Resurgence reprint the advisor calls neutral (the price is holding so
/// far) stays the calendar's: its dips did not recover (see
/// [`crate::advisor`]), so a dip there must not turn into "wait" and hide the
/// reprint, and at its high the coming supply and the price both say sell. Everything the calendar has nothing to say on, which is every
/// non-prime, goes by price. A drop gives no order: only about half recover
/// within a month, so the row says why instead.
pub fn row_advice(
    advice: Option<&Advice>,
    cause: Option<&Cause>,
    timing: &Timing,
) -> Option<RowAdvice> {
    let calendar = |act| {
        Some(RowAdvice {
            act,
            basis: Basis::Calendar,
            overruled: act != Some(Act::SellNow) && *timing == Timing::Peak,
        })
    };
    let price = |act| {
        Some(RowAdvice {
            act,
            basis: Basis::Price,
            overruled: false,
        })
    };
    match (advice, timing) {
        (Some(Advice::SellNow), _) => calendar(Some(Act::SellNow)),
        (Some(Advice::Hold), _) => calendar(Some(Act::Wait)),
        (Some(Advice::Neutral), Timing::Peak) if reprinting(cause) => calendar(Some(Act::SellNow)),
        (Some(Advice::Neutral), _) if reprinting(cause) => calendar(None),
        (_, Timing::Peak) => price(Some(Act::SellNow)),
        (_, Timing::Hold) => price(Some(Act::Wait)),
        (_, Timing::Drop) => price(None),
        (_, Timing::Neutral) => None,
    }
}

/// A set's one answer wherever it is shown: its Sell row, Set picks and Trade
/// Session. The inputs are the ones the Sell row has, the calendar's verdict
/// and the set's own price position, so a set reads the same in all three. A
/// set with no market entry has no price position.
pub fn set_advice(
    verdict: Option<&Verdict>,
    market: Option<&ScoringMarketEntry>,
) -> Option<RowAdvice> {
    let timing = market.map_or(Timing::Neutral, scoring::price_timing);
    row_advice(
        verdict.map(|v| &v.advice),
        verdict.map(|v| &v.cause),
        &timing,
    )
}

/// The price position as the row shows it: the "dip" and "near high" chips
/// filter on it, and their colours promise Wait and Sell now, so a position
/// the calendar overrules reads neutral.
fn shown_timing(timing: &Timing, advice: Option<RowAdvice>) -> Timing {
    let calendar = advice.filter(|a| a.basis == Basis::Calendar);
    match (timing, calendar.map(|a| a.act)) {
        (Timing::Hold, Some(act)) if act != Some(Act::Wait) => Timing::Neutral,
        (Timing::Peak, Some(act)) if act != Some(Act::SellNow) => Timing::Neutral,
        _ => timing.clone(),
    }
}

/// A row's answer from its own fields; a row without a score has no price
/// position yet.
fn advice_of(r: &SellFilterRow) -> Option<RowAdvice> {
    let timing = r.fact.as_ref().map_or(&Timing::Neutral, |f| &f.timing);
    row_advice(r.advice.as_ref(), r.cause.as_ref(), timing)
}

/// A row that passed, by its index in the request.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct SellResult {
    pub index: usize,
    pub sellable: f64,
    pub potential_plat: f64,
    pub raw_value: f64,
    pub timing: Timing,
    pub advice: Option<RowAdvice>,
    /// The row's priority, stack value and raw value are unknown: the page
    /// shows them as missing and every sort on them puts the row last.
    pub quantity_unknown: bool,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct AvailableTag {
    pub tag: String,
    pub count: usize,
    pub group: TagGroup,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum EmptyKind {
    NoMarket,
    Price,
    Owned,
    Type,
    Kept,
    Tag,
    Vault,
    Ducats,
    /// Every copy that would show is kept back or already listed.
    Reserved,
    Vol,
    Median,
    Spares,
    Advice,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct EmptyReason {
    pub kind: EmptyKind,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub excluded: Option<usize>,
    pub candidates: usize,
}

/// The filters, with the request's tags folded to canonical ids once.
struct Cascade<'a> {
    f: &'a SellFilters,
    names: Vec<String>,
    /// Canonical id of each request tag.
    canonical: Vec<usize>,
    active: Vec<bool>,
}

impl<'a> Cascade<'a> {
    fn new(set: &SellRowSet, f: &'a SellFilters) -> Self {
        let mut names: Vec<String> = Vec::new();
        let mut ids: HashMap<String, usize> = HashMap::new();
        let canonical = set
            .tags
            .iter()
            .map(|tag| {
                *ids.entry(tags::canonical_tag(tag))
                    .or_insert_with_key(|tag| {
                        names.push(tag.clone());
                        names.len() - 1
                    })
            })
            .collect();
        let active = names.iter().map(|n| f.active_tags.contains(n)).collect();
        Cascade {
            f,
            names,
            canonical,
            active,
        }
    }

    /// The row's canonical tag ids, each once, in first-seen order.
    fn row_tags(&self, r: &SellFilterRow) -> Vec<usize> {
        let mut out: Vec<usize> = Vec::with_capacity(r.tags.len());
        for id in r
            .tags
            .iter()
            .filter_map(|&i| self.canonical.get(i).copied())
        {
            if !out.contains(&id) {
                out.push(id);
            }
        }
        out
    }
}

type Clause = fn(&SellFilterRow, &Cascade) -> bool;

fn passes_price(r: &SellFilterRow, c: &Cascade) -> bool {
    r.sale_value().unwrap_or(0.0) >= c.f.min_price.0
}
fn passes_owned(r: &SellFilterRow, c: &Cascade) -> bool {
    r.count.0 >= c.f.min_owned.0
}
fn passes_type(r: &SellFilterRow, c: &Cascade) -> bool {
    let item_type = r.item_type.as_ref();
    if !c.f.types_any.is_empty() && !item_type.is_some_and(|t| c.f.types_any.contains(t)) {
        return false;
    }
    c.f.type_filter == "all" || item_type == Some(&c.f.type_filter)
}
fn passes_advice(r: &SellFilterRow, c: &Cascade) -> bool {
    // A calendar neutral that falls back to a quiet price leaves the cell
    // empty, and a preset row with nothing to read only hides the ones that
    // speak.
    !c.f.advice_only || (r.advice.is_some() && advice_of(r).is_some())
}
fn passes_spares(r: &SellFilterRow, c: &Cascade) -> bool {
    let kept = r.kept_lvl.map(|k| k.0).filter(|k| k.is_finite());
    !c.f.spares_only || sell_priority::spare_qty(r.count.0, kept, r.leveled.0) >= 1.0
}
fn passes_kept(r: &SellFilterRow, c: &Cascade) -> bool {
    r.kept_lvl.is_none_or(|k| k.0 < c.f.hide_at_lvl.0)
}
fn passes_tag(r: &SellFilterRow, c: &Cascade) -> bool {
    c.f.active_tags.is_empty()
        || r.tags
            .iter()
            .filter_map(|&i| c.canonical.get(i))
            .any(|&id| c.active.get(id).copied().unwrap_or(false))
}
fn passes_vault(r: &SellFilterRow, c: &Cascade) -> bool {
    !c.f.vault_only || matches!(r.vault.as_deref(), Some("vaulted" | "vaulting-soon"))
}
fn passes_ducats(r: &SellFilterRow, c: &Cascade) -> bool {
    // The 'prime' tag alone also matches syndicate augments for prime weapons
    // (gilded_truth is tagged burston_prime), which have no ducat value - a
    // "best ducat value" list showing "Ducats: -" rows is nonsense.
    !c.f.ducats_only || (r.subtype.as_deref().is_none_or(str::is_empty) && r.ducats.is_some())
}
/// The Ducats preset answers what may be scrapped at Baro, so a row whose
/// copies are all kept back or listed has nothing to show there.
fn passes_free(r: &SellFilterRow, c: &Cascade) -> bool {
    !c.f.ducats_only
        || r.quantity_unknown == Some(true)
        || r.allocation.is_none_or(|free| free.0 > 0.0)
}
fn passes_vol(r: &SellFilterRow, c: &Cascade) -> bool {
    c.f.min_vol.0 <= 0.0 || js::or_zero(r.vol.0) >= c.f.min_vol.0
}
fn passes_median(r: &SellFilterRow, c: &Cascade) -> bool {
    c.f.min_median.0 <= 0.0 || js::or_zero(r.median_90d.0) >= c.f.min_median.0
}

/// The cascade in diagnosis order; ties in the empty reason go to the earlier.
const CLAUSES: [(EmptyKind, Clause); 12] = [
    (EmptyKind::Price, passes_price),
    (EmptyKind::Owned, passes_owned),
    (EmptyKind::Type, passes_type),
    (EmptyKind::Kept, passes_kept),
    (EmptyKind::Tag, passes_tag),
    (EmptyKind::Vault, passes_vault),
    (EmptyKind::Ducats, passes_ducats),
    (EmptyKind::Reserved, passes_free),
    (EmptyKind::Vol, passes_vol),
    (EmptyKind::Median, passes_median),
    (EmptyKind::Spares, passes_spares),
    (EmptyKind::Advice, passes_advice),
];

/// Every clause but the tag chips', which the chip counts leave out: a count
/// that assumed its own chip would overstate what clicking it yields.
fn passes_except_tag(r: &SellFilterRow, c: &Cascade) -> bool {
    CLAUSES
        .iter()
        .all(|(kind, passes)| *kind == EmptyKind::Tag || passes(r, c))
}

/// A column value as the table orders it: a missing or non-numeric value has
/// none and sinks below every row that has one, whichever the direction.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SortValue<'a> {
    Number(f64),
    Text(&'a str),
}

fn number(n: f64) -> Option<SortValue<'static>> {
    (!n.is_nan()).then_some(SortValue::Number(n + 0.0))
}

fn optional(n: Option<JsNumber>) -> Option<SortValue<'static>> {
    n.and_then(|n| number(n.0))
}

/// Advice orders by the answer the cell shows, most urgent first in a
/// descending sort; an empty cell has no value and sinks.
fn advice_rank(advice: Option<RowAdvice>) -> Option<SortValue<'static>> {
    advice.map(|a| SortValue::Number(a.rank()))
}

fn sort_value<'a>(
    key: SellSortKey,
    r: &'a SellFilterRow,
    fact: &SellFilterFact,
    result: &SellResult,
    delta: f64,
) -> Option<SortValue<'a>> {
    match key {
        SellSortKey::Name => Some(SortValue::Text(&r.name)),
        SellSortKey::Owned => number(r.count.0),
        SellSortKey::Delta => number(delta),
        SellSortKey::SellScore => number(fact.sell_score.0).filter(|_| !result.quantity_unknown),
        SellSortKey::AvgPrice => number(r.avg.0),
        // No ask on warframe.market is 0 in the snapshot; nobody can list
        // under 1p, so it is a missing value, not the cheapest one.
        SellSortKey::LowSell => number(r.low_sell.0).filter(|_| r.low_sell.0 > 0.0),
        // No bid is 0 in the snapshot, the same missing value as no ask.
        SellSortKey::TopBuy => number(r.top_buy.0).filter(|_| r.top_buy.0 > 0.0),
        SellSortKey::Delta90dPct => optional(fact.delta_90d_pct),
        SellSortKey::Volume48h => number(r.vol.0),
        SellSortKey::Ratio => number(r.ratio.0),
        SellSortKey::Advice => advice_rank(result.advice),
        SellSortKey::Ducats => optional(fact.ducats),
        SellSortKey::PlatPer100d => optional(fact.plat_per_100d),
        // With no ask and no average the row has no price, so its raw value is
        // missing; with a price and nothing sellable it is a real 0.
        SellSortKey::RawValue => number(result.raw_value)
            .filter(|_| !result.quantity_unknown && (r.low5_avg.0 > 0.0 || r.avg.0 > 0.0)),
        SellSortKey::PotentialPlat => {
            // As for raw value: no price is missing, nothing sellable is 0.
            number(result.potential_plat)
                .filter(|_| !result.quantity_unknown && r.sale_value().is_some())
        }
    }
}

/// A Latin-1 letter without its accent, lower case: the letters item names
/// carry ("Höllvanian", "Cathédrale"). Other characters compare as they are.
fn base_letter(c: char) -> char {
    match c.to_lowercase().next().unwrap_or(c) {
        'à'..='å' => 'a',
        'ç' => 'c',
        'è'..='ë' => 'e',
        'ì'..='ï' => 'i',
        'ñ' => 'n',
        'ò'..='ö' | 'ø' => 'o',
        'ù'..='ü' => 'u',
        'ý' | 'ÿ' => 'y',
        lower => lower,
    }
}

/// Names in the order the page's collation gave them: by letter first, so an
/// accent or a capital only breaks a tie, then accents, then lower case before
/// upper. Not full Unicode collation, which would need a collation table in
/// every build for item names that are English.
fn collate(a: &str, b: &str) -> Ordering {
    let lower = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<String>();
    // Upper and lower case swapped, so that lower case sorts first.
    let swapped = |s: &str| {
        s.chars()
            .map(|c| {
                if c.is_uppercase() {
                    c.to_lowercase().next().unwrap_or(c)
                } else {
                    c.to_uppercase().next().unwrap_or(c)
                }
            })
            .collect::<String>()
    };
    a.chars()
        .map(base_letter)
        .cmp(b.chars().map(base_letter))
        .then_with(|| lower(a).cmp(&lower(b)))
        .then_with(|| swapped(a).cmp(&swapped(b)))
}

fn compare_values(a: Option<SortValue>, b: Option<SortValue>, descending: bool) -> Ordering {
    let directed = |o: Ordering| if descending { o.reverse() } else { o };
    match (a, b) {
        (None, None) => Ordering::Equal,
        (None, Some(_)) => Ordering::Greater,
        (Some(_), None) => Ordering::Less,
        (Some(SortValue::Number(a)), Some(SortValue::Number(b))) => directed(a.total_cmp(&b)),
        (Some(SortValue::Text(a)), Some(SortValue::Text(b))) => directed(collate(a, b)),
        (Some(SortValue::Number(_)), Some(SortValue::Text(_))) => Ordering::Less,
        (Some(SortValue::Text(_)), Some(SortValue::Number(_))) => Ordering::Greater,
    }
}

/// The Sell table's rows in the order it shows them: by `sort`, ties in
/// best-native-score order, then request order. `deltas` are each row's
/// change since the previous scan, by request index; a missing one is 0.
/// A row the native scorer has not answered for is not shown: the table never
/// scores on its own.
pub fn sell_results(
    set: &SellRowSet,
    filters: &SellFilters,
    sort: SellSort,
    deltas: &[f64],
) -> Vec<SellResult> {
    let c = Cascade::new(set, filters);
    let mut out: Vec<(f64, SellResult)> = Vec::new();
    for (index, r) in set.rows.iter().enumerate() {
        if !passes_except_tag(r, &c) || !passes_tag(r, &c) {
            continue;
        }
        let Some(fact) = &r.fact else { continue };
        let sellable = js::min(fact.sellable.0, r.allocation.map_or(f64::INFINITY, |a| a.0));
        // Raw stack value at the ~5 cheapest live asks, falling back to the
        // 48h closed average on snapshots that predate low5_avg.
        let unit = if js::or_zero(r.low5_avg.0) > 0.0 {
            r.low5_avg.0
        } else {
            r.avg.0
        };
        // Near its 90-day low usually means "wait": over the year to 2026-10, a
        // dip won back ~20% within four weeks. Where the advisor says sell now
        // (a new prime, or a Resurgence reprint and its relic companions) the
        // same dip kept falling instead, so the generic hold would contradict it.
        let advice = row_advice(r.advice.as_ref(), r.cause.as_ref(), &fact.timing);
        let timing = shown_timing(&fact.timing, advice);
        let quantity_unknown = r.quantity_unknown == Some(true);
        out.push((
            // The default order is by priority, so an unknown one sinks there too.
            if quantity_unknown {
                f64::NAN
            } else {
                fact.sell_score.0
            },
            SellResult {
                index,
                sellable,
                potential_plat: sellable * r.sale_value().unwrap_or(0.0),
                raw_value: sellable * unit,
                timing,
                advice,
                quantity_unknown,
            },
        ));
    }
    // A stable sort on a total order: -0 is 0 as JS compares it, and a NaN
    // score sinks rather than leaving the order undefined, as JS would. The
    // NaN is deliberate: a row with unknown copies is pushed with one above
    // so that it sinks in the default order.
    let key = |score: f64| {
        if score.is_nan() {
            f64::NEG_INFINITY
        } else {
            score + 0.0
        }
    };
    out.sort_by(|(a, _), (b, _)| key(*b).total_cmp(&key(*a)));
    if sort != BEST_FIRST {
        out.sort_by(|(_, a), (_, b)| {
            let value = |row: &SellResult| {
                let r = set.rows.get(row.index)?;
                let fact = r.fact.as_ref()?;
                let delta = deltas.get(row.index).copied().unwrap_or(0.0);
                sort_value(sort.key, r, fact, row, delta)
            };
            compare_values(value(a), value(b), sort.descending)
        });
    }
    out.into_iter().map(|(_, row)| row).collect()
}

/// Each canonical tag on a row that passes every other clause, with its row
/// count, in first-seen order. The page orders them for its locale.
pub fn available_tags(set: &SellRowSet, filters: &SellFilters) -> Vec<AvailableTag> {
    let c = Cascade::new(set, filters);
    let mut counts = vec![0_usize; c.names.len()];
    let mut order: Vec<usize> = Vec::new();
    for r in set.rows.iter().filter(|r| passes_except_tag(r, &c)) {
        for id in c.row_tags(r) {
            if let Some(count) = counts.get_mut(id) {
                if *count == 0 {
                    order.push(id);
                }
                *count += 1;
            }
        }
    }
    order
        .into_iter()
        .filter_map(|id| {
            let tag = c.names.get(id)?;
            Some(AvailableTag {
                tag: tag.clone(),
                count: *counts.get(id)?,
                group: tags::tag_group(tag),
            })
        })
        .collect()
}

/// Which single clause excludes the most rows, for the empty state's "relax
/// this filter". Every clause is walked on every row, so a row counts against
/// each clause it fails: a diagnostic, not a filter.
pub fn empty_reason(set: &SellRowSet, filters: &SellFilters) -> EmptyReason {
    let c = Cascade::new(set, filters);
    let candidates = set.rows.len();
    if candidates == 0 {
        return EmptyReason {
            kind: EmptyKind::NoMarket,
            excluded: None,
            candidates,
        };
    }
    // Rows only the keep rules hide are the ones the player came for, whatever
    // else the preset leaves out.
    let reserved = set
        .rows
        .iter()
        .filter(|r| {
            CLAUSES
                .iter()
                .all(|(kind, passes)| (*kind == EmptyKind::Reserved) != passes(r, &c))
        })
        .count();
    if reserved > 0 {
        return EmptyReason {
            kind: EmptyKind::Reserved,
            excluded: Some(reserved),
            candidates,
        };
    }
    let mut top = (EmptyKind::Price, 0);
    for (index, (kind, passes)) in CLAUSES.iter().enumerate() {
        let excluded = set.rows.iter().filter(|r| !passes(r, &c)).count();
        if index == 0 || excluded > top.1 {
            top = (*kind, excluded);
        }
    }
    EmptyReason {
        kind: top.0,
        excluded: Some(top.1),
        candidates,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn filters(overrides: Value) -> SellFilters {
        let mut base = json!({
            "min_price": 0, "min_owned": 1, "type_filter": "all", "hide_at_lvl": HIDE_RANKED_OFF,
            "active_tags": [], "vault_only": false, "ducats_only": false, "min_vol": 0,
            "min_median": 0, "types_any": [], "spares_only": false, "advice_only": false,
        });
        for (k, v) in overrides.as_object().unwrap() {
            base[k] = v.clone();
        }
        serde_json::from_value(base).unwrap()
    }

    fn row(overrides: Value) -> Value {
        let mut base = json!({
            "name": "Item", "count": 1, "type": "Mods", "kept_lvl": null, "leveled": 0,
            "subtype": null, "avg": 50, "low_sell": 50, "top_buy": 40, "ratio": 1, "vol": 10,
            "median_90d": "NaN", "low5_avg": "NaN", "ducats": null,
            "tags": [], "vault": null, "advice": null,
            "fact": { "sellable": 1, "sell_score": 10, "timing": "neutral" },
        });
        for (k, v) in overrides.as_object().unwrap() {
            base[k] = v.clone();
        }
        if let Some(fact) = base["fact"].as_object_mut() {
            for key in ["ducats", "plat_per_100d", "delta_90d_pct"] {
                fact.entry(key).or_insert(Value::Null);
            }
        }
        base
    }

    // Rows give their tags by name; the request interns them.
    fn set(rows: &[Value]) -> SellRowSet {
        let mut names: Vec<String> = Vec::new();
        let rows = rows
            .iter()
            .map(|r| {
                let mut r = r.clone();
                let ids: Vec<usize> = r["tags"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|t| {
                        let t = t.as_str().unwrap().to_owned();
                        names.iter().position(|n| *n == t).unwrap_or_else(|| {
                            names.push(t);
                            names.len() - 1
                        })
                    })
                    .collect();
                r["tags"] = json!(ids);
                serde_json::from_value(r).unwrap()
            })
            .collect();
        SellRowSet { tags: names, rows }
    }

    fn results(rows: &[Value], f: &SellFilters) -> Vec<SellResult> {
        sell_results(&set(rows), f, BEST_FIRST, &[])
    }

    fn sorted(rows: &[Value], key: &str, descending: bool, deltas: &[f64]) -> Vec<usize> {
        let sort = serde_json::from_value(json!({ "key": key, "descending": descending })).unwrap();
        sell_results(&set(rows), &filters(json!({})), sort, deltas)
            .iter()
            .map(|r| r.index)
            .collect()
    }

    fn fact(score: f64, extra: Value) -> Value {
        let mut fact = json!({ "sellable": 1, "sell_score": score, "timing": "neutral" });
        for (k, v) in extra.as_object().unwrap() {
            fact[k] = v.clone();
        }
        fact
    }

    #[test]
    fn a_column_sort_orders_the_rows_and_breaks_ties_by_score() {
        let rows = [
            row(json!({"name": "beta", "low_sell": 20, "fact": fact(10.0, json!({}))})),
            row(json!({"name": "Alpha", "low_sell": 30, "fact": fact(5.0, json!({}))})),
            row(json!({"name": "gamma", "low_sell": 20, "fact": fact(30.0, json!({}))})),
        ];
        assert_eq!(sorted(&rows, "sell_score", true, &[]), [2, 0, 1]);
        assert_eq!(sorted(&rows, "sell_score", false, &[]), [1, 0, 2]);
        assert_eq!(sorted(&rows, "low_sell", true, &[]), [1, 2, 0]);
        assert_eq!(sorted(&rows, "low_sell", false, &[]), [2, 0, 1]);
        // Names compare without regard to case.
        assert_eq!(sorted(&rows, "name", false, &[]), [1, 0, 2]);
        assert_eq!(sorted(&rows, "delta", true, &[0.0, -1.0, 4.0]), [2, 0, 1]);
    }

    #[test]
    fn names_sort_as_letters_whatever_their_accents_and_case() {
        let named = |name: &str| row(json!({"name": name, "fact": fact(10.0, json!({}))}));
        let rows = [
            named("Hydroid Prime Set"),
            named("Höllvanian Historic Quarter Scene"),
            named("Hok"),
            named("La Cathédrale Scene"),
            named("La Cathedral"),
            named("Alpha"),
            named("alpha"),
        ];
        // "Höllvanian" sorts among the "Ho" rows, an accent only breaks a tie,
        // and lower case comes before upper case, as the page's collation had it.
        assert_eq!(sorted(&rows, "name", false, &[]), [6, 5, 2, 1, 0, 4, 3]);
    }

    #[test]
    fn rows_without_a_value_sink_in_either_direction() {
        let rows = [
            row(json!({"fact": fact(30.0, json!({}))})),
            row(json!({"fact": fact(20.0, json!({"ducats": 45}))})),
            row(json!({"top_buy": "NaN", "fact": fact(10.0, json!({"ducats": 100}))})),
        ];
        assert_eq!(sorted(&rows, "ducats", true, &[]), [2, 1, 0]);
        assert_eq!(sorted(&rows, "ducats", false, &[]), [1, 2, 0]);
        assert_eq!(sorted(&rows, "top_buy", false, &[]), [0, 1, 2]);
        assert_eq!(sorted(&rows, "top_buy", true, &[]), [0, 1, 2]);
    }

    fn timed(score: f64, timing: &str) -> Value {
        fact(score, json!({ "timing": timing }))
    }

    const REPRINT: &str = r#"{"kind": "reprint", "until": "2026-09-01"}"#;

    #[test]
    fn a_row_without_an_ask_or_a_bid_sinks_in_either_direction() {
        let rows = [
            row(json!({"low_sell": 0, "fact": fact(30.0, json!({}))})),
            row(json!({"low_sell": 20, "fact": fact(20.0, json!({}))})),
            row(json!({"low_sell": 5, "fact": fact(10.0, json!({}))})),
        ];
        assert_eq!(sorted(&rows, "low_sell", false, &[]), [2, 1, 0]);
        assert_eq!(sorted(&rows, "low_sell", true, &[]), [1, 2, 0]);
        let bids = [
            row(json!({"top_buy": 0, "fact": fact(30.0, json!({}))})),
            row(json!({"top_buy": 20, "fact": fact(20.0, json!({}))})),
            row(json!({"top_buy": 5, "fact": fact(10.0, json!({}))})),
        ];
        assert_eq!(sorted(&bids, "top_buy", false, &[]), [2, 1, 0]);
        assert_eq!(sorted(&bids, "top_buy", true, &[]), [1, 2, 0]);
    }

    #[test]
    fn a_row_with_unknown_copies_sinks_on_every_value_sort() {
        let rows = [
            row(
                json!({"avg": 50, "low5_avg": 50, "quantity_unknown": true, "fact": fact(90.0, json!({}))}),
            ),
            row(json!({"avg": 10, "low_sell": 10, "low5_avg": 10, "fact": fact(20.0, json!({}))})),
            row(
                json!({"avg": 30, "low_sell": 30, "low5_avg": 30, "quantity_unknown": false, "fact": fact(10.0, json!({}))}),
            ),
        ];
        for key in ["sell_score", "potential_plat", "raw_value"] {
            let asc = if key == "sell_score" {
                [2, 1, 0]
            } else {
                [1, 2, 0]
            };
            let desc = if key == "sell_score" {
                [1, 2, 0]
            } else {
                [2, 1, 0]
            };
            assert_eq!(sorted(&rows, key, false, &[]), asc, "{key} ascending");
            assert_eq!(sorted(&rows, key, true, &[]), desc, "{key} descending");
        }
        // Nothing sellable at a known price is a real 0, which sorts as one;
        // no price at all is missing and sinks.
        let priced = [
            row(json!({"avg": 40, "low5_avg": 40, "fact": fact(10.0, json!({"sellable": 0}))})),
            row(json!({"avg": 0, "low5_avg": 0, "fact": fact(20.0, json!({}))})),
            row(json!({"avg": 10, "low5_avg": 10, "fact": fact(30.0, json!({}))})),
        ];
        assert_eq!(sorted(&priced, "raw_value", false, &[]), [0, 2, 1]);
        assert_eq!(sorted(&priced, "raw_value", true, &[]), [2, 0, 1]);
        let priced = [
            row(json!({"low_sell": 40, "fact": fact(10.0, json!({"sellable": 0}))})),
            row(json!({"avg": 0, "low_sell": 0, "fact": fact(20.0, json!({}))})),
            row(json!({"low_sell": 10, "fact": fact(30.0, json!({}))})),
        ];
        assert_eq!(sorted(&priced, "potential_plat", false, &[]), [0, 2, 1]);
        assert_eq!(sorted(&priced, "potential_plat", true, &[]), [2, 0, 1]);
        let unknown: Vec<bool> = sell_results(&set(&rows), &filters(json!({})), BEST_FIRST, &[])
            .iter()
            .map(|r| r.quantity_unknown)
            .collect();
        assert_eq!(unknown, [false, false, true]);
    }

    #[test]
    fn advice_sorts_by_the_answer_the_cell_shows() {
        let reprint: Value = serde_json::from_str(REPRINT).unwrap();
        let rows = [
            row(json!({"advice": "neutral", "fact": timed(90.0, "neutral")})),
            row(json!({"advice": null, "fact": timed(80.0, "drop")})),
            row(json!({"advice": null, "fact": timed(70.0, "hold")})),
            row(json!({"advice": "hold", "fact": timed(60.0, "neutral")})),
            row(json!({"advice": null, "fact": timed(50.0, "peak")})),
            row(json!({"advice": "sell_now", "fact": timed(40.0, "hold")})),
            row(json!({"advice": "neutral", "cause": reprint, "fact": timed(75.0, "hold")})),
            row(json!({"advice": "neutral", "fact": timed(20.0, "peak")})),
        ];
        // Calendar sell now, price sell now, calendar wait, price wait, the
        // reprint note, the falling note, then the empty cell.
        assert_eq!(sorted(&rows, "advice", true, &[]), [5, 4, 7, 3, 2, 6, 1, 0]);
    }

    #[test]
    fn the_calendar_answers_first_and_the_price_for_the_rest() {
        let reprint: Value = serde_json::from_str(REPRINT).unwrap();
        let cause: Cause = serde_json::from_value(reprint).unwrap();
        let answer = |advice: Option<Advice>, cause: Option<&Cause>, timing: Timing| {
            row_advice(advice.as_ref(), cause, &timing).map(|a| (a.act, a.basis, a.overruled))
        };
        let (sell, wait) = (Some(Act::SellNow), Some(Act::Wait));
        use Basis::{Calendar, Price};
        // The calendar decides, whatever the price says, and says so when the
        // price alone would have said sell now.
        assert_eq!(
            answer(Some(Advice::SellNow), None, Timing::Hold),
            Some((sell, Calendar, false))
        );
        assert_eq!(
            answer(Some(Advice::Hold), None, Timing::Peak),
            Some((wait, Calendar, true))
        );
        assert_eq!(
            answer(Some(Advice::Hold), None, Timing::Hold),
            Some((wait, Calendar, false))
        );
        // A reprint holding its price is a note, never a dip's wait.
        assert_eq!(
            answer(Some(Advice::Neutral), Some(&cause), Timing::Hold),
            Some((None, Calendar, false))
        );
        assert_eq!(
            answer(Some(Advice::Neutral), Some(&cause), Timing::Peak),
            Some((sell, Calendar, false))
        );
        // A calendar neutral with nothing behind it, and no calendar at all, go
        // by price; a drop is a note, a quiet price says nothing.
        assert_eq!(
            answer(Some(Advice::Neutral), Some(&Cause::Settled), Timing::Hold),
            Some((wait, Price, false))
        );
        assert_eq!(answer(None, None, Timing::Peak), Some((sell, Price, false)));
        assert_eq!(answer(None, None, Timing::Drop), Some((None, Price, false)));
        assert_eq!(answer(None, None, Timing::Neutral), None);
    }

    fn indices(rows: &[Value], f: &SellFilters) -> Vec<usize> {
        results(rows, f).iter().map(|r| r.index).collect()
    }

    #[test]
    fn each_clause_excludes_what_it_names() {
        let none: Vec<usize> = vec![];
        let one = |r: Value, f: Value| indices(&[row(r)], &filters(f));
        // The floor is on what a copy would sell for, not on past sales.
        assert_eq!(one(json!({"low_sell": 3}), json!({"min_price": 5})), none);
        assert_eq!(one(json!({"avg": 3}), json!({"min_price": 5})), [0]);
        assert_eq!(one(json!({"count": 1}), json!({"min_owned": 2})), none);
        assert_eq!(one(json!({"kept_lvl": 5}), json!({"hide_at_lvl": 5})), none);
        // Off hides nothing: a Primed mod kept at its top rank still shows.
        assert_eq!(one(json!({"kept_lvl": 10}), json!({})), [0]);
        assert_eq!(
            one(json!({"kept_lvl": 5}), json!({"hide_at_lvl": "Infinity"})),
            [0]
        );
        // A record restored without its kept level fails, as `undefined < n` does.
        assert_eq!(one(json!({"kept_lvl": "NaN"}), json!({})), none);
        assert_eq!(
            one(json!({"tags": ["mod"]}), json!({"active_tags": ["prime"]})),
            none
        );
        assert_eq!(
            one(
                json!({"tags": ["prime"]}),
                json!({"active_tags": ["prime"]})
            ),
            [0]
        );
        assert_eq!(one(json!({"avg": "NaN"}), json!({})), [0]);
        assert_eq!(
            one(json!({"type": "Arcanes"}), json!({"type_filter": "Mods"})),
            none
        );
        assert_eq!(one(json!({"vol": 9}), json!({"min_vol": 10})), none);
        assert_eq!(one(json!({"vol": "NaN"}), json!({"min_vol": 0})), [0]);
        assert_eq!(
            one(json!({"median_90d": 4}), json!({"min_median": 5})),
            none
        );
    }

    #[test]
    fn vault_ducat_and_advice_presets_keep_their_rows() {
        let rows = [
            row(json!({"vault": "vaulted"})),
            row(json!({"vault": "available"})),
            row(json!({"vault": "vaulting-soon"})),
        ];
        assert_eq!(
            indices(&rows, &filters(json!({"vault_only": true}))),
            [0, 2]
        );
        let rows = [
            row(json!({"ducats": 45})),
            row(json!({"ducats": null})),
            row(json!({"ducats": 45, "subtype": "radiant"})),
            row(json!({"ducats": 45, "subtype": ""})),
        ];
        assert_eq!(
            indices(&rows, &filters(json!({"ducats_only": true}))),
            [0, 3]
        );
        // The calendar's rows whose cell says something, whoever answered.
        let rows = [
            row(json!({"advice": "hold"})),
            row(json!({})),
            row(json!({"advice": "neutral"})),
            row(json!({"advice": "neutral", "fact": timed(10.0, "peak")})),
            row(json!({"fact": timed(10.0, "peak")})),
        ];
        assert_eq!(
            indices(&rows, &filters(json!({"advice_only": true}))),
            [0, 3]
        );
    }

    #[test]
    fn the_ducats_preset_shows_only_copies_free_to_scrap() {
        let ducats = filters(json!({"ducats_only": true}));
        let kept = row(json!({"ducats": 45, "allocation": 0}));
        let rows = [
            kept.clone(),
            row(json!({"ducats": 45, "allocation": 2})),
            // Copies nobody could place are unknown, not none.
            row(json!({"ducats": 45, "allocation": 0, "quantity_unknown": true})),
        ];
        assert_eq!(indices(&rows, &ducats), [1, 2]);
        // Every other view still shows a row with nothing free.
        assert_eq!(indices(&rows, &filters(json!({}))), [0, 1, 2]);
        // Prime parts that are all held back are not "none owned", however
        // much of the inventory earns no ducats at all.
        let mut held = vec![row(json!({})); 5];
        held.push(kept);
        let reason = empty_reason(&set(&held), &ducats);
        assert_eq!(
            (reason.kind, reason.excluded),
            (EmptyKind::Reserved, Some(1))
        );
        assert_eq!(
            empty_reason(&set(&[row(json!({}))]), &ducats).kind,
            EmptyKind::Ducats
        );
    }

    #[test]
    fn only_rows_the_native_scorer_answered_for_show_best_first() {
        let rows = [
            row(json!({"fact": {"sellable": 1, "sell_score": 75, "timing": "neutral"}})),
            row(json!({"fact": null})),
            row(json!({"fact": {"sellable": 1, "sell_score": 125, "timing": "neutral"}})),
            row(json!({"fact": {"sellable": 1, "sell_score": 75, "timing": "neutral"}})),
        ];
        assert_eq!(indices(&rows, &filters(json!({}))), [2, 0, 3]);
    }

    #[test]
    fn caps_the_native_quantity_at_the_allocation_and_revalues_it() {
        let fact = json!({"sellable": 4, "sell_score": 10, "timing": "neutral"});
        let capped = results(
            &[row(
                json!({"count": 5, "low5_avg": 60, "fact": fact, "allocation": 2}),
            )],
            &filters(json!({})),
        );
        assert_eq!(
            (
                capped[0].sellable,
                capped[0].potential_plat,
                capped[0].raw_value
            ),
            (2.0, 100.0, 120.0)
        );
        let unknown = results(
            &[row(json!({"fact": fact, "allocation": 0}))],
            &filters(json!({})),
        );
        assert_eq!(unknown[0].sellable, 0.0);
        let uncapped = results(&[row(json!({"fact": fact}))], &filters(json!({})));
        assert_eq!((uncapped[0].sellable, uncapped[0].raw_value), (4.0, 200.0));
    }

    /// Stack value is the clearing price of each copy, whatever the average
    /// says: a lone cheap ask, a fantasy ask on a thin book, no ask at all,
    /// and a ranked or sized row by its own tier's figures.
    #[test]
    fn stack_value_is_the_sellable_copies_at_the_clearing_price() {
        let value = |r: Value| {
            let fact = json!({"sellable": 3, "sell_score": 10, "timing": "neutral"});
            let mut r = r;
            r["fact"] = fact;
            r["count"] = json!(3);
            results(&[row(r)], &filters(json!({})))[0].potential_plat
        };
        assert_eq!(
            value(json!({"avg": 20, "low_sell": 32, "median_now": 30})),
            96.0
        );
        assert_eq!(
            value(json!({"avg": 60, "low_sell": 1, "median_now": 38})),
            114.0
        );
        assert_eq!(
            value(json!({"avg": 10, "low_sell": 100, "median_now": 10, "vol": 2})),
            45.0
        );
        assert_eq!(
            value(json!({"avg": 12, "low_sell": 0, "median_now": 0, "median_90d": 12, "vol": 0})),
            36.0
        );
        assert_eq!(
            value(json!({"avg": 15, "low_sell": 200, "thin_median": 15, "vol": 2})),
            67.5
        );
        // Counterweight: 21 asks up to 1,000p and no sale in 48 hours.
        assert_eq!(
            value(
                json!({"avg": 22.5, "low_sell": 1000, "median_now": 1000, "median_90d": 22.5, "vol": 0})
            ),
            101.25
        );
        assert_eq!(value(json!({"avg": 0, "low_sell": 0})), 0.0);
    }

    /// Lith A6: 30 sales near 3p under one 50p ask. The 5p floor reads the
    /// price, so a price that followed the ask let the row through.
    #[test]
    fn a_lone_high_ask_does_not_lift_a_cheap_item_over_the_price_floor() {
        let relic = |low_sell: f64| {
            row(json!({
                "avg": 3, "low_sell": low_sell, "median_now": 3, "median_90d": 3, "vol": 30,
            }))
        };
        let floor = filters(json!({"min_price": DEFAULT_MIN_PRICE}));
        let none: Vec<usize> = vec![];
        assert_eq!(indices(&[relic(50.0)], &floor), none);
        assert_eq!(indices(&[relic(3.0)], &floor), none);
    }

    #[test]
    fn spares_keep_mods_and_arcanes_with_a_spare_copy() {
        let rows = [
            row(json!({"count": 4, "kept_lvl": 5})),
            row(json!({"count": 3})),
            row(json!({"count": 1})),
            row(json!({"count": 2, "type": "Arcanes"})),
            row(json!({"count": 3, "type": "Warframes"})),
            row(json!({"count": 3, "kept_lvl": 10, "leveled": 3})),
        ];
        let spares = filters(json!({"types_any": ["Mods", "Arcanes"], "spares_only": true}));
        assert_eq!(indices(&rows, &spares), [0, 1, 3]);
        let lonely = [row(json!({"count": 1})), row(json!({"count": 1}))];
        assert_eq!(empty_reason(&set(&lonely), &spares).kind, EmptyKind::Spares);
    }

    #[test]
    fn a_price_position_the_calendar_overrules_reads_neutral() {
        let reprint: Value = serde_json::from_str(REPRINT).unwrap();
        let timing = |advice: Value, cause: Value, raw: &str| {
            results(
                &[row(
                    json!({"fact": timed(10.0, raw), "advice": advice, "cause": cause}),
                )],
                &filters(json!({})),
            )[0]
            .timing
            .clone()
        };
        let none = Value::Null;
        assert_eq!(timing(none.clone(), none.clone(), "hold"), Timing::Hold);
        assert_eq!(timing(json!("hold"), none.clone(), "hold"), Timing::Hold);
        assert_eq!(
            timing(json!("sell_now"), none.clone(), "hold"),
            Timing::Neutral
        );
        assert_eq!(
            timing(json!("neutral"), reprint.clone(), "hold"),
            Timing::Neutral
        );
        assert_eq!(timing(json!("neutral"), none.clone(), "hold"), Timing::Hold);
        // "near high" promises sell now, so a calendar wait drops it.
        assert_eq!(
            timing(json!("sell_now"), none.clone(), "peak"),
            Timing::Peak
        );
        assert_eq!(timing(json!("hold"), none.clone(), "peak"), Timing::Neutral);
        assert_eq!(timing(json!("neutral"), reprint, "peak"), Timing::Peak);
        assert_eq!(timing(none.clone(), none, "drop"), Timing::Drop);
    }

    // A set's answer outside the Sell table must be its Sell row's: the same
    // verdict and the price position its row is scored with. Each case runs
    // the set through score_inventory and sell_results as Sell does.
    #[test]
    fn a_set_answers_as_its_sell_row_does() {
        // A 90-day channel of 100-200p; the median places the set in it.
        let entry = |median: f64| -> ScoringMarketEntry {
            serde_json::from_value(json!({
                "vol": 20, "low_sell": median, "avg": median, "median_now": median,
                "median_90d": 150, "donch_top_90d": 200, "donch_bot_90d": 100, "top_buy": median,
            }))
            .unwrap()
        };
        let verdict = |advice: &str, cause: Value| -> Verdict {
            serde_json::from_value(json!({ "advice": advice, "cause": cause, "reasons": [] }))
                .unwrap()
        };
        let sell_row = |m: &ScoringMarketEntry, verdict: Option<&Verdict>| {
            let owned: crate::inventory::OwnedItem = serde_json::from_value(json!({
                "count": 1, "name": "Akbolto Prime Set", "type": "Set", "slug": "akbolto_prime_set",
                "subtype": null, "kept_lvl": null, "leveled": 0,
            }))
            .unwrap();
            let facts = scoring::score_inventory(scoring::ScoreInventoryRequest {
                owned: vec![("akbolto_prime_set|".into(), owned)],
                market: scoring::ScoringMarket {
                    items: [("akbolto_prime_set".to_owned(), m.clone())].into(),
                    ..Default::default()
                },
                reserve_copies: 0.0,
                spares_only: false,
                availability: None,
            })
            .unwrap();
            let timing = serde_json::to_value(&facts[0].timing).unwrap();
            let advice = verdict.map_or(Value::Null, |v| serde_json::to_value(&v.advice).unwrap());
            let cause = verdict.map_or(Value::Null, |v| serde_json::to_value(&v.cause).unwrap());
            results(
                &[row(json!({ "fact": { "sellable": 1, "sell_score": 10, "timing": timing }, "advice": advice, "cause": cause }))],
                &filters(json!({})),
            )[0]
            .advice
        };
        let (dip, peak, middle) = (entry(110.0), entry(195.0), entry(150.0));
        let at = |act, basis, overruled| {
            Some(RowAdvice {
                act,
                basis,
                overruled,
            })
        };
        let reprint = verdict("neutral", serde_json::from_str(REPRINT).unwrap());
        let vaulted = verdict("hold", json!({ "kind": "post_vault", "days": 21 }));
        let released = verdict("sell_now", json!({ "kind": "released", "days": 9 }));
        let cases: [(&ScoringMarketEntry, Option<&Verdict>, Option<RowAdvice>); 8] = [
            // With nothing on the calendar the price position decides.
            (&dip, None, at(Some(Act::Wait), Basis::Price, false)),
            (&peak, None, at(Some(Act::SellNow), Basis::Price, false)),
            (&middle, None, None),
            // The calendar overrules the price, and says so at a peak.
            (
                &peak,
                Some(&vaulted),
                at(Some(Act::Wait), Basis::Calendar, true),
            ),
            (
                &dip,
                Some(&released),
                at(Some(Act::SellNow), Basis::Calendar, false),
            ),
            // A reprint the advisor calls neutral stays the calendar's: a note
            // on a dip, sell now at a high.
            (&dip, Some(&reprint), at(None, Basis::Calendar, false)),
            (
                &peak,
                Some(&reprint),
                at(Some(Act::SellNow), Basis::Calendar, false),
            ),
            (
                &middle,
                Some(&vaulted),
                at(Some(Act::Wait), Basis::Calendar, false),
            ),
        ];
        for (m, v, want) in cases {
            assert_eq!(set_advice(v, Some(m)), want, "{v:?} at {:?}", m.median_now);
            assert_eq!(
                sell_row(m, v),
                want,
                "Sell row: {v:?} at {:?}",
                m.median_now
            );
        }
        // Without a market entry only the calendar speaks.
        assert_eq!(
            set_advice(Some(&vaulted), None),
            at(Some(Act::Wait), Basis::Calendar, false)
        );
        assert_eq!(set_advice(None, None), None);
    }

    #[test]
    fn tag_counts_fold_breeds_and_skip_only_their_own_clause() {
        let rows = [
            row(json!({"tags": ["mod", "huras_kubrow"]})),
            row(json!({"tags": ["mod", "kubrow", "sunika_kubrow"]})),
            row(json!({"tags": ["kubrow_claws"]})),
            row(json!({"tags": ["prime"], "low_sell": 1})),
        ];
        let f = filters(json!({"active_tags": ["kubrow"], "min_price": 5}));
        let counts: Vec<_> = available_tags(&set(&rows), &f)
            .into_iter()
            .map(|t| (t.tag, t.count, t.group))
            .collect();
        assert_eq!(
            counts,
            [
                ("mod".into(), 2, TagGroup::Type),
                ("kubrow".into(), 2, TagGroup::Companion),
                ("kubrow_claws".into(), 1, TagGroup::Slot),
            ]
        );
        assert_eq!(indices(&rows, &f), [0, 1]);
    }

    #[test]
    fn the_empty_reason_names_the_clause_excluding_the_most() {
        assert_eq!(
            empty_reason(&set(&[]), &filters(json!({}))),
            EmptyReason {
                kind: EmptyKind::NoMarket,
                excluded: None,
                candidates: 0
            }
        );
        let rows = [row(json!({"low_sell": 5})), row(json!({"low_sell": 5}))];
        assert_eq!(
            empty_reason(&set(&rows), &filters(json!({"min_price": 999}))),
            EmptyReason {
                kind: EmptyKind::Price,
                excluded: Some(2),
                candidates: 2
            }
        );
        assert_eq!(
            empty_reason(&set(&rows), &filters(json!({"advice_only": true}))).kind,
            EmptyKind::Advice
        );
        // Nothing excluded at all still names the first clause.
        assert_eq!(
            empty_reason(&set(&rows), &filters(json!({}))),
            EmptyReason {
                kind: EmptyKind::Price,
                excluded: Some(0),
                candidates: 2
            }
        );
        // A tie goes to the earlier clause.
        let tie = [row(json!({"low_sell": 1, "count": 0}))];
        assert_eq!(
            empty_reason(&set(&tie), &filters(json!({"min_price": 5}))).kind,
            EmptyKind::Price
        );
    }
}
