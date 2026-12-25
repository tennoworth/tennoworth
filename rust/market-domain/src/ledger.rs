//! Ledger arithmetic over EE.log-confirmed trades. The trades arrive as the
//! desktop's own trade store wrote them, so every number is a plain JSON
//! number. Week boundaries come from the page: they are local calendar
//! weeks, and only the page knows the user's time zone.

use crate::js;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum TradeKind {
    Sale,
    Purchase,
    Trade,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum ItemDirection {
    Given,
    Received,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct LedgerItem {
    pub name: String,
    pub qty: f64,
    pub direction: ItemDirection,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct LedgerTrade {
    pub kind: TradeKind,
    pub plat: f64,
    pub items: Vec<LedgerItem>,
    /// The user's correction of how this trade is read, if any.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub reading: Option<TradeReading>,
}

/// How the user corrected the reading of one trade. What the game confirmed
/// (plat, items, partner, time) is never part of it: only how the ledger
/// groups the items, shares the plat between them, and whether it counts.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, TS)]
pub struct TradeReading {
    /// Show complete sets as the parts the log named.
    #[serde(default)]
    pub as_parts: bool,
    /// Plat per item given in a sale, by the item's name as the ledger shows
    /// it, in place of the split by quantity. Adds up to the trade's plat.
    #[serde(default)]
    #[ts(optional = nullable)]
    pub shares: Option<BTreeMap<String, f64>>,
    /// Left out of the totals, the weekly chart and top sellers.
    #[serde(default)]
    pub hidden: bool,
}

impl TradeReading {
    /// A reading that changes nothing is no reading: store none.
    pub fn is_unchanged(&self) -> bool {
        !self.as_parts && self.shares.is_none() && !self.hidden
    }

    /// Whole, non-negative shares that add up to the trade's plat. Which
    /// names they cover is checked where the items are read, because that
    /// depends on the sets the snapshot knows.
    pub fn check(&self, plat: f64) -> Result<(), String> {
        let Some(shares) = &self.shares else {
            return Ok(());
        };
        if shares.is_empty() || shares.keys().any(|name| name.trim().is_empty()) {
            return Err("Each share needs the item it belongs to.".into());
        }
        if shares
            .values()
            .any(|plat| !plat.is_finite() || *plat < 0.0 || plat.fract() != 0.0)
        {
            return Err("Each share is a whole number of platinum, zero or more.".into());
        }
        let total: f64 = shares.values().sum();
        if total != plat {
            return Err(format!(
                "The shares add up to {total}p; the trade was {plat}p."
            ));
        }
        Ok(())
    }
}

impl LedgerTrade {
    fn hidden(&self) -> bool {
        self.reading.as_ref().is_some_and(|r| r.hidden)
    }

    fn lines(&self, sets: &[LedgerSet]) -> Vec<LedgerLine> {
        let as_parts = self.reading.as_ref().is_some_and(|r| r.as_parts);
        trade_lines(&self.items, if as_parts { &[] } else { sets })
    }

    /// The user's shares, when they still name exactly the items given.
    fn shares(&self, given: &[LedgerLine]) -> Option<&BTreeMap<String, f64>> {
        let reading = self.reading.as_ref()?;
        let shares = reading.shares.as_ref()?;
        reading.check(self.plat).ok()?;
        let names: HashSet<&str> = given.iter().map(|l| l.name_and_qty().0).collect();
        let keys: HashSet<&str> = shares.keys().map(String::as_str).collect();
        (names == keys).then_some(shares)
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct LedgerTotals {
    pub sales: usize,
    pub purchases: usize,
    /// Plat received on sales.
    pub plat_in: f64,
    /// Plat spent on purchases.
    pub plat_out: f64,
    pub net: f64,
}

pub fn totals<'a>(trades: impl IntoIterator<Item = &'a LedgerTrade>) -> LedgerTotals {
    let mut t = LedgerTotals::default();
    for trade in trades.into_iter().filter(|t| !t.hidden()) {
        match trade.kind {
            TradeKind::Sale => {
                t.sales += 1;
                t.plat_in += trade.plat;
            }
            TradeKind::Purchase => {
                t.purchases += 1;
                t.plat_out += trade.plat;
            }
            TradeKind::Trade => {}
        }
    }
    t.net = t.plat_in - t.plat_out;
    t
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct LedgerSinceRequest {
    /// Each trade's time, Unix seconds.
    pub at: Vec<f64>,
    pub days: f64,
    pub now_secs: f64,
}

/// The trades at or after `now_secs - days * 86400`, by index.
pub fn since(request: &LedgerSinceRequest) -> Vec<usize> {
    let cutoff = request.now_secs - request.days * 86_400.0;
    request
        .at
        .iter()
        .enumerate()
        .filter(|(_, at)| **at >= cutoff)
        .map(|(i, _)| i)
        .collect()
}

/// A prime set as the ledger matches it. The game has no set item: a set is
/// traded as its parts in one window, so EE.log names the parts, and a side
/// that holds every part of a set is read as that set.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct LedgerSet {
    pub slug: String,
    /// "Loki Prime Set".
    pub name: String,
    pub parts: Vec<LedgerSetPart>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct LedgerSetPart {
    /// Every catalog name of the part, lowercase: the log prints WFM's
    /// display names, so a case-insensitive exact match is the join.
    pub names: Vec<String>,
    /// "Neuroptics": what the set calls the part.
    pub component: String,
    /// Copies one set takes.
    pub quantity: f64,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct SetRecipePart {
    pub slug: String,
    pub component_name: String,
    #[serde(default)]
    #[ts(optional)]
    pub quantity: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct SetRecipe {
    pub name: String,
    pub parts: Vec<SetRecipePart>,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct LedgerSetsRequest {
    /// The snapshot's `catalog`: lowercase display name to slug.
    #[serde(default)]
    pub catalog: HashMap<String, String>,
    /// The snapshot's `set_to_parts`.
    #[serde(default)]
    pub set_to_parts: BTreeMap<String, SetRecipe>,
}

/// The sets a trade can be read as, from the market snapshot. A set with a
/// part the catalog cannot name is left out: its trades stay as parts rather
/// than being matched by guesswork.
pub fn ledger_sets(request: &LedgerSetsRequest) -> Vec<LedgerSet> {
    let mut names: HashMap<&str, Vec<String>> = HashMap::new();
    for (name, slug) in &request.catalog {
        names
            .entry(slug)
            .or_default()
            .push(name.trim().to_lowercase());
    }
    for list in names.values_mut() {
        list.sort();
    }
    request
        .set_to_parts
        .iter()
        .filter_map(|(slug, set)| {
            let parts = set
                .parts
                .iter()
                .map(|part| {
                    Some(LedgerSetPart {
                        names: names.get(part.slug.as_str())?.clone(),
                        component: part.component_name.clone(),
                        quantity: part.quantity.unwrap_or(1.0).floor().max(1.0),
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            if parts.is_empty() {
                return None;
            }
            let name = set.name.trim();
            let name = if name.to_lowercase().ends_with(" set") {
                name.to_string()
            } else {
                format!("{name} Set")
            };
            Some(LedgerSet {
                slug: slug.clone(),
                name,
                parts,
            })
        })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct SetLinePart {
    pub component: String,
    pub qty: f64,
}

/// A trade's items as the ledger shows them: complete sets folded into one
/// line each, every other item as the log wrote it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum LedgerLine {
    Item {
        name: String,
        qty: f64,
        direction: ItemDirection,
    },
    Set {
        slug: String,
        name: String,
        /// Complete copies of the set.
        qty: f64,
        direction: ItemDirection,
        parts: Vec<SetLinePart>,
    },
}

impl LedgerLine {
    fn direction(&self) -> ItemDirection {
        match self {
            Self::Item { direction, .. } | Self::Set { direction, .. } => *direction,
        }
    }

    fn name_and_qty(&self) -> (&str, f64) {
        match self {
            Self::Item { name, qty, .. } | Self::Set { name, qty, .. } => (name, *qty),
        }
    }
}

struct Slot {
    key: String,
    direction: ItemDirection,
    left: f64,
}

/// Folds every complete set on each side of one trade into a set line, in
/// the place of its first part. Parts beyond the complete copies stay as
/// items. No part belongs to two sets in the snapshot, so the order sets are
/// tried in cannot change the result.
pub fn trade_lines(items: &[LedgerItem], sets: &[LedgerSet]) -> Vec<LedgerLine> {
    let mut slots: Vec<Slot> = items
        .iter()
        .map(|item| Slot {
            key: item.name.trim().to_lowercase(),
            direction: item.direction,
            left: item.qty,
        })
        .collect();
    let present: HashSet<&str> = slots.iter().map(|slot| slot.key.as_str()).collect();
    let candidates: Vec<&LedgerSet> = sets
        .iter()
        .filter(|set| {
            set.parts.iter().all(|part| {
                part.names
                    .iter()
                    .any(|name| present.contains(name.as_str()))
            })
        })
        .collect();
    let mut placed: Vec<(usize, LedgerLine)> = Vec::new();
    for set in candidates {
        for direction in [ItemDirection::Given, ItemDirection::Received] {
            let holds = |slot: &Slot, part: &LedgerSetPart| {
                slot.direction == direction && part.names.contains(&slot.key)
            };
            let copies = set
                .parts
                .iter()
                .map(|part| {
                    let have: f64 = slots
                        .iter()
                        .filter(|slot| holds(slot, part))
                        .map(|slot| slot.left.max(0.0))
                        .sum();
                    (have / part.quantity).floor()
                })
                .fold(f64::INFINITY, f64::min);
            if !(copies >= 1.0 && copies.is_finite()) {
                continue;
            }
            let mut anchor = usize::MAX;
            for part in &set.parts {
                let mut need = copies * part.quantity;
                for (index, slot) in slots.iter_mut().enumerate() {
                    if need <= 0.0 {
                        break;
                    }
                    if !holds(slot, part) || slot.left <= 0.0 {
                        continue;
                    }
                    let take = slot.left.min(need);
                    slot.left -= take;
                    need -= take;
                    anchor = anchor.min(index);
                }
            }
            placed.push((
                anchor,
                LedgerLine::Set {
                    slug: set.slug.clone(),
                    name: set.name.clone(),
                    qty: copies,
                    direction,
                    parts: set
                        .parts
                        .iter()
                        .map(|part| SetLinePart {
                            component: part.component.clone(),
                            qty: copies * part.quantity,
                        })
                        .collect(),
                },
            ));
        }
    }
    for (index, (item, slot)) in items.iter().zip(&slots).enumerate() {
        // A line the log gave no quantity is never taken into a set, so it
        // stays as written.
        if slot.left > 0.0 || item.qty <= 0.0 {
            placed.push((
                index,
                LedgerLine::Item {
                    name: item.name.clone(),
                    qty: slot.left,
                    direction: item.direction,
                },
            ));
        }
    }
    placed.sort_by_key(|(index, _)| *index);
    placed.into_iter().map(|(_, line)| line).collect()
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct LedgerLinesRequest {
    pub trades: Vec<LedgerTrade>,
    #[serde(default)]
    pub sets: Vec<LedgerSet>,
}

/// [`trade_lines`] for each trade, in order.
pub fn ledger_lines(request: &LedgerLinesRequest) -> Vec<Vec<LedgerLine>> {
    request
        .trades
        .iter()
        .map(|trade| trade.lines(&request.sets))
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct ItemShare {
    pub name: String,
    pub plat: f64,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct LedgerSharesRequest {
    pub trade: LedgerTrade,
    #[serde(default)]
    pub sets: Vec<LedgerSet>,
}

/// The plat each item given in a sale is credited with, in whole plat: the
/// user's shares when they still fit, else the split by quantity, rounded so
/// the shares add up to the trade (largest remainder first). What the edit
/// form starts from.
pub fn ledger_shares(request: &LedgerSharesRequest) -> Vec<ItemShare> {
    let trade = &request.trade;
    let given: Vec<LedgerLine> = trade
        .lines(&request.sets)
        .into_iter()
        .filter(|l| l.direction() == ItemDirection::Given)
        .collect();
    let mut units: Vec<(String, f64)> = Vec::new();
    for line in &given {
        let (name, qty) = line.name_and_qty();
        match units.iter_mut().find(|(n, _)| n == name) {
            Some((_, u)) => *u += js::max(1.0, qty),
            None => units.push((name.to_string(), js::max(1.0, qty))),
        }
    }
    if let Some(shares) = trade.shares(&given) {
        return units
            .into_iter()
            .map(|(name, _)| ItemShare {
                plat: shares.get(&name).copied().unwrap_or(0.0),
                name,
            })
            .collect();
    }
    let total: f64 = units.iter().map(|(_, u)| u).sum();
    if total <= 0.0 {
        return vec![];
    }
    let plat = trade.plat.max(0.0).floor();
    let exact: Vec<f64> = units.iter().map(|(_, u)| plat * u / total).collect();
    let mut shares: Vec<f64> = exact.iter().map(|x| x.floor()).collect();
    let mut left = plat - shares.iter().sum::<f64>();
    let mut order: Vec<usize> = (0..exact.len()).collect();
    order.sort_by(|a, b| {
        let fa = exact.get(*a).map_or(0.0, |x| x.fract());
        let fb = exact.get(*b).map_or(0.0, |x| x.fract());
        fb.total_cmp(&fa).then(a.cmp(b))
    });
    for i in order {
        if left < 1.0 {
            break;
        }
        if let Some(share) = shares.get_mut(i) {
            *share += 1.0;
            left -= 1.0;
        }
    }
    units
        .into_iter()
        .zip(shares)
        .map(|((name, _), plat)| ItemShare { name, plat })
        .collect()
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct SoldItemTotal {
    pub name: String,
    pub qty: f64,
    /// Plat attributed to this item: whole-trade plat when it was the only
    /// item given, else split evenly by quantity across the given items (a
    /// complete set counting as one) - an honest approximation, labelled as
    /// such in the UI.
    pub plat: f64,
    pub trades: usize,
}

/// Realised plat per item across sales, rounded, in first-sold order. A set
/// sold as its parts counts as one item, so a set sale is not spread across
/// its parts. The page ranks them, because ties fall to a locale's name order.
pub fn sold_by_item(request: &LedgerLinesRequest) -> Vec<SoldItemTotal> {
    let mut out: Vec<SoldItemTotal> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for trade in request
        .trades
        .iter()
        .filter(|t| t.kind == TradeKind::Sale && !t.hidden())
    {
        let given: Vec<LedgerLine> = trade
            .lines(&request.sets)
            .into_iter()
            .filter(|line| line.direction() == ItemDirection::Given)
            .collect();
        let units = given
            .iter()
            .fold(0.0, |n, line| n + js::max(1.0, line.name_and_qty().1));
        let shares = trade.shares(&given);
        let mut credited: HashSet<&str> = HashSet::new();
        for line in &given {
            let (name, qty) = line.name_and_qty();
            let share = match shares {
                // A name the log wrote on two lines has one share; credit it once.
                Some(shares) => {
                    if credited.insert(name) {
                        shares.get(name).copied().unwrap_or(0.0)
                    } else {
                        0.0
                    }
                }
                None if units > 0.0 => trade.plat * js::max(1.0, qty) / units,
                None => 0.0,
            };
            let at = *index.entry(name.to_string()).or_insert_with(|| {
                out.push(SoldItemTotal {
                    name: name.to_string(),
                    qty: 0.0,
                    plat: 0.0,
                    trades: 0,
                });
                out.len() - 1
            });
            if let Some(row) = out.get_mut(at) {
                row.qty += qty;
                row.plat += share;
                row.trades += 1;
            }
        }
    }
    for row in &mut out {
        row.plat = js::round(row.plat);
    }
    out
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct TopSellersRequest {
    /// The ranked sellers' plat, best first.
    pub plats: Vec<f64>,
    pub count: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct OtherSellers {
    pub items: usize,
    pub plat: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct TopSellers {
    /// How many of the ranked sellers to show.
    pub top: usize,
    pub other: Option<OtherSellers>,
}

/// The first `count` sellers, and what the rest add up to as one "Other" row,
/// so a long tail neither crowds the ranking nor drops out of the total.
pub fn top_sellers(request: &TopSellersRequest) -> TopSellers {
    let top = js::slice_index(request.count, request.plats.len());
    let rest = request.plats.get(top..).unwrap_or_default();
    TopSellers {
        top,
        other: (!rest.is_empty()).then(|| OtherSellers {
            items: rest.len(),
            plat: rest.iter().fold(0.0, |n, p| n + p),
        }),
    }
}

/// A trade with its time, for the weekly chart.
#[derive(Debug, Clone, Deserialize)]
pub struct DatedTrade {
    pub kind: TradeKind,
    pub plat: f64,
    /// Unix seconds.
    pub at: f64,
    #[serde(default)]
    pub reading: Option<TradeReading>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct WeeklySalesRequest {
    pub trades: Vec<DatedTrade>,
    /// The weeks' local boundaries in epoch ms, ascending: each week's start,
    /// then the end of the current one. Only the page knows the time zone,
    /// so it steps them by calendar date.
    pub bounds: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct WeekTotal {
    /// Local midnight on the Monday that starts the week, in ms.
    pub start: f64,
    pub plat: f64,
    pub sales: usize,
    /// The current week, still running: a short bar is not a drop.
    pub partial: bool,
}

/// Plat realised from sales in each week of `bounds`, oldest first, ending
/// with the current week. Weeks that end before the first recorded trade are
/// left out: the ledger was not running then, so they are unknown, not weeks
/// with no sales. A hidden trade does not count.
pub fn weekly_sales(request: &WeeklySalesRequest) -> Vec<WeekTotal> {
    let first = request
        .trades
        .iter()
        .map(|t| t.at * 1000.0)
        .fold(f64::NAN, f64::min);
    let last = request.bounds.len().saturating_sub(2);
    request
        .bounds
        .windows(2)
        .enumerate()
        .filter_map(|(at, week)| {
            let (&start, &end) = (week.first()?, week.get(1)?);
            let started = if first.is_nan() {
                at == last
            } else {
                first < end
            };
            started.then(|| {
                let sales = request.trades.iter().filter(|t| {
                    let ms = t.at * 1000.0;
                    t.kind == TradeKind::Sale
                        && !t.reading.as_ref().is_some_and(|r| r.hidden)
                        && start <= ms
                        && ms < end
                });
                let (plat, count) = sales.fold((0.0, 0), |(plat, n), t| (plat + t.plat, n + 1));
                WeekTotal {
                    start,
                    plat,
                    sales: count,
                    partial: at == last,
                }
            })
        })
        .collect()
}

/// A trade as the store keeps it.
#[derive(Debug, Clone, Deserialize)]
pub struct RecordedTrade {
    /// Unix seconds.
    pub at: f64,
    #[serde(flatten)]
    pub trade: LedgerTrade,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LedgerSummaryRequest {
    /// Every stored trade: a figure over part of the record is not a lifetime
    /// figure.
    pub trades: Vec<RecordedTrade>,
    #[serde(default)]
    pub sets: Vec<LedgerSet>,
    /// As [`WeeklySalesRequest::bounds`].
    pub bounds: Vec<f64>,
    pub now_secs: f64,
}

/// The Ledger's figures over the whole record.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct LedgerSummary {
    pub all_time: LedgerTotals,
    pub last_7_days: LedgerTotals,
    pub weeks: Vec<WeekTotal>,
    /// Unranked, as [`sold_by_item`] leaves them.
    pub sold: Vec<SoldItemTotal>,
}

pub fn summary(request: LedgerSummaryRequest) -> LedgerSummary {
    let (at, trades): (Vec<f64>, Vec<LedgerTrade>) =
        request.trades.into_iter().map(|t| (t.at, t.trade)).unzip();
    let dated = at
        .iter()
        .zip(&trades)
        .map(|(at, trade)| DatedTrade {
            kind: trade.kind,
            plat: trade.plat,
            at: *at,
            reading: trade.reading.clone(),
        })
        .collect();
    let recent = since(&LedgerSinceRequest {
        at,
        days: 7.0,
        now_secs: request.now_secs,
    });
    LedgerSummary {
        all_time: totals(&trades),
        last_7_days: totals(recent.into_iter().filter_map(|i| trades.get(i))),
        weeks: weekly_sales(&WeeklySalesRequest {
            trades: dated,
            bounds: request.bounds,
        }),
        sold: sold_by_item(&LedgerLinesRequest {
            trades,
            sets: request.sets,
        }),
    }
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct WeekPlat {
    pub plat: f64,
    /// The current week, still running.
    pub partial: bool,
}

/// Median plat of the finished weeks; `None` when there are none.
pub fn median_week(weeks: &[WeekPlat]) -> Option<f64> {
    let mut done: Vec<f64> = weeks
        .iter()
        .filter(|w| !w.partial)
        .map(|w| w.plat)
        .collect();
    done.sort_by(f64::total_cmp);
    let mid = done.len() / 2;
    if done.len() % 2 == 1 {
        done.get(mid).copied()
    } else {
        Some((done.get(mid.checked_sub(1)?)? + done.get(mid)?) / 2.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn trades() -> Vec<LedgerTrade> {
        serde_json::from_value(json!([
            {"kind": "sale", "plat": 40, "items": [{"name": "Primed Flow", "qty": 1, "direction": "given"}]},
            {"kind": "sale", "plat": 30, "items": [{"name": "Lith C5 Relic", "qty": 3, "direction": "given"}]},
            {"kind": "purchase", "plat": 25, "items": [{"name": "Ash Prime Blueprint", "qty": 1, "direction": "received"}]},
            {"kind": "trade", "plat": 0, "items": [{"name": "A", "qty": 1, "direction": "given"}, {"name": "B", "qty": 1, "direction": "received"}]},
            {"kind": "sale", "plat": 90, "items": [{"name": "Primed Flow", "qty": 1, "direction": "given"}, {"name": "Lith C5 Relic", "qty": 2, "direction": "given"}]},
        ]))
        .unwrap()
    }

    const DAY: f64 = 86_400_000.0;

    fn weeks(trades: Value, bounds: &[f64]) -> Vec<(f64, f64, usize, bool)> {
        weekly_sales(&WeeklySalesRequest {
            trades: serde_json::from_value(trades).unwrap(),
            bounds: bounds.to_vec(),
        })
        .into_iter()
        .map(|w| (w.start, w.plat, w.sales, w.partial))
        .collect()
    }

    #[test]
    fn weekly_sales_buckets_sales_into_the_given_weeks_ending_with_the_running_one() {
        let bounds = [0.0, 7.0 * DAY, 14.0 * DAY, 21.0 * DAY];
        let secs = |days: f64| days * DAY / 1000.0;
        let sale = |plat: f64, days: f64| json!({ "kind": "sale", "plat": plat, "at": secs(days) });
        let trades = json!([
            sale(50.0, 14.0),
            sale(20.0, 13.99),
            sale(7.0, 8.0),
            { "kind": "purchase", "plat": 99, "at": secs(15.0) },
            { "kind": "sale", "plat": 500, "at": secs(9.0), "reading": { "hidden": true } },
            sale(1000.0, 21.0),
            sale(3.0, -1.0),
        ]);
        assert_eq!(
            weeks(trades, &bounds),
            [
                (0.0, 0.0, 0, false),
                (7.0 * DAY, 27.0, 2, false),
                (14.0 * DAY, 50.0, 1, true)
            ]
        );
    }

    #[test]
    fn weekly_sales_starts_at_the_first_recorded_trade() {
        let bounds = [0.0, 7.0 * DAY, 14.0 * DAY, 21.0 * DAY];
        let purchase = json!([{ "kind": "purchase", "plat": 5, "at": 8.0 * DAY / 1000.0 }]);
        assert_eq!(
            weeks(purchase, &bounds),
            [(7.0 * DAY, 0.0, 0, false), (14.0 * DAY, 0.0, 0, true)]
        );
        assert_eq!(weeks(json!([]), &bounds), [(14.0 * DAY, 0.0, 0, true)]);
        assert_eq!(weeks(json!([]), &[0.0]), []);
    }

    fn lines(trades: Vec<LedgerTrade>, sets: Vec<LedgerSet>) -> LedgerLinesRequest {
        LedgerLinesRequest { trades, sets }
    }

    fn sets() -> Vec<LedgerSet> {
        ledger_sets(
            &serde_json::from_value(json!({
                "catalog": {
                    "loki prime blueprint": "loki_prime_blueprint",
                    "loki prime chassis blueprint": "loki_prime_chassis_blueprint",
                    "loki prime neuroptics blueprint": "loki_prime_neuroptics_blueprint",
                    "loki prime systems blueprint": "loki_prime_systems_blueprint",
                    "dual kamas prime blade": "dual_kamas_prime_blade",
                    "dual kamas prime blueprint": "dual_kamas_prime_blueprint",
                    "dual kamas prime handle": "dual_kamas_prime_handle",
                    "orphan prime blueprint": "orphan_prime_blueprint",
                },
                "set_to_parts": {
                    "loki_prime_set": {"name": "Loki Prime", "parts": [
                        {"slug": "loki_prime_blueprint", "component_name": "Blueprint", "quantity": 1},
                        {"slug": "loki_prime_chassis_blueprint", "component_name": "Chassis", "quantity": 1},
                        {"slug": "loki_prime_neuroptics_blueprint", "component_name": "Neuroptics", "quantity": 1},
                        {"slug": "loki_prime_systems_blueprint", "component_name": "Systems"},
                    ]},
                    "dual_kamas_prime_set": {"name": "Dual Kamas Prime Set", "parts": [
                        {"slug": "dual_kamas_prime_blade", "component_name": "Blade", "quantity": 2},
                        {"slug": "dual_kamas_prime_blueprint", "component_name": "Blueprint", "quantity": 1},
                        {"slug": "dual_kamas_prime_handle", "component_name": "Handle", "quantity": 2},
                    ]},
                    "orphan_prime_set": {"name": "Orphan Prime", "parts": [
                        {"slug": "orphan_prime_blueprint", "component_name": "Blueprint"},
                        {"slug": "orphan_prime_barrel", "component_name": "Barrel"},
                    ]},
                    "empty_prime_set": {"name": "Empty Prime", "parts": []},
                },
            }))
            .unwrap(),
        )
    }

    fn items(rows: &[(&str, f64, &str)]) -> Vec<LedgerItem> {
        serde_json::from_value(json!(rows
            .iter()
            .map(|(name, qty, direction)| json!({"name": name, "qty": qty, "direction": direction}))
            .collect::<Vec<_>>()))
        .unwrap()
    }

    fn loki(direction: &str) -> Vec<(&'static str, f64, &str)> {
        vec![
            ("Loki Prime Blueprint", 1.0, direction),
            ("Loki Prime Chassis Blueprint", 1.0, direction),
            ("Loki Prime Neuroptics Blueprint", 1.0, direction),
            ("Loki Prime Systems Blueprint", 1.0, direction),
        ]
    }

    fn summary(lines: &[LedgerLine]) -> Vec<(String, f64)> {
        lines
            .iter()
            .map(|line| {
                let (name, qty) = line.name_and_qty();
                (name.to_string(), qty)
            })
            .collect()
    }

    #[test]
    fn sets_come_from_the_snapshot_and_skip_what_the_catalog_cannot_name() {
        let sets = sets();
        assert_eq!(
            sets.iter().map(|s| s.name.as_str()).collect::<Vec<_>>(),
            ["Dual Kamas Prime Set", "Loki Prime Set"]
        );
        let loki = &sets[1];
        assert_eq!(loki.parts[3].names, ["loki prime systems blueprint"]);
        assert_eq!(loki.parts[3].quantity, 1.0);
        assert!(ledger_sets(&serde_json::from_value(json!({})).unwrap()).is_empty());
    }

    #[test]
    fn a_complete_set_folds_into_one_line_with_its_parts() {
        let lines = trade_lines(&items(&loki("given")), &sets());
        assert_eq!(
            lines,
            [LedgerLine::Set {
                slug: "loki_prime_set".into(),
                name: "Loki Prime Set".into(),
                qty: 1.0,
                direction: ItemDirection::Given,
                parts: ["Blueprint", "Chassis", "Neuroptics", "Systems"]
                    .map(|component| SetLinePart {
                        component: component.into(),
                        qty: 1.0
                    })
                    .to_vec(),
            }]
        );
    }

    #[test]
    fn a_missing_part_leaves_the_trade_as_written() {
        let mut rows = loki("given");
        rows.pop();
        let lines = trade_lines(&items(&rows), &sets());
        assert_eq!(summary(&lines).len(), 3);
        assert!(lines.iter().all(|l| matches!(l, LedgerLine::Item { .. })));
        assert_eq!(trade_lines(&items(&loki("given")), &[]).len(), 4);
    }

    #[test]
    fn spare_parts_and_other_items_keep_their_place() {
        let mut rows = vec![("Primed Flow", 1.0, "given")];
        rows.extend(loki("given"));
        rows[1].1 = 3.0;
        let lines = trade_lines(&items(&rows), &sets());
        assert_eq!(
            summary(&lines),
            [
                ("Primed Flow".into(), 1.0),
                ("Loki Prime Set".into(), 1.0),
                ("Loki Prime Blueprint".into(), 2.0),
            ]
        );
    }

    #[test]
    fn parts_a_set_needs_twice_must_all_be_there() {
        let kamas = |blades: f64| {
            items(&[
                ("Dual Kamas Prime Blade", blades, "given"),
                ("Dual Kamas Prime Blueprint", 1.0, "given"),
                ("Dual Kamas Prime Handle", 2.0, "given"),
            ])
        };
        assert_eq!(
            summary(&trade_lines(&kamas(2.0), &sets())),
            [("Dual Kamas Prime Set".into(), 1.0)]
        );
        assert_eq!(trade_lines(&kamas(1.0), &sets()).len(), 3);
    }

    #[test]
    fn copies_count_and_each_side_folds_on_its_own() {
        // Two sets given as repeated lines in another case; one set received.
        let mut rows: Vec<(&str, f64, &str)> = loki("given")
            .into_iter()
            .map(|(n, _, d)| (n, 2.0, d))
            .collect();
        rows[0].0 = "LOKI PRIME BLUEPRINT";
        rows.extend(loki("received"));
        let lines = trade_lines(&items(&rows), &sets());
        assert_eq!(
            lines
                .iter()
                .map(|l| (l.name_and_qty().1, l.direction()))
                .collect::<Vec<_>>(),
            [(2.0, ItemDirection::Given), (1.0, ItemDirection::Received)]
        );
        // A set split across the two sides is not a set on either.
        let mut split = loki("given");
        split[3].2 = "received";
        assert_eq!(trade_lines(&items(&split), &sets()).len(), 4);
    }

    #[test]
    fn a_line_without_a_quantity_is_never_taken_into_a_set() {
        let mut rows = loki("given");
        rows.push(("Loki Prime Blueprint", 0.0, "given"));
        assert_eq!(
            summary(&trade_lines(&items(&rows), &sets())),
            [
                ("Loki Prime Set".into(), 1.0),
                ("Loki Prime Blueprint".into(), 0.0)
            ]
        );
    }

    #[test]
    fn a_set_sale_counts_as_one_item_in_top_sellers() {
        let mut given = loki("given");
        given.push(("Primed Flow", 1.0, "given"));
        let sale = |plat: f64, rows: &[(&str, f64, &str)]| LedgerTrade {
            kind: TradeKind::Sale,
            plat,
            items: items(rows),
            reading: None,
        };
        let sold = sold_by_item(&lines(
            vec![sale(100.0, &loki("given")), sale(120.0, &given)],
            sets(),
        ));
        assert_eq!(
            sold.iter()
                .map(|r| (r.name.as_str(), r.qty, r.plat, r.trades))
                .collect::<Vec<_>>(),
            [
                ("Loki Prime Set", 2.0, 160.0, 2),
                ("Primed Flow", 1.0, 60.0, 1)
            ]
        );
        // Without the snapshot's sets the same sales stay as parts.
        assert_eq!(
            sold_by_item(&lines(vec![sale(100.0, &loki("given"))], vec![])).len(),
            4
        );
    }

    fn sale(plat: f64, rows: &[(&str, f64, &str)], reading: Option<TradeReading>) -> LedgerTrade {
        LedgerTrade {
            kind: TradeKind::Sale,
            plat,
            items: items(rows),
            reading,
        }
    }

    fn shares(pairs: &[(&str, f64)]) -> Option<BTreeMap<String, f64>> {
        Some(pairs.iter().map(|(n, p)| (n.to_string(), *p)).collect())
    }

    #[test]
    fn a_hidden_trade_counts_nowhere() {
        let hide = TradeReading {
            hidden: true,
            ..Default::default()
        };
        let trades = vec![
            sale(40.0, &[("Primed Flow", 1.0, "given")], None),
            sale(500.0, &[("Primed Flow", 1.0, "given")], Some(hide)),
        ];
        assert_eq!(totals(&trades).plat_in, 40.0);
        assert_eq!(totals(&trades).sales, 1);
        let sold = sold_by_item(&lines(trades, vec![]));
        assert_eq!((sold[0].plat, sold[0].trades), (40.0, 1));
    }

    #[test]
    fn as_parts_keeps_the_parts_the_log_named() {
        let parts = TradeReading {
            as_parts: true,
            ..Default::default()
        };
        let trade = sale(100.0, &loki("given"), Some(parts));
        let request = lines(vec![trade], sets());
        assert_eq!(ledger_lines(&request)[0].len(), 4);
        assert_eq!(sold_by_item(&request).len(), 4);
    }

    #[test]
    fn the_users_shares_replace_the_split_by_quantity() {
        let rows = [
            ("Primed Flow", 1.0, "given"),
            ("Lith C5 Relic", 2.0, "given"),
        ];
        let split = TradeReading {
            shares: shares(&[("Primed Flow", 80.0), ("Lith C5 Relic", 10.0)]),
            ..Default::default()
        };
        let sold = sold_by_item(&lines(vec![sale(90.0, &rows, Some(split))], vec![]));
        assert_eq!(
            sold.iter()
                .map(|r| (r.name.as_str(), r.plat))
                .collect::<Vec<_>>(),
            [("Primed Flow", 80.0), ("Lith C5 Relic", 10.0)]
        );
        // Shares that no longer name the items given, or no longer add up,
        // fall back to the split by quantity rather than inventing one.
        for stale in [
            shares(&[("Primed Flow", 90.0)]),
            shares(&[("Primed Flow", 80.0), ("Lith C5 Relic", 20.0)]),
        ] {
            let reading = TradeReading {
                shares: stale,
                ..Default::default()
            };
            let sold = sold_by_item(&lines(vec![sale(90.0, &rows, Some(reading))], vec![]));
            assert_eq!((sold[0].plat, sold[1].plat), (30.0, 60.0));
        }
    }

    #[test]
    fn a_set_can_take_its_own_share() {
        let mut rows = loki("given");
        rows.push(("Primed Flow", 1.0, "given"));
        let split = TradeReading {
            shares: shares(&[("Loki Prime Set", 100.0), ("Primed Flow", 20.0)]),
            ..Default::default()
        };
        let sold = sold_by_item(&lines(vec![sale(120.0, &rows, Some(split))], sets()));
        assert_eq!((sold[0].plat, sold[1].plat), (100.0, 20.0));
    }

    #[test]
    fn the_edit_form_starts_from_whole_shares_that_add_up() {
        let rows = [
            ("A", 1.0, "given"),
            ("B", 1.0, "given"),
            ("C", 1.0, "given"),
            ("A", 1.0, "given"),
            ("Plat", 1.0, "received"),
        ];
        let start = ledger_shares(&LedgerSharesRequest {
            trade: sale(101.0, &rows, None),
            sets: vec![],
        });
        assert_eq!(
            start
                .iter()
                .map(|s| (s.name.as_str(), s.plat))
                .collect::<Vec<_>>(),
            [("A", 51.0), ("B", 25.0), ("C", 25.0)]
        );
        let saved = TradeReading {
            shares: shares(&[("A", 1.0), ("B", 0.0), ("C", 100.0)]),
            ..Default::default()
        };
        let again = ledger_shares(&LedgerSharesRequest {
            trade: sale(101.0, &rows, Some(saved)),
            sets: vec![],
        });
        assert_eq!(
            again.iter().map(|s| s.plat).collect::<Vec<_>>(),
            [1.0, 0.0, 100.0]
        );
        assert!(ledger_shares(&LedgerSharesRequest {
            trade: sale(5.0, &[], None),
            sets: vec![]
        })
        .is_empty());
    }

    #[test]
    fn a_reading_checks_its_shares_against_the_trade() {
        let with = |pairs: &[(&str, f64)]| TradeReading {
            shares: shares(pairs),
            ..Default::default()
        };
        assert!(with(&[("A", 60.0), ("B", 30.0)]).check(90.0).is_ok());
        assert!(TradeReading::default().check(90.0).is_ok());
        assert!(TradeReading::default().is_unchanged());
        for bad in [
            with(&[("A", 60.0), ("B", 20.0)]),
            with(&[("A", 90.5), ("B", -0.5)]),
            with(&[("A", f64::NAN)]),
            with(&[(" ", 90.0)]),
            with(&[]),
        ] {
            assert!(bad.check(90.0).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn totals_sales_purchases_and_net() {
        assert_eq!(
            totals(&trades()),
            LedgerTotals {
                sales: 3,
                purchases: 1,
                plat_in: 160.0,
                plat_out: 25.0,
                net: 135.0
            }
        );
        assert_eq!(totals(&[]), LedgerTotals::default());
    }

    #[test]
    fn the_summary_reads_each_figure_over_the_whole_record() {
        let request = |now_secs: f64| {
            serde_json::from_value(json!({
                "trades": [
                    {"at": 10, "kind": "sale", "plat": 40, "items": [{"name": "A", "qty": 1, "direction": "given"}]},
                    {"at": 604_900, "kind": "purchase", "plat": 15, "items": []},
                    {"at": 604_900, "kind": "trade", "plat": 0, "items": [{"name": "B", "qty": 1, "direction": "given"}]},
                    {"at": 604_900, "kind": "sale", "plat": 9, "items": [{"name": "A", "qty": 1, "direction": "given"}], "reading": {"hidden": true}},
                ],
                "bounds": [0, 604_800_000, 1_209_600_000],
                "now_secs": now_secs,
            }))
            .unwrap()
        };
        let whole = super::summary(request(604_810.0));
        assert_eq!((whole.all_time.sales, whole.all_time.purchases), (1, 1));
        assert_eq!(whole.all_time.net, 25.0);
        // Exactly seven days old still counts; a second later it does not.
        assert_eq!(whole.last_7_days.net, 25.0);
        assert_eq!(super::summary(request(604_811.0)).last_7_days.net, -15.0);
        let weeks: Vec<_> = whole.weeks.iter().map(|w| (w.plat, w.sales)).collect();
        assert_eq!(weeks, [(40.0, 1), (0.0, 0)]);
        assert_eq!((whole.sold.len(), whole.sold[0].plat), (1, 40.0));
    }

    #[test]
    fn the_summary_names_a_set_from_the_sets_it_is_given() {
        let sold = |sets: serde_json::Value| {
            let request = serde_json::from_value(json!({
                "trades": [{"at": 10, "kind": "sale", "plat": 40, "items": [
                    {"name": "Lex Prime Barrel", "qty": 1, "direction": "given"},
                    {"name": "Lex Prime Receiver", "qty": 1, "direction": "given"},
                ]}],
                "sets": sets,
                "bounds": [0, 604_800_000],
                "now_secs": 20,
            }))
            .unwrap();
            super::summary(request)
                .sold
                .into_iter()
                .map(|s| (s.name, s.plat))
                .collect::<Vec<_>>()
        };
        let lex = json!([{"slug": "lex_prime_set", "name": "Lex Prime Set", "parts": [
            {"names": ["lex prime barrel"], "component": "Barrel", "quantity": 1},
            {"names": ["lex prime receiver"], "component": "Receiver", "quantity": 1},
        ]}]);
        assert_eq!(sold(lex), [("Lex Prime Set".to_string(), 40.0)]);
        assert_eq!(sold(json!([])).len(), 2);
    }

    #[test]
    fn since_slices_by_age() {
        let request = LedgerSinceRequest {
            at: vec![1000.0, 2000.0, 3000.0, 4000.0, 5000.0],
            days: 1.0,
            now_secs: 4000.0 + 86_400.0,
        };
        assert_eq!(since(&request), [3, 4]);
    }

    #[test]
    fn sold_by_item_splits_multi_item_sales_by_quantity() {
        // The last sale: 90p over 1 Primed Flow + 2 relics = 30p a unit.
        let sold = sold_by_item(&lines(trades(), vec![]));
        assert_eq!(
            sold,
            [
                SoldItemTotal {
                    name: "Primed Flow".into(),
                    qty: 2.0,
                    plat: 70.0,
                    trades: 2
                },
                SoldItemTotal {
                    name: "Lith C5 Relic".into(),
                    qty: 5.0,
                    plat: 90.0,
                    trades: 2
                },
            ]
        );
        // A zero-quantity line still counts as one unit, and halves round up.
        let odd: Vec<LedgerTrade> = serde_json::from_value(json!([
            {"kind": "sale", "plat": 5, "items": [{"name": "X", "qty": 0, "direction": "given"}, {"name": "Y", "qty": 1, "direction": "given"}]},
        ])).unwrap();
        let sold = sold_by_item(&lines(odd, vec![]));
        assert_eq!((sold[0].qty, sold[0].plat, sold[1].plat), (0.0, 3.0, 3.0));
    }

    #[test]
    fn the_tail_of_top_sellers_folds_into_one_other_row() {
        let plats = vec![10.0, 20.0, 30.0, 40.0];
        assert_eq!(
            top_sellers(&TopSellersRequest {
                plats: plats.clone(),
                count: 2.0
            }),
            TopSellers {
                top: 2,
                other: Some(OtherSellers {
                    items: 2,
                    plat: 70.0
                })
            }
        );
        assert_eq!(
            top_sellers(&TopSellersRequest { plats, count: 8.0 }),
            TopSellers {
                top: 4,
                other: None
            }
        );
    }

    #[test]
    fn the_median_week_counts_finished_weeks_only() {
        let w = |plat: f64, partial: bool| WeekPlat { plat, partial };
        assert_eq!(
            median_week(&[
                w(10.0, false),
                w(30.0, false),
                w(20.0, false),
                w(500.0, true)
            ]),
            Some(20.0)
        );
        assert_eq!(median_week(&[w(10.0, false), w(30.0, false)]), Some(20.0));
        assert_eq!(median_week(&[w(9.0, true)]), None);
    }
}
