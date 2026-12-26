//! Baro stock decisions and inventory yield use the same snapshot on every surface.
use crate::js::{self, JsNumber};
use crate::math::sell_priority::LIQUID_VOL;
use crate::planners::{entry_value, validate_owned, PlannerOwned};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use ts_rs::TS;

// Ducats cost farming time; keep the board's conservative value floor.
const SKIP_PLAT_PER_DUCAT: f64 = 0.16;
// A small move above baseline is noise, rather than evidence to sell into.
const FLIP_PREMIUM: f64 = 1.05;

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BaroStock {
    pub item: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub slug: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unique: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub ducats: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub credits: Option<f64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum BaroVerdict {
    Flip,
    Hold,
    Thin,
    Skip,
    Unpriced,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BaroRow {
    #[serde(flatten)]
    pub stock: BaroStock,
    pub price: Option<f64>,
    pub baseline: Option<f64>,
    pub vol: Option<f64>,
    pub plat_per_ducat: Option<f64>,
    pub verdict: BaroVerdict,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BaroPick {
    pub name: String,
    pub plat_per_ducat: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BaroValue {
    pub rows: Vec<BaroRow>,
    pub best: Vec<BaroPick>,
    pub more_tradeable: usize,
    pub fodder_ducats: Option<f64>,
    pub fodder_items: Option<f64>,
    pub cheap_fodder: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct BaroRequest {
    pub stock: Vec<BaroStock>,
    #[ts(type = "unknown")]
    pub market: Value,
    /// None means inventory evidence is unavailable, rather than an empty scan.
    pub owned: Option<Vec<PlannerOwned>>,
}
fn number(entry: &Value, field: &str) -> Option<f64> {
    entry
        .get(field)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n >= 0.0)
}
fn positive(entry: &Value, field: &str) -> Option<f64> {
    number(entry, field).filter(|n| *n > 0.0)
}
fn entry<'a>(market: &'a Value, slug: &str) -> &'a Value {
    market
        .get("items")
        .and_then(|items| items.get(slug))
        .unwrap_or(&Value::Null)
}
/// The board's order: most platinum per ducat first, unpriced last, then by
/// name. The market browser's stock list shows Baro's stock in the same order.
fn board_order(a: (Option<f64>, &str), b: (Option<f64>, &str)) -> std::cmp::Ordering {
    b.0.unwrap_or(-1.0)
        .total_cmp(&a.0.unwrap_or(-1.0))
        .then_with(|| a.1.to_lowercase().cmp(&b.1.to_lowercase()))
}

fn plat_per_ducat(price: Option<f64>, ducats: Option<f64>) -> Option<f64> {
    price
        .zip(ducats.filter(|d| d.is_finite() && *d > 0.0))
        .map(|(p, d)| p / d)
        .filter(|ratio| ratio.is_finite())
}

/// One stock item as the market browser has it: the snapshot's price fields
/// for its slug, if it resolved to one.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct StockRankRequest {
    pub stock: Vec<BaroStock>,
    /// The snapshot's `items` and `catalog`, as the board reads them.
    #[ts(type = "unknown")]
    pub market: Value,
}

/// A stock row placed as the board places it, with the numbers that place it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct RankedStock {
    /// The row's position in the request.
    pub index: usize,
    /// The market slug the row priced by, empty when it has none.
    pub slug: String,
    pub price: Option<f64>,
    pub plat_per_ducat: Option<f64>,
}

/// `rows` in the board's order, each with the price and ratio that order is
/// built from, so the list can show what it ranks by.
pub fn stock_rank(request: &StockRankRequest) -> Vec<RankedStock> {
    let rows = &request.stock;
    let mut ranked: Vec<RankedStock> = rows
        .iter()
        .enumerate()
        .map(|(index, stock)| {
            let slug = stock_slug(&request.market, stock);
            let price = entry_value(entry(&request.market, &slug));
            RankedStock {
                index,
                plat_per_ducat: plat_per_ducat(price, stock.ducats),
                slug,
                price,
            }
        })
        .collect();
    let name = |i: usize| rows.get(i).map_or("", |r| r.item.as_str());
    ranked.sort_by(|a, b| {
        board_order(
            (a.plat_per_ducat, name(a.index)),
            (b.plat_per_ducat, name(b.index)),
        )
    });
    ranked
}

/// The market slug a stock line prices by: its own, else the catalog's for
/// its name. Lines from the warframestat fallback carry no slug; the board
/// and the market browser's stock list both resolve through here.
fn stock_slug(market: &Value, stock: &BaroStock) -> String {
    stock
        .slug
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| {
            market
                .get("catalog")
                .and_then(|c| c.get(stock.item.to_lowercase()))
                .and_then(Value::as_str)
                .map(str::to_owned)
        })
        .unwrap_or_default()
}

pub fn baro_value(request: &BaroRequest) -> Result<BaroValue, String> {
    let mut rows: Vec<_> = request
        .stock
        .iter()
        .map(|stock| {
            let slug = stock_slug(&request.market, stock);
            let item = entry(&request.market, &slug);
            let price = entry_value(item);
            let baseline = positive(item, "median_90d");
            let vol = number(item, "vol");
            let plat_per_ducat = plat_per_ducat(price, stock.ducats);
            let verdict = if slug.is_empty() || price.is_none() {
                BaroVerdict::Unpriced
            } else if vol.is_some_and(|v| v < LIQUID_VOL) {
                BaroVerdict::Thin
            } else if plat_per_ducat.is_some_and(|r| r < SKIP_PLAT_PER_DUCAT) {
                BaroVerdict::Skip
            } else if price
                .zip(baseline)
                .is_some_and(|(p, b)| p >= b * FLIP_PREMIUM)
            {
                BaroVerdict::Flip
            } else {
                BaroVerdict::Hold
            };
            BaroRow {
                stock: stock.clone(),
                price,
                baseline,
                vol,
                plat_per_ducat,
                verdict,
            }
        })
        .collect();
    rows.sort_by(|a, b| {
        board_order(
            (a.plat_per_ducat, &a.stock.item),
            (b.plat_per_ducat, &b.stock.item),
        )
    });
    let best: Vec<_> = rows
        .iter()
        .filter(|r| matches!(r.verdict, BaroVerdict::Flip | BaroVerdict::Hold))
        .filter_map(|r| {
            r.plat_per_ducat.map(|ratio| BaroPick {
                name: r.stock.item.clone(),
                plat_per_ducat: ratio,
            })
        })
        .take(2)
        .collect();
    let tradeable = rows
        .iter()
        .filter(|r| r.verdict != BaroVerdict::Unpriced && r.plat_per_ducat.is_some())
        .count();
    let (mut ducats, mut count, mut cheap) = (0.0, 0.0, 0.0);
    if let Some(owned) = &request.owned {
        validate_owned(owned)?;
        for rec in owned
            .iter()
            .filter(|r| r.subtype.as_deref().is_none_or(str::is_empty))
        {
            let item = entry(&request.market, &rec.slug);
            // Baro takes parts, not sets.
            if rec.slug.ends_with("_set") {
                continue;
            }
            if let Some(value) = positive(item, "ducats") {
                ducats += value * rec.count;
                count += rec.count;
                // One low ask over dearer sales is no reason to scrap.
                let under = |price: Option<f64>| price.is_some_and(|p| p < 4.0);
                if under(entry_value(item)) && under(positive(item, "avg")) {
                    cheap += rec.count;
                }
            }
        }
        if [ducats, count, cheap]
            .iter()
            .any(|v| !v.is_finite() || *v > 9_007_199_254_740_991.0)
        {
            return Err("Ducat totals exceed the supported quantity.".into());
        }
    }
    Ok(BaroValue {
        more_tradeable: tradeable.saturating_sub(best.len()),
        best,
        rows,
        fodder_ducats: request.owned.as_ref().map(|_| ducats),
        fodder_items: request.owned.as_ref().map(|_| count),
        cheap_fodder: request.owned.as_ref().map(|_| cheap),
    })
}

/// A board row as the basket reads it; the page hands back the rows
/// [`baro_value`] ranked.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct BasketRow {
    pub verdict: BaroVerdict,
    #[serde(default)]
    pub ducats: Option<f64>,
    #[serde(default)]
    pub baseline: Option<f64>,
    #[serde(default)]
    pub price: Option<f64>,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct BasketRequest {
    pub rows: Vec<BasketRow>,
    /// Ducats scrapping every spare part would yield.
    pub scrap_potential: JsNumber,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct DucatBasket {
    /// Ducats the worthwhile items cost, all together.
    pub needed: f64,
    /// How many items that is.
    pub count: usize,
    /// How many of them scrapping every spare part would cover, best value first.
    pub covered_by_scrapping: usize,
    /// What the basket resells for at 90-day baselines.
    pub resale: f64,
}

/// What his stock costs, and how far your spare parts would go toward it.
///
/// **There is no ducat balance here, because we cannot see one.** Ducats are
/// account state, not an item, so an inventory scan never observes them - the
/// only ducat figure a scan can derive is what your spare prime parts would
/// yield IF you scrapped them. An earlier version treated that potential as
/// money already banked, then proposed scrapping those very same parts to
/// cover the remainder: the same ducats counted twice, and a plan wrong in the
/// user's favour. So this takes the potential explicitly and reports
/// COVERAGE, never affordability.
///
/// "Worthwhile" is flip-or-hold: skip and thin rows are left out, because
/// sizing the basket with items the board just told the user not to buy would
/// inflate it.
pub fn ducat_basket(request: &BasketRequest) -> DucatBasket {
    let basket: Vec<&BasketRow> = request
        .rows
        .iter()
        .filter(|r| {
            matches!(r.verdict, BaroVerdict::Flip | BaroVerdict::Hold)
                && r.ducats.unwrap_or(0.0) > 0.0
        })
        .collect();
    let needed = basket
        .iter()
        .fold(0.0, |sum, r| sum + r.ducats.unwrap_or(0.0));
    let mut spent = 0.0;
    let mut covered_by_scrapping = 0;
    for r in &basket {
        let cost = r.ducats.unwrap_or(0.0);
        if spent + cost > request.scrap_potential.0 {
            break;
        }
        spent += cost;
        covered_by_scrapping += 1;
    }
    let resale = basket
        .iter()
        .fold(0.0, |sum, r| sum + r.baseline.or(r.price).unwrap_or(0.0));
    DucatBasket {
        needed,
        count: basket.len(),
        covered_by_scrapping,
        resale: js::round(resale),
    }
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct PhaseRequest {
    /// Arrival and departure in epoch ms; `NaN` when unknown.
    pub activation_ms: JsNumber,
    pub expiry_ms: JsNumber,
    pub now_ms: JsNumber,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum VisitPhase {
    Here,
    Incoming,
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct BaroPhase {
    pub phase: VisitPhase,
    /// Time left in this phase.
    pub window_ms: Option<f64>,
}

/// Where a visit sits relative to `now_ms`. The caller passes its ticking
/// clock: a view reading the time inside a `$derived` froze the countdown.
pub fn baro_phase(request: &PhaseRequest) -> BaroPhase {
    let (start, end, now) = (
        request.activation_ms.0,
        request.expiry_ms.0,
        request.now_ms.0,
    );
    if end.is_finite() && now < end && start.is_finite() && now >= start {
        BaroPhase {
            phase: VisitPhase::Here,
            window_ms: Some(end - now),
        }
    } else if start.is_finite() && now < start {
        BaroPhase {
            phase: VisitPhase::Incoming,
            window_ms: Some(start - now),
        }
    } else {
        BaroPhase {
            phase: VisitPhase::Unknown,
            window_ms: None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn value(stock: Value, items: Value, owned: Value) -> BaroValue {
        let request: BaroRequest =
            serde_json::from_value(json!({"stock":stock,"market":{"items":items},"owned":owned}))
                .unwrap();
        baro_value(&request).unwrap()
    }
    #[test]
    fn empty_unpriced_and_untradeable_stock_have_no_picks() {
        for stock in [
            json!([]),
            json!([{"item":"Missing","slug":"missing","ducats":350}]),
            json!([{"item":"Cosmetic","ducats":200}]),
        ] {
            let result = value(stock, json!({}), json!([]));
            assert!(result.best.is_empty());
            assert_eq!(result.more_tradeable, 0);
        }
        let result = value(
            json!([{"item":"Missing cost","slug":"priced"},{"item":"Zero cost","slug":"priced","ducats":0}]),
            json!({"priced":{"low_sell":20,"vol":40}}),
            Value::Null,
        );
        assert!(result.best.is_empty());
        assert_eq!(result.fodder_ducats, None);
        let subnormal = value(
            json!([{"item":"Invalid cost","slug":"priced","ducats":5e-324}]),
            json!({"priced":{"low_sell":20,"vol":40}}),
            Value::Null,
        );
        assert!(subnormal.best.is_empty());
        assert_eq!(subnormal.rows[0].plat_per_ducat, None);
    }
    #[test]
    fn board_prices_verdicts_and_order_are_preserved() {
        let result = value(
            json!([
                {"item":"Cosmetic","ducats":200},
                {"item":"Prisma Angstrum","slug":"angstrum","ducats":400},
                {"item":"Prisma Skana","slug":"skana","ducats":400},
                {"item":"Primed Reload Speed","slug":"reload","ducats":375},
                {"item":"Primed Fury","slug":"fury","ducats":350}
            ]),
            json!({
                "fury":{"low_sell":142,"median_90d":128,"vol":41},
                "reload":{"low_sell":96,"median_90d":104,"vol":22},
                "skana":{"low_sell":72,"median_90d":75,"vol":3},
                "angstrum":{"low_sell":44,"median_90d":47,"vol":30}
            }),
            Value::Null,
        );
        assert_eq!(
            result
                .rows
                .iter()
                .map(|r| r.stock.item.as_str())
                .collect::<Vec<_>>(),
            vec![
                "Primed Fury",
                "Primed Reload Speed",
                "Prisma Skana",
                "Prisma Angstrum",
                "Cosmetic"
            ]
        );
        assert_eq!(
            result.rows.iter().map(|r| &r.verdict).collect::<Vec<_>>(),
            vec![
                &BaroVerdict::Flip,
                &BaroVerdict::Hold,
                &BaroVerdict::Thin,
                &BaroVerdict::Skip,
                &BaroVerdict::Unpriced
            ]
        );
        assert!((result.best[0].plat_per_ducat - 142.0 / 350.0).abs() < 1e-9);
        assert_eq!(result.best[1].name, "Primed Reload Speed");
        assert_eq!(result.more_tradeable, 2);
        assert_eq!(result.rows[4].price, None);
    }
    /// Sands of Inaros on 24 December: one 50p ask over a 15p quarter with no
    /// sale. Baro said 50p where Sell said 22.5p.
    #[test]
    fn stock_and_spares_are_priced_as_every_other_page_prices_them() {
        let items = json!({
            "sands":{"low_sell":50,"low5_avg":50,"avg":15,"median_now":12,"median_90d":15,"vol":0},
            "slip":{"low_sell":23,"low5_avg":31.6,"avg":28.6,"median_now":30,"median_90d":32,"vol":17},
            "part":{"ducats":45,"low_sell":9,"low5_avg":9,"avg":2,"median_now":2,"median_90d":2,"vol":0}
        });
        let result = value(
            json!([
                {"item":"Primed Slip Magazine","slug":"slip","ducats":280},
                {"item":"Sands Of Inaros","slug":"sands","ducats":100}
            ]),
            items.clone(),
            json!([{"slug":"part","name":"Part","count":3}]),
        );
        let prices: Vec<_> = result
            .rows
            .iter()
            .map(|r| (r.stock.item.as_str(), r.price))
            .collect();
        assert_eq!(
            prices,
            [
                ("Sands Of Inaros", Some(22.5)),
                ("Primed Slip Magazine", Some(23.0))
            ]
        );
        for slug in ["sands", "slip", "part"] {
            let entry: crate::scoring::ScoringMarketEntry =
                serde_json::from_value(items[slug].clone()).unwrap();
            assert_eq!(
                entry_value(&items[slug]),
                crate::math::sell_priority::sale_value(&entry.priced()),
                "{slug}"
            );
        }
        // One 9p ask over 2p sales is a 3p part, so it is cheap to scrap.
        assert_eq!(result.cheap_fodder, Some(3.0));
    }
    /// "Likely to sell for under 4p" is advice to scrap, so a stray 3p ask over
    /// dearer sales does not earn it, and Baro takes no whole set: Bronco Prime
    /// had one 3p ask over 9p sales.
    #[test]
    fn sets_earn_no_ducats_and_the_cheap_count_needs_cheap_sales() {
        let part = |avg: f64| json!({"ducats":45,"low_sell":3,"avg":avg,"median_now":3,"median_90d":3,"vol":30});
        let result = value(
            json!([]),
            json!({"cheap":part(3.9),"dearer":part(4.0),"bronco_prime_set":part(3.0),
                   "unsold":{"ducats":45,"low_sell":3}}),
            json!([
                {"slug":"cheap","name":"Cheap","count":2},
                {"slug":"dearer","name":"Dearer","count":10},
                {"slug":"bronco_prime_set","name":"Bronco Prime Set","count":100},
                {"slug":"unsold","name":"Unsold","count":1000}
            ]),
        );
        assert_eq!(result.cheap_fodder, Some(2.0));
        assert_eq!(result.fodder_items, Some(1012.0));
        assert_eq!(result.fodder_ducats, Some(45.0 * 1012.0));
    }
    #[test]
    fn the_browser_lists_stock_in_the_board_order() {
        let stock = json!([
            {"item":"Cosmetic","ducats":200},
            {"item":"Prisma Angstrum","slug":"angstrum","ducats":400},
            {"item":"Prisma Skana","slug":"skana","ducats":400},
            {"item":"Primed Reload Speed","slug":"reload","ducats":375},
            {"item":"Primed Fury","slug":"fury","ducats":350},
            {"item":"Primed Shred","ducats":350}
        ]);
        let items = json!({
            "shred":{"low_sell":70,"vol":20},
            "fury":{"low5_avg":150,"low_sell":142,"vol":41},
            "reload":{"low_sell":96,"vol":22},
            "skana":{"low_sell":72,"vol":3},
            "angstrum":{"low_sell":44,"vol":30}
        });
        let request: BaroRequest = serde_json::from_value(json!({
            "stock": stock, "market": {"items": items, "catalog": {"primed shred": "shred"}}, "owned": null
        }))
        .unwrap();
        let value = baro_value(&request).unwrap();
        let board: Vec<String> = value.rows.iter().map(|r| r.stock.item.clone()).collect();
        // A line priced through the catalog is judged like any priced line.
        let shred = value
            .rows
            .iter()
            .find(|r| r.stock.item == "Primed Shred")
            .unwrap();
        assert_ne!(shred.verdict, BaroVerdict::Unpriced);
        let ranked = stock_rank(&StockRankRequest {
            stock: request.stock.clone(),
            market: request.market.clone(),
        });
        let listed: Vec<String> = ranked
            .iter()
            .map(|r| request.stock[r.index].item.clone())
            .collect();
        assert_eq!(
            ranked
                .iter()
                .find(|r| request.stock[r.index].item == "Primed Shred")
                .map(|r| r.slug.as_str()),
            Some("shred")
        );
        assert_eq!(listed, board);
        let fury = &ranked[0];
        assert_eq!(fury.price, Some(142.0));
        assert!((fury.plat_per_ducat.unwrap() - 142.0 / 350.0).abs() < 1e-12);
        assert_eq!(ranked[1].price, Some(96.0));
        assert_eq!(ranked.last().map(|r| r.price), Some(None));
        // Ducats alone would have put the 400-ducat Prismas first.
        assert_eq!(listed[0], "Primed Fury");
    }
    #[test]
    fn tied_picks_use_names_and_thin_or_poor_values_are_not_recommended() {
        let result = value(
            json!([
                {"item":"Zeta","slug":"good","ducats":100},
                {"item":"Alpha","slug":"good","ducats":100},
                {"item":"Beta","slug":"good","ducats":100},
                {"item":"Thin","slug":"thin","ducats":100},
                {"item":"Poor","slug":"poor","ducats":100}
            ]),
            json!({"good":{"low_sell":30,"vol":5},"thin":{"low_sell":100,"vol":4},"poor":{"low_sell":15,"vol":10}}),
            Value::Null,
        );
        assert_eq!(
            result
                .best
                .iter()
                .map(|p| p.name.as_str())
                .collect::<Vec<_>>(),
            vec!["Alpha", "Beta"]
        );
        assert_eq!(result.more_tradeable, 3);
    }
    #[test]
    fn fodder_counts_copies_once_even_when_held_item_is_also_in_stock() {
        let result = value(
            json!([{"item":"Part","slug":"part","ducats":400}]),
            json!({
                "part":{"ducats":45,"low5_avg":5,"low_sell":3,"avg":3,"median_90d":3,"vol":30},
                "valuable":{"ducats":100,"low_sell":30},
                "unknown":{"ducats":15},
                "relic":{"ducats":100,"low_sell":1}
            }),
            json!([
                {"slug":"part","name":"Part","count":3},
                {"slug":"part","name":"Part","count":1},
                {"slug":"valuable","name":"Valuable","count":2},
                {"slug":"unknown","name":"Unknown","count":1},
                {"slug":"absent","name":"Absent","count":9},
                {"slug":"relic","name":"Relic","count":8,"subtype":"Radiant"}
            ]),
        );
        assert_eq!(result.fodder_ducats, Some(395.0));
        assert_eq!(result.fodder_items, Some(7.0));
        assert_eq!(result.cheap_fodder, Some(4.0));
    }
    #[test]
    fn invalid_prices_do_not_become_zero_and_unsafe_totals_are_refused() {
        assert_eq!(entry_value(&json!({"avg":"invalid","low_sell":null})), None);
        assert_eq!(entry_value(&json!({"avg":0,"low_sell":30})), Some(30.0));
        assert_eq!(entry_value(&json!({"low5_avg":50,"low_sell":0})), None);
        let request: BaroRequest = serde_json::from_value(json!({"stock":[],"market":{"items":{"part":{"ducats":100}}},"owned":[{"slug":"part","name":"Part","count":9_007_199_254_740_991_u64}]})).unwrap();
        assert!(baro_value(&request).is_err());
    }

    fn basket(scrap: impl Into<Value>) -> DucatBasket {
        let scrap: Value = scrap.into();
        let request: BasketRequest = serde_json::from_value(json!({
            "rows": [
                {"item": "A", "ducats": 350, "platPerDucat": 0.41, "baseline": 128, "verdict": "flip"},
                {"item": "B", "ducats": 500, "platPerDucat": 0.34, "baseline": 151, "verdict": "flip"},
                {"item": "C", "ducats": 375, "platPerDucat": 0.26, "baseline": 104, "verdict": "hold"},
                {"item": "D", "ducats": 400, "platPerDucat": 0.18, "baseline": 75, "verdict": "thin"},
                {"item": "E", "price": 9, "verdict": "hold"}
            ],
            "scrap_potential": scrap,
        }))
        .unwrap();
        ducat_basket(&request)
    }
    #[test]
    fn the_basket_counts_only_what_the_board_recommends_buying() {
        assert_eq!((basket(0.0).needed, basket(0.0).count), (1225.0, 3));
        assert_eq!(basket(900.0).covered_by_scrapping, 2);
        assert_eq!(basket(2000.0).covered_by_scrapping, 3);
        assert_eq!(basket(2000.0).resale, 383.0);
        // Not a number compares false, so nothing stops the coverage.
        assert_eq!(basket("NaN").covered_by_scrapping, 3);
    }
    #[test]
    fn the_phase_counts_down_to_arrival_then_departure() {
        let (start, end) = (1_787_317_200_000.0, 1_787_490_000_000.0);
        let phase = |a: f64, e: f64, now: f64| {
            baro_phase(&PhaseRequest {
                activation_ms: JsNumber(a),
                expiry_ms: JsNumber(e),
                now_ms: JsNumber(now),
            })
        };
        assert_eq!(
            phase(start, end, start - 3_600_000.0),
            BaroPhase {
                phase: VisitPhase::Incoming,
                window_ms: Some(3_600_000.0)
            }
        );
        assert_eq!(
            phase(start, end, start),
            BaroPhase {
                phase: VisitPhase::Here,
                window_ms: Some(end - start)
            }
        );
        assert_eq!(
            phase(start, end, end - 7_200_000.0),
            BaroPhase {
                phase: VisitPhase::Here,
                window_ms: Some(7_200_000.0)
            }
        );
        assert_eq!(
            phase(start, end, end),
            BaroPhase {
                phase: VisitPhase::Unknown,
                window_ms: None
            }
        );
        assert_eq!(
            phase(f64::NAN, f64::NAN, start),
            BaroPhase {
                phase: VisitPhase::Unknown,
                window_ms: None
            }
        );
        // An arrival without a known departure still counts down.
        assert_eq!(
            phase(start, f64::NAN, start - 1.0).phase,
            VisitPhase::Incoming
        );
        assert_eq!(phase(start, f64::NAN, start).phase, VisitPhase::Unknown);
    }
}
