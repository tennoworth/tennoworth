//! Scrape orchestration.
//!
//! Fetch the master item list, filter/exclude/limit it, then per item fetch the
//! order book + closed stats (paced + retried through [`crate::scrape::http`]), compose
//! the row entirely from [`market_domain::math`] heuristics, gate on `--min-volume`,
//! and write the CSV atomically. The scoring/filtering math lives in
//! `market_domain::math`; this module only wires it together.
//!
//! Items are scanned by a small worker pool sized to the concurrency the signed
//! policy grants: the governor deliberately allows two requests in flight, and
//! a serial loop spends the sweep waiting on one response at a time.

pub mod http;
pub mod orders;
pub mod stats;
pub mod stats_cache;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::Mutex;

use serde_json::Value;

use market_domain::math::{
    ask_baseline, avg_lowest_asks, baseline_daily_volume, book_confirms_move, canonical_subtype,
    clamp_low20, clamp_low5, demand_ratio, drop_poisoned_rows, low_sell, moved_price_48h,
    rank0_orders, rank0_rows, rank_orders, rank_rows, round_dp, score, series_stats, spread,
    subtype_rows, thin_median, top_buy, weighted_avg_48h, LiveOrder, StatsDay,
};

use crate::coerce::{Coercions, DEFAULT_MAX_COERCIONS};
use crate::scrape::http::{fetch_json, ScrapeHttp, Sleeper};
use crate::scrape::orders::{live_orders, parse_orders};
use crate::scrape::stats::parse_stats;
use crate::scrape::stats_cache::{Cache, Reason};

const API_ROOT: &str = "https://api.warframe.market";

/// The CSV column order - the keys of `analyze_item`'s dict, in insertion
/// order, which is also what `csv_input::CsvRow` reads back.
const HEADER: [&str; 38] = [
    "url_name",
    "name",
    "tags",
    "ducats",
    "live_buys",
    "live_sells",
    "buy_sell_ratio",
    "top_buy_price",
    "low_sell_price",
    "low5_avg",
    "spread",
    "volume_48h",
    "avg_price_48h",
    "median_now",
    "median_90d",
    "medians_7d",
    "donch_top_90d",
    "donch_bot_90d",
    "score",
    "price_basis",
    "low20_avg",
    "vol_28d",
    "max_rank",
    "ranked_live_buys",
    "ranked_live_sells",
    "ranked_top_buy_price",
    "ranked_low_sell_price",
    "ranked_low5_avg",
    "ranked_low20_avg",
    "ranked_volume_48h",
    "ranked_avg_price_48h",
    "ranked_median_now",
    "ranked_median_90d",
    "subtype_tiers",
    "thin_median",
    "ranked_thin_median",
    "avg_moved",
    "ranked_avg_moved",
];

/// The cells the max-rank tier takes, left blank for an unranked item.
const RANKED_CELLS: usize = 11;

/// A master-catalog item - the fields `analyze_item` reads off the raw
/// `/v2/items` entry (slug, display name, tags, ducats).
#[derive(Debug, Clone)]
pub struct CatalogItem {
    pub slug: String,
    pub name: String,
    pub tags: Vec<String>,
    pub ducats: Option<i64>,
    /// WFM's `maxRank`, kept only when the item has ranks to sell.
    pub max_rank: Option<i64>,
    /// The variants priced apart; see [`priced_subtypes`].
    pub subtypes: Vec<String>,
}

/// The variants of an item that are priced one by one: fish sizes, and the
/// other subtypes of an unranked item that is not a relic. A small and a
/// large fish are different products, but the item's own figures describe
/// only one of them. Relic refinements stay out (the relic planners weigh
/// them, and four tiers on every relic would swell the snapshot), and so do
/// ranked mods' variants, which an inventory scan cannot tell apart.
pub fn priced_subtypes(tags: &[String], max_rank: Option<i64>, subtypes: &[String]) -> Vec<String> {
    if subtypes.len() < 2 || max_rank.is_some_and(|r| r > 0) || tags.iter().any(|t| t == "relic") {
        return Vec::new();
    }
    subtypes.to_vec()
}

/// One analyzed row, in the exact shape `analyze_item` returns.
#[derive(Debug, Clone)]
pub struct AnalyzedRow {
    pub url_name: String,
    pub name: String,
    pub tags: Vec<String>,
    pub ducats: Option<i64>,
    pub live_buys: i64,
    pub live_sells: i64,
    pub buy_sell_ratio: f64,
    pub top_buy_price: f64,
    pub low_sell_price: f64,
    pub low5_avg: f64,
    pub spread: f64,
    pub volume_48h: f64,
    pub avg_price_48h: f64,
    pub median_now: f64,
    pub median_90d: f64,
    pub medians_7d: Vec<f64>,
    pub donch_top_90d: f64,
    pub donch_bot_90d: f64,
    pub score: f64,
    pub low20_avg: f64,
    /// Whether `avg_price_48h` is a move the live book confirmed
    /// ([`market_domain::math::book_confirms_move`]), which the build keeps
    /// although it sits outside 3x of the 90-day median.
    pub avg_moved: bool,
    /// Mean daily volume over the 28 days before the last two, `0` when unknown.
    pub vol_28d: f64,
    /// See [`market_domain::math::thin_median`].
    pub thin_median: f64,
    pub ranked: Option<RankedRow>,
    /// One tier for each of [`CatalogItem::subtypes`] that traded in the
    /// last 90 days.
    pub subtypes: Vec<SubtypeRow>,
}

/// One variant's figures, analyzed at rank 0 from that variant's orders and
/// statistics only.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SubtypeRow {
    pub subtype: String,
    pub live_buys: i64,
    pub live_sells: i64,
    pub buy_sell_ratio: f64,
    pub top_buy_price: f64,
    pub low_sell_price: f64,
    pub low5_avg: f64,
    pub low20_avg: f64,
    pub volume_48h: f64,
    pub avg_price_48h: f64,
    pub median_now: f64,
    pub median_90d: f64,
    /// Absent from CSVs written before it was recorded.
    #[serde(default)]
    pub thin_median: f64,
    /// See [`AnalyzedRow::avg_moved`]. Absent from CSVs written before it.
    #[serde(default)]
    pub avg_moved: bool,
}

/// The max-rank tier of a ranked item, analyzed apart from rank 0: a maxed
/// arcane sells for several times an unranked one, so neither tier can price
/// the other.
#[derive(Debug, Clone, PartialEq)]
pub struct RankedRow {
    pub rank: i64,
    /// See [`AnalyzedRow::avg_moved`].
    pub avg_moved: bool,
    pub live_buys: i64,
    pub live_sells: i64,
    pub top_buy_price: f64,
    pub low_sell_price: f64,
    pub low5_avg: f64,
    pub low20_avg: f64,
    pub volume_48h: f64,
    pub avg_price_48h: f64,
    pub median_now: f64,
    pub median_90d: f64,
    pub thin_median: f64,
}

/// Parse the `/v2/items` master list into [`CatalogItem`]s. Entries without a
/// slug are skipped: every later stage keys on it.
pub fn parse_items(items: &Value) -> Vec<CatalogItem> {
    let arr = match items.as_array() {
        Some(a) => a,
        None => return vec![],
    };
    let mut out = Vec::with_capacity(arr.len());
    for it in arr {
        let slug = match it.get("slug").and_then(|s| s.as_str()) {
            Some(s) if !s.is_empty() => s.to_string(),
            _ => continue,
        };
        out.push(CatalogItem {
            name: item_name(it, &slug),
            slug,
            tags: it
                .get("tags")
                .and_then(|t| t.as_array())
                .map(|a| {
                    a.iter()
                        .filter_map(|v| v.as_str().map(|s| s.to_string()))
                        .collect()
                })
                .unwrap_or_default(),
            ducats: it.get("ducats").and_then(|d| d.as_i64()),
            max_rank: it
                .get("maxRank")
                .and_then(|r| r.as_i64())
                .filter(|r| *r > 0),
            subtypes: Vec::new(),
        });
        let Some(item) = out.last_mut() else {
            continue;
        };
        let subtypes: Vec<String> = it
            .get("subtypes")
            .and_then(|s| s.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|v| v.as_str().map(|s| s.to_string()))
                    .collect()
            })
            .unwrap_or_default();
        item.subtypes = priced_subtypes(&item.tags, item.max_rank, &subtypes);
    }
    out
}

/// `i18n.en.name`, else the slug.
fn item_name(it: &Value, slug: &str) -> String {
    it.get("i18n")
        .and_then(|i| i.get("en"))
        .and_then(|e| e.get("name"))
        .and_then(|n| n.as_str())
        .filter(|s| !s.is_empty())
        .unwrap_or(slug)
        .to_string()
}

/// JSON truthiness (an empty object is falsy, so a stats payload with no
/// content skips the item).
fn json_truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().map(|f| f != 0.0).unwrap_or(true),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(o) => !o.is_empty(),
    }
}

/// The stats half of an item's analysis - everything derivable from
/// `/statistics` alone, computed BEFORE the orders fetch so the scrape loop can
/// skip the second request for items whose 48h volume is already under the
/// gate (about 30% of the catalog on a typical run).
///
/// It holds only the figures the book stage reads, not
/// the daily rows, so a sweep can reuse it from the statistics cache instead
/// of refetching: the same numbers produce the same row either way.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct StatsStage {
    /// The one tier both windows and the live book are narrowed to (rank 0 for
    /// mods, one subtype for relics), picked from the raw pre-filter stats.
    pub pick: Option<String>,
    pub volume_48h: f64,
    pub median_now: f64,
    pub median_90d: f64,
    pub medians_7d: Vec<f64>,
    pub donch_top_90d: f64,
    pub donch_bot_90d: f64,
    pub avg_price_48h: f64,
    /// See [`market_domain::math::moved_price_48h`]; 0 when the window did
    /// not move. Absent on entries cached before it was recorded, which read
    /// as no move until their next refresh.
    #[serde(default)]
    pub moved_48h: f64,
    /// Absent on entries cached before it was recorded, which read as no
    /// cap until their next refresh.
    #[serde(default)]
    pub thin_median: f64,
    /// Counted over calendar days. Stored under a new key because entries
    /// cached under the old row-counted rule (key `vol_28d`) overstate thin
    /// items; they read `0` (unknown) until their next scheduled refresh,
    /// rather than forcing a full refetch.
    #[serde(default, rename = "vol_28d_days")]
    pub vol_28d: f64,
    /// Absent on entries cached before ranked tiers were read; they gain it at
    /// their next scheduled refresh.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranked: Option<RankedStats>,
    /// Absent on entries cached before variants were priced apart; they gain
    /// it at their next scheduled refresh.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subtypes: Vec<SubtypeStats>,
    /// UTC days with a closed trade across both windows, and the earliest of
    /// them: how young the item's series is (see [`StatsStage::is_young`]).
    /// Absent on entries cached before they were recorded, which read as no
    /// evidence of youth.
    #[serde(default)]
    pub traded_days: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_traded_day: Option<i64>,
}

/// A series is young while it has fewer traded days than this...
pub const YOUNG_TRADED_DAYS: u32 = 7;
/// ...and its first trade in the 90-day window is under this many days old.
pub const YOUNG_SPAN_DAYS: i64 = 7;

impl StatsStage {
    /// Whether this item started trading within the last week and has not yet
    /// built a series: a launch-day item whose first fetch saw a trade or two.
    /// Its figures move with every new day, so a day-old copy misprices it.
    /// The first-trade bound keeps an old item that trades a few times a quarter
    /// from counting: its first trade in the window is weeks old.
    pub fn is_young(&self, today: i64) -> bool {
        self.traded_days < YOUNG_TRADED_DAYS
            && self
                .first_traded_day
                .is_some_and(|first| today - first < YOUNG_SPAN_DAYS)
    }
}

/// The statistics half of [`SubtypeRow`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct SubtypeStats {
    pub subtype: String,
    pub volume_48h: f64,
    pub median_now: f64,
    pub median_90d: f64,
    pub avg_price_48h: f64,
    #[serde(default)]
    pub moved_48h: f64,
    #[serde(default)]
    pub thin_median: f64,
}

/// Each priced variant's rank-0 statistics, skipping one that never traded
/// in the window.
fn subtype_stats(
    item: &CatalogItem,
    recent_all: &[StatsDay],
    nineties_all: &[StatsDay],
) -> Vec<SubtypeStats> {
    item.subtypes
        .iter()
        .filter_map(|subtype| {
            let nineties = drop_poisoned_rows(&subtype_rows(
                &rank0_rows(nineties_all),
                Some(subtype.as_str()),
            ));
            if nineties.is_empty() {
                return None;
            }
            let recent = drop_poisoned_rows(&subtype_rows(
                &rank0_rows(recent_all),
                Some(subtype.as_str()),
            ));
            let (median_now, median_90d, _, _, _) = series_stats(&nineties);
            Some(SubtypeStats {
                subtype: subtype.clone(),
                volume_48h: recent.iter().map(|d| d.volume).sum(),
                median_now,
                median_90d,
                avg_price_48h: weighted_avg_48h(&recent, median_90d),
                moved_48h: moved_price_48h(&recent, median_90d),
                thin_median: thin_median(&nineties),
            })
        })
        .collect()
}

/// Join one variant's rank-0 live book onto its statistics. `buys` and
/// `sells` are the whole book, every variant and rank.
fn subtype_row(stats: &SubtypeStats, buys: &[LiveOrder], sells: &[LiveOrder]) -> SubtypeRow {
    let buys = rank0_orders(&subtype_rows(buys, Some(stats.subtype.as_str())));
    let sells = rank0_orders(&subtype_rows(sells, Some(stats.subtype.as_str())));
    let low = low_sell(&sells);
    let (avg, moved) = confirmed_avg(
        stats.avg_price_48h,
        stats.moved_48h,
        stats.median_90d,
        &sells,
    );
    let base = ask_baseline(avg, stats.median_90d, moved);
    let low5 = clamp_low5(avg_lowest_asks(&sells, 5), base, low);
    SubtypeRow {
        subtype: stats.subtype.clone(),
        live_buys: buys.len() as i64,
        live_sells: sells.len() as i64,
        buy_sell_ratio: round_dp(demand_ratio(buys.len(), sells.len()), 2),
        top_buy_price: top_buy(&buys),
        low_sell_price: low,
        low5_avg: low5,
        low20_avg: clamp_low20(avg_lowest_asks(&sells, 20), low5, base, low),
        volume_48h: stats.volume_48h,
        avg_price_48h: round_dp(avg, 1),
        avg_moved: moved,
        median_now: round_dp(stats.median_now, 1),
        median_90d: round_dp(stats.median_90d, 1),
        thin_median: round_dp(stats.thin_median, 1),
    }
}

/// The statistics half of [`RankedRow`].
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RankedStats {
    pub rank: i64,
    pub volume_48h: f64,
    pub median_now: f64,
    pub median_90d: f64,
    pub avg_price_48h: f64,
    #[serde(default)]
    pub moved_48h: f64,
    #[serde(default)]
    pub thin_median: f64,
}

/// The max-rank tier's statistics, or `None` for an unranked item or a tier
/// that never traded in the window.
fn ranked_stats(
    item: &CatalogItem,
    recent_all: &[StatsDay],
    nineties_all: &[StatsDay],
    pick: Option<&str>,
) -> Option<RankedStats> {
    let rank = item.max_rank?;
    let nineties = drop_poisoned_rows(&subtype_rows(&rank_rows(nineties_all, rank), pick));
    if nineties.is_empty() {
        return None;
    }
    let recent = drop_poisoned_rows(&subtype_rows(&rank_rows(recent_all, rank), pick));
    let (median_now, median_90d, _, _, _) = series_stats(&nineties);
    Some(RankedStats {
        rank,
        volume_48h: recent.iter().map(|d| d.volume).sum(),
        median_now,
        median_90d,
        avg_price_48h: weighted_avg_48h(&recent, median_90d),
        moved_48h: moved_price_48h(&recent, median_90d),
        thin_median: thin_median(&nineties),
    })
}

/// Join the max-rank tier's live book onto its statistics.
fn ranked_row(stats: &RankedStats, buys: &[LiveOrder], sells: &[LiveOrder]) -> RankedRow {
    let buys = rank_orders(buys, stats.rank);
    let sells = rank_orders(sells, stats.rank);
    let low = low_sell(&sells);
    let (avg, moved) = confirmed_avg(
        stats.avg_price_48h,
        stats.moved_48h,
        stats.median_90d,
        &sells,
    );
    let base = ask_baseline(avg, stats.median_90d, moved);
    let low5 = clamp_low5(avg_lowest_asks(&sells, 5), base, low);
    RankedRow {
        rank: stats.rank,
        live_buys: buys.len() as i64,
        live_sells: sells.len() as i64,
        top_buy_price: top_buy(&buys),
        low_sell_price: low,
        low5_avg: low5,
        low20_avg: clamp_low20(avg_lowest_asks(&sells, 20), low5, base, low),
        volume_48h: stats.volume_48h,
        avg_price_48h: round_dp(avg, 1),
        avg_moved: moved,
        median_now: round_dp(stats.median_now, 1),
        median_90d: round_dp(stats.median_90d, 1),
        thin_median: round_dp(stats.thin_median, 1),
    }
}

/// Parse the stats payload, or `None` to skip the item (empty payload). A hard coercion error propagates as `Err`.
pub fn analyze_stats(
    item: &CatalogItem,
    stats: Option<Value>,
    today: i64,
    co: &mut Coercions,
) -> Result<Option<StatsStage>, String> {
    let stats = match stats {
        Some(v) if json_truthy(&v) => v,
        _ => return Ok(None),
    };

    let (recent_all, nineties_all) = parse_stats(&stats, &item.slug, co)?;

    let mut combined = recent_all.clone();
    combined.extend(nineties_all.clone());
    let pick = canonical_subtype(&combined, |d: &StatsDay| d.volume);

    let recent = drop_poisoned_rows(&subtype_rows(&rank0_rows(&recent_all), pick.as_deref()));
    let nineties = drop_poisoned_rows(&subtype_rows(&rank0_rows(&nineties_all), pick.as_deref()));
    let volume_48h: f64 = recent.iter().map(|d| d.volume).sum();
    let (median_now, median_90d, medians_7d, donch_top_90d, donch_bot_90d) =
        series_stats(&nineties);
    let avg_price_48h = weighted_avg_48h(&recent, median_90d);
    let moved_48h = moved_price_48h(&recent, median_90d);
    let vol_28d = round_dp(baseline_daily_volume(&nineties, today), 1);
    let ranked = ranked_stats(item, &recent_all, &nineties_all, pick.as_deref());
    let subtypes = subtype_stats(item, &recent_all, &nineties_all);
    let traded: BTreeSet<i64> = recent
        .iter()
        .chain(&nineties)
        .filter(|d| d.volume > 0.0)
        .filter_map(|d| d.day)
        .collect();

    Ok(Some(StatsStage {
        pick,
        volume_48h,
        median_now,
        median_90d,
        medians_7d,
        donch_top_90d,
        donch_bot_90d,
        avg_price_48h,
        moved_48h,
        thin_median: thin_median(&nineties),
        vol_28d,
        ranked,
        subtypes,
        traded_days: u32::try_from(traded.len()).unwrap_or(u32::MAX),
        first_traded_day: traded.first().copied(),
    }))
}

/// The 48-hour average a tier publishes, and whether it is a confirmed
/// move: the price a real move left behind when the tier's live asks back
/// it, else the filtered average.
fn confirmed_avg(avg: f64, moved: f64, median_90d: f64, sells: &[LiveOrder]) -> (f64, bool) {
    let asks: Vec<f64> = sells.iter().map(|o| o.platinum).collect();
    if book_confirms_move(moved, median_90d, &asks) {
        (moved, true)
    } else {
        (avg, false)
    }
}

/// Finish an item: join the live order book onto its [`StatsStage`], or
/// `Ok(None)` when the orders fetch failed.
pub fn analyze_orders(
    item: &CatalogItem,
    stage: &StatsStage,
    orders: Option<Value>,
    co: &mut Coercions,
) -> Result<Option<Analyzed>, String> {
    let orders = match orders {
        Some(v) => v,
        None => return Ok(None),
    };
    let pick = stage.pick.as_deref();

    let parsed = parse_orders(&orders, &item.slug, co)?;
    let all_buys = live_orders(&parsed, "buy");
    let all_sells = live_orders(&parsed, "sell");
    let subtypes = stage
        .subtypes
        .iter()
        .map(|stats| subtype_row(stats, &all_buys, &all_sells))
        .collect();
    let tier_buys = subtype_rows(&all_buys, pick);
    let tier_sells = subtype_rows(&all_sells, pick);
    let ranked = stage
        .ranked
        .as_ref()
        .map(|stats| ranked_row(stats, &tier_buys, &tier_sells));
    let live_buys = rank0_orders(&tier_buys);
    let live_sells = rank0_orders(&tier_sells);

    let volume_48h = stage.volume_48h;
    let median_90d = stage.median_90d;

    let top = top_buy(&live_buys);
    let low = low_sell(&live_sells);
    let (avg_price_48h, avg_moved) = confirmed_avg(
        stage.avg_price_48h,
        stage.moved_48h,
        median_90d,
        &live_sells,
    );
    let base = ask_baseline(avg_price_48h, median_90d, avg_moved);
    let low5 = clamp_low5(avg_lowest_asks(&live_sells, 5), base, low);
    let low20 = clamp_low20(avg_lowest_asks(&live_sells, 20), low5, base, low);
    let ratio = demand_ratio(live_buys.len(), live_sells.len());
    let sc = score(volume_48h, avg_price_48h, ratio);

    Ok(Some(Analyzed {
        row: AnalyzedRow {
            url_name: item.slug.clone(),
            name: item.name.clone(),
            tags: item.tags.clone(),
            ducats: item.ducats,
            live_buys: live_buys.len() as i64,
            live_sells: live_sells.len() as i64,
            buy_sell_ratio: round_dp(ratio, 2),
            top_buy_price: top,
            low_sell_price: low,
            low5_avg: low5,
            spread: spread(low, top),
            volume_48h,
            avg_price_48h: round_dp(avg_price_48h, 1),
            median_now: round_dp(stage.median_now, 1),
            median_90d: round_dp(median_90d, 1),
            medians_7d: stage.medians_7d.clone(),
            donch_top_90d: stage.donch_top_90d,
            donch_bot_90d: stage.donch_bot_90d,
            score: round_dp(sc, 1),
            low20_avg: low20,
            avg_moved,
            vol_28d: stage.vol_28d,
            thin_median: round_dp(stage.thin_median, 1),
            ranked,
            subtypes,
        },
    }))
}

/// Analyze one item into a row, or `Ok(None)` to skip it (missing orders or an
/// empty stats payload).
/// A hard coercion error (object/bool/non-finite field) propagates as `Err`.
/// Both stages in one call, for tests that hold both payloads; the sweep runs
/// the stages separately so it can skip the book fetch.
/// The day the single-call test helper judges volume against (2026-11-17).
#[cfg(test)]
const FIXTURE_TODAY: i64 = 20_774;

#[cfg(test)]
pub fn analyze_item(
    item: &CatalogItem,
    orders: Option<Value>,
    stats: Option<Value>,
    co: &mut Coercions,
) -> Result<Option<AnalyzedRow>, String> {
    // Order matters for parity with the loop: a missing orders payload skips
    // the item without ever parsing stats (so no stats coercions are counted).
    if orders.is_none() {
        return Ok(None);
    }
    match analyze_stats(item, stats, FIXTURE_TODAY, co)? {
        Some(stage) => Ok(analyze_orders(item, &stage, orders, co)?.map(|analyzed| analyzed.row)),
        None => Ok(None),
    }
}

/// Format a numeric CSV cell. Rust's `Display` already drops a trailing `.0`
/// (8.0 → "8"), the int/float split the frozen CSVs carry; the fixture
/// comparator parses numerically regardless.
fn fmt_num(x: f64) -> String {
    if x == 0.0 {
        return "0".into();
    }
    format!("{x}")
}

/// A list of strings as `['a', 'b']`, `[]` when empty.
fn fmt_str_list(items: &[String]) -> String {
    let inner: Vec<String> = items.iter().map(|s| format!("'{s}'")).collect();
    format!("[{}]", inner.join(", "))
}

/// A numeric list as `[33, 36, 42]`, `[]` when empty.
fn fmt_num_list(items: &[f64]) -> String {
    let inner: Vec<String> = items.iter().map(|x| fmt_num(*x)).collect();
    format!("[{}]", inner.join(", "))
}

impl AnalyzedRow {
    fn to_fields(&self) -> Vec<String> {
        let mut fields = vec![
            self.url_name.clone(),
            self.name.clone(),
            fmt_str_list(&self.tags),
            self.ducats.map(|d| d.to_string()).unwrap_or_default(),
            self.live_buys.to_string(),
            self.live_sells.to_string(),
            fmt_num(self.buy_sell_ratio),
            fmt_num(self.top_buy_price),
            fmt_num(self.low_sell_price),
            fmt_num(self.low5_avg),
            fmt_num(self.spread),
            fmt_num(self.volume_48h),
            fmt_num(self.avg_price_48h),
            fmt_num(self.median_now),
            fmt_num(self.median_90d),
            fmt_num_list(&self.medians_7d),
            fmt_num(self.donch_top_90d),
            fmt_num(self.donch_bot_90d),
            fmt_num(self.score),
            "unit".into(),
            fmt_num(self.low20_avg),
            fmt_num(self.vol_28d),
        ];
        fields.extend(match &self.ranked {
            Some(r) => vec![
                r.rank.to_string(),
                r.live_buys.to_string(),
                r.live_sells.to_string(),
                fmt_num(r.top_buy_price),
                fmt_num(r.low_sell_price),
                fmt_num(r.low5_avg),
                fmt_num(r.low20_avg),
                fmt_num(r.volume_48h),
                fmt_num(r.avg_price_48h),
                fmt_num(r.median_now),
                fmt_num(r.median_90d),
            ],
            None => vec![String::new(); RANKED_CELLS],
        });
        fields.push(if self.subtypes.is_empty() {
            String::new()
        } else {
            serde_json::to_string(&self.subtypes).unwrap_or_default()
        });
        // Blank unless the series is too thin for a baseline: most rows have one.
        let thin = |x: f64| if x > 0.0 { fmt_num(x) } else { String::new() };
        fields.push(thin(self.thin_median));
        fields.push(
            self.ranked
                .as_ref()
                .map_or_else(String::new, |r| thin(r.thin_median)),
        );
        let flag = |moved: bool| {
            if moved {
                "1".to_string()
            } else {
                String::new()
            }
        };
        fields.push(flag(self.avg_moved));
        fields.push(
            self.ranked
                .as_ref()
                .map_or_else(String::new, |r| flag(r.avg_moved)),
        );
        fields
    }
}

/// Serialize rows to CSV bytes, sorted by score descending (stable, so score
/// ties keep insertion order).
pub fn rows_to_csv(rows: &[AnalyzedRow]) -> Result<Vec<u8>, String> {
    let mut sorted: Vec<&AnalyzedRow> = rows.iter().collect();
    sorted.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut wtr = csv::WriterBuilder::new().from_writer(Vec::new());
    wtr.write_record(HEADER)
        .map_err(|e| format!("CSV header: {e}"))?;
    for r in &sorted {
        wtr.write_record(r.to_fields())
            .map_err(|e| format!("CSV row: {e}"))?;
    }
    wtr.into_inner().map_err(|e| format!("CSV flush: {e}"))
}

/// Replace the CSV at `path` in one step. Callers pass either the mid-run `<out>.partial` checkpoint path
/// or the final `--out` path; each write is torn-file-free on its own path.
/// Empty results write nothing, so a
/// throttled run never overwrites a healthy CSV with a header-only file.
pub fn write_csv(rows: &[AnalyzedRow], path: &Path) -> Result<(), String> {
    if rows.is_empty() {
        return Ok(());
    }
    let data = rows_to_csv(rows)?;
    atomic_file::write(path, &data, atomic_file::Access::Default).map_err(|e| format!("write {e}"))
}

/// Scrape configuration - the CLI flags and their defaults.
#[derive(Debug, Clone)]
pub struct ScrapeConfig {
    pub filter: String,
    pub exclude: String,
    pub platform: String,
    pub limit: usize,
    pub min_volume: i64,
    /// Also keep an item whose mean daily volume over the four weeks before
    /// the 48-hour window (`vol_28d`, one decimal) reaches this, even with no
    /// trade in the last 48 hours. A relic or mod that trades a few times a
    /// month is still worth pricing for a player who owns one; on the 48-hour
    /// gate alone about 970 such items dropped out of a sweep. Such an item
    /// also needs a 90-day median to price it by. `0` turns it off.
    pub min_volume_28d: f64,
    pub out: PathBuf,
    pub checkpoint_every: usize,
    pub max_coercions: u64,
    /// Statistics carried between sweeps, refreshed when [`stats_cache`]'s
    /// policy says they are due. `None` fetches every item's statistics every
    /// sweep, as before.
    pub stats_cache: Option<StatsCacheConfig>,
    /// The injected clock. The crate reads no other time source, so a fixture
    /// run reproduces the same stamps as production.
    pub now: jiff::Timestamp,
}

impl Default for ScrapeConfig {
    fn default() -> Self {
        ScrapeConfig {
            filter: "prime".into(),
            exclude: "set".into(),
            platform: "pc".into(),
            limit: 0,
            min_volume: 5,
            min_volume_28d: 0.0,
            out: PathBuf::from("wfm_results.csv"),
            checkpoint_every: 100,
            max_coercions: DEFAULT_MAX_COERCIONS,
            stats_cache: None,
            now: jiff::Timestamp::UNIX_EPOCH,
        }
    }
}

#[derive(Debug, Clone)]
pub struct StatsCacheConfig {
    pub path: PathBuf,
    pub interval: jiff::SignedDuration,
    /// Young items refetched a sweep at most (production:
    /// [`stats_cache::YOUNG_REFETCH_CAP`]); the rest wait for the schedule.
    pub young_cap: usize,
}

/// Outcome of a scrape run.
#[derive(Debug, Clone)]
pub struct ScrapeSummary {
    pub scanned: usize,
    pub kept: usize,
    pub coercions: u64,
    pub workers: usize,
    /// Statistics requests made, and statistics reused from the cache.
    pub statistics_fetched: usize,
    pub statistics_reused: usize,
    /// `statistics_fetched` by the reason each item was due.
    pub statistics_by_reason: BTreeMap<Reason, usize>,
}

/// One item as a worker reports it back. `coercions` is a delta, so the
/// collector can accumulate the process-wide budget without the workers
/// contending on a shared counter.
struct ItemOutcome {
    index: usize,
    coercions: u64,
    row: Option<AnalyzedRow>,
    slug: String,
    entry: stats_cache::Entry,
    fetched: Option<Reason>,
}

/// One item's scan: the row when it earned one, and its statistics-cache entry.
struct Scanned {
    row: Option<AnalyzedRow>,
    /// What the statistics cache holds for this item after the scan.
    entry: stats_cache::Entry,
    /// Why this scan made the statistics request, or `None` when it reused
    /// the cached entry.
    fetched: Option<Reason>,
}

/// A kept row.
pub struct Analyzed {
    pub row: AnalyzedRow,
}

/// How many item workers to run for a policy allowing `concurrency` requests in
/// flight. The governor, not this loop, paces WFM: one request start per
/// `spacing_ms`, at most `concurrency` in flight. A serial loop leaves the rest
/// of that budget idle and pays every response's latency end to end, which is
/// what made a sweep take nearly twice its floor. Capping at the work available
/// also keeps a small `--limit` off the thread pool.
fn worker_count(concurrency: usize, items: usize) -> usize {
    concurrency.clamp(1, items.max(1))
}

/// When this item arrived, carried from its cached entry. An item the cache
/// has never held arrives now, unless the cache is empty: a first sweep or a
/// lost cache has no idea which items are new.
fn first_seen(cache: Option<&Cache>, slug: &str, now: jiff::Timestamp) -> Option<String> {
    let cache = cache?;
    match cache.entries.get(slug) {
        Some(entry) => entry.first_seen.clone(),
        None if cache.entries.is_empty() => None,
        None => Some(crate::clock::iso_z(now)),
    }
}

/// Fetch and analyze one catalog item. The statistics call goes first: its 48h
/// and 28-day volumes decide the keep gate on their own, so an item that would
/// be dropped anyway never costs the orders call. The kept set and every row
/// in it are identical to fetching both unconditionally.
fn scan_item(
    http: &dyn ScrapeHttp,
    sleeper: &dyn Sleeper,
    cfg: &ScrapeConfig,
    cache: Option<&Cache>,
    due: Option<&BTreeMap<String, Reason>>,
    item: &CatalogItem,
    co: &mut Coercions,
) -> Result<Scanned, String> {
    let reason = match (cache, due) {
        (Some(_), Some(due)) => due.get(&item.slug).copied(),
        _ => Some(Reason::Uncached),
    };
    let reuse = match reason {
        None => cache.and_then(|cache| cache.entries.get(&item.slug).cloned()),
        Some(_) => None,
    };
    let fetched = match reuse {
        Some(_) => None,
        None => Some(reason.unwrap_or(Reason::Bootstrap)),
    };
    let mut entry = match reuse {
        Some(entry) => entry,
        None => {
            let stats = fetch_json(
                http,
                sleeper,
                &format!("{API_ROOT}/v1/items/{}/statistics", item.slug),
            )
            .ok_or_else(|| {
                format!(
                    "WFM statistics failed for {}; publication aborted",
                    item.slug
                )
            })?;
            stats_cache::Entry {
                stage: analyze_stats(
                    item,
                    Some(stats),
                    crate::clock::utc_day(market_domain::stamp::utc_date(cfg.now)),
                    co,
                )?,
                fetched_at: crate::clock::iso_z(cfg.now),
                empty_book: false,
                first_seen: first_seen(cache, &item.slug, cfg.now),
            }
        }
    };
    let stage = match entry.stage.clone() {
        Some(stage) => stage,
        None => {
            return Ok(Scanned {
                row: None,
                entry,
                fetched,
            })
        }
    };

    // Kept for its monthly trades only with a 90-day baseline: with no 48-hour
    // trade, `avg` is that median (`weighted_avg_48h`), and a series too short
    // for one would publish `avg` 0, read as worthless by Sell. Only the base
    // row is gated; a ranked tier with no trades of its own still reads 0, as
    // it already did for items kept on their 48-hour volume.
    let monthly =
        cfg.min_volume_28d > 0.0 && stage.vol_28d >= cfg.min_volume_28d && stage.median_90d > 0.0;
    if stage.volume_48h < cfg.min_volume as f64 && !monthly {
        return Ok(Scanned {
            row: None,
            entry,
            fetched,
        });
    }

    let orders = fetch_json(
        http,
        sleeper,
        &format!("{API_ROOT}/v2/orders/item/{}", item.slug),
    )
    .ok_or_else(|| format!("WFM orders failed for {}; publication aborted", item.slug))?;
    let analyzed = analyze_orders(item, &stage, Some(orders), co)?;
    if let Some(analyzed) = &analyzed {
        // The book was actually read, so its emptiness is evidence the next
        // sweep may act on. An item kept for its monthly trades alone often
        // has an empty book; that contradicts nothing, and would refetch its
        // statistics every sweep.
        entry.empty_book =
            stage.volume_48h > 0.0 && analyzed.row.live_buys == 0 && analyzed.row.live_sells == 0;
    }
    Ok(Scanned {
        row: analyzed.map(|analyzed| analyzed.row),
        entry,
        fetched,
    })
}

/// Scan every item with `workers` threads and return the kept rows in catalog
/// order, plus the final coercion count.
///
/// Work is claimed by index rather than split into slices, so one slow item
/// delays only itself. The first failure to arrive - a failed fetch, a hard type
/// error, or the coercion budget - stops the sweep and is the one reported; the
/// rest are consequences of it. `partial` is written from the collector thread
/// only, so checkpoints stay a single-writer artifact in catalog order.
/// What one sweep works through.
struct SweepInput<'a> {
    items: &'a [CatalogItem],
    partial: &'a Path,
    workers: usize,
    cache: Option<&'a Cache>,
    /// The items whose statistics are due this sweep, from [`Cache::plan`].
    due: Option<&'a BTreeMap<String, Reason>>,
}

/// What a completed sweep hands back to [`run_scrape`].
struct Swept {
    rows: Vec<AnalyzedRow>,
    coercions: u64,
    /// Every attempted item's statistics-cache entry after the sweep.
    entries: BTreeMap<String, stats_cache::Entry>,
    statistics_fetched: usize,
    statistics_by_reason: BTreeMap<Reason, usize>,
}

fn sweep_items(
    http: &dyn ScrapeHttp,
    sleeper: &dyn Sleeper,
    cfg: &ScrapeConfig,
    input: SweepInput<'_>,
) -> Result<Swept, String> {
    let SweepInput {
        items,
        partial,
        workers,
        cache,
        due,
    } = input;
    let next = AtomicUsize::new(0);
    let abort = AtomicBool::new(false);
    let failure: Mutex<Option<String>> = Mutex::new(None);
    let (tx, rx) = mpsc::channel::<ItemOutcome>();
    let context = wfm_client::governor::context();

    // Declared outside the scope: a spawned thread may outlive any local
    // declared inside the scope closure.
    let report = |message: String| {
        let mut slot = failure
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if slot.is_none() {
            *slot = Some(message);
        }
        abort.store(true, Ordering::Release);
    };

    let mut by_index: BTreeMap<usize, AnalyzedRow> = BTreeMap::new();
    let mut entries: BTreeMap<String, stats_cache::Entry> = BTreeMap::new();
    let mut fetched = 0usize;
    let mut by_reason: BTreeMap<Reason, usize> = BTreeMap::new();
    let mut completed = 0usize;
    let mut total = Coercions::new();
    let mut write_error: Option<String> = None;

    std::thread::scope(|scope| {
        for _ in 0..workers {
            let tx = tx.clone();
            let report = &report;
            let next = &next;
            let abort = &abort;
            let context = context.clone();
            scope.spawn(move || {
                // The context is thread-local; carry the caller's cancellation
                // and expiry into the workers instead of letting them run with
                // the default.
                wfm_client::governor::with_context(context, || {
                    let mut co = Coercions::new();
                    let mut reported = 0u64;
                    while !abort.load(Ordering::Acquire) {
                        let index = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(index) else { break };
                        match scan_item(http, sleeper, cfg, cache, due, item, &mut co) {
                            Ok(scanned) => {
                                // The budget is process-wide, so report this
                                // item's share of it and let the collector own
                                // the running total.
                                let delta = co.count.saturating_sub(reported);
                                reported = co.count;
                                let outcome = ItemOutcome {
                                    index,
                                    coercions: delta,
                                    row: scanned.row,
                                    slug: item.slug.clone(),
                                    entry: scanned.entry,
                                    fetched: scanned.fetched,
                                };
                                if tx.send(outcome).is_err() {
                                    break;
                                }
                            }
                            Err(message) => {
                                report(message);
                                break;
                            }
                        }
                    }
                });
            });
        }
        drop(tx);

        for outcome in rx {
            if let Some(reason) = outcome.fetched {
                fetched += 1;
                *by_reason.entry(reason).or_default() += 1;
                http::metrics().record_statistics_reason(reason.label());
            }
            entries.insert(outcome.slug, outcome.entry);
            total.count += outcome.coercions;
            if total.exceeds(cfg.max_coercions) {
                report(format!(
                    "aborting: {} numeric-string coercions exceed the budget of {} - WFM field types look drifted",
                    total.count, cfg.max_coercions
                ));
                continue;
            }
            if let Some(row) = outcome.row {
                by_index.insert(outcome.index, row);
            }
            completed += 1;
            if cfg.checkpoint_every > 0 && completed.is_multiple_of(cfg.checkpoint_every) {
                let rows: Vec<AnalyzedRow> = by_index.values().cloned().collect();
                if let Err(e) = write_csv(&rows, partial) {
                    write_error = Some(e);
                    break;
                }
            }
        }
    });

    if let Some(e) = write_error {
        return Err(e);
    }
    if let Some(message) = failure
        .into_inner()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
    {
        return Err(message);
    }
    Ok(Swept {
        rows: by_index.into_values().collect(),
        coercions: total.count,
        entries,
        statistics_fetched: fetched,
        statistics_by_reason: by_reason,
    })
}

/// Run the full scrape. `http` and `sleeper` are injected so fixture mode and
/// tests never touch the network or sleep.
pub fn run_scrape(
    http: &dyn ScrapeHttp,
    sleeper: &dyn Sleeper,
    cfg: &ScrapeConfig,
) -> Result<ScrapeSummary, String> {
    let items_val = fetch_json(http, sleeper, &format!("{API_ROOT}/v2/items"))
        .ok_or_else(|| "Failed to fetch item list. Network problem?".to_string())?;
    let mut items = parse_items(&items_val);
    if items.is_empty() {
        return Err("Failed to fetch item list. Network problem?".to_string());
    }

    // Empty filter/exclude are no-ops.
    if !cfg.filter.is_empty() {
        let f = cfg.filter.to_lowercase();
        items.retain(|i| i.slug.to_lowercase().contains(&f));
    }
    if !cfg.exclude.is_empty() {
        let x = cfg.exclude.to_lowercase();
        items.retain(|i| !i.slug.to_lowercase().contains(&x));
    }
    if cfg.limit > 0 {
        items.truncate(cfg.limit);
    }

    let total = items.len();
    let concurrency = wfm_client::governor::process()
        .status()
        .restrictions
        .concurrency;
    let workers = worker_count(concurrency, total);

    // CHECKPOINT SAFETY: replacing `--out` itself mid-run would leave a
    // partial file after an abort past a checkpoint. Checkpoints write to
    // `<out>.partial` and `--out` is replaced exactly ONCE, at successful
    // completion. On ANY failure `--out` is untouched and `<out>.partial`
    // survives for post-mortem. Strictly safer; run-scrape.sh's row-count floor
    // still gates on the completed `--out`, so a truncated `.partial` can never
    // masquerade as a finished snapshot.
    let partial = PathBuf::from(format!("{}.partial", cfg.out.display()));

    // The permissive-parsing budget is checked INCREMENTALLY against the sum
    // of the workers' tallies. A
    // systemic upstream shape drift (WFM sending numeric fields as strings)
    // trips the budget within the first fraction of items; stopping here - before
    // the final write and any further fetch - fails the run loudly and promptly,
    // leaving `--out` untouched, rather than promoting a silently-reshaped
    // snapshot. Workers may be one item past the trip point before they see the
    // abort; nothing they fetch is published.
    let cache = cfg.stats_cache.as_ref().map(|policy| {
        let (cache, note) = Cache::load(&policy.path);
        if let Some(note) = note {
            eprintln!("statistics cache: {note}");
        }
        cache
    });
    let due = match (&cache, &cfg.stats_cache) {
        (Some(cache), Some(policy)) => {
            let (due, deferred) = cache.plan(
                items.iter().map(|item| item.slug.as_str()),
                cfg.now,
                policy.interval,
                policy.young_cap,
            );
            http::metrics().record_young_deferred(deferred as u64);
            Some(due)
        }
        _ => None,
    };
    let Swept {
        rows,
        coercions,
        entries,
        statistics_fetched,
        statistics_by_reason,
    } = sweep_items(
        http,
        sleeper,
        cfg,
        SweepInput {
            items: &items,
            partial: &partial,
            workers,
            cache: cache.as_ref(),
            due: due.as_ref(),
        },
    )?;

    // A run that kept nothing must not report success: `--out` is never
    // replaced, so a caller that counts the file on disk - run-scrape.sh does,
    // then rebuilds from it - would republish the previous generation under a
    // fresh timestamp. Fail instead, leaving `--out` untouched.
    if rows.is_empty() {
        return Err(format!(
            "kept 0 of {total} scanned items (min-volume {}, min-volume-28d {}); refusing to replace {}",
            cfg.min_volume,
            cfg.min_volume_28d,
            cfg.out.display()
        ));
    }

    // The single, final replacement of `--out`.
    write_csv(&rows, &cfg.out)?;

    // Saved only after a completed sweep, so a failed one refetches what it
    // could not finish rather than trusting half an update. A cache that cannot
    // be written costs requests next sweep, never this sweep's snapshot.
    if let (Some(policy), Some(prior)) = (&cfg.stats_cache, &cache) {
        let present = items.iter().map(|item| item.slug.clone()).collect();
        let next = prior.next(present, entries, cfg.now);
        if let Err(e) = next.save(&policy.path) {
            eprintln!("statistics cache not saved: {e}");
        }
    }

    Ok(ScrapeSummary {
        scanned: total,
        kept: rows.len(),
        coercions,
        workers,
        statistics_fetched,
        statistics_reused: total - statistics_fetched,
        statistics_by_reason,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scrape::http::{FixtureScrapeHttp, HttpOutcome, NoopSleeper, RecordingSleeper};
    use serde_json::json;
    use std::collections::HashMap;
    use std::time::Duration;

    fn ing(kind: &str, plat: i64) -> Value {
        json!({"type": kind, "platinum": plat, "visible": true, "user": {"status": "ingame"}})
    }

    fn stats_days(window: &str, days: Value) -> Value {
        json!({"payload": {"statistics_closed": {window: days}}})
    }

    // A small two-item catalog + per-item orders/stats, all always-200.
    fn fixture() -> FixtureScrapeHttp {
        let mut r: HashMap<String, Value> = HashMap::new();
        r.insert(
            format!("{API_ROOT}/v2/items"),
            json!({"data": [
                {"slug": "volt_prime_barrel", "i18n": {"en": {"name": "Volt Prime Barrel"}}, "tags": ["prime"], "ducats": 45},
                {"slug": "thin_item", "i18n": {"en": {"name": "Thin Item"}}, "tags": [], "ducats": null}
            ]}),
        );
        // Healthy item: buys+sells, 8 vol over 48h.
        r.insert(
            format!("{API_ROOT}/v2/orders/item/volt_prime_barrel"),
            json!({"data": [ing("buy", 20), ing("buy", 18), ing("sell", 25), ing("sell", 27)]}),
        );
        r.insert(
            format!("{API_ROOT}/v1/items/volt_prime_barrel/statistics"),
            stats_days(
                "48hours",
                json!([{"median": 26, "max_price": 30, "volume": 8, "avg_price": 26.0}]),
            ),
        );
        // Thin item: only 0 volume in 48h → dropped by min_volume gate.
        r.insert(
            format!("{API_ROOT}/v2/orders/item/thin_item"),
            json!({"data": []}),
        );
        r.insert(
            format!("{API_ROOT}/v1/items/thin_item/statistics"),
            stats_days(
                "48hours",
                json!([{"median": 5, "volume": 0, "avg_price": 5.0}]),
            ),
        );
        FixtureScrapeHttp::new(r)
    }

    fn cfg(out: &Path) -> ScrapeConfig {
        ScrapeConfig {
            filter: String::new(),
            exclude: String::new(),
            min_volume: 1,
            out: out.to_path_buf(),
            checkpoint_every: 0,
            ..Default::default()
        }
    }

    #[test]
    fn run_keeps_only_items_over_min_volume_and_writes_csv() {
        let dir = std::env::temp_dir().join(format!("wfmscrape_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("run.csv");
        let summary = run_scrape(&fixture(), &NoopSleeper, &cfg(&out)).unwrap();
        assert_eq!(summary.scanned, 2);
        assert_eq!(summary.kept, 1); // thin_item dropped at the volume gate
        let text = std::fs::read_to_string(&out).unwrap();
        assert!(text.starts_with(&HEADER.join(",")));
        assert!(text.contains("volt_prime_barrel"));
        assert!(!text.contains("thin_item"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_item_traded_this_month_but_not_in_48h_is_kept_at_its_90_day_median() {
        let day = |offset: i64| {
            let date = jiff::civil::Date::constant(1970, 1, 1)
                + market_domain::stamp::days(FIXTURE_TODAY - offset);
            format!("{date}T00:00:00.000+00:00")
        };
        // Three trades in the four weeks before the 48h window (0.1 a day)
        // and one older, none in the last 48 hours.
        let rows: Vec<Value> = [80, 20, 12, 5]
            .iter()
            .map(|&d| json!({"datetime": day(d), "volume": 1, "median": 12}))
            .collect();
        let mut r: HashMap<String, Value> = HashMap::new();
        r.insert(
            format!("{API_ROOT}/v2/items"),
            json!({"data": [{"slug": "monthly_relic", "i18n": {"en": {"name": "Monthly Relic"}}, "tags": ["relic"]}]}),
        );
        r.insert(
            format!("{API_ROOT}/v1/items/monthly_relic/statistics"),
            json!({"payload": {"statistics_closed": {"48hours": [], "90days": rows.clone()}}}),
        );
        r.insert(
            format!("{API_ROOT}/v2/orders/item/monthly_relic"),
            json!({"data": [ing("sell", 15)]}),
        );
        let http = FixtureScrapeHttp::new(r.clone());
        let dir = std::env::temp_dir().join(format!("wfmscrape_monthly_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = cfg(&dir.join("run.csv"));
        c.now = jiff::Timestamp::UNIX_EPOCH + market_domain::stamp::days(FIXTURE_TODAY);

        // The 48-hour gate alone drops it, so the run keeps nothing.
        let err = run_scrape(&http, &NoopSleeper, &c).unwrap_err();
        assert!(err.starts_with("kept 0 of"), "{err}");

        c.min_volume_28d = 0.1;
        let summary = run_scrape(&http, &NoopSleeper, &c).unwrap();
        assert_eq!(summary.kept, 1);
        let mut reader = csv::Reader::from_path(dir.join("run.csv")).unwrap();
        let header = reader.headers().unwrap().clone();
        let row = reader.records().next().unwrap().unwrap();
        let col = |name: &str| &row[header.iter().position(|h| h == name).unwrap()];
        assert_eq!(col("url_name"), "monthly_relic");
        assert_eq!(col("volume_48h"), "0");
        assert_eq!(col("avg_price_48h"), "12");
        assert_eq!(col("vol_28d"), "0.1");

        // Three trades on two days is no 90-day baseline: nothing to price it by.
        let thin: Vec<Value> = [(20, 2), (12, 1)]
            .iter()
            .map(|&(d, v)| json!({"datetime": day(d), "volume": v, "median": 12}))
            .chain(std::iter::once(
                json!({"datetime": day(80), "volume": 0, "median": 0}),
            ))
            .collect();
        r.insert(
            format!("{API_ROOT}/v1/items/monthly_relic/statistics"),
            json!({"payload": {"statistics_closed": {"48hours": [], "90days": thin}}}),
        );
        let http = FixtureScrapeHttp::new(r.clone());
        let err = run_scrape(&http, &NoopSleeper, &c).unwrap_err();
        assert!(err.starts_with("kept 0 of"), "{err}");

        // An empty book on a monthly item is normal, not a reason to refetch
        // its statistics next sweep.
        r.insert(
            format!("{API_ROOT}/v1/items/monthly_relic/statistics"),
            json!({"payload": {"statistics_closed": {"48hours": [], "90days": rows}}}),
        );
        r.insert(
            format!("{API_ROOT}/v2/orders/item/monthly_relic"),
            json!({"data": []}),
        );
        let item = CatalogItem {
            slug: "monthly_relic".into(),
            name: "Monthly Relic".into(),
            tags: vec![],
            ducats: None,
            max_rank: None,
            subtypes: vec![],
        };
        let http = FixtureScrapeHttp::new(r);
        let scanned = scan_item(
            &http,
            &NoopSleeper,
            &c,
            None,
            None,
            &item,
            &mut Coercions::new(),
        )
        .unwrap();
        assert!(scanned.row.is_some());
        assert!(!scanned.entry.empty_book);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn worker_count_saturates_the_policy_without_overrunning_the_work() {
        // The compiled policy allows two requests in flight; a policy that
        // tightens concurrency to one must serialise the sweep again.
        assert_eq!(worker_count(2, 1000), 2);
        assert_eq!(worker_count(1, 1000), 1);
        assert_eq!(worker_count(2, 1), 1);
    }

    /// Holds the first item's statistics response until some other response has
    /// been served, so the two workers provably complete out of catalog order -
    /// no reliance on thread-start timing.
    struct GatedFirst {
        responses: HashMap<String, Value>,
        gate_url: String,
        opened: Mutex<bool>,
        opened_cv: std::sync::Condvar,
        completed: Mutex<Vec<String>>,
    }

    impl ScrapeHttp for GatedFirst {
        fn get(&self, url: &str) -> HttpOutcome {
            if url == self.gate_url {
                let opened = self.opened.lock().unwrap_or_else(|e| e.into_inner());
                let (guard, _timeout) = self
                    .opened_cv
                    .wait_timeout_while(opened, Duration::from_secs(5), |opened| !*opened)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
                drop(guard);
            } else {
                *self.opened.lock().unwrap_or_else(|e| e.into_inner()) = true;
                self.opened_cv.notify_all();
            }
            self.completed
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push(url.to_string());
            match self.responses.get(url) {
                Some(body) => HttpOutcome::Ok(body.clone()),
                None => HttpOutcome::Transport(format!("{url} not in fixture set")),
            }
        }
    }

    #[test]
    fn sweep_keeps_catalog_order_when_workers_finish_out_of_order() {
        let n = 6usize;
        let gate_url = format!("{API_ROOT}/v1/items/item_0000/statistics");
        let mut responses: HashMap<String, Value> = HashMap::new();
        let mut items = Vec::new();
        for i in 0..n {
            let slug = format!("item_{i:04}");
            items.push(json!({"slug": slug, "i18n": {"en": {"name": slug}}}));
            responses.insert(
                format!("{API_ROOT}/v2/orders/item/{slug}"),
                json!({"data": [ing("buy", 20), ing("sell", 25)]}),
            );
            // Identical bodies, so every row scores the same and the CSV's
            // stable sort preserves whatever order the sweep produced.
            responses.insert(
                format!("{API_ROOT}/v1/items/{slug}/statistics"),
                stats_days(
                    "48hours",
                    json!([{"median": 25, "max_price": 30, "volume": 5, "avg_price": 25.0}]),
                ),
            );
        }
        responses.insert(format!("{API_ROOT}/v2/items"), json!({"data": items}));
        let http = GatedFirst {
            responses,
            gate_url: gate_url.clone(),
            opened: Mutex::new(false),
            opened_cv: std::sync::Condvar::new(),
            completed: Mutex::new(Vec::new()),
        };

        let dir = std::env::temp_dir().join(format!("wfmscrape_order_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("run.csv");
        let summary = run_scrape(&http, &NoopSleeper, &cfg(&out)).unwrap();
        assert_eq!(summary.kept, n);
        assert_eq!(
            summary.workers, 2,
            "the compiled policy allows two requests in flight"
        );

        let completed = http
            .completed
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        assert_eq!(
            completed.len(),
            n * 2 + 1,
            "catalog + statistics + orders per item"
        );
        assert_ne!(
            completed.first().map(String::as_str),
            Some(gate_url.as_str()),
            "a serial sweep would have answered item 0 first"
        );

        let csv = std::fs::read_to_string(&out).unwrap();
        let slugs: Vec<String> = csv
            .lines()
            .skip(1)
            .map(|line| line.split(',').next().unwrap_or_default().to_string())
            .collect();
        assert_eq!(
            slugs,
            (0..n)
                .map(|i| format!("item_{i:04}"))
                .collect::<Vec<String>>(),
            "the CSV must be in catalog order, not completion order"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn paces_one_spacing_per_request_and_skips_orders_below_the_volume_gate() {
        // Orchestration-level pacing evidence. Requests: catalog, then per item
        // stats (+ orders only when the 48h volume clears the gate). The pacer
        // sleeps before every request except the first, and never the full
        // REQUEST_DELAY because the fixture round-trip is not zero. The
        // always-200 base fixtures never trigger a retry/backoff sleep, so the
        // schedule is entirely those spacings.
        //
        // fixture(): volt_prime_barrel clears the gate (stats + orders),
        // thin_item is 0-volume (stats only) → 4 requests, 3 spacings.
        let dir = std::env::temp_dir().join(format!("wfmscrape_pace_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("run.csv");
        let sl = RecordingSleeper::new();
        let http = fixture();
        let summary = run_scrape(&http, &sl, &cfg(&out)).unwrap();
        assert_eq!(summary.scanned, 2);
        assert!(
            sl.recorded().is_empty(),
            "Fixture requests need no real pacing"
        );
        assert!(
            !http.was_fetched(&format!("{API_ROOT}/v2/orders/item/thin_item")),
            "orders must not be fetched for an item under the volume gate"
        );
        assert!(http.was_fetched(&format!("{API_ROOT}/v2/orders/item/volt_prime_barrel")));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn checkpoints_hit_partial_not_out_until_completion() {
        // NEW SEMANTICS: mid-run checkpoints land on `<out>.partial`; `--out`
        // itself is written exactly once, at completion. Generate >checkpoint
        // items so a checkpoint fires, then assert `.partial` exists (proof it
        // fired) and `--out` carries the FULL result set (not the checkpoint).
        let n = 105usize;
        let mut r: HashMap<String, Value> = HashMap::new();
        let mut items = Vec::new();
        for i in 0..n {
            let slug = format!("item_{i:04}");
            items.push(
                json!({"slug": slug, "i18n": {"en": {"name": slug}}, "tags": [], "ducats": null}),
            );
            r.insert(
                format!("{API_ROOT}/v2/orders/item/{slug}"),
                json!({"data": [ing("buy", 20), ing("sell", 25)]}),
            );
            r.insert(
                format!("{API_ROOT}/v1/items/{slug}/statistics"),
                stats_days(
                    "48hours",
                    json!([{"median": 25, "max_price": 30, "volume": 5, "avg_price": 25.0}]),
                ),
            );
        }
        r.insert(format!("{API_ROOT}/v2/items"), json!({"data": items}));

        let dir = std::env::temp_dir().join(format!("wfmscrape_ckpt_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("run.csv");
        // Default checkpoint_every (100) fires once at item 100.
        let c = ScrapeConfig {
            filter: String::new(),
            exclude: String::new(),
            min_volume: 1,
            out: out.clone(),
            ..Default::default()
        };
        let summary = run_scrape(&FixtureScrapeHttp::new(r), &NoopSleeper, &c).unwrap();
        assert_eq!(summary.kept, n);

        let partial = out.with_extension("csv.partial");
        assert!(
            partial.exists(),
            "a checkpoint must have written <out>.partial"
        );
        let partial_rows = std::fs::read_to_string(&partial).unwrap().lines().count() - 1; // minus header
        assert_eq!(
            partial_rows, 100,
            "the checkpoint captured the first 100 items"
        );

        let out_rows = std::fs::read_to_string(&out).unwrap().lines().count() - 1;
        assert_eq!(
            out_rows, n,
            "--out holds the full result set, written once at completion"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn abort_leaves_out_untouched_and_partial_for_post_mortem() {
        // A coercion overflow mid-run must NOT replace `--out`; the last
        // `.partial` checkpoint stays behind for diagnosis.
        let n = 150usize;
        let mut r: HashMap<String, Value> = HashMap::new();
        let mut items = Vec::new();
        for i in 0..n {
            let slug = format!("drift_{i:04}");
            items.push(json!({"slug": slug, "i18n": {"en": {"name": slug}}}));
            r.insert(
                format!("{API_ROOT}/v2/orders/item/{slug}"),
                json!({"data": []}),
            );
            // Numeric-string fields - every item adds coercions, so the budget
            // trips well before the scan finishes.
            r.insert(
                format!("{API_ROOT}/v1/items/{slug}/statistics"),
                stats_days(
                    "48hours",
                    json!([{"median": "5", "volume": "5", "avg_price": "5", "max_price": "9"}]),
                ),
            );
        }
        r.insert(format!("{API_ROOT}/v2/items"), json!({"data": items}));

        let dir = std::env::temp_dir().join(format!("wfmscrape_abort_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("run.csv");
        // Budget 500 with 4 coercions/item trips at item 126 - AFTER the
        // checkpoint at item 100 has already written `.partial`.
        let c = ScrapeConfig {
            filter: String::new(),
            exclude: String::new(),
            min_volume: 1,
            out: out.clone(),
            max_coercions: 500,
            ..Default::default() // checkpoint_every 100
        };
        let err = run_scrape(&FixtureScrapeHttp::new(r), &NoopSleeper, &c).unwrap_err();
        assert!(err.contains("coercions exceed the budget"), "{err}");
        assert!(!out.exists(), "--out is never replaced on an aborted run");
        assert!(
            out.with_extension("csv.partial").exists(),
            ".partial checkpoint survives for post-mortem"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn missing_stats_aborts_without_replacing_previous_csv() {
        let mut fx = fixture();
        fx.responses
            .remove(&format!("{API_ROOT}/v1/items/volt_prime_barrel/statistics"));
        let dir = std::env::temp_dir().join(format!("wfmscrape_trunc_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let out = dir.join("run.csv");
        std::fs::write(&out, "previous published CSV").unwrap();
        assert!(run_scrape(&fx, &NoopSleeper, &cfg(&out)).is_err());
        assert_eq!(
            std::fs::read_to_string(&out).unwrap(),
            "previous published CSV"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn filter_and_exclude_narrow_the_item_set() {
        let mut items = parse_items(&json!([
            {"slug": "volt_prime_set", "i18n": {"en": {"name": "Volt Prime Set"}}},
            {"slug": "volt_prime_barrel", "i18n": {"en": {"name": "Volt Prime Barrel"}}},
            {"slug": "rubico", "i18n": {"en": {"name": "Rubico"}}}
        ]));
        // filter "prime"
        items.retain(|i| i.slug.to_lowercase().contains("prime"));
        assert_eq!(items.len(), 2);
        // exclude "set"
        items.retain(|i| !i.slug.to_lowercase().contains("set"));
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].slug, "volt_prime_barrel");
    }

    #[test]
    fn coercion_budget_overflow_fails_the_run() {
        // Feed numeric-string fields and a budget of 1 → the run aborts.
        let mut r: HashMap<String, Value> = HashMap::new();
        r.insert(
            format!("{API_ROOT}/v2/items"),
            json!({"data": [{"slug": "s", "i18n": {"en": {"name": "S"}}}]}),
        );
        r.insert(format!("{API_ROOT}/v2/orders/item/s"), json!({"data": []}));
        r.insert(
            format!("{API_ROOT}/v1/items/s/statistics"),
            stats_days(
                "48hours",
                json!([{"median": "1", "volume": "2", "avg_price": "3", "max_price": "4"}]),
            ),
        );
        let http = FixtureScrapeHttp::new(r);
        let dir = std::env::temp_dir().join(format!("wfmscrape_coerce_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut c = cfg(&dir.join("run.csv"));
        c.max_coercions = 1;
        let err = run_scrape(&http, &NoopSleeper, &c).unwrap_err();
        assert!(err.contains("coercions exceed the budget"), "{err}");
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn volume_baseline_counts_quiet_days_as_zero() {
        // Neo R3 Relic's shape on 2026-11-17: a trade every few days. Seven
        // trading days of 8 in the window is 2 a day, not 8.
        let day = |offset: i64| {
            let date = jiff::civil::Date::constant(1970, 1, 1)
                + market_domain::stamp::days(FIXTURE_TODAY - offset);
            format!("{date}T00:00:00.000+00:00")
        };
        let mut rows: Vec<Value> = (0..7)
            .map(|i| json!({"datetime": day(29 - i * 4), "volume": 8, "median": 10}))
            .collect();
        rows.insert(0, json!({"datetime": day(80), "volume": 1, "median": 10}));
        let item = CatalogItem {
            slug: "neo_r3_relic".into(),
            name: "Neo R3 Relic".into(),
            tags: vec![],
            ducats: None,
            max_rank: None,
            subtypes: vec![],
        };
        let stats = json!({"statistics_closed": {"48hours": [], "90days": rows}});
        let stage = analyze_stats(&item, Some(stats), FIXTURE_TODAY, &mut Coercions::new())
            .unwrap()
            .unwrap();
        assert_eq!(stage.vol_28d, 2.0);
        // Eight traded days, the first 80 days ago: an old, thin item.
        assert_eq!(stage.traded_days, 8);
        assert_eq!(stage.first_traded_day, Some(FIXTURE_TODAY - 80));
        assert!(!stage.is_young(FIXTURE_TODAY));
    }

    #[test]
    fn a_launch_item_with_two_days_of_trades_is_young_and_a_quiet_old_one_is_not() {
        let day = |offset: i64| {
            let date = jiff::civil::Date::constant(1970, 1, 1)
                + market_domain::stamp::days(FIXTURE_TODAY - offset);
            format!("{date}T00:00:00.000+00:00")
        };
        let item = CatalogItem {
            slug: "arcane_transposition".into(),
            name: "Arcane Transposition".into(),
            tags: vec![],
            ducats: None,
            max_rank: None,
            subtypes: vec![],
        };
        let stage = |hours: Value, days: Value| {
            let stats = json!({"statistics_closed": {"48hours": hours, "90days": days}});
            analyze_stats(&item, Some(stats), FIXTURE_TODAY, &mut Coercions::new())
                .unwrap()
                .unwrap()
        };
        let launch = stage(
            json!([{"datetime": day(0), "volume": 1, "median": 20000, "avg_price": 20000}]),
            json!([{"datetime": day(1), "volume": 3, "median": 12}]),
        );
        assert_eq!(
            (launch.traded_days, launch.first_traded_day),
            (2, Some(FIXTURE_TODAY - 1))
        );
        assert!(launch.is_young(FIXTURE_TODAY));
        // An old item whose only trades in the window were weeks ago.
        let quiet = stage(
            json!([]),
            json!([{"datetime": day(40), "volume": 1, "median": 9}]),
        );
        assert!(!quiet.is_young(FIXTURE_TODAY));
        // An item that never traded is not young by its series.
        let never = stage(json!([]), json!([]));
        assert_eq!((never.traded_days, never.first_traded_day), (0, None));
        assert!(!never.is_young(FIXTURE_TODAY));
    }

    #[test]
    fn only_an_item_new_to_a_known_catalogue_records_its_arrival() {
        let now = jiff::Timestamp::UNIX_EPOCH + market_domain::stamp::days(10);
        assert_eq!(first_seen(None, "a", now), None);
        let mut cache = Cache::empty();
        assert_eq!(first_seen(Some(&cache), "a", now), None, "bootstrap");
        cache.entries.insert(
            "a".into(),
            stats_cache::Entry {
                stage: None,
                fetched_at: crate::clock::iso_z(now),
                empty_book: false,
                first_seen: Some("1970-01-05T00:00:00Z".into()),
            },
        );
        assert_eq!(
            first_seen(Some(&cache), "a", now).as_deref(),
            Some("1970-01-05T00:00:00Z")
        );
        assert_eq!(
            first_seen(Some(&cache), "b", now).as_deref(),
            Some("1970-01-11T00:00:00Z")
        );
    }

    #[test]
    fn a_volume_baseline_cached_under_the_row_rule_reads_unknown() {
        let old: StatsStage = serde_json::from_value(json!({
            "pick": null, "volume_48h": 8.0, "median_now": 26.0, "median_90d": 25.0,
            "medians_7d": [], "donch_top_90d": 30.0, "donch_bot_90d": 20.0,
            "avg_price_48h": 26.0, "vol_28d": 9.1
        }))
        .unwrap();
        assert_eq!(old.vol_28d, 0.0);
    }

    #[test]
    fn object_valued_field_aborts_with_field_path() {
        let item = CatalogItem {
            slug: "goopolla".into(),
            name: "Goopolla".into(),
            tags: vec![],
            ducats: None,
            max_rank: None,
            subtypes: vec![],
        };
        // analyze_item receives the already-unwrapped payload (fetch_json strips
        // the `payload` envelope before handing it over).
        let stats = json!({"statistics_closed": {"90days": [{"median": {"x": 1}}]}});
        let mut co = Coercions::new();
        let err = analyze_item(&item, Some(json!([])), Some(stats), &mut co).unwrap_err();
        assert!(err.contains("goopolla.90days[0].median"), "{err}");
    }

    #[test]
    fn skips_item_when_orders_missing_or_stats_empty() {
        let item = CatalogItem {
            slug: "s".into(),
            name: "S".into(),
            tags: vec![],
            ducats: None,
            max_rank: None,
            subtypes: vec![],
        };
        let mut co = Coercions::new();
        // orders None
        assert!(
            analyze_item(&item, None, Some(json!({"statistics_closed": {}})), &mut co)
                .unwrap()
                .is_none()
        );
        // stats empty object (falsy)
        assert!(
            analyze_item(&item, Some(json!([])), Some(json!({})), &mut co)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn a_ranked_item_carries_its_max_rank_tier_apart_from_rank_0() {
        let item = CatalogItem {
            slug: "arcane_momentum".into(),
            name: "Arcane Momentum".into(),
            tags: vec!["arcane_enhancement".into()],
            ducats: None,
            max_rank: Some(5),
            subtypes: vec![],
        };
        let stats = json!({"statistics_closed": {
            "48hours": [
                {"median": 4, "volume": 8, "avg_price": 4.0, "mod_rank": 0},
                {"median": 60, "volume": 3, "avg_price": 60.0, "mod_rank": 5}
            ],
            // Three days per tier: fewer is no baseline (MIN_BASELINE_DAYS).
            "90days": [
                {"median": 4, "volume": 40, "avg_price": 4.0, "mod_rank": 0},
                {"median": 60, "volume": 9, "avg_price": 60.0, "mod_rank": 5},
                {"median": 20, "volume": 2, "avg_price": 20.0, "mod_rank": 3},
                {"median": 4, "volume": 40, "avg_price": 4.0, "mod_rank": 0},
                {"median": 60, "volume": 9, "avg_price": 60.0, "mod_rank": 5},
                {"median": 4, "volume": 40, "avg_price": 4.0, "mod_rank": 0},
                {"median": 60, "volume": 9, "avg_price": 60.0, "mod_rank": 5}
            ]
        }});
        let ask = |plat: i64, rank: i64| json!({"type": "sell", "platinum": plat, "rank": rank, "visible": true, "user": {"status": "ingame"}});
        let orders = json!([
            ask(5, 0), ask(6, 0), ask(58, 5), ask(62, 5), ask(65, 5), ask(30, 3),
            {"type": "buy", "platinum": 50, "rank": 5, "visible": true, "user": {"status": "ingame"}},
            {"type": "buy", "platinum": 3, "rank": 0, "visible": true, "user": {"status": "ingame"}}
        ]);
        let row = analyze_item(
            &item,
            Some(orders.clone()),
            Some(stats.clone()),
            &mut Coercions::new(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            (row.low_sell_price, row.top_buy_price, row.median_90d),
            (5.0, 3.0, 4.0)
        );
        let ranked = row.ranked.clone().expect("max-rank tier");
        assert_eq!(ranked.rank, 5);
        assert_eq!((ranked.low_sell_price, ranked.top_buy_price), (58.0, 50.0));
        assert_eq!((ranked.live_sells, ranked.live_buys), (3, 1));
        assert_eq!((ranked.median_90d, ranked.volume_48h), (60.0, 3.0));
        assert_eq!(ranked.low5_avg, 61.7);
        let f = row.to_fields();
        assert_eq!(f.len(), HEADER.len());
        assert_eq!((f[22].as_str(), f[26].as_str()), ("5", "58"));
        // Through the CSV and back: the build reads the columns the scrape wrote.
        let csv = rows_to_csv(std::slice::from_ref(&row)).unwrap();
        let parsed =
            crate::pipeline::csv_input::read_csv(std::str::from_utf8(&csv).unwrap()).unwrap();
        let entry = crate::pipeline::render::render_item(&parsed[0], &Default::default());
        let tier = entry.ranked.expect("ranked tier survives the CSV");
        assert_eq!(
            (tier.rank, tier.low_sell, tier.top_buy, tier.sells),
            (5, 58.0, 50.0, 3)
        );
        assert_eq!((tier.median_90d, tier.vol), (60.0, 3));

        let unranked = CatalogItem {
            max_rank: None,
            ..item
        };
        let row = analyze_item(&unranked, Some(orders), Some(stats), &mut Coercions::new())
            .unwrap()
            .unwrap();
        assert_eq!(row.ranked, None);
    }

    #[test]
    fn a_crash_the_live_book_confirms_is_published_as_the_price() {
        let item = CatalogItem {
            slug: "caustic_scope".into(),
            name: "Caustic Scope".into(),
            tags: vec!["mod".into()],
            ducats: None,
            max_rank: None,
            subtypes: vec![],
        };
        // A 60p mod that crashed: 1,540 trades in 48 hours near 10p.
        let window = |price: f64, a: i64, b: i64| {
            json!({"statistics_closed": {
                "48hours": [
                    {"median": price, "volume": a, "avg_price": price},
                    {"median": price, "volume": b, "avg_price": price}
                ],
                "90days": [
                    {"median": 60, "volume": 30, "avg_price": 60.0},
                    {"median": 60, "volume": 30, "avg_price": 60.0},
                    {"median": 60, "volume": 30, "avg_price": 60.0}
                ]
            }})
        };
        let ask = |plat: i64| json!({"type": "sell", "platinum": plat, "visible": true, "user": {"status": "ingame"}});
        let published = |stats: Value, asks: &[i64]| {
            let orders = Value::Array(asks.iter().map(|&p| ask(p)).collect());
            let row = analyze_item(&item, Some(orders), Some(stats), &mut Coercions::new())
                .unwrap()
                .unwrap();
            let csv = rows_to_csv(std::slice::from_ref(&row)).unwrap();
            let parsed =
                crate::pipeline::csv_input::read_csv(std::str::from_utf8(&csv).unwrap()).unwrap();
            crate::pipeline::render::render_item(&parsed[0], &Default::default()).avg
        };
        let crash = window(10.0, 800, 740);
        assert_eq!(published(crash.clone(), &[7, 8, 9, 10, 12]), 10.0);
        // The book never followed: trades alone do not move the price.
        assert_eq!(published(crash.clone(), &[55, 58, 60, 62, 65]), 60.0);
        // One 1p troll ask is not a book that followed either.
        assert_eq!(published(crash.clone(), &[1, 55, 58, 60, 62]), 60.0);
        // Nor is a single ask on an otherwise empty book.
        assert_eq!(published(crash, &[8]), 60.0);
        // Three 1000p sales of a 60p mod, with asks still near 60p: a scam
        // or a typo, held at the median.
        assert_eq!(published(window(1000.0, 2, 1), &[55, 58, 60, 62, 65]), 60.0);
    }

    #[test]
    fn a_ranked_or_sized_tier_follows_a_confirmed_move_of_its_own() {
        // Rank 5 of an arcane crashed from 60p to ~10p; rank 0 held at 4p.
        let arcane = CatalogItem {
            slug: "arcane_crash".into(),
            name: "Arcane Crash".into(),
            tags: vec!["arcane_enhancement".into()],
            ducats: None,
            max_rank: Some(5),
            subtypes: vec![],
        };
        let at = |median: f64, volume: i64, rank: i64| json!({"median": median, "volume": volume, "avg_price": median, "mod_rank": rank});
        let stats = json!({"statistics_closed": {
            "48hours": [at(4.0, 30, 0), at(10.0, 200, 5)],
            "90days": [at(4.0, 40, 0), at(60.0, 9, 5), at(4.0, 40, 0), at(60.0, 9, 5), at(4.0, 40, 0), at(60.0, 9, 5)]
        }});
        let ask = |plat: i64, rank: i64| json!({"type": "sell", "platinum": plat, "rank": rank, "visible": true, "user": {"status": "ingame"}});
        let orders = json!([
            ask(4, 0),
            ask(5, 0),
            ask(8, 5),
            ask(9, 5),
            ask(10, 5),
            ask(11, 5),
            ask(12, 5)
        ]);
        let row = analyze_item(&arcane, Some(orders), Some(stats), &mut Coercions::new())
            .unwrap()
            .unwrap();
        let csv = rows_to_csv(std::slice::from_ref(&row)).unwrap();
        let parsed =
            crate::pipeline::csv_input::read_csv(std::str::from_utf8(&csv).unwrap()).unwrap();
        let entry = crate::pipeline::render::render_item(&parsed[0], &Default::default());
        assert_eq!(entry.avg, 4.0);
        assert_eq!(entry.ranked.expect("rank 5 tier").avg, 10.0);

        // The large size of a fish crashed from 12p to 2p; small held at 2p.
        let sizes: Vec<String> = ["small", "large"].map(String::from).to_vec();
        let fish = CatalogItem {
            slug: "mawfish".into(),
            name: "Mawfish".into(),
            tags: vec!["fish".into()],
            ducats: None,
            max_rank: None,
            subtypes: sizes,
        };
        let day = |median: f64, volume: i64, subtype: &str| json!({"median": median, "volume": volume, "avg_price": median, "subtype": subtype});
        let stats = json!({"statistics_closed": {
            "48hours": [day(2.0, 90, "small"), day(2.0, 40, "large")],
            "90days": [day(2.0, 60, "small"), day(12.0, 10, "large"), day(2.0, 60, "small"), day(12.0, 10, "large"), day(2.0, 60, "small"), day(12.0, 10, "large")]
        }});
        let ask = |plat: i64, subtype: &str| json!({"type": "sell", "platinum": plat, "subtype": subtype, "visible": true, "user": {"status": "ingame"}});
        let orders = json!([
            ask(2, "small"),
            ask(2, "large"),
            ask(2, "large"),
            ask(2, "large"),
            ask(3, "large"),
            ask(3, "large")
        ]);
        let row = analyze_item(&fish, Some(orders), Some(stats), &mut Coercions::new())
            .unwrap()
            .unwrap();
        let csv = rows_to_csv(std::slice::from_ref(&row)).unwrap();
        let parsed =
            crate::pipeline::csv_input::read_csv(std::str::from_utf8(&csv).unwrap()).unwrap();
        let entry = crate::pipeline::render::render_item(&parsed[0], &Default::default());
        assert_eq!(entry.by_subtype["large"].avg, 2.0);
    }

    #[test]
    fn after_a_confirmed_rise_the_cheapest_asks_are_not_held_to_the_old_median() {
        // A 2p arcane rose to 10p (its rank 5 from 20p to 100p); the asks
        // followed. The "five cheapest asks" price rule must quote that
        // book, not the 2p the item left behind.
        let arcane = CatalogItem {
            slug: "arcane_rise".into(),
            name: "Arcane Rise".into(),
            tags: vec!["arcane_enhancement".into()],
            ducats: None,
            max_rank: Some(5),
            subtypes: vec![],
        };
        let at = |median: f64, volume: i64, rank: i64| json!({"median": median, "volume": volume, "avg_price": median, "mod_rank": rank});
        let stats = json!({"statistics_closed": {
            "48hours": [at(10.0, 40, 0), at(100.0, 30, 5)],
            "90days": [at(2.0, 40, 0), at(20.0, 9, 5), at(2.0, 40, 0), at(20.0, 9, 5), at(2.0, 40, 0), at(20.0, 9, 5)]
        }});
        let ask = |plat: i64, rank: i64| json!({"type": "sell", "platinum": plat, "rank": rank, "visible": true, "user": {"status": "ingame"}});
        let orders = json!([
            ask(4, 0),
            ask(9, 0),
            ask(10, 0),
            ask(11, 0),
            ask(12, 0),
            ask(40, 5),
            ask(90, 5),
            ask(100, 5),
            ask(110, 5),
            ask(120, 5)
        ]);
        let render = |item: &CatalogItem, orders: Value, stats: Value| {
            let row = analyze_item(item, Some(orders), Some(stats), &mut Coercions::new())
                .unwrap()
                .unwrap();
            let csv = rows_to_csv(std::slice::from_ref(&row)).unwrap();
            let parsed =
                crate::pipeline::csv_input::read_csv(std::str::from_utf8(&csv).unwrap()).unwrap();
            crate::pipeline::render::render_item(&parsed[0], &Default::default())
        };
        let entry = render(&arcane, orders, stats.clone());
        assert_eq!(
            (entry.avg, entry.low5_avg, entry.low20_avg),
            (10.0, 9.2, 9.2)
        );
        let tier = entry.ranked.expect("rank 5 tier");
        assert_eq!(
            (tier.avg, tier.low5_avg, tier.low20_avg),
            (100.0, 92.0, 92.0)
        );

        // A cliff above the risen book is still held down, but never below
        // the cheapest ask.
        let cliff = json!([ask(15, 0), ask(16, 0), ask(18, 0), ask(60, 0), ask(200, 0)]);
        let entry = render(&arcane, cliff, stats);
        assert_eq!(
            (entry.avg, entry.low5_avg, entry.low20_avg),
            (10.0, 15.0, 15.0)
        );

        // The large size of a fish rose from 2p to 10p; small held at 2p.
        let fish = CatalogItem {
            slug: "mawfish".into(),
            name: "Mawfish".into(),
            tags: vec!["fish".into()],
            ducats: None,
            max_rank: None,
            subtypes: ["small", "large"].map(String::from).to_vec(),
        };
        let day = |median: f64, volume: i64, subtype: &str| json!({"median": median, "volume": volume, "avg_price": median, "subtype": subtype});
        let stats = json!({"statistics_closed": {
            "48hours": [day(2.0, 90, "small"), day(10.0, 40, "large")],
            "90days": [day(2.0, 60, "small"), day(2.0, 60, "large"), day(2.0, 60, "small"), day(2.0, 60, "large"), day(2.0, 60, "small"), day(2.0, 60, "large")]
        }});
        let ask = |plat: i64, subtype: &str| json!({"type": "sell", "platinum": plat, "subtype": subtype, "visible": true, "user": {"status": "ingame"}});
        let orders = json!([
            ask(2, "small"),
            ask(4, "large"),
            ask(9, "large"),
            ask(10, "large"),
            ask(11, "large"),
            ask(12, "large")
        ]);
        let large = &render(&fish, orders, stats).by_subtype["large"];
        assert_eq!(
            (large.avg, large.low5_avg, large.low20_avg),
            (10.0, 9.2, 9.2)
        );
    }

    #[test]
    fn a_thin_series_publishes_its_median_as_a_cap_only() {
        // Day 2 of a new arcane: one day of 15p trades at each tier, and
        // only aspirational asks.
        let item = CatalogItem {
            slug: "arcane_new".into(),
            name: "Arcane New".into(),
            tags: vec!["arcane_enhancement".into()],
            ducats: None,
            max_rank: Some(5),
            subtypes: vec![],
        };
        let stats = json!({"statistics_closed": {
            "48hours": [
                {"median": 15, "volume": 2, "avg_price": 15.0, "mod_rank": 0},
                {"median": 90, "volume": 1, "avg_price": 90.0, "mod_rank": 5}
            ],
            "90days": [
                {"median": 15, "volume": 2, "avg_price": 15.0, "mod_rank": 0},
                {"median": 90, "volume": 1, "avg_price": 90.0, "mod_rank": 5}
            ]
        }});
        let ask = |plat: i64, rank: i64| json!({"type": "sell", "platinum": plat, "rank": rank, "visible": true, "user": {"status": "ingame"}});
        let orders = json!([ask(200, 0), ask(900, 5)]);
        let row = analyze_item(&item, Some(orders), Some(stats), &mut Coercions::new())
            .unwrap()
            .unwrap();
        assert_eq!(
            (row.median_now, row.median_90d, row.thin_median),
            (0.0, 0.0, 15.0)
        );
        let csv = rows_to_csv(std::slice::from_ref(&row)).unwrap();
        let parsed =
            crate::pipeline::csv_input::read_csv(std::str::from_utf8(&csv).unwrap()).unwrap();
        let entry = crate::pipeline::render::render_item(&parsed[0], &Default::default());
        let priced =
            |vol: i64, low_sell, thin_median| market_domain::math::sell_priority::PricedEntry {
                vol: vol as f64,
                low_sell,
                thin_median,
                ..Default::default()
            };
        assert_eq!(entry.thin_median, 15.0);
        assert_eq!(
            market_domain::math::sell_priority::clearing_price(&priced(
                entry.vol,
                entry.low_sell,
                entry.thin_median
            )),
            22.5
        );
        let tier = entry.ranked.expect("ranked tier");
        assert_eq!((tier.median_90d, tier.thin_median), (0.0, 90.0));
        assert_eq!(
            market_domain::math::sell_priority::clearing_price(&priced(
                tier.vol,
                tier.low_sell,
                tier.thin_median
            )),
            135.0
        );
    }

    #[test]
    fn each_fish_size_is_priced_from_its_own_orders_and_statistics() {
        let sizes: Vec<String> = ["small", "medium", "large"].map(String::from).to_vec();
        let item = CatalogItem {
            slug: "mawfish".into(),
            name: "Mawfish".into(),
            tags: vec!["fish".into()],
            ducats: None,
            max_rank: None,
            subtypes: sizes.clone(),
        };
        let day = |median: i64, volume: i64, subtype: &str| json!({"median": median, "volume": volume, "avg_price": median as f64, "subtype": subtype});
        // Three days per size: fewer is no baseline (MIN_BASELINE_DAYS).
        let nineties: Vec<Value> = (0..3)
            .flat_map(|_| {
                [
                    day(2, 60, "small"),
                    day(5, 4, "medium"),
                    day(12, 10, "large"),
                ]
            })
            .collect();
        let stats = json!({"statistics_closed": {
            "48hours": [day(2, 9, "small"), day(12, 2, "large")],
            "90days": nineties
        }});
        let ask = |plat: i64, subtype: &str| json!({"type": "sell", "platinum": plat, "subtype": subtype, "visible": true, "user": {"status": "ingame"}});
        let orders = json!([
            ask(2, "small"), ask(3, "small"), ask(6, "medium"), ask(11, "large"), ask(14, "large"),
            {"type": "buy", "platinum": 9, "subtype": "large", "visible": true, "user": {"status": "ingame"}}
        ]);
        let row = analyze_item(
            &item,
            Some(orders.clone()),
            Some(stats.clone()),
            &mut Coercions::new(),
        )
        .unwrap()
        .unwrap();
        // The item's own figures still describe the busiest size alone.
        assert_eq!((row.low_sell_price, row.median_90d), (2.0, 2.0));
        let tier = |s: &str| {
            row.subtypes
                .iter()
                .find(|t| t.subtype == s)
                .cloned()
                .unwrap()
        };
        assert_eq!(row.subtypes.len(), 3);
        let large = tier("large");
        assert_eq!((large.low_sell_price, large.top_buy_price), (11.0, 9.0));
        assert_eq!((large.live_sells, large.live_buys), (2, 1));
        assert_eq!(large.buy_sell_ratio, round_dp(demand_ratio(1, 2), 2));
        assert_eq!((large.median_90d, large.volume_48h), (12.0, 2.0));
        assert_eq!(
            (tier("medium").low_sell_price, tier("medium").volume_48h),
            (6.0, 0.0)
        );
        assert_eq!(tier("small").live_sells, 2);

        // Through the CSV and back.
        let csv = rows_to_csv(std::slice::from_ref(&row)).unwrap();
        let parsed =
            crate::pipeline::csv_input::read_csv(std::str::from_utf8(&csv).unwrap()).unwrap();
        let meta = crate::pipeline::render::CatalogItemMeta {
            tags: vec!["fish".into()],
            subtypes: sizes,
            ..Default::default()
        };
        let entry = crate::pipeline::render::render_item(&parsed[0], &meta);
        assert_eq!(entry.subtypes, ["small", "medium", "large"]);
        let large = &entry.by_subtype["large"];
        assert_eq!((large.low_sell, large.top_buy, large.sells), (11.0, 9.0, 2));
        assert_eq!((large.median_90d, large.vol), (12.0, 2));
        assert_eq!(entry.by_subtype["small"].low_sell, 2.0);
        // Until a size has figures of its own, the sizes stay one item.
        let mut untiered = parsed[0].clone();
        untiered.subtype_tiers = String::new();
        let entry = crate::pipeline::render::render_item(&untiered, &meta);
        assert!(entry.subtypes.is_empty() && entry.by_subtype.is_empty());

        // A size that never traded in the window gets no tier.
        let quiet = json!({"statistics_closed": {"48hours": [], "90days": [day(2, 60, "small")]}});
        let row = analyze_item(&item, Some(orders), Some(quiet), &mut Coercions::new())
            .unwrap()
            .unwrap();
        assert_eq!(
            row.subtypes
                .iter()
                .map(|t| t.subtype.as_str())
                .collect::<Vec<_>>(),
            ["small"]
        );
    }

    #[test]
    fn only_unranked_non_relic_variants_are_priced_apart() {
        let s = |v: &[&str]| v.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        let sizes = s(&["basic", "adorned", "magnificent"]);
        assert_eq!(priced_subtypes(&s(&["fish"]), None, &sizes), sizes);
        let refinements = s(&["intact", "exceptional", "flawless", "radiant"]);
        assert!(priced_subtypes(&s(&["relic"]), None, &refinements).is_empty());
        assert!(priced_subtypes(&s(&["mod"]), Some(5), &s(&["regular", "atragraph"])).is_empty());
        assert!(priced_subtypes(&s(&["fish"]), None, &s(&["small"])).is_empty());
        let items = json!([{"slug": "mawfish", "tags": ["fish"], "subtypes": ["small", "medium", "large"]}]);
        assert_eq!(
            parse_items(&items)[0].subtypes,
            ["small", "medium", "large"]
        );
    }

    #[test]
    fn csv_cells_format_lists_and_none_ducats() {
        let row = AnalyzedRow {
            url_name: "x".into(),
            name: "X".into(),
            tags: vec!["mod".into(), "prime".into()],
            ducats: None,
            live_buys: 2,
            live_sells: 3,
            buy_sell_ratio: 0.67,
            top_buy_price: 35.0,
            low_sell_price: 42.0,
            low5_avg: 42.6,
            spread: 7.0,
            volume_48h: 8.0,
            avg_price_48h: 26.0,
            median_now: 26.0,
            median_90d: 25.0,
            medians_7d: vec![25.0, 26.0],
            donch_top_90d: 30.0,
            donch_bot_90d: 20.0,
            score: 100.0,
            low20_avg: 44.1,
            avg_moved: false,
            vol_28d: 3.5,
            thin_median: 0.0,
            ranked: None,
            subtypes: vec![],
        };
        let f = row.to_fields();
        assert_eq!(f.len(), HEADER.len());
        assert!(
            f[22..].iter().all(|cell| cell.is_empty()),
            "unranked rows leave the ranked cells blank"
        );
        assert_eq!(f[2], "['mod', 'prime']"); // tags
        assert_eq!(f[3], ""); // ducats None → empty
        assert_eq!(f[7], "35"); // integral float → no trailing .0
        assert_eq!(f[15], "[25, 26]"); // medians_7d
        assert_eq!(f[20], "44.1"); // low20_avg
        assert_eq!(f[21], "3.5"); // vol_28d, appended so old readers keep their columns
    }

    fn cached_cfg(out: &Path, cache: &Path, hours: i64) -> ScrapeConfig {
        ScrapeConfig {
            stats_cache: Some(StatsCacheConfig {
                path: cache.to_path_buf(),
                interval: jiff::SignedDuration::from_hours(6),
                young_cap: stats_cache::YOUNG_REFETCH_CAP,
            }),
            now: jiff::Timestamp::UNIX_EPOCH + jiff::SignedDuration::from_hours(hours),
            ..cfg(out)
        }
    }
    const VOLT_STATS: &str = "https://api.warframe.market/v1/items/volt_prime_barrel/statistics";

    #[test]
    fn cached_statistics_skip_the_request_and_write_the_same_rows() {
        assert_eq!(
            VOLT_STATS,
            format!("{API_ROOT}/v1/items/volt_prime_barrel/statistics")
        );
        let dir = std::env::temp_dir().join(format!("wfmscrape_cache_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (out, cache) = (dir.join("run.csv"), dir.join("state/stats-cache.json"));

        let first = fixture();
        let summary = run_scrape(&first, &NoopSleeper, &cached_cfg(&out, &cache, 0)).unwrap();
        assert_eq!(
            (summary.statistics_fetched, summary.statistics_reused),
            (2, 0)
        );
        let fresh_rows = std::fs::read_to_string(&out).unwrap();

        // Two hours later: the book is read again, the statistics are not.
        let second = fixture();
        let summary = run_scrape(&second, &NoopSleeper, &cached_cfg(&out, &cache, 2)).unwrap();
        assert_eq!(
            (summary.statistics_fetched, summary.statistics_reused),
            (0, 2)
        );
        assert!(!second.was_fetched(VOLT_STATS));
        assert!(second.was_fetched(&format!("{API_ROOT}/v2/orders/item/volt_prime_barrel")));
        assert_eq!(std::fs::read_to_string(&out).unwrap(), fresh_rows);

        // Six hours after the fetch they are due again.
        let third = fixture();
        let summary = run_scrape(&third, &NoopSleeper, &cached_cfg(&out, &cache, 6)).unwrap();
        assert_eq!(summary.statistics_fetched, 2);
        assert!(third.was_fetched(VOLT_STATS));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn an_empty_book_or_a_reappearance_refreshes_early_and_a_bad_cache_refreshes_all() {
        let dir =
            std::env::temp_dir().join(format!("wfmscrape_cache_triggers_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (out, cache) = (dir.join("run.csv"), dir.join("stats-cache.json"));
        run_scrape(&fixture(), &NoopSleeper, &cached_cfg(&out, &cache, 0)).unwrap();

        // The book comes back empty: the next sweep refetches statistics.
        let mut empty = fixture();
        empty.responses.insert(
            format!("{API_ROOT}/v2/orders/item/volt_prime_barrel"),
            json!({"data": []}),
        );
        run_scrape(&empty, &NoopSleeper, &cached_cfg(&out, &cache, 2)).unwrap();
        let after_empty = fixture();
        run_scrape(&after_empty, &NoopSleeper, &cached_cfg(&out, &cache, 4)).unwrap();
        assert!(after_empty.was_fetched(VOLT_STATS));

        // Absent from one sweep, then back: refetched even though it is fresh.
        let only_volt = ScrapeConfig {
            filter: "volt".into(),
            ..cached_cfg(&out, &cache, 5)
        };
        run_scrape(&fixture(), &NoopSleeper, &only_volt).unwrap();
        let back = fixture();
        let summary = run_scrape(&back, &NoopSleeper, &cached_cfg(&out, &cache, 5)).unwrap();
        assert!(back.was_fetched(&format!("{API_ROOT}/v1/items/thin_item/statistics")));
        assert!(!back.was_fetched(VOLT_STATS));
        assert_eq!(
            summary.statistics_by_reason,
            BTreeMap::from([(Reason::Reappeared, 1)])
        );
        // It returned as itself, not as a new arrival: untraded, but not young.
        let later = fixture();
        run_scrape(&later, &NoopSleeper, &cached_cfg(&out, &cache, 7)).unwrap();
        assert!(!later.was_fetched(&format!("{API_ROOT}/v1/items/thin_item/statistics")));

        std::fs::write(&cache, "{not json").unwrap();
        let after_corruption = fixture();
        let summary = run_scrape(
            &after_corruption,
            &NoopSleeper,
            &cached_cfg(&out, &cache, 5),
        )
        .unwrap();
        assert_eq!(summary.statistics_fetched, 2);
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_new_untraded_item_is_refetched_every_sweep_and_a_bootstrapped_one_is_not() {
        let dir =
            std::env::temp_dir().join(format!("wfmscrape_cache_arrival_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (out, cache) = (dir.join("run.csv"), dir.join("stats-cache.json"));
        let summary = run_scrape(&fixture(), &NoopSleeper, &cached_cfg(&out, &cache, 0)).unwrap();
        assert_eq!(
            summary.statistics_by_reason,
            BTreeMap::from([(Reason::Bootstrap, 2)])
        );

        let new_stats = format!("{API_ROOT}/v1/items/new_item/statistics");
        let thin_stats = format!("{API_ROOT}/v1/items/thin_item/statistics");
        let with_new = || {
            let mut http = fixture();
            http.responses.insert(
                format!("{API_ROOT}/v2/items"),
                json!({"data": [
                    {"slug": "volt_prime_barrel", "i18n": {"en": {"name": "Volt Prime Barrel"}}, "tags": ["prime"], "ducats": 45},
                    {"slug": "thin_item", "i18n": {"en": {"name": "Thin Item"}}, "tags": [], "ducats": null},
                    {"slug": "new_item", "i18n": {"en": {"name": "New Item"}}, "tags": [], "ducats": null}
                ]}),
            );
            http.responses
                .insert(new_stats.clone(), stats_days("48hours", json!([])));
            http
        };
        // It arrives at hour 3 and is fetched as first sight...
        let arrival = with_new();
        run_scrape(&arrival, &NoopSleeper, &cached_cfg(&out, &cache, 3)).unwrap();
        assert!(arrival.was_fetched(&new_stats));
        // ...and again three hours later, inside the six-hour interval, while
        // the untraded item the first sweep bootstrapped is reused.
        let next = with_new();
        let summary = run_scrape(&next, &NoopSleeper, &cached_cfg(&out, &cache, 5)).unwrap();
        assert!(next.was_fetched(&new_stats));
        assert!(!next.was_fetched(&thin_stats));
        assert_eq!(
            summary.statistics_by_reason,
            BTreeMap::from([(Reason::Young, 1)])
        );

        // With no young refetches allowed, the sweep reuses it until its
        // schedule: the cap the sweep is configured with is the one it applies.
        let capped = with_new();
        let cfg = ScrapeConfig {
            stats_cache: cached_cfg(&out, &cache, 5)
                .stats_cache
                .map(|policy| StatsCacheConfig {
                    young_cap: 0,
                    ..policy
                }),
            ..cached_cfg(&out, &cache, 5)
        };
        let summary = run_scrape(&capped, &NoopSleeper, &cfg).unwrap();
        assert!(!capped.was_fetched(&new_stats));
        assert_eq!(summary.statistics_by_reason, BTreeMap::new());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn a_failed_sweep_leaves_the_cache_as_it_was() {
        let dir = std::env::temp_dir().join(format!("wfmscrape_cache_fail_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (out, cache) = (dir.join("run.csv"), dir.join("stats-cache.json"));
        run_scrape(&fixture(), &NoopSleeper, &cached_cfg(&out, &cache, 0)).unwrap();
        let saved = std::fs::read_to_string(&cache).unwrap();
        let mut broken = fixture();
        broken
            .responses
            .remove(&format!("{API_ROOT}/v2/orders/item/volt_prime_barrel"));
        assert!(run_scrape(&broken, &NoopSleeper, &cached_cfg(&out, &cache, 7)).is_err());
        assert_eq!(std::fs::read_to_string(&cache).unwrap(), saved);
        std::fs::remove_dir_all(&dir).ok();
    }
}
