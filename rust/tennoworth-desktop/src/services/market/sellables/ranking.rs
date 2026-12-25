use std::cmp::Ordering;
use std::collections::BTreeMap;

use market_domain::advisor::{advise_slugs, AdvisorInput};
use market_domain::math::sell_priority;
use market_domain::planners::{
    allocate_sets, complete_sets, AllocateSetsRequest, PartStock, PlannerOwned, PlannerRequest,
    SetToAllocate,
};
use market_domain::sell_filter;
use serde_json::{json, Value};
use std::sync::Arc;

use crate::persistence::Db;
use crate::services::market::cache::MarketCache;

use super::{MarketData, ScanNotification, SellableRow};

/// Rank every sellable item in the latest scan, highest prioritization score
/// first. Each item offers native holdings' free copies, the copies Sell
/// offers, read against `orders` when the caller has them; without them, the
/// copies the keep rules leave, as Sell estimates. A complete set that sells
/// better than its parts is a row of its own and takes its copies from its
/// parts, as in Sell. Rows with no market entry, nothing to offer or a zero
/// score are dropped. Sorted by score desc, then slug asc for a deterministic
/// order.
pub fn rank_sellables(
    db: &Db,
    market: &MarketData,
    orders: Option<Vec<market_domain::holdings::Listing>>,
) -> Vec<SellableRow> {
    let inventory = match market.latest_holdings(db, orders).and_then(|held| {
        let copies = MarketData::holdings_by_slug(&held, |row| row.free.or(row.estimated));
        Ok((copies, market.scanned_names(db)?))
    }) {
        Ok(rows) => rows,
        Err(error) => {
            tracing::warn!("sellable quantities unavailable: {error}");
            return vec![];
        }
    };
    let (copies, mut names) = inventory;
    let copies = market.fold_sets(copies, &mut names);
    let usage = market.usage_index();
    let mut rows: Vec<SellableRow> = Vec::new();
    for (slug, safe) in copies {
        let name = names.get(&slug).cloned().unwrap_or_else(|| slug.clone());
        let Some(entry) = market.items.get(&slug) else {
            continue;
        };
        let sellable = i64::from(safe);
        if sellable <= 0 {
            continue;
        }
        let priced = entry.priced();
        let score = sell_priority::score_row_weighted(
            sellable as f64,
            &priced,
            usage.resolve(&slug).0.map(|u| u.share),
        );
        if score.sell_score <= 0.0 {
            continue;
        }
        rows.push(SellableRow {
            name,
            slug,
            sellable_qty: sellable,
            price: sell_priority::clearing_price(&priced),
            score: score.sell_score,
            patience: score.patience,
            timing: entry.timing(),
            avg: entry.avg,
        });
    }

    rows.sort_by(|a, b| {
        b.score
            .partial_cmp(&a.score)
            .unwrap_or(Ordering::Equal)
            .then_with(|| a.slug.cmp(&b.slug))
    });
    rows
}

impl MarketData {
    /// Sell's set rows: the complete sets the offered part copies make are
    /// judged by `complete_sets`, and `allocate_sets` moves the copies of
    /// every set that sells better than its parts from the parts to the set.
    fn fold_sets(
        &self,
        mut copies: BTreeMap<String, u32>,
        names: &mut BTreeMap<String, String>,
    ) -> BTreeMap<String, u32> {
        let recipes: serde_json::Map<String, Value> = self
            .set_to_parts
            .iter()
            .filter(|(_, set)| set.parts.iter().any(|p| copies.contains_key(&p.slug)))
            .map(|(slug, set)| {
                let parts: Vec<Value> = set
                    .parts
                    .iter()
                    .map(|p| json!({"slug": p.slug, "component_name": p.component_name, "quantity": p.quantity}))
                    .collect();
                (slug.clone(), json!({"name": set.name, "parts": parts}))
            })
            .collect();
        if recipes.is_empty() {
            return copies;
        }
        let priced: serde_json::Map<String, Value> = recipes
            .iter()
            .flat_map(|(slug, set)| {
                std::iter::once(slug.as_str()).chain(
                    set["parts"]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|p| p["slug"].as_str()),
                )
            })
            .filter_map(|slug| {
                let entry = self.items.get(slug)?;
                Some((
                    slug.to_owned(),
                    json!({"low_sell": entry.low_sell, "vol": entry.vol}),
                ))
            })
            .collect();
        let sets = complete_sets(&PlannerRequest {
            owned: copies
                .iter()
                .map(|(slug, count)| PlannerOwned {
                    slug: slug.clone(),
                    name: slug.clone(),
                    count: f64::from(*count),
                    subtype: None,
                })
                .collect(),
            market: json!({"items": priced, "set_to_parts": recipes}),
            limit: None,
        });
        let allocation = allocate_sets(&AllocateSetsRequest {
            sets: sets
                .iter()
                .map(|set| SetToAllocate {
                    slug: set.set_slug.clone(),
                    parts: set
                        .parts
                        .iter()
                        .map(|p| (p.slug.clone(), p.required))
                        .collect(),
                    takes_copies: set.set_wins,
                    set_low_sell: None,
                    set_vol: None,
                })
                .collect(),
            parts: copies
                .iter()
                .map(|(slug, count)| PartStock {
                    slug: slug.clone(),
                    owned: f64::from(*count),
                    available: f64::from(*count),
                    low_sell: None,
                })
                .collect(),
        });
        let whole = |n: f64| n.max(0.0).min(f64::from(u32::MAX)) as u32;
        for (slug, left) in allocation.available {
            copies.insert(slug, whole(left));
        }
        for allocated in allocation.sets.iter().filter(|set| set.copies >= 1.0) {
            if let Some(set) = sets.iter().find(|set| set.set_slug == allocated.slug) {
                let name = if set.set_name.to_lowercase().ends_with(" set") {
                    set.set_name.clone()
                } else {
                    format!("{} Set", set.set_name)
                };
                names.insert(set.set_slug.clone(), name);
                let held = copies.entry(set.set_slug.clone()).or_default();
                *held = held.saturating_add(whole(allocated.copies));
            }
        }
        copies
    }
}

/// What the calendar advisor answers from: the raw snapshot, and the price
/// history Sell loads too. Loaded together, so no native list can rank on
/// calendar dates alone while Sell reads the history. Without a cached history
/// both fall back to the dates.
pub struct AdviceSource {
    pub market: Value,
    pub history: Option<Arc<Value>>,
}

impl AdviceSource {
    /// `None` when there is no usable snapshot.
    pub fn load(cache: &MarketCache) -> Option<Self> {
        let market = MarketData::raw(cache)?;
        let history = cache.price_history(&market);
        Some(Self { market, history })
    }
}

/// What Top picks name from `rows`, at most `cap`: the calendar advisor's
/// sell-now rows first, then best score, leaving out a row under the default
/// preset's price floor, a slow book, a long-tail score and a row Sell's
/// Advice column says to wait on (`sell_filter::row_advice`, the answer the
/// table shows). The tray and the evening digest both list these, so neither
/// can offer a row Sell's Top picks leave out.
/// Sell asks the advisor by default, so this does too.
pub fn top_picks(
    rows: &[SellableRow],
    source: &AdviceSource,
    now: i64,
    cap: usize,
) -> Vec<SellableRow> {
    let floor = f64::from(sell_filter::DEFAULT_MIN_PRICE);
    let shown: Vec<&SellableRow> = rows.iter().filter(|r| r.avg >= floor).collect();
    let slugs: Vec<String> = shown.iter().map(|r| r.slug.clone()).collect();
    let advice = advise_slugs(
        &slugs,
        AdvisorInput {
            market: &source.market,
            history: source.history.as_deref(),
            now_ms: now as f64 * 1000.0,
        },
    );
    let candidates: Vec<_> = shown
        .iter()
        .map(|r| {
            let verdict = advice.get(&r.slug);
            let answer = sell_filter::row_advice(
                verdict.map(|v| &v.advice),
                verdict.map(|v| &v.cause),
                &r.timing,
            );
            sell_priority::PickCandidate {
                sellable: r.sellable_qty as f64,
                patience: r.patience,
                hold: answer.is_some_and(|a| a.act == Some(sell_filter::Act::Wait)),
                score: r.score,
                advised_hold: false,
                sell_now: answer.is_some_and(|a| {
                    a.act == Some(sell_filter::Act::SellNow)
                        && a.basis == sell_filter::Basis::Calendar
                }),
            }
        })
        .collect();
    sell_priority::select_picks(&candidates, cap)
        .into_iter()
        .filter_map(|i| shown.get(i).map(|r| (*r).clone()))
        .collect()
}

/// The notification payload for a completed scan, or `None` when nothing is
/// sellable (→ the caller fires no notification). Total is the realizable plat
/// across the WHOLE sellable set, rounded - "N items worth ~Xp to sell".
pub fn build_notification(sellables: &[SellableRow]) -> Option<ScanNotification> {
    if sellables.is_empty() {
        return None;
    }
    let total: f64 = sellables
        .iter()
        .map(|r| r.price * r.sellable_qty as f64)
        .sum();
    Some(ScanNotification {
        count: sellables.len(),
        total_plat: total.round() as i64,
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use market_domain::scoring::Timing;

    /// A fixture list's name, its rows and the names it picks, in order.
    pub(crate) type PickList = (String, Vec<SellableRow>, Vec<String>);

    /// A source with no price history.
    pub(crate) fn dates_only(market: Value) -> AdviceSource {
        AdviceSource {
            market,
            history: None,
        }
    }

    /// `pick-floor.json`'s lists as sellable rows, with a calendar that gives
    /// each row the advice the fixture names, and the moment it applies at.
    pub(crate) fn pick_lists() -> (AdviceSource, i64, Vec<PickList>) {
        let floor: Value = serde_json::from_str(include_str!(
            "../../../../../../tests/fixtures/sell-priority/pick-floor.json"
        ))
        .unwrap();
        let now = market_domain::stamp::parse_rfc3339("2026-09-04T13:00:00Z")
            .unwrap()
            .as_second();
        let mut primes = serde_json::Map::new();
        let mut row = |case: &Value| {
            let name = case["name"].as_str().unwrap().to_owned();
            match case["advice"].as_str() {
                Some("hold") => {
                    primes.insert(
                        name.clone(),
                        json!({"vaulted": false, "est_vault_date": "2026-09-14"}),
                    );
                }
                Some("sell_now") => {
                    primes.insert(name.clone(), json!({"released": "2026-09-01"}));
                }
                _ => {}
            }
            SellableRow {
                name: name.clone(),
                slug: name,
                sellable_qty: case["sellable"].as_i64().unwrap(),
                price: 10.0,
                score: case["score"].as_f64().unwrap(),
                patience: case["patience"].as_bool().unwrap(),
                timing: serde_json::from_value(case["timing"].clone()).unwrap_or(Timing::Neutral),
                avg: case["avg"].as_f64().unwrap_or(f64::INFINITY),
            }
        };
        let mut lists: Vec<_> = floor["cases"]
            .as_array()
            .unwrap()
            .iter()
            .map(|case| {
                let picks = if case["pick"].as_bool().unwrap() {
                    vec![case["name"].as_str().unwrap().to_owned()]
                } else {
                    vec![]
                };
                (
                    case["name"].as_str().unwrap().to_owned(),
                    vec![row(case)],
                    picks,
                )
            })
            .collect();
        for list in floor["lists"].as_array().unwrap() {
            lists.push((
                list["name"].as_str().unwrap().to_owned(),
                list["rows"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(&mut row)
                    .collect(),
                list["picks"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|n| n.as_str().unwrap().to_owned())
                    .collect(),
            ));
        }
        (
            dates_only(json!({"calendar": {"primes": primes}})),
            now,
            lists,
        )
    }

    #[test]
    fn top_picks_name_what_the_pick_fixture_does() {
        let (source, now, lists) = pick_lists();
        for (name, rows, picks) in lists {
            let picked: Vec<_> = top_picks(&rows, &source, now, sell_priority::MAX_PICKS)
                .into_iter()
                .map(|r| r.name)
                .collect();
            assert_eq!(picked, picks, "{name}");
        }
    }

    #[test]
    fn a_dip_the_calendar_overrules_is_still_a_pick_as_on_sells_table() {
        let now = market_domain::stamp::parse_rfc3339("2026-09-04T13:00:00Z")
            .unwrap()
            .as_second();
        let source = dates_only(json!({"calendar": {
            "primes": {
                "fresh_prime_set": {"released": "2026-09-01"},
                "reprint_prime_set": {"vaulted": true, "vault_date": "2024-01-01"},
                "high_reprint_prime_set": {"vaulted": true, "vault_date": "2024-01-01"},
                "held_prime_set": {"vaulted": false, "est_vault_date": "2026-09-14"},
            },
            "resurgence_current": {"from": "2026-09-01", "to": "2026-09-20", "frames": ["reprint_prime_set", "high_reprint_prime_set"]},
        }}));
        let row = |slug: &str, score: f64, timing: Timing| SellableRow {
            name: slug.to_owned(),
            slug: slug.to_owned(),
            sellable_qty: 1,
            price: 10.0,
            score,
            patience: false,
            timing,
            avg: 10.0,
        };
        let dip = |slug: &str| row(slug, 50.0, Timing::Hold);
        let rows = [
            dip("fresh_prime_set"),
            dip("reprint_prime_set"),
            dip("held_prime_set"),
            dip("plain_mod"),
            row("high_reprint_prime_set", 30.0, Timing::Peak),
        ];
        let picked: Vec<_> = top_picks(&rows, &source, now, sell_priority::MAX_PICKS)
            .into_iter()
            .map(|r| r.name)
            .collect();
        // Sell now and a reprint note never read Wait; a calendar hold and a
        // plain dip do. A reprint at its high is the calendar's Sell now, so it
        // joins the sell-now rows ahead of a higher-scored reprint note.
        assert_eq!(
            picked,
            [
                "fresh_prime_set",
                "high_reprint_prime_set",
                "reprint_prime_set"
            ]
        );
    }

    // A Resurgence reprint sells now only once its price falls, which only the
    // history shows. Sell reads it, so the tray and the digest must rank with it.
    #[test]
    fn top_picks_read_the_price_history_sell_reads() {
        let now = market_domain::stamp::parse_rfc3339("2026-09-10T13:00:00Z")
            .unwrap()
            .as_second();
        let market = json!({"calendar": {
            "primes": {"reprint_prime_set": {"vaulted": true, "vault_date": "2024-01-01"}},
            "resurgence_current": {"from": "2026-09-01", "to": "2026-09-20", "frames": ["reprint_prime_set"]},
        }});
        let row = |slug: &str, score: f64| SellableRow {
            name: slug.to_owned(),
            slug: slug.to_owned(),
            sellable_qty: 1,
            price: 40.0,
            score,
            patience: false,
            timing: Timing::Neutral,
            avg: 40.0,
        };
        let rows = [row("primed_flow", 50.0), row("reprint_prime_set", 30.0)];
        let picked = |source: &AdviceSource| -> Vec<String> {
            top_picks(&rows, source, now, sell_priority::MAX_PICKS)
                .into_iter()
                .map(|r| r.name)
                .collect()
        };
        assert_eq!(
            picked(&dates_only(market.clone())),
            ["primed_flow", "reprint_prime_set"]
        );
        let falling: Vec<f64> = [vec![60.0; 345], vec![40.0; 20]].concat();
        let source = AdviceSource {
            market,
            history: Some(Arc::new(json!({
                "start": "2025-09-10",
                "items": {"reprint_prime_set": {"median": falling}},
            }))),
        };
        assert_eq!(picked(&source), ["reprint_prime_set", "primed_flow"]);
    }

    // A snapshot without a 48h median: Sell reads the 90-day median in its
    // place. That is the usual price itself, so it is no dip even where it
    // sits at the channel's floor.
    #[test]
    fn the_usual_price_at_the_channels_floor_is_a_pick_as_on_sells_table() {
        let market: MarketData = serde_json::from_value(json!({
            "items": {"dip_mod": {
                "low_sell": 110, "top_buy": 100, "vol": 20, "avg": 110,
                "median_90d": 110, "donch_top_90d": 200, "donch_bot_90d": 100,
            }},
        }))
        .unwrap();
        let timing = market.items["dip_mod"].timing();
        assert_eq!(timing, Timing::Neutral);
        let row = SellableRow {
            name: "dip_mod".to_owned(),
            slug: "dip_mod".to_owned(),
            sellable_qty: 1,
            price: 110.0,
            score: 50.0,
            patience: false,
            timing,
            avg: 110.0,
        };
        assert_eq!(
            top_picks(&[row], &dates_only(json!({})), 0, sell_priority::MAX_PICKS).len(),
            1
        );
    }

    fn set_market(set_low_sell: f64) -> MarketData {
        serde_json::from_value(json!({
            "items": {
                "x_set": {"low_sell": set_low_sell, "vol": 20},
                "x_a": {"low_sell": 20, "vol": 20},
                "x_b": {"low_sell": 20, "vol": 20},
            },
            "set_to_parts": {"x_set": {"name": "X", "parts": [
                {"slug": "x_a", "component_name": "A", "quantity": 1},
                {"slug": "x_b", "component_name": "B", "quantity": 2},
            ]}},
        }))
        .unwrap()
    }

    // Sell offers a complete set that beats its parts as a row of its own, so
    // Top picks can name it; the tray and the digest must be able to as well.
    #[test]
    fn a_set_that_beats_its_parts_takes_their_copies() {
        let copies = BTreeMap::from([("x_a".to_owned(), 3), ("x_b".to_owned(), 4)]);
        let mut names = BTreeMap::new();
        let folded = set_market(100.0).fold_sets(copies.clone(), &mut names);
        assert_eq!(
            folded,
            BTreeMap::from([
                ("x_a".to_owned(), 1),
                ("x_b".to_owned(), 0),
                ("x_set".to_owned(), 2)
            ])
        );
        assert_eq!(names.get("x_set").map(String::as_str), Some("X Set"));

        let mut names = BTreeMap::new();
        assert_eq!(
            set_market(62.0).fold_sets(copies.clone(), &mut names),
            copies
        );
        assert!(names.is_empty());
    }
}
