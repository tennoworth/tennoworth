//! Desktop "what to sell right now": join the latest inventory snapshot × the
//! market snapshot, rank by the shared sell-priority score, and return the top
//! sellables. Backs BOTH the tray menu and the post-scan notification.
//!
//! Three moving parts:
//!   1. RESOLUTION. The snapshot stores DE item paths (`/Lotus/...`); the market
//!      is keyed by WFM slug. `resolve` mirrors the primary paths of
//!      market_domain::inventory's resolution: market.json's baked `path_to_info`
//!      (direct path→slug for prime parts/warframes), then the wfstat catalog
//!      (path→name, with Component/Blueprint trimming) → market's `catalog`
//!      (name→slug), then a de-camelled name guess. Relic refinement subtypes
//!      are NOT reconstructed - the snapshot doesn't carry per-instance subtype -
//!      so relics collapse to their base slug (a low-value edge for a top-5 tray).
//!   2. SCORING. `market_domain::math::sell_priority` - the only implementation;
//!      the SPA reads its scores from `score_inventory`. We only rank; we never
//!      re-derive the score.
//!   3. DATA FLOOR. Both catalogs are bundled from `frontend/public/*.json`, so
//!      the tray works offline on a first run before any refresh. The live
//!      market prefers the app-data cache (last known-good from the server)
//!      over the compile-time bundle.

use std::collections::{BTreeMap, HashMap};

#[cfg(test)]
use market_domain::inventory::{path_guess_candidates, slug_guess};
#[cfg(test)]
use market_domain::math::sell_priority;
use market_domain::math::sell_priority::PricedEntry;
use serde::{Deserialize, Deserializer};

#[cfg(test)]
use crate::persistence::Db;
#[cfg(test)]
use crate::services::market::cache::MarketCache;

mod market;
mod quantities;
mod ranking;
mod resolution;
mod rewards;

pub use quantities::Held;
#[cfg(test)]
pub(crate) use ranking::tests::{dates_only, pick_lists};
pub use ranking::{build_notification, page_advice, rank_sellables, top_picks, AdviceSource};
pub use rewards::LiveReward;

/// Compile-time floors - always present because `frontend/public/*.json` is
/// committed (unlike the gitignored `dist-desktop`, so `include_str!` never
/// breaks a fresh checkout). The market floor is only used when the app-data
/// cache is absent/corrupt; the catalog never changes at runtime.
pub(crate) const BUNDLED_MARKET: &str =
    include_str!("../../../../../../frontend/public/market.json");
const BUNDLED_CATALOG: &str = include_str!("../../../../../../frontend/public/wfstat-catalog.json");

/// One ranked sellable row - the shape the tray label and the notification both
/// read, and what `top_sellables` returns to the SPA. `price` is the clamped
/// clearing price; `score` is the usage-weighted prioritization score.
#[derive(serde::Serialize, Debug, Clone, PartialEq)]
pub struct SellableRow {
    pub name: String,
    pub slug: String,
    pub sellable_qty: i64,
    pub price: f64,
    pub score: f64,
    /// Under 3 trades / 48 h: worth listing, too slow for a pick.
    pub patience: bool,
    /// Where the price sits in its 90-day channel; see `MarketEntry::timing`.
    pub timing: market_domain::scoring::Timing,
}

/// The post-scan summary payload: how many items are worth listing and
/// their total realizable plat (Σ sellable_qty × clearing price).
#[derive(serde::Serialize, Debug, Clone, Copy, PartialEq)]
pub struct ScanNotification {
    pub count: usize,
    pub total_plat: i64,
}

#[derive(Deserialize)]
struct MarketEntry {
    #[serde(default)]
    vol: f64,
    #[serde(default)]
    low_sell: f64,
    #[serde(default)]
    avg: f64,
    #[serde(default)]
    median_now: f64,
    #[serde(default)]
    median_90d: f64,
    #[serde(default)]
    thin_median: f64,
    #[serde(default)]
    top_buy: f64,
    #[serde(default)]
    donch_top_90d: f64,
    #[serde(default)]
    donch_bot_90d: f64,
    #[serde(default)]
    vol_28d: f64,
    #[serde(default)]
    ducats: Option<i64>,
    #[serde(default)]
    tags: Vec<String>,
    /// The variants the snapshot prices apart (a fish's sizes). A relic's
    /// refinements are not among them.
    #[serde(default, deserialize_with = "null_default")]
    subtypes: Vec<String>,
    /// The max-rank tier priced apart. Kept as JSON and read leniently: an
    /// odd tier must not discard the whole snapshot for the bundled one.
    #[serde(default)]
    ranked: Option<serde_json::Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OverlayCatalogItem {
    pub name: String,
    pub slug: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OverlayMarketFacts {
    pub cached_platinum: Option<u32>,
    pub ducats: Option<u32>,
}

impl MarketEntry {
    fn priced(&self) -> PricedEntry {
        PricedEntry {
            vol: self.vol,
            low_sell: self.low_sell,
            avg: self.avg,
            median_now: self.median_now,
            median_90d: self.median_90d,
            thin_median: self.thin_median,
        }
    }

    /// The same price position the Sell table's Advice column reads, so Top
    /// picks and the digest answer each row as the table does.
    fn timing(&self) -> market_domain::scoring::Timing {
        let channel = market_domain::scoring::ScoringMarketEntry {
            median_now: Some(self.median_now),
            median_90d: Some(self.median_90d),
            vol: Some(self.vol),
            vol_28d: Some(self.vol_28d),
            low_sell: Some(self.low_sell),
            top_buy: Some(self.top_buy),
            donch_top_90d: Some(self.donch_top_90d),
            donch_bot_90d: Some(self.donch_bot_90d),
            ..Default::default()
        };
        market_domain::scoring::price_timing(&channel)
    }
}

#[derive(Deserialize)]
struct PathInfo {
    #[serde(default)]
    name: String,
    #[serde(default)]
    slug: String,
}

#[derive(Deserialize)]
struct SetPart {
    #[serde(default)]
    slug: String,
    #[serde(default)]
    component_name: String,
    #[serde(default)]
    quantity: Option<u32>,
}

#[derive(Deserialize)]
struct SetEntry {
    #[serde(default)]
    name: String,
    #[serde(default)]
    parts: Vec<SetPart>,
}

#[derive(Deserialize)]
struct RelicRewardEntry {
    #[serde(default)]
    reward_name: String,
    #[serde(default)]
    reward_slug: String,
}

#[derive(Deserialize, Default)]
struct LocalizedRewardNames {
    #[serde(default, deserialize_with = "null_default")]
    names: HashMap<String, String>,
}

fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Deserialize)]
pub struct MarketData {
    /// The snapshot's own stamp. Read only to order the app-data cache against
    /// the bundled floor; older cached files predate it, hence the default.
    #[serde(default)]
    updated_at: Option<String>,
    #[serde(default)]
    items: HashMap<String, MarketEntry>,
    /// name (lowercased) → WFM slug.
    #[serde(default, deserialize_with = "null_default")]
    catalog: HashMap<String, String>,
    /// DE path → {name, slug} - prime parts pre-baked by the scraper.
    #[serde(default, deserialize_with = "null_default")]
    path_to_info: HashMap<String, PathInfo>,
    #[serde(default, deserialize_with = "null_default")]
    usage: BTreeMap<String, serde_json::Value>,
    #[serde(default, deserialize_with = "null_default")]
    set_to_parts: HashMap<String, SetEntry>,
    #[serde(default, deserialize_with = "null_default")]
    relic_rewards: HashMap<String, Vec<RelicRewardEntry>>,
    /// WFM language → localized relic-reward names, for reward-screen OCR in
    /// a non-English game. Optional like the maps above.
    #[serde(default, deserialize_with = "null_default")]
    reward_names: HashMap<String, LocalizedRewardNames>,
    /// The riven weapons and stat manifest, for the verdicts a riven sale
    /// report carries. Read leniently: a riven surface this build cannot read
    /// must not cost the tray its whole market.
    #[serde(default, deserialize_with = "lenient_rivens")]
    rivens: Option<market_domain::rivens::sold::RivenRefs>,
    /// The day each prime came out, by set, from the snapshot's `calendar`.
    #[serde(default, rename = "calendar", deserialize_with = "release_days")]
    released: BTreeMap<String, String>,
}

fn release_days<'de, D: Deserializer<'de>>(d: D) -> Result<BTreeMap<String, String>, D::Error> {
    let calendar = serde_json::Value::deserialize(d)?;
    Ok(market_domain::scoring::release_days(calendar.get("primes")))
}

fn lenient_rivens<'de, D: Deserializer<'de>>(
    d: D,
) -> Result<Option<market_domain::rivens::sold::RivenRefs>, D::Error> {
    let value = serde_json::Value::deserialize(d)?;
    Ok(serde_json::from_value(value).ok())
}

#[cfg(test)]
mod tests {
    use super::*;
    use market_domain::inventory::path_name_guess;

    /// Every field here defaults, so a name the reader misspells or stops
    /// taking reads as zero without an error. The names are the ones
    /// wfm-scrape's render tests hold the writer to; each one must land in a
    /// field, and every field must come from one.
    #[test]
    fn reads_exactly_the_names_the_pipeline_is_held_to() {
        let contract: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../../tests/fixtures/market-contract/reader-fields.json"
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
        let object = |key: &str, sample: &dyn Fn(&str) -> serde_json::Value| {
            serde_json::Value::Object(names(key).iter().map(|n| (n.clone(), sample(n))).collect())
        };

        let item = object("item", &|name| match name {
            "tags" | "subtypes" => serde_json::json!(["x"]),
            _ => serde_json::json!(7),
        });
        let MarketEntry {
            vol,
            low_sell,
            avg,
            median_now,
            median_90d,
            thin_median,
            top_buy,
            donch_top_90d,
            donch_bot_90d,
            vol_28d,
            ducats,
            tags,
            subtypes,
            ranked,
        } = serde_json::from_value(item).unwrap();
        for (field, value) in [
            ("vol", vol),
            ("low_sell", low_sell),
            ("avg", avg),
            ("median_now", median_now),
            ("median_90d", median_90d),
            ("thin_median", thin_median),
            ("top_buy", top_buy),
            ("donch_top_90d", donch_top_90d),
            ("donch_bot_90d", donch_bot_90d),
            ("vol_28d", vol_28d),
        ] {
            assert_eq!(value, 7.0, "MarketEntry does not read `{field}`");
        }
        assert_eq!(ducats, Some(7), "MarketEntry does not read `ducats`");
        assert_eq!(tags, ["x"], "MarketEntry does not read `tags`");
        assert_eq!(subtypes, ["x"], "MarketEntry does not read `subtypes`");
        assert!(ranked.is_some(), "MarketEntry does not read `ranked`");
        assert_eq!(
            names("item").len(),
            14,
            "the contract names an item field MarketEntry does not read"
        );

        let text = |_: &str| serde_json::json!("x");
        let PathInfo { name, slug } =
            serde_json::from_value(object("path_to_info", &text)).unwrap();
        assert!(
            !name.is_empty() && !slug.is_empty(),
            "PathInfo misses a contract name"
        );
        assert_eq!(names("path_to_info").len(), 2);

        let part = object("set_part", &|name| match name {
            "quantity" => serde_json::json!(2),
            _ => serde_json::json!("x"),
        });
        let SetPart {
            slug,
            component_name,
            quantity,
        } = serde_json::from_value(part.clone()).unwrap();
        assert!(
            !slug.is_empty() && !component_name.is_empty() && quantity == Some(2),
            "SetPart misses a contract name"
        );
        assert_eq!(names("set_part").len(), 3);
        let set = object("set", &|name| match name {
            "parts" => serde_json::json!([part.clone()]),
            _ => serde_json::json!("x"),
        });
        let SetEntry { name, parts } = serde_json::from_value(set).unwrap();
        assert!(
            !name.is_empty() && parts.len() == 1,
            "SetEntry misses a contract name"
        );
        assert_eq!(names("set").len(), 2);

        let RelicRewardEntry {
            reward_name,
            reward_slug,
        } = serde_json::from_value(object("relic_reward", &text)).unwrap();
        assert!(
            !reward_name.is_empty() && !reward_slug.is_empty(),
            "RelicRewardEntry misses a contract name"
        );
        assert_eq!(names("relic_reward").len(), 2);

        let LocalizedRewardNames { names: localized } =
            serde_json::from_value(object("reward_names", &|_| serde_json::json!({ "k": "v" })))
                .unwrap();
        assert!(
            !localized.is_empty(),
            "LocalizedRewardNames misses a contract name"
        );
        assert_eq!(names("reward_names").len(), 1);

        let top = object("top", &|key| match key {
            "updated_at" => serde_json::json!("x"),
            "items" => serde_json::json!({ "k": {} }),
            "catalog" => serde_json::json!({ "k": "k" }),
            "relic_rewards" => serde_json::json!({ "k": [] }),
            "rivens" => serde_json::json!({ "weapons": { "k": {} } }),
            "calendar" => serde_json::json!({
                names("calendar")[0].as_str(): { "k": { names("prime")[0].as_str(): "2025-12-10" } }
            }),
            "path_to_info" | "usage" | "set_to_parts" | "reward_names" => {
                serde_json::json!({ "k": {} })
            }
            other => panic!("no sample for top-level `{other}`; add one"),
        });
        let MarketData {
            updated_at,
            items,
            catalog,
            path_to_info,
            usage,
            set_to_parts,
            relic_rewards,
            reward_names,
            rivens,
            released,
        } = serde_json::from_value(top).unwrap();
        assert!(
            updated_at.is_some(),
            "MarketData does not read `updated_at`"
        );
        for (key, empty) in [
            ("items", items.is_empty()),
            ("catalog", catalog.is_empty()),
            ("path_to_info", path_to_info.is_empty()),
            ("usage", usage.is_empty()),
            ("set_to_parts", set_to_parts.is_empty()),
            ("relic_rewards", relic_rewards.is_empty()),
            ("reward_names", reward_names.is_empty()),
            ("rivens", rivens.is_none()),
            ("calendar", released.is_empty()),
        ] {
            assert!(!empty, "MarketData does not read `{key}`");
        }
        assert_eq!(
            names("top").len(),
            10,
            "the contract names a top-level map MarketData does not read"
        );
    }

    #[test]
    fn the_snapshot_names_the_sets_a_trade_can_be_read_as() {
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": {},
            "catalog": {"nova prime set": "nova_prime_set", "nova prime blueprint": "nova_prime_blueprint"},
            "set_to_parts": {"nova_prime_set": {"name": "Nova Prime", "parts": [
                {"slug": "nova_prime_blueprint", "component_name": "Blueprint", "quantity": 1}
            ]}}
        }))
        .expect("market");
        let sets = market.ledger_sets();
        assert_eq!(sets.len(), 1);
        let set = &sets[0];
        assert_eq!(
            (set.slug.as_str(), set.name.as_str()),
            ("nova_prime_set", "Nova Prime Set")
        );
        assert_eq!(set.parts[0].names, vec!["nova prime blueprint".to_string()]);
        assert_eq!(set.parts[0].component, "Blueprint");
    }

    #[derive(Deserialize)]
    struct CompositionInventoryRow {
        path: String,
        name: String,
        slug: String,
        count: i64,
        xp: i64,
    }

    #[derive(Deserialize)]
    struct CompositionExpectedRow {
        slug: String,
        sellable_qty: i64,
    }

    #[derive(Deserialize)]
    struct CompositionExpected {
        shared_order: Vec<String>,
        tray: Vec<CompositionExpectedRow>,
    }

    #[derive(Deserialize)]
    struct CompositionFixture {
        reserve_copies: i64,
        inventory: Vec<CompositionInventoryRow>,
        market: serde_json::Value,
        protected: BTreeMap<String, u32>,
        traded_after_scan: String,
        expected: CompositionExpected,
    }

    #[test]
    fn tray_composes_the_shared_scan_with_local_protection_and_trade_history() {
        let raw = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/tray-table-composition.json"
        ));
        let fixture: CompositionFixture = serde_json::from_str(raw).unwrap();
        let mut market_json = fixture.market;
        let path_to_info: serde_json::Map<String, serde_json::Value> = fixture
            .inventory
            .iter()
            .map(|row| {
                (
                    row.path.clone(),
                    serde_json::json!({ "name": row.name, "slug": row.slug }),
                )
            })
            .collect();
        market_json["path_to_info"] = serde_json::Value::Object(path_to_info);
        let market: MarketData = serde_json::from_value(market_json).unwrap();
        let db = Db::open_in_memory().unwrap();
        let snapshot: Vec<crate::persistence::SnapshotItem> = fixture
            .inventory
            .iter()
            .map(|row| crate::persistence::SnapshotItem {
                slug: row.path.clone(),
                count: row.count,
                leveled: if row.xp > 0 { row.count } else { 0 },
            })
            .collect();
        let scan_id = db
            .insert_snapshot("memory", Some("1970-01-01T00:01:40Z"), None, &snapshot)
            .unwrap();
        db.set_setting("reserve-copies", &fixture.reserve_copies.to_string())
            .unwrap();
        crate::services::trading::protection::ProtectionPlan {
            reserves: fixture.protected,
            goal: None,
        }
        .save(&db, &market)
        .unwrap();
        let boundary = crate::services::game_log::eelog::LogPosition {
            session: "composition".into(),
            start: 100,
            end: 100,
            observed_after: 100,
        };
        db.save_allowance(crate::services::game_log::allowance::Observation::scanned(
            "account".into(),
            scan_id,
            &serde_json::json!({"TradesRemaining": 8}),
            Some(boundary.clone()),
            Some(boundary.clone()),
            100,
            100,
        ))
        .unwrap();
        db.insert_trade(
            &crate::services::game_log::eelog::TradeEvent {
                partner: "Buyer".into(),
                kind: "sale".into(),
                plat: 50,
                log_stamp: Some("110".into()),
                items: vec![crate::services::game_log::eelog::TradeItem {
                    name: fixture.traded_after_scan,
                    qty: 1,
                    direction: "given".into(),
                }],
            },
            110,
            &crate::services::game_log::eelog::LogPosition {
                start: 101,
                end: 120,
                observed_after: 110,
                ..boundary
            },
            &[],
        )
        .unwrap();

        let ranked = rank_sellables(&db, &market, None);
        assert_eq!(
            ranked
                .iter()
                .map(|row| (&row.slug, row.sellable_qty))
                .collect::<Vec<_>>(),
            fixture
                .expected
                .tray
                .iter()
                .map(|row| (&row.slug, row.sellable_qty))
                .collect::<Vec<_>>()
        );
        assert_eq!(
            ranked
                .iter()
                .map(|row| row.slug.clone())
                .collect::<Vec<_>>(),
            fixture.expected.shared_order
        );
    }

    // Scenario: since a scan the player sold a set (its listing waits for
    // the next scan), sold a part on its own and once more under a name the
    // log gives it apart from the scan's, gave a riven nothing names, and
    // received a set; later they are handed something nothing names. A
    // refined relic sits in the inventory.
    #[test]
    fn the_trade_window_names_what_moved_since_the_scan() {
        use crate::persistence::LineOutcome;
        use market_domain::holdings::{TradeWindow, TradedCopies};
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": {
                "test_barrel": { "tags": ["prime", "component"] },
                "test_receiver": { "tags": ["prime", "component"] },
                "test_set": { "tags": ["prime", "set"] },
                "lith_a1_relic": { "tags": ["relic"] },
                "test_mod": { "tags": ["mod"] },
                "test_sculpture": { "tags": ["ayatan_sculpture"] }
            },
            "catalog": { "lith a1 relic": "lith_a1_relic", "old barrel name": "test_barrel" },
            "path_to_info": {
                "/Lotus/TestBarrel": { "name": "Test Barrel", "slug": "test_barrel" },
                "/Lotus/TestReceiver": { "name": "Test Receiver", "slug": "test_receiver" }
            },
            "set_to_parts": { "test_set": { "name": "Test", "parts": [
                { "slug": "test_barrel", "component_name": "Barrel", "quantity": 1 },
                { "slug": "test_receiver", "component_name": "Receiver", "quantity": 2 }
            ]}}
        }))
        .unwrap();
        let db = Db::open_in_memory().unwrap();
        let item = |slug: &str, count| crate::persistence::SnapshotItem {
            slug: slug.into(),
            count,
            leveled: 0,
        };
        let id = db
            .insert_snapshot(
                "memory",
                Some("2026-06-15T12:00:00Z"),
                None,
                &[
                    item("/Lotus/Types/Game/Projections/T1VoidProjectionGPlatinum", 2),
                    item("/Lotus/TestBarrel", 1),
                    item("/Lotus/TestReceiver", 2),
                ],
            )
            .unwrap();
        let taken = db.snapshot_taken_at(id).unwrap().unwrap();
        let line = |name: &str, direction: &str| crate::services::game_log::eelog::TradeItem {
            name: name.into(),
            qty: 1,
            direction: direction.into(),
        };
        db.insert_trade(
            &crate::services::game_log::eelog::TradeEvent {
                partner: "Buyer".into(),
                kind: "sale".into(),
                plat: 90,
                log_stamp: Some("1".into()),
                items: vec![
                    line("Test Set", "given"),
                    line("Test Barrel", "given"),
                    line("Old Barrel Name", "given"),
                    line("Riven Mod", "given"),
                    line("Test Set", "received"),
                ],
            },
            taken + 10,
            &crate::services::game_log::eelog::LogPosition {
                session: "s".into(),
                start: 10,
                end: 20,
                observed_after: taken,
            },
            &[Some(LineOutcome::AwaitsScan), None, None, None, None],
        )
        .unwrap();

        let crate::services::market::sellables::Held {
            rows,
            window,
            unresolved,
        } = market.held_rows(&db).unwrap();
        assert_eq!(unresolved, Some(0), "every entry names an item");
        let relic = rows
            .iter()
            .find(|row| row.slug == "lith_a1_relic")
            .expect("a refined relic is a row of its own");
        assert_eq!(
            (relic.subtype.as_deref(), relic.count),
            (Some("radiant"), 2)
        );
        let copies = |copies| TradedCopies {
            copies,
            ranks: Default::default(),
        };
        // The set's sale waits for the next scan to settle its listing, its
        // parts with it; the set received counts for its parts too.
        assert_eq!(
            window,
            TradeWindow {
                given: [("test_barrel".to_owned(), copies(2))].into(),
                settling: [
                    ("test_barrel".to_owned(), copies(1)),
                    ("test_receiver".to_owned(), copies(2)),
                    ("test_set".to_owned(), copies(1)),
                ]
                .into(),
                received: ["test_barrel", "test_receiver", "test_set"]
                    .map(str::to_owned)
                    .into(),
                unnamed: false,
            }
        );
        db.insert_trade(
            &crate::services::game_log::eelog::TradeEvent {
                partner: "Seller".into(),
                kind: "purchase".into(),
                plat: 5,
                log_stamp: Some("2".into()),
                items: vec![line("Something Unnamed", "received")],
            },
            taken + 20,
            &crate::services::game_log::eelog::LogPosition {
                session: "s".into(),
                start: 30,
                end: 40,
                observed_after: taken,
            },
            &[None],
        )
        .unwrap();
        assert!(market.held_rows(&db).unwrap().window.unnamed);

        let facts = market.item_facts([
            "test_barrel",
            "lith_a1_relic",
            "test_mod",
            "test_sculpture",
            "off_market",
        ]);
        let read = |slug: &str| {
            let f = &facts[slug];
            (f.ranked, f.scanned, f.named)
        };
        assert_eq!(read("test_barrel"), (false, true, true));
        assert_eq!(read("lith_a1_relic"), (false, true, false));
        assert_eq!(read("test_mod"), (true, true, false));
        assert_eq!(read("test_sculpture"), (false, false, false));
        assert!(!facts.contains_key("off_market"));
    }

    // Scenario: the player sells a Primed Flow while an automatic scan walks
    // memory, then restarts the app. The log names the mod with its rank, and
    // the trade is logged before the scan's stamp.
    #[test]
    fn holdings_count_a_mod_given_during_the_scan_walk_as_traded() {
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": { "primed_flow": { "avg": 50, "low_sell": 50, "vol": 10 } },
            "path_to_info": {
                "/Lotus/Upgrades/Mods/Warframe/Expert/AvatarPowerMaxModExpert":
                    { "name": "Primed Flow", "slug": "primed_flow" }
            }
        }))
        .unwrap();
        let db = Db::open_in_memory().unwrap();
        let id = db
            .insert_snapshot(
                "memory",
                Some("2026-06-15T12:00:00Z"),
                None,
                &[crate::persistence::SnapshotItem {
                    slug: "/Lotus/Upgrades/Mods/Warframe/Expert/AvatarPowerMaxModExpert".into(),
                    count: 2,
                    leveled: 0,
                }],
            )
            .unwrap();
        let taken = db.snapshot_taken_at(id).unwrap().unwrap();
        let before = crate::services::game_log::eelog::LogPosition {
            session: "s".into(),
            start: 1000,
            end: 1000,
            observed_after: taken - 120,
        };
        db.save_allowance(crate::services::game_log::allowance::Observation::scanned(
            "account".into(),
            id,
            &serde_json::json!({"TradesRemaining": 8}),
            Some(before.clone()),
            Some(crate::services::game_log::eelog::LogPosition {
                end: 2000,
                ..before.clone()
            }),
            taken - 120,
            taken,
        ))
        .unwrap();
        let window = market.held_rows(&db).unwrap().window;
        assert_eq!(window, market_domain::holdings::TradeWindow::default());
        db.insert_trade(
            &crate::services::game_log::eelog::TradeEvent {
                partner: "Buyer".into(),
                kind: "sale".into(),
                plat: 50,
                log_stamp: Some("1".into()),
                items: vec![crate::services::game_log::eelog::TradeItem {
                    name: "Primed Flow (LEGENDARY RANK 0)".into(),
                    qty: 1,
                    direction: "given".into(),
                }],
            },
            taken - 100,
            &crate::services::game_log::eelog::LogPosition {
                start: 1001,
                end: 1100,
                observed_after: taken - 100,
                ..before
            },
            &[],
        )
        .unwrap();
        let window = market.held_rows(&db).unwrap().window;
        assert_eq!(
            window.given.keys().collect::<Vec<_>>(),
            ["primed_flow"],
            "the copy given counts at the rank the log printed: {window:?}"
        );
        assert_eq!(window.given["primed_flow"].ranks.get(&0), Some(&1));
    }

    #[test]
    fn entries_no_catalogue_names_are_counted_as_unresolved() {
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": { "test_barrel": { "tags": ["prime", "component"] } },
            "path_to_info": {
                "/Lotus/TestBarrel": { "name": "Test Barrel", "slug": "test_barrel" }
            }
        }))
        .unwrap();
        let db = Db::open_in_memory().unwrap();
        assert_eq!(market.held_rows(&db).unwrap().unresolved, Some(0));
        let item = |slug: &str| crate::persistence::SnapshotItem {
            slug: slug.into(),
            count: 1,
            leveled: 0,
        };
        db.insert_snapshot(
            "memory",
            None,
            None,
            &[
                item("/Lotus/TestBarrel"),
                item("/Lotus/Unknown/First"),
                item("/Lotus/Unknown/Second"),
            ],
        )
        .unwrap();
        assert_eq!(market.held_rows(&db).unwrap().unresolved, Some(2));
    }

    /// A unique empty dir per test, so a parallel run never shares a cache.
    fn temp_dir(tag: &str) -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let dir = std::env::temp_dir().join(format!(
            "tennoworth-sellables-{}-{}-{}",
            tag,
            std::process::id(),
            N.fetch_add(1, std::sync::atomic::Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    // The score has no second implementation to compare with, so this pins it
    // to a committed order: a scoring change must update `expected_order`.
    #[derive(Deserialize)]
    struct PMarket {
        vol: f64,
        low_sell: f64,
        avg: f64,
        median_now: f64,
        median_90d: f64,
        #[serde(default)]
        thin_median: f64,
    }
    #[derive(Deserialize)]
    struct PCase {
        slug: String,
        count: i64,
        reserve: i64,
        leveled: i64,
        market: PMarket,
    }
    #[derive(Deserialize)]
    struct PFixture {
        cases: Vec<PCase>,
        expected_order: Vec<String>,
    }

    #[test]
    fn ranking_matches_the_golden_fixture() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/sell-priority/cases.json"
        );
        let raw = std::fs::read_to_string(path).expect("read the golden ranking fixture");
        let fx: PFixture = serde_json::from_str(&raw).expect("parse the golden ranking fixture");

        let mut ranked: Vec<(String, f64)> = fx
            .cases
            .iter()
            .filter_map(|c| {
                let sellable = sell_priority::sellable_qty(c.count, c.reserve, c.leveled);
                if sellable <= 0 {
                    return None;
                }
                let priced = PricedEntry {
                    vol: c.market.vol,
                    low_sell: c.market.low_sell,
                    avg: c.market.avg,
                    median_now: c.market.median_now,
                    median_90d: c.market.median_90d,
                    thin_median: c.market.thin_median,
                };
                Some((
                    c.slug.clone(),
                    sell_priority::score_row(sellable as f64, &priced).sell_score,
                ))
            })
            .collect();
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then_with(|| a.0.cmp(&b.0)));
        let order: Vec<String> = ranked.into_iter().map(|(s, _)| s).collect();

        assert_eq!(
            order, fx.expected_order,
            "ranking diverged from the golden order"
        );
    }

    #[derive(Deserialize)]
    struct WeightedCase {
        id: String,
        count: i64,
        reserve: i64,
        leveled: i64,
        market: PMarket,
        #[serde(default)]
        usage_share: serde_json::Value,
        #[serde(default)]
        part_year: bool,
        expected_base_score: f64,
        expected_weight: f64,
        expected_score: f64,
    }
    #[derive(Deserialize)]
    struct WeightedFixture {
        cases: Vec<WeightedCase>,
        expected_order: Vec<String>,
    }

    fn fixture_share(value: &serde_json::Value) -> Option<f64> {
        match value {
            serde_json::Value::Number(value) => value.as_f64(),
            serde_json::Value::String(value) if value == "NaN" => Some(f64::NAN),
            serde_json::Value::String(value) if value == "Infinity" => Some(f64::INFINITY),
            _ => None,
        }
    }

    #[test]
    fn weighted_score_matches_fixture() {
        let raw = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/usage-weighted-score.json"
        ));
        let fixture: WeightedFixture = serde_json::from_str(raw).unwrap();
        let mut ranked = Vec::new();
        for test_case in fixture.cases {
            let sellable =
                sell_priority::sellable_qty(test_case.count, test_case.reserve, test_case.leveled);
            let priced = PricedEntry {
                vol: test_case.market.vol,
                low_sell: test_case.market.low_sell,
                avg: test_case.market.avg,
                median_now: test_case.market.median_now,
                median_90d: test_case.market.median_90d,
                thin_median: test_case.market.thin_median,
            };
            let share = fixture_share(&test_case.usage_share);
            let base = sell_priority::score_row(sellable as f64, &priced).sell_score;
            let weight = sell_priority::liquidity_weight(share, test_case.part_year);
            let weighted =
                sell_priority::score_row_weighted(sellable as f64, &priced, weight).sell_score;
            assert_eq!(base, test_case.expected_base_score, "{} base", test_case.id);
            assert_eq!(weight, test_case.expected_weight, "{} weight", test_case.id);
            assert_eq!(weighted, test_case.expected_score, "{} score", test_case.id);
            if sellable > 0 {
                ranked.push((test_case.id, weighted));
            }
        }
        ranked.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap().then_with(|| a.0.cmp(&b.0)));
        assert_eq!(
            ranked.into_iter().map(|row| row.0).collect::<Vec<_>>(),
            fixture.expected_order
        );
    }

    /// The tray reads its own set entries into market-domain's index; the
    /// resolution rules are tested there, the reading here.
    #[test]
    fn tray_usage_index_reads_the_market_sets() {
        let market: MarketData = serde_json::from_str(include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/usage-resolution.json"
        )))
        .unwrap();
        let index = market.usage_index();
        let read = index.resolve("inherited_part");
        assert_eq!(read.usage.map(|u| u.share), Some(0.2));
        assert!(read.inherited);
        assert!(index.resolve("ambiguous_part").usage.is_none());
        assert_eq!(
            index.resolve("direct_item").usage.map(|u| u.share),
            Some(1.2)
        );
    }

    /// Gyre Prime came out on 10 December 2025 and DE's figures cover all of
    /// that year: the tray must not rank it down for them, nor its parts. The
    /// Sell table's side of the same rule is tested in market-domain.
    #[test]
    fn the_tray_does_not_mark_a_new_prime_down_for_a_year_it_was_not_out() {
        let score = |calendar: serde_json::Value| {
            let row = serde_json::json!({ "vol": 400, "low_sell": 20, "avg": 20, "median_now": 20, "median_90d": 20 });
            let market: MarketData = serde_json::from_value(serde_json::json!({
                "items": { "gyre_prime_systems": row },
                "catalog": { "gyre prime systems": "gyre_prime_systems" },
                "path_to_info": { "/Lotus/Gyre": { "name": "Gyre Prime Systems", "slug": "gyre_prime_systems" } },
                "set_to_parts": { "gyre_prime_set": { "name": "Gyre Prime", "parts": [
                    { "slug": "gyre_prime_systems", "component_name": "Systems", "quantity": 1 },
                    { "slug": "gyre_prime_chassis", "component_name": "Chassis", "quantity": 1 }
                ] } },
                "usage": { "gyre_prime_set": { "name": "Gyre Prime", "category": "Warframe", "year": 2025, "share": 0.1148, "peak_mr": 10, "by_mr": [1.0] } },
                "calendar": calendar,
            }))
            .unwrap();
            let db = Db::open_in_memory().unwrap();
            db.insert_snapshot(
                "memory",
                Some("1970-01-01T00:01:40Z"),
                None,
                &[crate::persistence::SnapshotItem {
                    slug: "/Lotus/Gyre".into(),
                    count: 3,
                    leveled: 0,
                }],
            )
            .unwrap();
            let row = rank_sellables(&db, &market, None).remove(0);
            row.score / (row.price * row.sellable_qty as f64)
        };
        let primes =
            |day: &str| serde_json::json!({ "primes": { "gyre_prime_set": { "released": day } } });
        assert_eq!(score(primes("2025-12-10")), 1.0);
        assert_eq!(score(primes("2024-12-10")), 0.75);
        for unknown in [serde_json::Value::Null, serde_json::json!("bad")] {
            assert_eq!(score(unknown), 0.75);
        }
    }

    #[test]
    fn load_keeps_current_items_when_auxiliary_surfaces_are_null() {
        let dir = std::env::temp_dir().join(format!(
            "tennoworth-sellables-null-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("market.json"),
            format!(
                r#"{{"updated_at":"{}","items":{{"current_only":{{"vol":10,"low_sell":12}}}},"catalog":null,"path_to_info":null,"usage":null,"set_to_parts":null,"calendar":null}}"#,
                jiff::Timestamp::now()
            ),
        )
        .unwrap();

        let market = MarketData::load(&MarketCache::new(dir.clone()));
        assert!(market.items.contains_key("current_only"));
        assert!(market.catalog.is_empty());
        assert!(market.path_to_info.is_empty());
        assert!(market.usage.is_empty());
        assert!(market.set_to_parts.is_empty());

        let _ = std::fs::remove_dir_all(dir);
    }

    /// The bundle ships with each release, so a cache written before an upstream
    /// rollback can be older than the bundle the user just installed. Native
    /// consumers must not stay pinned to it.
    #[test]
    fn load_prefers_the_bundle_over_a_cache_older_than_it() {
        let dir = temp_dir("older-cache");
        std::fs::write(
            dir.join("market.json"),
            r#"{"updated_at":"2020-01-01T00:00:00Z","items":{"rolled_back_only":{"vol":1,"low_sell":1}}}"#,
        )
        .unwrap();

        let market = MarketData::load(&MarketCache::new(dir.clone()));

        assert!(
            !market.items.contains_key("rolled_back_only"),
            "the pre-rollback cache must not win over a newer bundle"
        );
        assert!(
            market.items.contains_key("acceltra_prime_barrel"),
            "the bundle's own rows should be what we loaded"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    /// Native readers load the market from timers, the tray and the overlay, so
    /// an unchanged file is parsed once and shared; a refresh that replaces it
    /// is picked up on the next load.
    #[test]
    fn load_parses_once_until_the_cache_file_changes() {
        let dir = temp_dir("memo");
        let write = |slug: &str| {
            std::fs::write(
                dir.join("market.json"),
                format!(r#"{{"updated_at":"2999-01-01T00:00:00Z","items":{{"{slug}":{{"vol":1,"low_sell":1}}}}}}"#),
            )
            .unwrap();
        };
        write("first");
        let cache = MarketCache::new(dir.clone());

        let a = MarketData::load(&cache);
        let b = MarketData::load(&cache);
        assert!(
            std::sync::Arc::ptr_eq(&a, &b),
            "an unchanged file was parsed again"
        );

        write("second_and_longer");
        let c = MarketData::load(&cache);
        assert!(c.items.contains_key("second_and_longer"));
        assert!(!c.items.contains_key("first"));

        let _ = std::fs::remove_dir_all(dir);
    }

    /// The other direction still holds: a cache newer than the bundle wins, which
    /// is the whole reason the cache exists.
    #[test]
    fn load_prefers_a_cache_newer_than_the_bundle() {
        let dir = temp_dir("newer-cache");
        std::fs::write(
            dir.join("market.json"),
            r#"{"updated_at":"2999-01-01T00:00:00Z","items":{"live_only":{"vol":1,"low_sell":1}}}"#,
        )
        .unwrap();

        let market = MarketData::load(&MarketCache::new(dir.clone()));

        assert!(market.items.contains_key("live_only"));
        assert!(
            !market.items.contains_key("acceltra_prime_barrel"),
            "a newer cache replaces the bundle rather than merging with it"
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    /// A cache that breaks the runtime market contract (no orderable stamp, no
    /// items) is not a snapshot the webview would adopt either. Native readers
    /// use the bundle, and the next refresh may replace the cache.
    #[test]
    fn load_falls_back_to_the_bundle_for_a_cache_that_breaks_the_contract() {
        for (tag, body) in [
            (
                "no-stamp",
                r#"{"items":{"broken_only":{"vol":1,"low_sell":1}}}"#,
            ),
            (
                "bad-stamp",
                r#"{"updated_at":"whenever","items":{"broken_only":{"vol":1,"low_sell":1}}}"#,
            ),
            (
                "no-items",
                r#"{"updated_at":"2026-07-20T10:00:00Z","items":{}}"#,
            ),
        ] {
            let dir = temp_dir(tag);
            std::fs::write(dir.join("market.json"), body).unwrap();

            let market = MarketData::load(&MarketCache::new(dir.clone()));

            assert!(
                !market.items.contains_key("broken_only"),
                "{tag}: the cache was adopted"
            );
            assert!(
                market.items.contains_key("acceltra_prime_barrel"),
                "{tag}: the bundle should be what we loaded"
            );
            let _ = std::fs::remove_dir_all(dir);
        }
    }

    // tests/fixtures/name-guess.json pins market_domain::inventory's guesses,
    // the only implementation since the browser resolver was retired.
    #[derive(Deserialize)]
    struct PathGuessCase {
        path: String,
        expected: Option<String>,
    }
    #[derive(Deserialize)]
    struct SlugGuessCase {
        name: String,
        expected: String,
    }
    #[derive(Deserialize)]
    struct GuessCandidatesCase {
        path: String,
        expected: Vec<String>,
    }
    #[derive(Deserialize)]
    struct NameGuessFixture {
        path_name_guess_cases: Vec<PathGuessCase>,
        slug_guess_cases: Vec<SlugGuessCase>,
        guess_candidates_cases: Vec<GuessCandidatesCase>,
    }

    #[test]
    fn name_guesses_match_the_shared_fixture() {
        let path = concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/name-guess.json"
        );
        let raw = std::fs::read_to_string(path).expect("read the shared name-guess fixture");
        let fx: NameGuessFixture =
            serde_json::from_str(&raw).expect("parse the name-guess fixture");

        for c in &fx.path_name_guess_cases {
            assert_eq!(
                path_name_guess(&c.path),
                c.expected,
                "path_name_guess({:?}) diverged from the name-guess fixture",
                c.path
            );
        }
        for c in &fx.slug_guess_cases {
            assert_eq!(
                slug_guess(&c.name),
                c.expected,
                "slug_guess({:?}) diverged from the name-guess fixture",
                c.name
            );
        }
        for c in &fx.guess_candidates_cases {
            assert_eq!(
                path_guess_candidates(&c.path),
                c.expected,
                "path_guess_candidates({:?}) diverged from the name-guess fixture",
                c.path
            );
        }
    }

    #[test]
    fn resolves_prime_part_via_path_to_info() {
        let m = MarketData::bundled();
        let (name, slug) = m
            .resolve("/Lotus/Types/Recipes/WarframeRecipes/AshPrimeBlueprint")
            .expect("ash prime bp resolves");
        assert_eq!(slug, "ash_prime_blueprint");
        assert_eq!(name, "Ash Prime Blueprint");
    }

    #[test]
    fn resolves_mod_via_wfstat_catalog_then_market_catalog() {
        let m = MarketData::bundled();
        let (name, slug) = m
            .resolve("/Lotus/Upgrades/Mods/Shotgun/DualStat/AcceleratedBlastMod")
            .expect("accelerated blast resolves");
        assert_eq!(slug, "accelerated_blast");
        assert_eq!(name, "Accelerated Blast");
        assert!(
            m.items.contains_key(&slug),
            "resolved slug is in the market"
        );
    }

    #[test]
    fn tray_ranks_a_component_suffixed_path_like_the_table_does() {
        let market = MarketData::bundled();
        let db = Db::open_in_memory().unwrap();
        let snapshot = [crate::persistence::SnapshotItem {
            slug: "/Lotus/Upgrades/Mods/Shotgun/DualStat/AcceleratedBlastModComponent".into(),
            count: 2,
            leveled: 0,
        }];
        db.insert_snapshot("memory", Some("1970-01-01T00:01:40Z"), None, &snapshot)
            .unwrap();
        let ranked = rank_sellables(&db, &market, None);
        assert!(
            ranked.iter().any(|row| row.slug == "accelerated_blast"),
            "the catalog's suffix fallback must reach the tray: {:?}",
            ranked.iter().map(|row| &row.slug).collect::<Vec<_>>()
        );

        // An unreadable keep-copies count offers nothing for sale anywhere,
        // rather than every copy.
        db.set_setting(crate::services::trading::protection::RESERVE_COPIES, "2abc")
            .unwrap();
        assert!(rank_sellables(&db, &market, None).is_empty());
        assert!(market.session_caps(&db, None, &Default::default()).is_err());
    }

    #[test]
    fn refined_relics_stay_out_of_slug_only_counts() {
        let market = MarketData::bundled();
        let relic = bundled_catalog_path_named(" Intact");
        assert!(
            market.resolve(&relic).is_none(),
            "{relic} merged into a refinement-less slug"
        );
    }

    fn bundled_catalog_path_named(suffix: &str) -> String {
        let pairs: Vec<(String, market_domain::inventory::CatalogItem)> =
            serde_json::from_str(BUNDLED_CATALOG).unwrap();
        pairs
            .into_iter()
            .find(|(_, info)| info.name.ends_with(suffix) && info.name.starts_with("Lith "))
            .map(|(path, _)| path)
            .expect("bundled catalog lists a refined Lith relic")
    }

    #[test]
    fn unresolvable_and_untradeable_paths_are_none_or_slugless() {
        let m = MarketData::bundled();
        assert!(m.resolve("/Lotus/Nonsense/DoesNotExistXyzzy").is_none());
        // Orokin Cell resolves to a name but has no WFM market entry - resolve
        // returns a slug, but rank_sellables drops it (no `items` entry).
        let cell = m.resolve("/Lotus/Types/Items/MiscItems/OrokinCell");
        if let Some((_, slug)) = cell {
            assert!(!m.items.contains_key(&slug), "orokin cell is not tradeable");
        }
    }

    #[test]
    fn path_name_guess_splits_camel_case_words() {
        assert_eq!(
            path_name_guess("SagekPrimeBarrel").unwrap(),
            "Sagek Prime Barrel"
        );
        assert_eq!(
            path_name_guess("AcceleratedBlast").unwrap(),
            "Accelerated Blast"
        );
        assert_eq!(path_name_guess("Already Spaced").unwrap(), "Already Spaced");
    }

    #[test]
    fn slug_guess_normalises_names_to_slugs() {
        assert_eq!(slug_guess("Ash Prime Blueprint"), "ash_prime_blueprint");
        assert_eq!(slug_guess("Secura Dual Cestra"), "secura_dual_cestra");
        assert_eq!(slug_guess("  Odd -- Name!! "), "odd_name");
    }

    fn row(slug: &str, qty: i64, price: f64, score: f64) -> SellableRow {
        SellableRow {
            name: slug.into(),
            slug: slug.into(),
            sellable_qty: qty,
            price,
            score,
            patience: false,
            timing: market_domain::scoring::Timing::Neutral,
        }
    }

    #[test]
    fn notification_none_when_nothing_sellable() {
        assert_eq!(build_notification(&[]), None);
    }

    #[test]
    fn notification_counts_items_and_sums_realizable_plat() {
        let rows = vec![row("a", 3, 40.0, 60.0), row("b", 2, 10.5, 10.0)];
        // total = 3×40 + 2×10.5 = 141 → rounded 141.
        assert_eq!(
            build_notification(&rows),
            Some(ScanNotification {
                count: 2,
                total_plat: 141
            })
        );
    }
}
