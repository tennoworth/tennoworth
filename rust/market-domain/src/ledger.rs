//! Ledger arithmetic over EE.log-confirmed trades. The trades arrive as the
//! desktop's own trade store wrote them, so every number is a plain JSON
//! number. Weeks stay with the page: they are local calendar weeks, and only
//! the page knows the user's time zone.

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

pub fn totals(trades: &[LedgerTrade]) -> LedgerTotals {
    let mut t = LedgerTotals::default();
    for trade in trades {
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
        .map(|trade| trade_lines(&trade.items, &request.sets))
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
    for trade in request.trades.iter().filter(|t| t.kind == TradeKind::Sale) {
        let given: Vec<LedgerLine> = trade_lines(&trade.items, &request.sets)
            .into_iter()
            .filter(|line| line.direction() == ItemDirection::Given)
            .collect();
        let units = given
            .iter()
            .fold(0.0, |n, line| n + js::max(1.0, line.name_and_qty().1));
        for line in &given {
            let (name, qty) = line.name_and_qty();
            let share = if units > 0.0 {
                trade.plat * js::max(1.0, qty) / units
            } else {
                0.0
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
    use serde_json::json;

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
