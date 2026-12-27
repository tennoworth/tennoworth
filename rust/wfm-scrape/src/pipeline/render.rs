//! Render - CSV rows → item entries → full snapshot.
//!
//! Pure transform with injected clock. No network I/O; no dependency on
//! the fetch stage. The fetch-dependent surfaces (`path_to_info`,
//! `set_to_parts`, etc.) are passed in by the caller so unit tests can
//! feed frozen inputs.

use std::collections::{BTreeMap, HashMap};

use jiff::Timestamp;
use serde::Serialize;

use crate::clock;
use crate::pipeline::csv_input;
use market_domain::math::{ask_baseline, clamp_avg, clamp_low20, clamp_low5};

#[derive(Debug, Clone, Serialize, Default)]
pub struct CatalogItemMeta {
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ducats: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_rank: Option<i64>,
    pub subtypes: Vec<String>,
    /// WFM's English display name and DE `gameRef` path. Pipeline inputs for
    /// the resolver fallback, not snapshot output.
    #[serde(skip)]
    pub name: Option<String>,
    #[serde(skip)]
    pub game_ref: Option<String>,
    /// The UTC day warframe.market listed the item (`YYYY-MM-DD`), read from
    /// its `id`. Pipeline input for the calendar, not snapshot output.
    #[serde(skip)]
    pub listed: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ItemEntry {
    pub avg: f64,
    pub low_sell: f64,
    pub low5_avg: f64,
    /// Mean of the ~20 cheapest live asks, clamped like `low5_avg`. `0` when the
    /// CSV predates the column - readers treat `0` as unknown.
    pub low20_avg: f64,
    pub top_buy: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub price_basis: Option<&'static str>,
    pub vol: i64,
    pub ratio: f64,
    pub buys: i64,
    pub sells: i64,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ducats: Option<i64>,
    pub median_now: f64,
    pub median_90d: f64,
    /// The median of a series too short for a baseline
    /// (`market_domain::math::thin_median`), when the medians above are 0.
    /// Readers may cap an ask with it, never raise one.
    #[serde(skip_serializing_if = "is_zero")]
    pub thin_median: f64,
    pub medians_7d: Vec<f64>,
    pub donch_top_90d: i64,
    pub donch_bot_90d: i64,
    /// Mean daily volume over the 28 days before the two `vol` covers: the
    /// normal a selling flood is measured against. `0` when unknown.
    pub vol_28d: f64,
    /// The max-rank tier, for a ranked item whose top rank traded in the last
    /// 90 days. The fields above describe rank 0 only.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ranked: Option<RankedEntry>,
    /// WFM's top rank, for an item listed by rank.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max_rank: Option<i64>,
    /// The variants priced apart (`scrape::priced_subtypes`), in WFM's order:
    /// a fish's sizes, smallest first. An inventory scan reads a fish's size
    /// against this list. Left empty until a variant has figures of its own
    /// (statistics cached before the tiers fill in at their next refresh),
    /// so a scan keeps counting the sizes as one item until it can price
    /// them apart.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub subtypes: Vec<String>,
    /// Each of `subtypes` that traded in the last 90 days, at rank 0. The
    /// fields above describe the item's busiest variant alone.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub by_subtype: BTreeMap<String, SubtypeEntry>,
}

/// One variant's figures, clamped like the fields of [`ItemEntry`].
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct SubtypeEntry {
    pub avg: f64,
    pub low_sell: f64,
    pub low5_avg: f64,
    pub low20_avg: f64,
    pub top_buy: f64,
    pub vol: i64,
    pub ratio: f64,
    pub buys: i64,
    pub sells: i64,
    pub median_now: f64,
    pub median_90d: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub thin_median: f64,
}

/// The variant tiers of a row. A blank or unreadable cell reads as none: a
/// missing tier leaves the item's own price, which is what every snapshot
/// before them carried.
fn render_subtypes(row: &csv_input::CsvRow) -> BTreeMap<String, SubtypeEntry> {
    let tiers: Vec<crate::scrape::SubtypeRow> = if row.subtype_tiers.is_empty() {
        Vec::new()
    } else {
        serde_json::from_str(&row.subtype_tiers).unwrap_or_default()
    };
    tiers
        .into_iter()
        .map(|t| {
            let avg = clamp_avg(t.avg_price_48h, t.median_90d, t.low_sell_price, t.avg_moved);
            let base = ask_baseline(avg, t.median_90d, t.avg_moved);
            let low5 = clamp_low5(t.low5_avg, base, t.low_sell_price);
            let entry = SubtypeEntry {
                avg,
                low_sell: t.low_sell_price,
                low5_avg: low5,
                low20_avg: clamp_low20(t.low20_avg, low5, base, t.low_sell_price),
                top_buy: t.top_buy_price,
                vol: t.volume_48h as i64,
                ratio: t.buy_sell_ratio,
                buys: t.live_buys,
                sells: t.live_sells,
                median_now: t.median_now,
                median_90d: t.median_90d,
                thin_median: t.thin_median,
            };
            (t.subtype, entry)
        })
        .collect()
}

/// One rank tier's figures, clamped like the rank-0 fields of [`ItemEntry`].
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct RankedEntry {
    pub rank: i64,
    pub avg: f64,
    pub low_sell: f64,
    pub low5_avg: f64,
    pub low20_avg: f64,
    pub top_buy: f64,
    pub vol: i64,
    pub buys: i64,
    pub sells: i64,
    pub median_now: f64,
    pub median_90d: f64,
    #[serde(skip_serializing_if = "is_zero")]
    pub thin_median: f64,
}

/// The ranked tier of a row, or `None` for an unranked item or a CSV that
/// predates the columns.
fn render_ranked(row: &csv_input::CsvRow) -> Option<RankedEntry> {
    let rank = parse_i64_or(&row.max_rank, 0);
    if rank <= 0 {
        return None;
    }
    let med90 = parse_f64_or(&row.ranked_median_90d, 0.0);
    let ls = parse_f64_or(&row.ranked_low_sell_price, 0.0);
    let moved = row.ranked_avg_moved == "1";
    let avg = clamp_avg(
        parse_f64_or(&row.ranked_avg_price_48h, 0.0),
        med90,
        ls,
        moved,
    );
    let base = ask_baseline(avg, med90, moved);
    let low5 = clamp_low5(parse_f64_or(&row.ranked_low5_avg, 0.0), base, ls);
    Some(RankedEntry {
        rank,
        avg,
        low_sell: ls,
        low5_avg: low5,
        low20_avg: clamp_low20(parse_f64_or(&row.ranked_low20_avg, 0.0), low5, base, ls),
        top_buy: parse_f64_or(&row.ranked_top_buy_price, 0.0),
        vol: parse_i64_or(&row.ranked_volume_48h, 0),
        buys: parse_i64_or(&row.ranked_live_buys, 0),
        sells: parse_i64_or(&row.ranked_live_sells, 0),
        median_now: parse_f64_or(&row.ranked_median_now, 0.0),
        median_90d: med90,
        thin_median: parse_f64_or(&row.ranked_thin_median, 0.0).max(0.0),
    })
}

fn is_zero(x: &f64) -> bool {
    *x == 0.0
}

/// Render a single CSV row into an [`ItemEntry`].
pub fn render_item(row: &csv_input::CsvRow, meta: &CatalogItemMeta) -> ItemEntry {
    let avg_raw = parse_f64_or(&row.avg_price_48h, 0.0);
    let med90 = parse_f64_or(&row.median_90d, 0.0);
    let ls = parse_f64_or(&row.low_sell_price, 0.0);
    let moved = row.avg_moved == "1";
    let avg = clamp_avg(avg_raw, med90, ls, moved);
    let base = ask_baseline(avg, med90, moved);
    let low5 = clamp_low5(parse_f64_or(&row.low5_avg, 0.0), base, ls);
    let by_subtype = render_subtypes(row);

    ItemEntry {
        avg,
        low_sell: ls,
        low5_avg: low5,
        low20_avg: clamp_low20(parse_f64_or(&row.low20_avg, 0.0), low5, base, ls),
        top_buy: parse_f64_or(&row.top_buy_price, 0.0),
        price_basis: (row.price_basis == "unit").then_some("unit"),
        vol: parse_i64_or(&row.volume_48h, 0),
        ratio: parse_f64_or(&row.buy_sell_ratio, 0.0),
        buys: parse_i64_or(&row.live_buys, 0),
        sells: parse_i64_or(&row.live_sells, 0),
        tags: meta.tags.clone(),
        ducats: meta.ducats,
        median_now: {
            let raw = row.median_now.as_str();
            // old CSVs lack median_now - fall back to median_90d
            let val = if raw.is_empty() {
                row.median_90d.as_str()
            } else {
                raw
            };
            parse_f64_or(val, 0.0)
        },
        median_90d: med90,
        thin_median: parse_f64_or(&row.thin_median, 0.0).max(0.0),
        medians_7d: csv_input::parse_medians_7d(&row.medians_7d),
        donch_top_90d: parse_i64_or(&row.donch_top_90d, 0),
        donch_bot_90d: parse_i64_or(&row.donch_bot_90d, 0),
        vol_28d: parse_f64_or(&row.vol_28d, 0.0).max(0.0),
        ranked: render_ranked(row),
        max_rank: meta.max_rank.filter(|r| *r > 0),
        subtypes: if by_subtype.is_empty() {
            Vec::new()
        } else {
            crate::scrape::priced_subtypes(&meta.tags, meta.max_rank, &meta.subtypes)
        },
        by_subtype,
    }
}

/// Render all rows into a slug→[`ItemEntry`] map.
pub fn render_items(
    rows: &[csv_input::CsvRow],
    meta_by_slug: &HashMap<String, CatalogItemMeta>,
) -> HashMap<String, ItemEntry> {
    let mut items = HashMap::new();
    for r in rows {
        let slug = r.url_name.clone();
        if slug.is_empty() {
            continue;
        }
        let meta = meta_by_slug.get(&slug).cloned().unwrap_or_default();
        items.insert(slug, render_item(r, &meta));
    }
    items
}

#[derive(Debug, Clone, Serialize)]
pub struct Snapshot {
    pub updated_at: String,
    pub platform: String,
    pub item_count: usize,
    pub catalog_count: usize,
    pub source: String,
    pub catalog: HashMap<String, String>,
    pub items: HashMap<String, ItemEntry>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub path_to_info: HashMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub set_to_parts: HashMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub relic_rewards: HashMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub vault_status: HashMap<String, String>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub baro: HashMap<String, serde_json::Value>,
    /// `weapons: {slug: {name, disposition, group, riven_type, req_mr}}` +
    /// `changes: [{slug, name, from, to, seen_at}]` (rolling 90 d) - see
    /// `ingest::fetch_rivens`.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub rivens: HashMap<String, serde_json::Value>,
    /// `primes: {set_slug: {name, released, vaulted, vault_date, …}}` +
    /// `resurgence: [{from, to, pack, frames}]` + `resurgence_current` - see
    /// `ingest::fetch_calendar`.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub calendar: HashMap<String, serde_json::Value>,
    /// `{slug: {name, unrolled?, rolled?}}` - DE's weekly riven price bands
    /// per weapon × reroll-state - see `ingest::fetch_riven_stats`.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub riven_stats: HashMap<String, serde_json::Value>,
    /// `{slug: {build_price, build_time, rush_price, ingredients[]}}` keyed by
    /// the item the recipe PRODUCES - see `de_extract::recipes_from_export`.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub recipes: HashMap<String, serde_json::Value>,
    /// `{slug: {name, category, year, share, peak_mr, by_mr[]}}` - DE's annual
    /// usage telemetry, keyed by the PARENT's slug. See
    /// `de_extract::usage_from_export`.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub usage: HashMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "UsageHistorySurface::is_empty")]
    pub usage_history: UsageHistorySurface,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub surface_fetched_at: HashMap<String, String>,
    /// Observation provenance is separate from data freshness: an unchanged
    /// hash check is fresh evidence about old data, while an outage is not.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub surface_provenance: HashMap<String, SurfaceProvenance>,
    /// Per-key evidence stamps for the surfaces a partial fetch can merge, read
    /// back by the next build. See `reconcile::KeyStamps`.
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    pub surface_key_fetched_at: HashMap<String, crate::pipeline::reconcile::KeyStamps>,
    #[serde(default, skip_serializing_if = "EventRewardsSurface::is_empty")]
    pub event_rewards: EventRewardsSurface,
    /// `{language: {fetched_at, names: {slug: name}}}` for relic rewards, read
    /// by the desktop's reward-screen OCR - see `pipeline::reward_names`.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub reward_names: crate::pipeline::reward_names::RewardNames,
    /// Digital Extremes provenance + the worldState-only surfaces.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub de: Option<DeSurface>,
    /// The homepage's three scored sample rows - see `pipeline::handoff`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub handoff_sample: Vec<crate::pipeline::handoff::HandoffPick>,
    /// What the desktop would advise for each item, and the homepage's lists.
    #[serde(skip_serializing_if = "market_domain::board::SellBoard::is_empty")]
    pub sell_board: market_domain::board::SellBoard,
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct UsageHistorySurface {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub years: Vec<u16>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub by_year: std::collections::BTreeMap<u16, HashMap<String, serde_json::Value>>,
}

impl UsageHistorySurface {
    pub fn is_empty(&self) -> bool {
        self.years.is_empty() || self.by_year.is_empty()
    }
}

#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct EventRewardsSurface {
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub goals: std::collections::BTreeMap<String, serde_json::Value>,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub events: std::collections::BTreeMap<String, serde_json::Value>,
}

impl EventRewardsSurface {
    pub fn is_empty(&self) -> bool {
        self.goals.is_empty() && self.events.is_empty()
    }
}

#[derive(Debug, Clone, serde::Serialize)]
pub struct SurfaceProvenance {
    pub disposition: crate::pipeline::reconcile::Disposition,
    pub attempted_at: String,
    pub data_fetched_at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
}

/// What one cycle took from DE, and what only DE can give.
///
/// `hashes` is provenance AND mechanism: next cycle compares it against a
/// freshly fetched 490-byte index and refetches only what moved. It is carried
/// forward verbatim when DE is unreachable, so an outage costs one skipped
/// cycle rather than a full re-download on recovery.
#[derive(Debug, Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct DeSurface {
    /// Export manifest basename → content hash, as published this cycle.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub hashes: std::collections::BTreeMap<String, String>,
    /// Manifests whose hash moved this cycle - a patch-day signal in itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub changed: Vec<String>,
    /// Whether worldState answered with an object. This does not describe
    /// individual children, and Baro may still be fresh from warframestat.
    pub world_ok: bool,
    /// Child timestamps do not inherit their parent's freshness. A successful
    /// PC weekly-riven fetch must not make a failed Switch child look current.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub child_fetched_at: std::collections::BTreeMap<String, String>,
    /// Announced Prime Vault rotations - the real thing, not the estimate.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vault_rotation: Vec<serde_json::Value>,
    /// Darvo's daily deal.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub deals: Vec<serde_json::Value>,
    /// Alerts and their rewards, named from `ExportResources` where the
    /// catalogue has no entry.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub alerts: Vec<serde_json::Value>,
    /// Game-wide boosters, such as double resource drops.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub boosters: Vec<serde_json::Value>,
    /// The running Nightwave season: none or one row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub nightwave: Vec<serde_json::Value>,
    /// `{slug: ducats}` for exactly the slugs DE's recipe tree set.
    ///
    /// This is PROVENANCE, and it is load-bearing. Ducats are an override on a
    /// catalogue rebuilt from warframe.market every cycle, so when the recipes
    /// manifest fails the override has to be re-applied from the prior
    /// snapshot - and without knowing which values were DE's, that carry would
    /// also stamp stale WFM values over fresh, legitimately-corrected ones.
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub ducats: std::collections::BTreeMap<String, i64>,
}

/// Assemble a [`Snapshot`] from rendered items + catalog + all surfaces.
///
/// The `now` parameter is the injected clock (see [`clock`]); every
/// timestamp in the snapshot - including per-surface stamps - flows
/// through it.
#[allow(clippy::too_many_arguments)]
pub fn assemble_snapshot(
    now: Timestamp,
    catalog: HashMap<String, String>,
    items: HashMap<String, ItemEntry>,
    path_to_info: HashMap<String, serde_json::Value>,
    set_to_parts: HashMap<String, serde_json::Value>,
    relic_rewards: HashMap<String, serde_json::Value>,
    vault_status: HashMap<String, String>,
    baro: HashMap<String, serde_json::Value>,
    rivens: HashMap<String, serde_json::Value>,
    calendar: HashMap<String, serde_json::Value>,
    riven_stats: HashMap<String, serde_json::Value>,
    recipes: HashMap<String, serde_json::Value>,
    usage: HashMap<String, serde_json::Value>,
    usage_history: UsageHistorySurface,
    surface_fetched_at: HashMap<String, String>,
) -> Snapshot {
    Snapshot {
        updated_at: clock::iso_z(now),
        platform: "pc".to_string(),
        item_count: items.len(),
        catalog_count: catalog.len(),
        source: "bootstrap from wfm_results.csv + /v2/items".to_string(),
        // Set by the caller after assembly - DE's surfaces are built from
        // manifests that may legitimately be absent this cycle.
        de: None,
        catalog,
        items,
        path_to_info,
        set_to_parts,
        relic_rewards,
        vault_status,
        baro,
        rivens,
        calendar,
        riven_stats,
        recipes,
        usage,
        usage_history,
        surface_fetched_at,
        surface_provenance: HashMap::new(),
        surface_key_fetched_at: HashMap::new(),
        event_rewards: EventRewardsSurface::default(),
        reward_names: Default::default(),
        handoff_sample: Vec::new(),
        sell_board: Default::default(),
    }
}

fn parse_f64_or(s: &str, default: f64) -> f64 {
    let s = s.trim();
    if s.is_empty() {
        return default;
    }
    s.parse().unwrap_or(default)
}

fn parse_i64_or(s: &str, default: i64) -> i64 {
    let s = s.trim();
    if s.is_empty() {
        return default;
    }
    // The scraper writes some integer columns float-formatted ("15.0");
    // read them as float, truncated toward zero. Falling back to a
    // bare i64 parse silently zeroed every such value (caught by the first
    // real-data shadow run: 2857 Donchian diffs).
    s.parse()
        .or_else(|_| s.parse::<f64>().map(|f| f.trunc() as i64))
        .unwrap_or(default)
}

#[cfg(test)]
mod tests {
    use super::*;
    use csv_input::CsvRow;

    fn test_meta() -> CatalogItemMeta {
        CatalogItemMeta {
            tags: vec!["mod".to_string()],
            ducats: Some(0),
            max_rank: Some(10),
            ..Default::default()
        }
    }

    fn test_row() -> CsvRow {
        CsvRow {
            url_name: "primed_continuity".into(),
            name: "Primed Continuity".into(),
            live_buys: "12".into(),
            live_sells: "18".into(),
            buy_sell_ratio: "0.67".into(),
            top_buy_price: "35".into(),
            low_sell_price: "42".into(),
            low5_avg: "42.6".into(),
            volume_48h: "384".into(),
            avg_price_48h: "43.2".into(),
            median_now: "37".into(),
            median_90d: "33".into(),
            medians_7d: "[33, 36, 42]".into(),
            donch_top_90d: "45".into(),
            donch_bot_90d: "15".into(),
            ..Default::default()
        }
    }

    #[test]
    fn writes_every_name_the_desktop_reader_takes() {
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/market-contract/reader-fields.json"
        ))
        .unwrap();
        let names = |key: &str| -> Vec<String> {
            contract[key]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect()
        };

        let item = serde_json::to_value(render_item(&test_row(), &test_meta())).unwrap();
        // Only an item priced by size writes its sizes.
        let tier = |subtype: &str| crate::scrape::SubtypeRow {
            subtype: subtype.into(),
            live_buys: 1,
            live_sells: 1,
            buy_sell_ratio: 1.0,
            top_buy_price: 5.0,
            low_sell_price: 6.0,
            low5_avg: 6.0,
            low20_avg: 6.0,
            volume_48h: 3.0,
            avg_price_48h: 6.0,
            median_now: 6.0,
            median_90d: 6.0,
            thin_median: 0.0,
            avg_moved: false,
        };
        let fish_row = CsvRow {
            subtype_tiers: serde_json::to_string(&[tier("small"), tier("large")]).unwrap(),
            ..test_row()
        };
        let fish_meta = CatalogItemMeta {
            tags: vec!["fish".into()],
            subtypes: vec!["small".into(), "large".into()],
            ..Default::default()
        };
        let fish = serde_json::to_value(render_item(&fish_row, &fish_meta)).unwrap();
        // Only a ranked item writes its priced rank.
        let ranked_row = CsvRow {
            max_rank: "5".into(),
            ..test_row()
        };
        let ranked = serde_json::to_value(render_item(&ranked_row, &test_meta())).unwrap();
        // Only an item without a baseline writes its thin median.
        let thin_row = CsvRow {
            median_now: "0".into(),
            median_90d: "0".into(),
            thin_median: "15".into(),
            ..test_row()
        };
        let thin = serde_json::to_value(render_item(&thin_row, &test_meta())).unwrap();
        assert!(item.get("thin_median").is_none());
        for field in names("item") {
            assert!(
                item.get(&field)
                    .or_else(|| fish.get(&field))
                    .or_else(|| ranked.get(&field))
                    .or_else(|| thin.get(&field))
                    .is_some(),
                "items no longer carry `{field}`"
            );
        }

        let one = |value: serde_json::Value| HashMap::from([("k".to_string(), value)]);
        let mut snapshot = assemble_snapshot(
            jiff::Timestamp::UNIX_EPOCH,
            HashMap::from([("k".to_string(), "k".to_string())]),
            HashMap::from([("k".to_string(), render_item(&test_row(), &test_meta()))]),
            one(serde_json::json!({})),
            one(serde_json::json!({})),
            one(serde_json::json!([])),
            HashMap::new(),
            HashMap::new(),
            one(serde_json::json!({})),
            one(serde_json::json!({})),
            HashMap::new(),
            HashMap::new(),
            one(serde_json::json!({})),
            UsageHistorySurface::default(),
            HashMap::new(),
        );
        let localized = crate::pipeline::reward_names::LocalizedNames {
            fetched_at: String::new(),
            names: std::collections::BTreeMap::new(),
        };
        let localized_value = serde_json::to_value(&localized).unwrap();
        snapshot.reward_names.insert("de".to_string(), localized);
        let top = serde_json::to_value(&snapshot).unwrap();
        for key in names("top") {
            assert!(
                top.get(&key).is_some(),
                "the snapshot no longer writes `{key}`"
            );
        }
        for field in names("reward_names") {
            assert!(
                localized_value.get(&field).is_some(),
                "reward_names entries no longer carry `{field}`"
            );
        }

        // The nested maps are built as untyped JSON in ingest, so their names
        // are held against the builders' source.
        let catalog = include_str!("../ingest/catalog.rs");
        let extract = include_str!("../ingest/de/extract.rs");
        let relics = include_str!("../ingest/relics.rs");
        let calendar = include_str!("../ingest/calendar.rs");
        for (key, sources) in [
            ("path_to_info", vec![catalog]),
            ("set", vec![catalog]),
            ("set_part", vec![catalog, extract]),
            ("relic_reward", vec![relics, extract]),
            ("calendar", vec![calendar]),
            ("prime", vec![calendar]),
        ] {
            for field in names(key) {
                for source in &sources {
                    assert!(
                        source.contains(&format!("\"{field}\"")),
                        "a {key} builder no longer writes `{field}`"
                    );
                }
            }
        }
    }

    #[test]
    fn render_item_clamps_and_populates_all_fields() {
        let entry = render_item(&test_row(), &test_meta());
        assert_eq!(entry.avg, 43.2); // within 3x of median_90d(33) → unchanged
        assert_eq!(entry.low_sell, 42.0);
        assert_eq!(entry.low5_avg, 42.6); // within 3x of 33 → unchanged
        assert_eq!(entry.top_buy, 35.0);
        assert_eq!(entry.vol, 384);
        assert_eq!(entry.ratio, 0.67);
        assert_eq!(entry.buys, 12);
        assert_eq!(entry.sells, 18);
        assert_eq!(entry.tags, vec!["mod"]);
        assert_eq!(entry.ducats, Some(0));
        assert_eq!(entry.median_now, 37.0);
        assert_eq!(entry.median_90d, 33.0);
        assert_eq!(entry.medians_7d, vec![33.0, 36.0, 42.0]);
        assert_eq!(entry.donch_top_90d, 45);
        assert_eq!(entry.donch_bot_90d, 15);
    }

    #[test]
    fn certifies_only_normalized_csv_prices_and_preserves_fractions() {
        let mut row = test_row();
        assert!(serde_json::to_value(render_item(&row, &test_meta()))
            .unwrap()
            .get("price_basis")
            .is_none());
        row.price_basis = "unit".into();
        row.low_sell_price = "7.2".into();
        row.top_buy_price = "6.8".into();
        let entry = render_item(&row, &test_meta());
        assert_eq!(entry.low_sell, 7.2);
        assert_eq!(entry.top_buy, 6.8);
        assert_eq!(serde_json::to_value(entry).unwrap()["price_basis"], "unit");
    }

    #[test]
    fn render_item_clamp_avg_triggers_on_outlier() {
        let mut row = test_row();
        row.avg_price_48h = "500".into();
        row.median_90d = "9".into();
        let entry = render_item(&row, &test_meta());
        assert_eq!(entry.avg, 9.0); // clamped to median
    }

    #[test]
    fn render_item_without_a_baseline_clamps_avg_to_the_ask() {
        // arcane_transposition on launch day: one 20,000p trade, 10p ask.
        let mut row = test_row();
        row.avg_price_48h = "20000".into();
        row.median_90d = "0".into();
        row.low_sell_price = "10".into();
        let entry = render_item(&row, &test_meta());
        assert_eq!(entry.avg, 30.0); // held within 3x of the ask
    }

    #[test]
    fn render_item_clamp_low5_triggers_on_cliff_book() {
        let mut row = test_row();
        row.low5_avg = "35.2".into();
        row.low_sell_price = "5".into();
        row.median_90d = "5".into();
        let entry = render_item(&row, &test_meta());
        assert_eq!(entry.low5_avg, 5.0); // clamped to median
    }

    #[test]
    fn render_item_median_now_falls_back_to_median_90d() {
        let mut row = test_row();
        row.median_now = "".into(); // old CSV
        row.median_90d = "33".into();
        let entry = render_item(&row, &test_meta());
        assert_eq!(entry.median_now, 33.0);
    }

    #[test]
    fn render_item_carries_and_clamps_low20() {
        let mut row = test_row();
        row.low20_avg = "47.3".into();
        assert_eq!(render_item(&row, &test_meta()).low20_avg, 47.3);
        // A cliff book: twenty asks average far above the 90-day median while
        // the cheapest ask sits near it - the same clamp low5 gets.
        row.median_90d = "5".into();
        row.low_sell_price = "5".into();
        row.low20_avg = "61.0".into();
        assert_eq!(render_item(&row, &test_meta()).low20_avg, 5.0);

        // A deep book clamped to a median below every live ask is floored at
        // the 5-ask mean instead (Paris Prime Grip, first live sweep).
        row.median_90d = "3".into();
        row.low_sell_price = "4".into();
        row.low5_avg = "5.4".into();
        row.low20_avg = "11.2".into();
        let entry = render_item(&row, &test_meta());
        assert_eq!(entry.low20_avg, 5.4);
        assert!(entry.low20_avg >= entry.low_sell);
    }

    #[test]
    fn render_item_empty_fields_default_to_zero() {
        let row = CsvRow {
            url_name: "empty_item".into(),
            ..Default::default()
        };
        let entry = render_item(&row, &CatalogItemMeta::default());
        assert_eq!(entry.avg, 0.0);
        assert_eq!(entry.low_sell, 0.0);
        assert_eq!(entry.low5_avg, 0.0);
        assert_eq!(entry.low20_avg, 0.0); // CSV from before the column
        assert_eq!(entry.top_buy, 0.0);
        assert_eq!(entry.vol, 0);
        assert_eq!(entry.ratio, 0.0);
        assert_eq!(entry.buys, 0);
        assert_eq!(entry.sells, 0);
        assert_eq!(entry.median_now, 0.0);
        assert_eq!(entry.median_90d, 0.0);
        assert!(entry.medians_7d.is_empty());
        assert_eq!(entry.donch_top_90d, 0);
        assert_eq!(entry.donch_bot_90d, 0);
        assert_eq!(entry.vol_28d, 0.0); // CSV from before the column
        assert!(entry.tags.is_empty());
        assert_eq!(entry.ducats, None);
    }

    #[test]
    fn render_item_carries_and_clamps_the_ranked_tier() {
        let mut row = test_row();
        assert_eq!(render_item(&row, &test_meta()).ranked, None);
        let json = serde_json::to_value(render_item(&row, &test_meta())).unwrap();
        assert!(
            json.get("ranked").is_none(),
            "unranked entries omit the key"
        );

        row.max_rank = "10".into();
        row.ranked_low_sell_price = "140".into();
        row.ranked_low5_avg = "151.2".into();
        row.ranked_low20_avg = "160".into();
        row.ranked_top_buy_price = "120".into();
        row.ranked_avg_price_48h = "900".into();
        row.ranked_volume_48h = "6".into();
        row.ranked_live_buys = "4".into();
        row.ranked_live_sells = "11".into();
        row.ranked_median_now = "148".into();
        row.ranked_median_90d = "145".into();
        let ranked = render_item(&row, &test_meta()).ranked.expect("ranked tier");
        assert_eq!(ranked.rank, 10);
        assert_eq!(
            (ranked.low_sell, ranked.low5_avg, ranked.low20_avg),
            (140.0, 151.2, 160.0)
        );
        assert_eq!(
            ranked.avg, 145.0,
            "an outlier average clamps to the tier's own median"
        );
        assert_eq!(
            (ranked.top_buy, ranked.vol, ranked.buys, ranked.sells),
            (120.0, 6, 4, 11)
        );
        assert_eq!((ranked.median_now, ranked.median_90d), (148.0, 145.0));
        // The rank-0 fields are untouched by the ranked columns.
        assert_eq!(render_item(&row, &test_meta()).low_sell, 42.0);
    }

    #[test]
    fn render_item_carries_the_volume_baseline() {
        let mut row = test_row();
        row.vol_28d = "61.5".into();
        assert_eq!(render_item(&row, &test_meta()).vol_28d, 61.5);
        row.vol_28d = "-3".into();
        assert_eq!(render_item(&row, &test_meta()).vol_28d, 0.0);
    }

    #[test]
    fn render_items_multiple_rows() {
        let rows = vec![
            CsvRow {
                url_name: "slug_a".into(),
                low_sell_price: "10".into(),
                median_90d: "10".into(),
                ..Default::default()
            },
            CsvRow {
                url_name: "slug_b".into(),
                low_sell_price: "20".into(),
                median_90d: "20".into(),
                ..Default::default()
            },
        ];
        let meta = HashMap::new();
        let items = render_items(&rows, &meta);
        assert_eq!(items.len(), 2);
        assert_eq!(items.get("slug_a").unwrap().low_sell, 10.0);
        assert_eq!(items.get("slug_b").unwrap().low_sell, 20.0);
    }

    #[test]
    fn render_items_skips_empty_slug() {
        let rows = vec![
            CsvRow {
                url_name: "".into(),
                ..Default::default()
            },
            CsvRow {
                url_name: "ok".into(),
                low_sell_price: "5".into(),
                median_90d: "5".into(),
                ..Default::default()
            },
        ];
        let items = render_items(&rows, &HashMap::new());
        assert_eq!(items.len(), 1);
    }
}
