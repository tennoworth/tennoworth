use crate::inventory::OwnedItem;
use crate::math::sell_priority::{self, PricedEntry};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct ScoringMarketEntry {
    #[serde(default)]
    pub vol: Option<f64>,
    #[serde(default)]
    pub low_sell: Option<f64>,
    #[serde(default)]
    pub avg: Option<f64>,
    #[serde(default)]
    pub median_now: Option<f64>,
    #[serde(default)]
    pub median_90d: Option<f64>,
    #[serde(default)]
    pub thin_median: Option<f64>,
    #[serde(default)]
    pub low5_avg: Option<f64>,
    #[serde(default)]
    pub ducats: Option<f64>,
    #[serde(default)]
    pub donch_top_90d: Option<f64>,
    #[serde(default)]
    pub donch_bot_90d: Option<f64>,
    #[serde(default)]
    pub top_buy: Option<f64>,
    #[serde(default)]
    pub medians_7d: Vec<f64>,
    #[serde(default)]
    pub vol_28d: Option<f64>,
}

impl ScoringMarketEntry {
    pub fn priced(&self) -> PricedEntry {
        PricedEntry {
            vol: self.vol.unwrap_or(0.0),
            low_sell: self.low_sell.unwrap_or(0.0),
            avg: self.avg.unwrap_or(0.0),
            median_now: self.median_now.unwrap_or(0.0),
            median_90d: self.median_90d.unwrap_or(0.0),
            thin_median: self.thin_median.unwrap_or(0.0),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct UsageSetPart {
    pub slug: String,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct UsageSet {
    #[serde(default)]
    pub parts: Vec<UsageSetPart>,
}
#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct ScoringMarket {
    pub items: BTreeMap<String, ScoringMarketEntry>,
    #[serde(default)]
    #[ts(type = "Record<string, unknown>")]
    pub usage: BTreeMap<String, Value>,
    #[serde(default)]
    pub set_to_parts: BTreeMap<String, UsageSet>,
    /// The day each prime came out, by set (the calendar's `released`).
    #[serde(default)]
    pub released: BTreeMap<String, String>,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct ScoreInventoryRequest {
    pub owned: Vec<(String, OwnedItem)>,
    pub market: ScoringMarket,
    pub reserve_copies: f64,
    pub spares_only: bool,
    /// Each row's share of the copies native holdings leave free, by key. The
    /// keep reserve is already in it, applied once per item, so a row given
    /// one is not held back by `reserve_copies` again.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub availability: Option<BTreeMap<String, f64>>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct UsageEntry {
    pub name: String,
    pub category: String,
    pub year: f64,
    pub share: f64,
    pub peak_mr: f64,
    pub by_mr: Vec<f64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct MasteryBand {
    pub from: usize,
    pub to: usize,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum Liquidity {
    SellsToday,
    Underpriced,
    /// Sells, though few players use it.
    FewPlayers,
    /// Sells, but was out for only part of the usage year, so a low annual
    /// share does not say how many play it.
    PartYear,
    SlowToSell,
    Unknown,
}
/// Demand from DE's own telemetry. Spread and volume say what is traded, not
/// what is wanted: two 12p parts can look alike while one belongs to a weapon
/// 5% of players run. Two honesties the views must carry: usage is measured on
/// the parent, so a part's figure is inherited (`inherited`), and it is annual
/// and published in arrears (`usage.year`).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct DemandRead {
    pub usage: Option<UsageEntry>,
    pub inherited: bool,
    pub liquidity: Liquidity,
    pub band: Option<MasteryBand>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Timing {
    Hold,
    /// Hold-band price on heavy selling: a repricing more than a dip.
    Drop,
    Peak,
    Neutral,
}
/// At or under this many platinum per 100 ducats, Baro is the better outlet
/// than warframe.market: the Sell table marks the row a ducat deal. Parts in
/// this band rarely move on the market anyway.
pub const DUCAT_DEAL_PLAT_PER_100D: f64 = 20.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
pub struct ScoredInventoryFact {
    pub key: String,
    pub sellable: f64,
    pub clearing_price: f64,
    pub sell_score: f64,
    pub patience: bool,
    pub ducats: Option<f64>,
    pub plat_per_100d: Option<f64>,
    pub potential_plat: f64,
    pub raw_value: f64,
    pub medians_7d: Vec<f64>,
    pub median_90d: Option<f64>,
    pub delta_90d_pct: Option<f64>,
    pub timing: Timing,
    pub demand: DemandRead,
}

pub fn valid_usage(value: &Value) -> Option<UsageEntry> {
    let row: UsageEntry = serde_json::from_value(value.clone()).ok()?;
    (!row.name.is_empty()
        && !row.category.is_empty()
        && row.year > 0.0
        && row.year.fract() == 0.0
        && row.share.is_finite()
        && row.share >= 0.0
        && row.peak_mr.is_finite()
        && row.peak_mr >= 0.0
        && !row.by_mr.is_empty()
        && row.by_mr.iter().all(|v| v.is_finite() && *v >= 0.0))
    .then_some(row)
}

/// The usage an item is scored with.
#[derive(Debug, Clone, PartialEq)]
pub struct UsageRead {
    pub usage: Option<UsageEntry>,
    /// The figure is its set's.
    pub inherited: bool,
    /// What the figure is measured on came out during the year it covers, or
    /// after. An item with no known release day is taken as out all year.
    pub part_year: bool,
}

impl UsageRead {
    /// The usage weight in Priority, for every ranking.
    pub fn weight(&self) -> f64 {
        sell_priority::liquidity_weight(self.usage.as_ref().map(|u| u.share), self.part_year)
    }
}

/// The day each prime came out, by set, from the snapshot calendar's `primes`.
pub fn release_days(primes: Option<&Value>) -> BTreeMap<String, String> {
    primes
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter_map(|(slug, prime)| {
            Some((slug.clone(), prime.get("released")?.as_str()?.to_owned()))
        })
        .collect()
}

/// Usage rows and the set each part inherits from: a part listed by exactly one
/// set takes that set's row; a part two sets claim takes none.
pub struct UsageIndex<'a> {
    usage: &'a BTreeMap<String, Value>,
    parents: BTreeMap<String, Option<String>>,
    released: &'a BTreeMap<String, String>,
}

impl<'a> UsageIndex<'a> {
    pub fn new(
        usage: &'a BTreeMap<String, Value>,
        sets: &BTreeMap<String, UsageSet>,
        released: &'a BTreeMap<String, String>,
    ) -> Self {
        Self::from_sets(
            usage,
            sets.iter()
                .map(|(parent, set)| (parent.as_str(), set.parts.iter().map(|p| p.slug.as_str()))),
            released,
        )
    }

    /// The same index over any set shape: each set's slug with its parts'
    /// slugs. The tray reads its own set entries and resolves usage here, so
    /// the tray and the Sell table cannot disagree on a part's usage.
    pub fn from_sets<'s, P>(
        usage: &'a BTreeMap<String, Value>,
        sets: impl IntoIterator<Item = (&'s str, P)>,
        released: &'a BTreeMap<String, String>,
    ) -> Self
    where
        P: IntoIterator<Item = &'s str>,
    {
        Self {
            usage,
            parents: parent_index(sets),
            released,
        }
    }

    /// The usage `slug` is scored with, and whether it came from its set. A
    /// row of its own that is invalid stops inheritance rather than falling
    /// through to the set's.
    pub fn resolve(&self, slug: &str) -> UsageRead {
        let source = self.measured_on(slug);
        let usage = self.usage.get(source).and_then(valid_usage);
        UsageRead {
            inherited: source != slug && usage.is_some(),
            part_year: usage
                .as_ref()
                .zip(self.released.get(source))
                .is_some_and(|(usage, day)| released_since(day, usage.year)),
            usage,
        }
    }

    /// The item `slug`'s usage is measured on: itself, or the one set it is in.
    fn measured_on<'k>(&'k self, slug: &'k str) -> &'k str {
        if self.usage.contains_key(slug) {
            return slug;
        }
        match self.parents.get(slug) {
            Some(Some(parent)) => parent,
            _ => slug,
        }
    }
}

fn parent_index<'s, P>(
    sets: impl IntoIterator<Item = (&'s str, P)>,
) -> BTreeMap<String, Option<String>>
where
    P: IntoIterator<Item = &'s str>,
{
    let mut index = BTreeMap::<String, Option<String>>::new();
    for (parent, parts) in sets {
        for part in parts {
            if part.is_empty() {
                continue;
            }
            match index.get(part) {
                None => {
                    index.insert(part.to_owned(), Some(parent.to_owned()));
                }
                Some(Some(existing)) if existing != parent => {
                    index.insert(part.to_owned(), None);
                }
                _ => {}
            }
        }
    }
    index
}

pub fn mastery_band(by_mr: &[f64]) -> Option<MasteryBand> {
    let total: f64 = by_mr.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let mut peak = 0;
    let mut highest = *by_mr.first()?;
    for (index, value) in by_mr.iter().enumerate().skip(1) {
        if *value > highest {
            peak = index;
            highest = *value;
        }
    }
    let (mut from, mut to, mut acc) = (peak, peak, highest);
    while acc / total < 0.6 && (from > 0 || to < by_mr.len().saturating_sub(1)) {
        let left = from
            .checked_sub(1)
            .and_then(|i| by_mr.get(i))
            .copied()
            .unwrap_or(-1.0);
        let right = by_mr.get(to + 1).copied().unwrap_or(-1.0);
        if right > left {
            to += 1;
            acc += right;
        } else {
            from = from.saturating_sub(1);
            acc += left;
        }
    }
    Some(MasteryBand { from, to })
}

/// A dip's daily volume against its 28-day normal at which it stops reading as
/// a dip. Over a year of history, 60% of dips on less were followed by a higher
/// price over the next month and 13% by a lower one; on 3x or more, 45% and
/// 33% (`tests/fixtures/sell-priority/timing.json`).
pub const FLOOD_RATIO: f64 = 3.0;
/// The measurement covered items trading at least 5 a day; below that, three
/// times normal is a handful of trades, not a flood.
pub const FLOOD_MIN_DAILY: f64 = 5.0;

/// How far today's price must be from the 90-day median before its place in
/// the range means anything. Over a year of history a low price within 5% of
/// its median rose no more often than any other price; from about 10% down,
/// most were higher over the next month (figures and limits in
/// `tests/fixtures/sell-priority/timing.json`).
pub const MIN_GAP_PCT: f64 = 10.0;
/// Prices are whole platinum, so on a cheap item 10% is under one step: 7p and
/// 8p are the same price a trade apart.
pub const MIN_GAP_PLAT: f64 = 2.0;

fn flooded(m: &ScoringMarketEntry) -> bool {
    let normal = m.vol_28d.unwrap_or(0.0);
    let daily = m.vol.unwrap_or(0.0) / 2.0;
    normal >= FLOOD_MIN_DAILY && daily >= normal * FLOOD_RATIO
}

/// Whether two prices are far enough apart to be a move rather than an item's
/// ordinary back and forth.
fn moved(from: f64, to: f64) -> bool {
    let gap = (to - from).abs();
    gap >= MIN_GAP_PLAT && gap * 100.0 >= from * MIN_GAP_PCT
}

/// Where `price` sits in the 90-day channel, when it has moved from the 90-day
/// median at all. Top picks drop a `Hold` row, and the desktop digest reads
/// this so it drops the same rows.
pub fn timing(price: f64, m: &ScoringMarketEntry) -> Timing {
    let top = m.donch_top_90d.unwrap_or(0.0);
    let bot = m.donch_bot_90d.unwrap_or(0.0);
    if price <= 0.0 || top <= 0.0 || bot <= 0.0 || top <= bot {
        return Timing::Neutral;
    }
    // An item with no 90-day median has no usual price to be under or over.
    let median = m.median_90d.unwrap_or(0.0);
    if median <= 0.0 || !moved(median, price) {
        return Timing::Neutral;
    }
    let position = (price - bot) / (top - bot);
    if position <= 0.2 && price < median {
        return if flooded(m) {
            Timing::Drop
        } else {
            Timing::Hold
        };
    }
    let ask = m.low_sell.unwrap_or(0.0);
    let buy = m.top_buy.unwrap_or(0.0);
    if position >= 0.8
        && price > median
        && ((ask > 0.0 && price <= ask * 2.0) || (buy > 0.0 && price <= buy * 2.0))
    {
        Timing::Peak
    } else {
        Timing::Neutral
    }
}

/// Today's median as the scorer reads it: the 90-day median stands in on a
/// snapshot without a current one.
fn current_median(m: &ScoringMarketEntry) -> f64 {
    let now = m.median_now.unwrap_or(0.0);
    if now != 0.0 {
        now
    } else {
        m.median_90d.unwrap_or(0.0)
    }
}

/// An item's price position, from its market entry alone. A scored row and a
/// set answered outside the Sell table both read it, so a set's Advice cannot
/// differ between them.
///
/// An item with no trade in 48 hours has no current price: its `median_now`
/// is the median of its last traded day, which can be weeks old, so it gives
/// no Sell now or Wait.
pub fn price_timing(m: &ScoringMarketEntry) -> Timing {
    if m.vol.is_some_and(|v| v <= 0.0) {
        return Timing::Neutral;
    }
    timing(current_median(m), m)
}

/// Whether an ISO `day` falls in `year` or later.
fn released_since(day: &str, year: f64) -> bool {
    day.get(..4)
        .and_then(|y| y.parse::<f64>().ok())
        .is_some_and(|y| y >= year)
}

pub fn score_inventory(request: ScoreInventoryRequest) -> Result<Vec<ScoredInventoryFact>, String> {
    if !request.reserve_copies.is_finite() || request.reserve_copies < 0.0 {
        return Err("Reserve must be a nonnegative number".into());
    }
    let usage_index = UsageIndex::new(
        &request.market.usage,
        &request.market.set_to_parts,
        &request.market.released,
    );
    let mut out = Vec::new();
    for (key, owned) in request.owned {
        if !owned.count.is_finite()
            || owned.count < 0.0
            || !owned.leveled.is_finite()
            || owned.leveled < 0.0
        {
            return Err("Owned quantities must be nonnegative numbers".into());
        }
        // A variant priced apart (a fish's size) and a ranked row arrive under
        // their owned key, which no slug can be; every other item by its slug.
        // A ranked row never falls back to the slug: that prices rank 0.
        let Some(m) = request.market.items.get(&key).or_else(|| {
            owned
                .rank
                .is_none()
                .then(|| request.market.items.get(&owned.slug))
                .flatten()
        }) else {
            continue;
        };
        let priced = m.priced();
        // Ranked copies hold back the ones in use; the keep-copy reserve
        // covers them only if the player chose so, which native holdings
        // apply. Given each row's share of those, the reserve is already in
        // it, applied once per item: a
        // fish's sizes are rows of their own, and keeping one copy of the
        // fish must not keep one of every size.
        let own = match (owned.rank, &request.availability) {
            (Some(_), _) => (owned.count - owned.in_use.unwrap_or(owned.count)).max(0.0),
            (None, Some(_)) => sell_priority::sellable(owned.count, 0.0, owned.leveled),
            (None, None) => {
                sell_priority::sellable(owned.count, request.reserve_copies, owned.leveled)
            }
        };
        let available = own.min(
            request
                .availability
                .as_ref()
                .map(|values| {
                    values
                        .get(&key)
                        .copied()
                        .filter(|n| n.is_finite() && *n >= 0.0)
                        .unwrap_or(0.0)
                })
                .unwrap_or(f64::INFINITY),
        );
        let sellable = if request.spares_only && owned.rank.is_none() {
            sell_priority::spare_qty(owned.count, owned.kept_lvl, owned.leveled).min(available)
        } else {
            available
        };
        let clearing_price = sell_priority::clearing_price(&priced);
        let read = usage_index.resolve(&owned.slug);
        let weight = read.weight();
        let UsageRead {
            usage,
            inherited,
            part_year,
        } = read;
        let liquidity = if sell_priority::slow_to_sell(priced.vol) {
            Liquidity::SlowToSell
        } else if let Some(usage) = &usage {
            if usage.share < sell_priority::DEAD_SHARE {
                if part_year {
                    Liquidity::PartYear
                } else {
                    Liquidity::FewPlayers
                }
            } else if priced.median_90d > 0.0 && clearing_price < priced.median_90d * 0.9 {
                Liquidity::Underpriced
            } else {
                Liquidity::SellsToday
            }
        } else {
            Liquidity::Unknown
        };
        let score = sell_priority::score_row_weighted(sellable, &priced, weight);
        let band = usage.as_ref().and_then(|u| mastery_band(&u.by_mr));
        let demand = DemandRead {
            usage,
            inherited,
            liquidity,
            band,
        };
        let median_now = current_median(m);
        let median_90d = (priced.median_90d > 0.0).then_some(priced.median_90d);
        let delta_90d_pct = median_90d
            .filter(|_| median_now != 0.0 && priced.vol >= sell_priority::LIQUID_VOL)
            .map(|baseline| ((median_now - baseline) / baseline) * 100.0);
        let ducats = if owned.subtype.as_ref().is_some_and(|s| !s.is_empty()) {
            None
        } else {
            m.ducats
        };
        out.push(ScoredInventoryFact {
            key,
            sellable,
            clearing_price,
            sell_score: score.sell_score,
            patience: score.patience,
            ducats,
            plat_per_100d: ducats
                .filter(|d| *d > 0.0 && clearing_price > 0.0)
                .map(|d| clearing_price * 100.0 / d),
            potential_plat: sellable * sell_priority::sale_value(&priced).unwrap_or(0.0),
            raw_value: sellable * m.low5_avg.filter(|v| *v > 0.0).unwrap_or(priced.avg),
            medians_7d: m.medians_7d.iter().copied().filter(|v| *v > 0.0).collect(),
            median_90d,
            delta_90d_pct,
            timing: price_timing(m),
            demand,
        });
    }
    if out.iter().any(|r| {
        !r.sell_score.is_finite()
            || !r.raw_value.is_finite()
            || !r.potential_plat.is_finite()
            || !r.clearing_price.is_finite()
            || r.plat_per_100d.is_some_and(|n| !n.is_finite())
            || r.delta_90d_pct.is_some_and(|n| !n.is_finite())
    }) {
        return Err("Scoring exceeded finite numeric range".into());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Deserialize)]
    struct ResolutionCase {
        slug: String,
        expected_source: Option<String>,
        expected_inherited: Option<bool>,
        expected_share: Option<f64>,
    }
    #[derive(Deserialize)]
    struct ResolutionFixture {
        usage: BTreeMap<String, Value>,
        set_to_parts: BTreeMap<String, UsageSet>,
        cases: Vec<ResolutionCase>,
    }

    #[test]
    fn usage_resolution_matches_the_fixture() {
        let fixture: ResolutionFixture = serde_json::from_str(include_str!(
            "../../../tests/fixtures/usage-resolution.json"
        ))
        .unwrap();
        let released = BTreeMap::new();
        let index = UsageIndex::new(&fixture.usage, &fixture.set_to_parts, &released);
        for case in fixture.cases {
            let UsageRead {
                usage, inherited, ..
            } = index.resolve(&case.slug);
            let source = usage.as_ref().map(|u| {
                fixture
                    .usage
                    .iter()
                    .find(|(_, v)| valid_usage(v).is_some_and(|row| row.name == u.name))
                    .map(|(k, _)| k.clone())
                    .unwrap()
            });
            assert_eq!(source, case.expected_source, "{} source", case.slug);
            if let Some(usage) = usage {
                assert_eq!(
                    Some(inherited),
                    case.expected_inherited,
                    "{} inherited",
                    case.slug
                );
                assert_eq!(
                    Some(usage.share),
                    case.expected_share,
                    "{} share",
                    case.slug
                );
            }
        }
    }

    // DE's share is a whole year's play. Gyre Prime came out on 10 December
    // 2025, so its 0.11% covers three weeks and says nothing about how many
    // play it. Volnus Prime was out all year: its share does.
    #[test]
    fn a_low_share_gets_no_usage_word_when_the_prime_came_out_that_year() {
        let read = |released: Value, share: f64, vol: f64, slug: &str| {
            let request: ScoreInventoryRequest = serde_json::from_value(serde_json::json!({
                "owned": [[slug, { "count": 1, "name": "x", "type": "Misc", "slug": slug, "subtype": null, "kept_lvl": null, "leveled": 0 }]],
                "market": {
                    "items": { slug: { "vol": vol, "low_sell": 20, "avg": 20, "median_now": 20, "median_90d": 20 } },
                    "usage": { "x_prime_set": { "name": "X Prime", "category": "Warframe", "year": 2025, "share": share, "peak_mr": 10, "by_mr": [1.0] } },
                    "set_to_parts": { "x_prime_set": { "parts": [{ "slug": "x_prime_systems" }] } },
                    "released": released,
                },
                "reserve_copies": 0, "spares_only": false,
            }))
            .unwrap();
            let fact = score_inventory(request).unwrap().remove(0);
            (fact.demand.liquidity, fact.sell_score)
        };
        let on = |day: &str| serde_json::json!({ "x_prime_set": day });
        for slug in ["x_prime_set", "x_prime_systems"] {
            assert_eq!(
                read(on("2025-12-10"), 0.11, 408.0, slug).0,
                Liquidity::PartYear
            );
            assert_eq!(
                read(on("2025-01-01"), 0.11, 408.0, slug).0,
                Liquidity::PartYear
            );
            assert_eq!(
                read(on("2026-03-01"), 0.11, 408.0, slug).0,
                Liquidity::PartYear
            );
            assert_eq!(
                read(on("2024-12-31"), 0.13, 59.0, slug).0,
                Liquidity::FewPlayers
            );
            // No known day, as for every item that is not a prime.
            assert_eq!(
                read(serde_json::json!({}), 0.11, 59.0, slug).0,
                Liquidity::FewPlayers
            );
            assert_eq!(read(on("bad"), 0.11, 59.0, slug).0, Liquidity::FewPlayers);
        }
        // A part year only understates, so a share that is high anyway counts,
        // and few sales are few whatever the year.
        assert_eq!(
            read(on("2025-12-10"), 0.4, 408.0, "x_prime_set").0,
            Liquidity::SellsToday
        );
        assert_eq!(
            read(on("2025-12-10"), 0.11, 4.0, "x_prime_set").0,
            Liquidity::SlowToSell
        );
    }

    // One copy at 20p: Priority is 20 times the usage weight.
    #[test]
    fn a_share_of_part_of_the_year_never_lowers_priority() {
        let priority = |released: Option<&str>, year: u16, share: f64, slug: &str| {
            let usage = BTreeMap::from([(
                "x_prime_set".to_owned(),
                serde_json::json!({ "name": "X Prime", "category": "Warframe", "year": year, "share": share, "peak_mr": 10, "by_mr": [1.0] }),
            )]);
            let request: ScoreInventoryRequest = serde_json::from_value(serde_json::json!({
                "owned": [[slug, { "count": 1, "name": "x", "type": "Misc", "slug": slug, "subtype": null, "kept_lvl": null, "leveled": 0 }]],
                "market": {
                    "items": { slug: { "vol": 400, "low_sell": 20, "avg": 20, "median_now": 20, "median_90d": 20 } },
                    "usage": usage,
                    "set_to_parts": { "x_prime_set": { "parts": [{ "slug": "x_prime_systems" }] } },
                    "released": released.map(|day| BTreeMap::from([("x_prime_set", day)])).unwrap_or_default(),
                },
                "reserve_copies": 0, "spares_only": false,
            }))
            .unwrap();
            score_inventory(request).unwrap()[0].sell_score
        };
        for slug in ["x_prime_set", "x_prime_systems"] {
            for share in [0.0, 0.11, 0.3] {
                assert_eq!(priority(Some("2025-12-10"), 2025, share, slug), 20.0);
            }
            // The year is the figures' own: next year's cover this prime whole.
            assert_eq!(priority(Some("2025-12-10"), 2026, 0.11, slug), 15.0);
            assert_eq!(priority(Some("2026-12-10"), 2026, 0.11, slug), 20.0);
            assert_eq!(priority(Some("2024-12-31"), 2025, 0.11, slug), 15.0);
            assert_eq!(priority(Some("bad"), 2025, 0.11, slug), 15.0);
            assert_eq!(priority(None, 2025, 0.11, slug), 15.0);
            // Popular within part of a year is popular.
            assert_eq!(priority(Some("2025-05-21"), 2025, 1.8, slug), 25.0);
        }
    }

    #[test]
    fn release_days_come_from_the_calendar_and_skip_what_has_none() {
        let primes = serde_json::json!({
            "gyre_prime_set": { "released": "2025-12-10" }, "undated_prime_set": { "name": "x" }, "bad_prime_set": null
        });
        assert_eq!(
            release_days(Some(&primes)),
            BTreeMap::from([("gyre_prime_set".to_owned(), "2025-12-10".to_owned())])
        );
        assert!(release_days(Some(&Value::Null)).is_empty());
        assert!(release_days(None).is_empty());
    }

    #[test]
    fn an_item_with_no_48h_trade_has_no_price_timing() {
        let trough = |vol: f64| ScoringMarketEntry {
            median_now: Some(12.0),
            median_90d: Some(30.0),
            vol: Some(vol),
            low_sell: Some(12.0),
            donch_top_90d: Some(50.0),
            donch_bot_90d: Some(10.0),
            ..Default::default()
        };
        assert_eq!(price_timing(&trough(1.0)), Timing::Hold);
        assert_eq!(price_timing(&trough(0.0)), Timing::Neutral);
    }

    #[test]
    fn timing_matches_the_shared_fixture() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/sell-priority/timing.json"
        ))
        .unwrap();
        assert_eq!(fixture["flood_ratio"].as_f64(), Some(FLOOD_RATIO));
        assert_eq!(fixture["flood_min_daily"].as_f64(), Some(FLOOD_MIN_DAILY));
        assert_eq!(fixture["min_gap_pct"].as_f64(), Some(MIN_GAP_PCT));
        assert_eq!(fixture["min_gap_plat"].as_f64(), Some(MIN_GAP_PLAT));
        for c in fixture["cases"].as_array().unwrap() {
            let f = |k: &str| c[k].as_f64();
            let m = ScoringMarketEntry {
                vol: f("vol"),
                vol_28d: f("vol_28d"),
                low_sell: f("low_sell"),
                top_buy: f("top_buy"),
                donch_top_90d: f("top"),
                donch_bot_90d: f("bot"),
                median_90d: f("median"),
                ..Default::default()
            };
            let got = serde_json::to_value(timing(f("price").unwrap(), &m)).unwrap();
            assert_eq!(got, c["expected"], "{}", c["name"]);
        }
    }

    #[test]
    fn the_thin_book_line_sits_where_the_shared_fixture_does() {
        let boundary: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/sell-priority/liquidity-boundary.json"
        ))
        .unwrap();
        for c in boundary["cases"].as_array().unwrap() {
            let f = |k: &str| c[k].as_f64().unwrap();
            let priced = PricedEntry {
                vol: f("vol"),
                low_sell: f("low_sell"),
                avg: f("avg"),
                median_now: 0.0,
                median_90d: f("median_90d"),
                thin_median: 0.0,
            };
            assert_eq!(
                sell_priority::clearing_price(&priced),
                f("clearing"),
                "vol {}",
                f("vol")
            );
        }
    }
    #[derive(Deserialize)]
    struct Case {
        name: String,
        request: ScoreInventoryRequest,
        expected: Vec<ScoredInventoryFact>,
    }
    #[derive(Deserialize)]
    struct Fixture {
        cases: Vec<Case>,
    }
    #[test]
    fn malformed_quantities_and_overflow_reject_the_batch() {
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../tests/fixtures/inventory-scoring.json"
        ))
        .unwrap();
        let mut request = fixture.cases.into_iter().next().unwrap().request;
        request.reserve_copies = -1.0;
        assert!(score_inventory(request.clone()).is_err());
        request.reserve_copies = 0.0;
        request.owned.first_mut().unwrap().1.count = -1.0;
        assert!(score_inventory(request.clone()).is_err());
        request.owned.first_mut().unwrap().1.count = f64::MAX;
        request.market.items.get_mut("item").unwrap().avg = Some(f64::MAX);
        assert!(score_inventory(request).is_err());
    }

    #[test]
    fn a_variant_priced_apart_is_scored_on_its_own_entry() {
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../tests/fixtures/inventory-scoring.json"
        ))
        .unwrap();
        let mut request = fixture.cases.into_iter().next().unwrap().request;
        let (_, item) = request.owned.first().unwrap().clone();
        let entry = request.market.items["item"].clone();
        request.owned = vec![
            (
                "item|small".into(),
                OwnedItem {
                    subtype: Some("small".into()),
                    ..item.clone()
                },
            ),
            (
                "item|large".into(),
                OwnedItem {
                    subtype: Some("large".into()),
                    ..item
                },
            ),
        ];
        let large = ScoringMarketEntry {
            avg: entry.avg.map(|v| v * 10.0),
            low_sell: entry.low_sell.map(|v| v * 10.0),
            median_now: entry.median_now.map(|v| v * 10.0),
            median_90d: entry.median_90d.map(|v| v * 10.0),
            ..entry
        };
        request.market.items.insert("item|large".into(), large);
        let facts = score_inventory(request).unwrap();
        let price = |key: &str| facts.iter().find(|f| f.key == key).unwrap().clearing_price;
        assert!(price("item|large") > price("item|small") * 5.0, "{facts:?}");
    }

    #[test]
    fn a_ranked_row_is_priced_by_its_own_entry_and_keeps_its_copies_in_use() {
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../tests/fixtures/inventory-scoring.json"
        ))
        .unwrap();
        let mut request = fixture.cases.into_iter().next().unwrap().request;
        let (_, item) = request.owned.first().unwrap().clone();
        let entry = request.market.items["item"].clone();
        let ranked = |rank: u32| OwnedItem {
            count: 4.0,
            leveled: 0.0,
            kept_lvl: None,
            rank: Some(rank),
            in_use: Some(1.0),
            ..item.clone()
        };
        request.owned = vec![
            ("item|".into(), item.clone()),
            ("item||5".into(), ranked(5)),
            ("item||3".into(), ranked(3)),
        ];
        request.reserve_copies = 2.0;
        request.market.items.insert(
            "item||5".into(),
            ScoringMarketEntry {
                low_sell: entry.low_sell.map(|v| v * 20.0),
                avg: entry.avg.map(|v| v * 20.0),
                median_now: entry.median_now.map(|v| v * 20.0),
                median_90d: entry.median_90d.map(|v| v * 20.0),
                ..entry
            },
        );
        let facts = score_inventory(request).unwrap();
        let fact = |key: &str| facts.iter().find(|f| f.key == key);
        let top = fact("item||5").expect("the priced rank is scored");
        assert!(
            top.clearing_price > fact("item|").unwrap().clearing_price * 10.0,
            "{facts:?}"
        );
        // Four copies, one in use; the keep-copy reserve is for unranked copies.
        assert_eq!(top.sellable, 3.0);
        assert!(
            fact("item||3").is_none(),
            "an unpriced rank must not borrow rank 0's price"
        );
    }

    /// A usage curve peaking at `peak`, with a little mass either side.
    fn curve(peak: f64) -> Vec<f64> {
        (0..34)
            .map(|mr| (9.0 - (f64::from(mr) - peak).abs() * 1.2).max(0.0))
            .collect()
    }

    #[test]
    fn the_mastery_band_brackets_the_peak_and_clamps_at_the_ends() {
        let band = mastery_band(&curve(10.0)).unwrap();
        assert!(band.from < 10 && band.to > 10);
        let (low, high) = (
            mastery_band(&curve(5.0)).unwrap(),
            mastery_band(&curve(28.0)).unwrap(),
        );
        assert!(low.to < high.from);
        assert_eq!(mastery_band(&curve(0.0)).unwrap().from, 0);
        assert_eq!(mastery_band(&curve(33.0)).unwrap().to, 33);
        assert_eq!(mastery_band(&[0.0; 34]), None);
        assert_eq!(mastery_band(&[]), None);
    }

    /// The table half of the shared scan: what score_inventory answers for the
    /// composed rows before local protection (the tray half is sellables.rs).
    #[test]
    fn scores_the_shared_scan_into_the_table() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/tray-table-composition.json"
        ))
        .unwrap();
        let mut owned = BTreeMap::<String, OwnedItem>::new();
        for row in fixture["inventory"].as_array().unwrap() {
            let slug = row["slug"].as_str().unwrap();
            let count = row["count"].as_f64().unwrap();
            let rec = owned
                .entry(format!("{slug}|"))
                .or_insert_with(|| OwnedItem {
                    count: 0.0,
                    name: row["name"].as_str().unwrap().into(),
                    item_type: row["category"].as_str().unwrap().into(),
                    slug: slug.into(),
                    subtype: None,
                    kept_lvl: None,
                    leveled: 0.0,
                    rank: None,
                    in_use: None,
                    used_by: None,
                });
            rec.count += count;
            if row["xp"].as_f64().unwrap() > 0.0 {
                rec.leveled += count;
            }
        }
        let mut facts = score_inventory(ScoreInventoryRequest {
            owned: owned.into_iter().collect(),
            market: serde_json::from_value(fixture["market"].clone()).unwrap(),
            reserve_copies: fixture["reserve_copies"].as_f64().unwrap(),
            spares_only: false,
            availability: None,
        })
        .unwrap();
        facts.sort_by(|a, b| b.sell_score.total_cmp(&a.sell_score));
        let table: Vec<Value> = facts
            .iter()
            .map(|f| serde_json::json!({ "slug": f.key.trim_end_matches('|'), "sellable": f.sellable }))
            .collect();
        let expected: Vec<Value> = fixture["expected"]["table"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| serde_json::json!({ "slug": row["slug"], "sellable": row["sellable"].as_f64() }))
            .collect();
        assert_eq!(table, expected);
    }

    #[test]
    fn matches_shared_frontend_fixture() {
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../tests/fixtures/inventory-scoring.json"
        ))
        .unwrap();
        for case in fixture.cases {
            assert_eq!(
                score_inventory(case.request).unwrap(),
                case.expected,
                "{}",
                case.name
            );
        }
    }
}
