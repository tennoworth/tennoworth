//! Selecting which snapshot tier an owned row reads, and the evidence a price
//! rule starts from. One owner for the rules the webview used to run in
//! `variantEntry`, `marketAtRank`, `cachedUnitMarket` and `rankEvidence`:
//! every operation that consumes an owned row or an order's tier calls these
//! functions with the raw snapshot entry the page holds.

use crate::math::sell_priority::{reference_median, PricedEntry};
use crate::orders::REGULAR_MOD;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use ts_rs::TS;

fn known(value: Option<f64>) -> Option<f64> {
    value.filter(|v| v.is_finite() && *v > 0.0)
}

/// Whether `subtype` is one of the variants the snapshot prices apart for
/// this item (a fish's size), rather than a relic refinement.
pub fn priced_variant(item: Option<&Value>, subtype: Option<&str>) -> bool {
    let (Some(item), Some(subtype)) = (item, subtype) else {
        return false;
    };
    !subtype.is_empty()
        && item
            .get("subtypes")
            .and_then(Value::as_array)
            .is_some_and(|subtypes| subtypes.iter().any(|value| value.as_str() == Some(subtype)))
}

fn sub_type_tier<'a>(item: &'a Value, subtype: &str) -> Option<&'a Value> {
    item.get("by_subtype")
        .and_then(Value::as_object)
        .and_then(|tiers| tiers.get(subtype))
        .filter(|tier| tier.is_object())
}

/// The entry an owned variant is priced by. A fish's size reads its own tier,
/// without the item's trend and channel, which describe another size; a size
/// without a tier has no price rather than another size's. Anything else
/// reads the item's own entry.
pub fn variant_entry(item: Option<&Value>, subtype: Option<&str>) -> Option<Value> {
    let item = item.filter(|value| !value.is_null())?;
    if !priced_variant(Some(item), subtype) {
        return Some(item.clone());
    }
    let Some(subtype) = subtype else {
        return Some(item.clone());
    };
    let tier = sub_type_tier(item, subtype)?;
    let base = item.as_object()?;
    let overlay = tier.as_object()?;
    let mut out = base.clone();
    for (key, value) in overlay {
        out.insert(key.clone(), value.clone());
    }
    // Another size's thin median or ask count says nothing about this one.
    for key in ["thin_median", "sells"] {
        if !overlay.contains_key(key) {
            out.remove(key);
        }
    }
    out.insert("medians_7d".into(), Value::Array(Vec::new()));
    out.insert("donch_top_90d".into(), Value::from(0.0));
    out.insert("donch_bot_90d".into(), Value::from(0.0));
    out.insert("vol_28d".into(), Value::from(0.0));
    out.remove("ranked");
    Some(Value::Object(out))
}

/// The snapshot figures for one rank of an item, or `null` when the snapshot
/// has none. An entry describes rank 0, plus its max rank under `ranked`; a
/// maxed arcane sells for several times an unranked one, so neither tier
/// stands in for the other.
pub fn market_at_rank(item: Option<&Value>, rank: Option<f64>) -> Option<Value> {
    let item = item.filter(|value| !value.is_null())?;
    let wanted = rank.unwrap_or(0.0);
    if wanted == 0.0 {
        return Some(item.clone());
    }
    let ranked = item.get("ranked").filter(|tier| tier.is_object())?;
    let tier_rank = ranked.get("rank").and_then(Value::as_f64)?;
    if tier_rank != wanted {
        return None;
    }
    let mut out = Map::new();
    if let Some(base) = item.as_object() {
        for key in ["price_basis", "tags", "ducats"] {
            if let Some(value) = base.get(key) {
                out.insert(key.into(), value.clone());
            }
        }
    }
    if let Some(tier) = ranked.as_object() {
        for key in [
            "avg",
            "low_sell",
            "low5_avg",
            "low20_avg",
            "top_buy",
            "vol",
            "buys",
            "sells",
            "median_now",
            "median_90d",
            "thin_median",
        ] {
            if let Some(value) = tier.get(key) {
                out.insert(key.into(), value.clone());
            }
        }
    }
    out.insert("ratio".into(), Value::from(0.0));
    Some(Value::Object(out))
}

/// Older snapshots mixed bulk totals into asks/bids. Their historical prices
/// remain usable, but a bulk item needs a normalized snapshot or a live check
/// before those book prices can be called per-unit evidence.
pub fn cached_unit(item: Value, bulk: bool) -> Value {
    let Some(object) = item.as_object() else {
        return item;
    };
    let unit = object.get("price_basis").and_then(Value::as_str) == Some("unit");
    let lot_tag = object
        .get("tags")
        .and_then(Value::as_array)
        .is_some_and(|tags| {
            tags.iter()
                .any(|tag| matches!(tag.as_str(), Some("arcane_enhancement") | Some("relic")))
        });
    if unit || (!bulk && !lot_tag) {
        return item;
    }
    let mut out = object.clone();
    for key in ["low_sell", "top_buy", "low5_avg", "low20_avg"] {
        out.insert(key.into(), Value::from(0.0));
    }
    Value::Object(out)
}

/// The tier an owned row reads: its ranked tier when it carries a rank, else
/// its priced variant for a subtype.
pub fn tier_for_row(
    item: Option<&Value>,
    rank: Option<f64>,
    subtype: Option<&str>,
) -> Option<Value> {
    match rank {
        Some(rank) => market_at_rank(item, Some(rank)),
        None => variant_entry(item, subtype),
    }
}

/// Whether the item's own entry describes an order at `subtype`. The snapshot
/// prices a relic intact and a mod as its regular card, and says nothing about
/// a radiant relic or an Atragraph mod. An item priced version by version has
/// no figure for an order that does not name its version.
fn own_entry_describes(item: &Value, subtype: Option<&str>) -> bool {
    let has = |key: &str, wanted: Option<&str>| {
        item.get(key).and_then(Value::as_array).is_some_and(|all| {
            all.iter()
                .any(|value| wanted.is_none() || value.as_str() == wanted)
        })
    };
    match subtype.filter(|subtype| !subtype.is_empty()) {
        None => !has("subtypes", None),
        Some("intact") => has("tags", Some("relic")),
        Some(subtype) => subtype == REGULAR_MOD,
    }
}

/// The snapshot figures for the version of the item an order lists, or `None`
/// when the snapshot has none: another version's price is never this one's.
pub fn market_for_order(
    item: Option<&Value>,
    rank: Option<f64>,
    subtype: Option<&str>,
) -> Option<Value> {
    let entry = item.filter(|value| !value.is_null())?;
    if priced_variant(item, subtype) {
        variant_entry(item, subtype)
    } else if own_entry_describes(entry, subtype) {
        market_at_rank(item, rank)
    } else {
        None
    }
}

/// The rule evidence for the version of the item an order lists. A refined
/// relic or an Atragraph mod keeps only the plain one's median, which still
/// judges troll asks as it does for a rank without figures: it is worth no
/// less than the plain one. A crafted part can be worth less than its
/// blueprint, so an item priced version by version lends nothing.
pub fn order_evidence(
    item: Option<&Value>,
    rank: Option<f64>,
    subtype: Option<&str>,
    bulk: bool,
) -> Value {
    if let Some(entry) = market_for_order(item, rank, subtype) {
        return snapshot_evidence(Some(&cached_unit(entry, bulk)));
    }
    let by_version = item
        .and_then(|item| item.get("subtypes"))
        .and_then(Value::as_array)
        .is_some_and(|subtypes| !subtypes.is_empty());
    let base = snapshot_evidence(item.filter(|_| !by_version));
    serde_json::json!({"median": base.get("median").cloned().unwrap_or(Value::Null)})
}

/// The snapshot bases a rule starts from, plus the median the live-ask read
/// judges outliers against: the clearing price's own reference, so the two
/// cannot disagree about which ask is a troll.
pub fn snapshot_evidence(item: Option<&Value>) -> Value {
    let mut out = Map::new();
    let Some(object) = item.and_then(Value::as_object) else {
        out.insert("median".into(), Value::Null);
        return Value::Object(out);
    };
    for (source, target) in [
        ("low5_avg", "low5Avg"),
        ("low20_avg", "low20Avg"),
        ("avg", "avg48h"),
        ("median_90d", "median90d"),
    ] {
        if let Some(value) = object.get(source) {
            out.insert(target.into(), value.clone());
        }
    }
    let figure = |key: &str| known(object.get(key).and_then(Value::as_f64)).unwrap_or(0.0);
    let median = reference_median(&PricedEntry {
        vol: figure("vol"),
        median_now: figure("median_now"),
        median_90d: figure("median_90d"),
        ..PricedEntry::default()
    });
    out.insert("median".into(), median.map_or(Value::Null, Value::from));
    Value::Object(out)
}

/// The rule evidence for one rank of an item. A rank the snapshot does not
/// describe keeps only the rank-0 median, which still judges troll asks on its
/// tier, so its rule falls back to that rank's live asks.
pub fn rank_evidence(item: Option<&Value>, rank: Option<f64>, bulk: bool) -> Value {
    let Some(item) = item.filter(|value| !value.is_null()) else {
        return serde_json::json!({"median": null});
    };
    match market_at_rank(Some(item), rank) {
        Some(tier) => snapshot_evidence(Some(&cached_unit(tier, bulk))),
        None => {
            let base = snapshot_evidence(Some(item));
            serde_json::json!({"median": base.get("median").cloned().unwrap_or(Value::Null)})
        }
    }
}

/// One query to the view-rule resolver.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct MarketTierQuery {
    /// `row` (ranked row or priced variant), `order` (the version an order
    /// lists, and no other), `rank`, `unit` (bulk-book normalisation), or
    /// `evidence` (a price rule's bases plus median).
    pub mode: String,
    /// The raw snapshot entry, or `null` when the item is off the market.
    #[serde(default)]
    #[ts(optional, type = "unknown")]
    pub item: Option<Value>,
    #[serde(default)]
    #[ts(optional)]
    pub subtype: Option<String>,
    #[serde(default)]
    #[ts(optional, type = "number")]
    pub rank: Option<f64>,
    #[serde(default)]
    pub bulk: bool,
    /// Apply the subtype variant before rank/evidence (the listing review's
    /// row entry when the row carries no market entry of its own).
    #[serde(default)]
    pub apply_variant: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct MarketTierRequest {
    pub queries: Vec<MarketTierQuery>,
}

#[derive(Debug, Clone, Serialize, TS)]
pub struct MarketTierAnswer {
    /// The selected entry for `row`/`rank`/`unit`, or null when no tier prices
    /// it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "unknown")]
    pub entry: Option<Value>,
    /// The evidence object for `evidence` (keys the page would send to a
    /// price rule: low5Avg, low20Avg, avg48h, median90d, median).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional, type = "unknown")]
    pub evidence: Option<Value>,
    /// Whether the subtype is a priced variant on the selected entry.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub priced_variant: Option<bool>,
    /// Whether the selection returned the input entry unchanged (the caller's
    /// original `m === base` check).
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub from_base: Option<bool>,
}

fn answer(mode: &str, query: &MarketTierQuery) -> MarketTierAnswer {
    let item = query.item.as_ref();
    match mode {
        "unit" => {
            let entry = item
                .filter(|value| !value.is_null())
                .map(|value| cached_unit(value.clone(), query.bulk));
            MarketTierAnswer {
                entry,
                evidence: None,
                priced_variant: Some(false),
                from_base: Some(true),
            }
        }
        "rank" => {
            let entry = market_at_rank(item, query.rank);
            MarketTierAnswer {
                entry,
                evidence: None,
                priced_variant: Some(false),
                from_base: None,
            }
        }
        "order" => MarketTierAnswer {
            entry: market_for_order(item, query.rank, query.subtype.as_deref()),
            evidence: None,
            priced_variant: None,
            from_base: None,
        },
        "priced" => MarketTierAnswer {
            entry: None,
            evidence: None,
            priced_variant: Some(priced_variant(item, query.subtype.as_deref())),
            from_base: None,
        },
        "evidence" => {
            let base = if query.apply_variant {
                variant_entry(item, query.subtype.as_deref())
            } else {
                item.filter(|value| !value.is_null()).cloned()
            };
            let evidence = rank_evidence(base.as_ref(), query.rank, query.bulk);
            MarketTierAnswer {
                entry: None,
                evidence: Some(evidence),
                priced_variant: None,
                from_base: None,
            }
        }
        _ => {
            let entry = tier_for_row(item, query.rank, query.subtype.as_deref());
            let from_base = if entry.is_some() && item.is_some() {
                match query.rank {
                    Some(rank) => rank == 0.0,
                    None => item
                        .is_some_and(|base| !priced_variant(Some(base), query.subtype.as_deref())),
                }
            } else {
                false
            };
            let priced = entry
                .as_ref()
                .is_some_and(|selected| priced_variant(Some(selected), query.subtype.as_deref()));
            MarketTierAnswer {
                entry,
                evidence: None,
                priced_variant: Some(priced),
                from_base: Some(from_base),
            }
        }
    }
}

/// Answer a batch of tier queries in order.
pub fn resolve(request: MarketTierRequest) -> Vec<MarketTierAnswer> {
    request
        .queries
        .iter()
        .map(|query| answer(&query.mode, query))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn fish() -> Value {
        json!({
            "avg": 2, "low_sell": 2, "top_buy": 1, "vol": 60, "ratio": 1, "buys": 3, "sells": 9,
            "medians_7d": [2, 2], "donch_top_90d": 3, "donch_bot_90d": 1, "vol_28d": 20,
            "tags": ["fish"], "subtypes": ["small", "medium", "large"],
            "by_subtype": { "large": { "avg": 12, "low_sell": 11, "low5_avg": 12, "low20_avg": 13,
                "top_buy": 9, "vol": 4, "buys": 1, "sells": 2, "median_now": 12, "median_90d": 12, "ratio": 0.5 } }
        })
    }

    /// The send's wrong-item check reads the ask count beside the five-ask
    /// average, so a tier's average must never sit beside another book's count.
    #[test]
    fn a_tier_without_an_ask_count_does_not_borrow_the_items() {
        let item = json!({ "low_sell": 9, "low5_avg": 9, "sells": 40, "subtypes": ["small", "large"],
            "ranked": { "rank": 5, "low_sell": 1, "low5_avg": 1 },
            "by_subtype": { "small": { "low_sell": 1, "low5_avg": 1 },
                            "large": { "low_sell": 1, "low5_avg": 1, "sells": 2 } } });
        let sells = |rank: Option<f64>, subtype: Option<&str>| {
            let tier = tier_for_row(Some(&item), rank, subtype).unwrap();
            assert_eq!(
                tier["low5_avg"],
                if rank.or(subtype.map(|_| 1.0)).is_some() {
                    1
                } else {
                    9
                }
            );
            tier.get("sells").cloned()
        };
        assert_eq!(sells(None, None), Some(json!(40)));
        assert_eq!(sells(Some(5.0), None), None);
        assert_eq!(sells(None, Some("small")), None);
        assert_eq!(sells(None, Some("large")), Some(json!(2)));
    }

    #[test]
    fn variant_entry_overlays_the_size_tier_and_drops_the_trend() {
        let large = variant_entry(Some(&fish()), Some("large")).unwrap();
        assert_eq!(large["low_sell"], 11);
        assert_eq!(large["ratio"], 0.5);
        assert_eq!(large["medians_7d"], json!([]));
        assert_eq!(large["donch_top_90d"], 0.0);
        assert_eq!(large["vol_28d"], 0.0);
        assert!(large.get("thin_median").is_none());
        assert_eq!(variant_entry(Some(&fish()), Some("medium")), None);
        assert_eq!(
            variant_entry(Some(&fish()), Some("radiant")).unwrap()["low_sell"],
            2
        );
        assert_eq!(variant_entry(None, Some("large")), None);
        assert!(priced_variant(Some(&fish()), Some("large")));
        assert!(!priced_variant(Some(&fish()), Some("radiant")));
    }

    #[test]
    fn an_order_reads_the_figures_of_its_own_version_only() {
        let ask = |item: &Value, rank: Option<f64>, subtype: Option<&str>| {
            market_for_order(Some(item), rank, subtype).map(|entry| entry["low_sell"].clone())
        };
        assert_eq!(ask(&fish(), None, Some("large")), Some(json!(11)));
        // A size without a tier, and an order that names no size.
        assert_eq!(ask(&fish(), None, Some("medium")), None);
        assert_eq!(ask(&fish(), None, None), None);

        let relic =
            json!({ "low_sell": 20, "median_90d": 21, "price_basis": "unit", "tags": ["relic"] });
        for own in [None, Some(""), Some("intact")] {
            assert_eq!(ask(&relic, None, own), Some(json!(20)), "{own:?}");
        }
        for refined in ["exceptional", "flawless", "radiant"] {
            assert_eq!(ask(&relic, None, Some(refined)), None, "{refined}");
        }

        let card =
            json!({ "low_sell": 6, "tags": ["mod"], "ranked": { "rank": 5, "low_sell": 30 } });
        assert_eq!(ask(&card, Some(5.0), Some("regular")), Some(json!(30)));
        assert_eq!(ask(&card, Some(0.0), Some("regular")), Some(json!(6)));
        assert_eq!(ask(&card, Some(3.0), Some("regular")), None);
        assert_eq!(ask(&card, Some(5.0), Some("atragraph")), None);
    }

    #[test]
    fn a_version_without_figures_borrows_a_troll_guard_only_from_a_plainer_one() {
        let relic = json!({ "low_sell": 20, "low5_avg": 22, "avg": 21, "median_90d": 21, "price_basis": "unit", "tags": ["relic"] });
        assert_eq!(
            order_evidence(Some(&relic), None, Some("radiant"), false),
            json!({"median": 21.0})
        );
        assert_eq!(
            order_evidence(Some(&relic), None, Some("intact"), false)["avg48h"],
            21
        );
        assert_eq!(
            order_evidence(Some(&fish()), None, Some("medium"), false),
            json!({"median": null})
        );
        assert_eq!(
            order_evidence(Some(&fish()), None, Some("large"), false)["low5Avg"],
            12
        );
        assert_eq!(
            order_evidence(None, None, None, false),
            json!({"median": null})
        );
    }

    #[test]
    fn market_at_rank_requires_the_matching_ranked_tier() {
        let item = json!({ "avg": 5, "ratio": 2, "tags": ["mod"], "ranked": { "rank": 5, "avg": 40, "low_sell": 38, "ratio": 9 } });
        let entry = market_at_rank(Some(&item), Some(5.0)).unwrap();
        assert_eq!(entry["avg"], 40);
        assert_eq!(entry["ratio"], 0.0);
        assert_eq!(entry["tags"], json!(["mod"]));
        assert!(entry.get("ranked").is_none());
        assert_eq!(market_at_rank(Some(&item), Some(3.0)), None);
        assert_eq!(market_at_rank(Some(&item), Some(0.0)).unwrap()["avg"], 5);
        assert_eq!(market_at_rank(Some(&item), None).unwrap()["avg"], 5);
    }

    #[test]
    fn bulk_legacy_books_are_normalised_unless_stated_unit() {
        let legacy = json!({ "low_sell": 48, "top_buy": 40, "low5_avg": 47, "low20_avg": 45, "median_now": 8 });
        let unchanged = cached_unit(legacy.clone(), false);
        assert_eq!(unchanged["low_sell"], 48.0);
        assert_eq!(unchanged["median_now"], 8.0);
        let out = cached_unit(legacy, true);
        assert_eq!(out["low_sell"], 0.0);
        assert_eq!(out["median_now"], 8.0);
        let arcane = json!({ "low_sell": 48, "top_buy": 40, "low5_avg": 47, "low20_avg": 45, "tags": ["arcane_enhancement"] });
        assert_eq!(cached_unit(arcane, false)["low_sell"], 0.0);
        let unit = json!({ "price_basis": "unit", "low_sell": 48, "tags": ["relic"] });
        assert_eq!(cached_unit(unit, true)["low_sell"], 48.0);
    }

    /// The live check skips troll asks against the clearing price's own
    /// reference: by a 999p last sale, a real 149p ask would read as a troll.
    #[test]
    fn the_live_check_judges_trolls_by_the_clearing_reference() {
        let helmet = |vol: u32| json!({ "vol": vol, "avg": 179, "low_sell": 200, "median_now": 999, "median_90d": 179 });
        for (vol, median) in [(0, 179.0), (1, 179.0), (5, 999.0)] {
            assert_eq!(
                snapshot_evidence(Some(&helmet(vol)))["median"],
                median,
                "{vol}"
            );
        }
        let ranked = json!({ "median_now": 5, "ranked": { "rank": 5, "vol": 0, "median_now": 900, "median_90d": 60 } });
        assert_eq!(
            rank_evidence(Some(&ranked), Some(5.0), false)["median"],
            60.0
        );
    }

    #[test]
    fn rank_evidence_falls_back_to_the_base_median() {
        let entry = json!({ "vol": 40, "avg": 46, "low5_avg": 47, "low20_avg": 49, "median_now": 44, "median_90d": 45,
            "ranked": { "rank": 5, "vol": 40, "avg": 46, "low5_avg": 47, "low20_avg": 49, "median_now": 44, "median_90d": 45 } });
        assert_eq!(
            rank_evidence(Some(&entry), Some(5.0), false),
            json!({"low5Avg": 47, "low20Avg": 49, "avg48h": 46, "median90d": 45, "median": 44.0})
        );
        assert_eq!(
            rank_evidence(Some(&entry), Some(0.0), false)["median"],
            44.0
        );
        let base = json!({"median_now": 3, "median_90d": 0});
        assert_eq!(
            rank_evidence(Some(&base), Some(7.0), false),
            json!({"median": 3.0})
        );
        assert_eq!(
            rank_evidence(None, Some(5.0), false),
            json!({"median": null})
        );
        let arcane = json!({"avg": 46, "low5_avg": 47, "low20_avg": 49, "median_now": 44, "median_90d": 45,
            "ranked": {"rank": 5, "avg": 46, "low5_avg": 47, "low20_avg": 49, "median_now": 44, "median_90d": 45}});
        let ev = rank_evidence(Some(&arcane), Some(5.0), true);
        assert_eq!(ev["low5Avg"], 0.0);
        assert_eq!(ev["avg48h"], 46.0);
    }
}

#[cfg(test)]
mod fixture_tests {
    use super::*;

    #[test]
    fn shared_entry_cases_match() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/market-tiers/entries.json");
        let fixture: Value = serde_json::from_str(
            &std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
        )
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let cases = fixture["cases"].as_array().expect("cases");
        assert!(!cases.is_empty());
        for case in cases {
            let queries: Vec<MarketTierQuery> =
                serde_json::from_value(case["queries"].clone()).expect("queries");
            let answers = serde_json::to_value(resolve(MarketTierRequest { queries }))
                .expect("serialise answers");
            assert_eq!(answers, case["expect"], "{}", case["name"]);
        }
    }
}
