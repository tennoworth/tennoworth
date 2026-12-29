//! Each own order's quantity against the scan: whether the player still holds
//! what it lists, and how sure that is. One verdict for every surface that
//! asks, so My orders, the trade check and the Keep status cannot disagree.
//!
//! A verdict can offer to delete or shrink a live listing, so it is given only
//! on evidence: a scan the app can vouch for ([`Evidence`]), an item the scan
//! reads, and an order whose copies the scan saw (not one created or raised
//! since). A verdict the app cannot fully vouch for is still given, as one the
//! player may want to check, but never [`OrderQuantity::certain`].

use super::{
    is_relic, is_set, priced_variant, recipe, HeldRow, HoldingsInput, ItemFacts, KeptListing,
    Listing,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

/// How far the local clock that stamps a scan may run ahead of the market's,
/// which stamps an order's creation: without it, an order listed just after
/// the scan on a fast PC clock reads as older than the scan.
pub const ORDER_CLOCK_SKEW_MS: i64 = 5 * 60_000;

/// How long a watched scan is trusted outright. Older, every verdict is one
/// the player may want to check: the trades are all recorded, but nothing
/// outside a trade (a purchase, a refinement) is.
pub const SCAN_TRUSTED_MS: i64 = 24 * 60 * 60 * 1000;

/// Copies of one item that changed hands since the scan.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct TradedCopies {
    /// Copies the log named without a rank: any rank of an item with ranks.
    #[serde(default)]
    pub copies: u32,
    /// Copies by the rank recorded with them, rank 0 included.
    #[serde(default)]
    pub ranks: BTreeMap<u32, u32>,
}

impl TradedCopies {
    fn total(&self) -> u32 {
        self.ranks
            .values()
            .fold(self.copies, |sum, n| sum.saturating_add(*n))
    }

    fn at(&self, rank: u32) -> u32 {
        self.ranks.get(&rank).copied().unwrap_or(0)
    }
}

/// What the trades since the scan moved, by item slug. A set given counts
/// under the set and, times the recipe, under each of its parts.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct TradeWindow {
    #[serde(default)]
    pub given: BTreeMap<String, TradedCopies>,
    /// Copies given in sales whose listing the next scan settles: the app
    /// adjusts that listing itself, so they are not held against it.
    #[serde(default)]
    pub settling: BTreeMap<String, TradedCopies>,
    #[serde(default)]
    pub received: BTreeSet<String>,
    /// A trade brought in an item no catalogue names: it may be any item.
    #[serde(default)]
    pub unnamed: bool,
}

impl TradeWindow {
    /// Whether copies of `slug` were given since the scan, settled or not:
    /// holdings then takes every copy of it as gone.
    pub fn traded(&self, slug: &str) -> bool {
        self.given.contains_key(slug) || self.settling.contains_key(slug)
    }

    pub(super) fn touches(&self, slug: &str) -> bool {
        self.traded(slug) || self.received.contains(slug)
    }
}

/// Why a scan says nothing about any listing.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum Gap {
    NoScan,
    /// A newer scan exists than the one judged.
    NotLatest,
    /// The latest scan attempt failed: the player may hold what it never saw.
    AttemptFailed,
    /// The game is logged in to another account than the signed-in one.
    OtherAccount,
    /// The game said the inventory changed outside a trade since the walk.
    InventoryChanged,
}

/// How far the app can vouch that the scan still says what the player owns.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, TS)]
#[serde(tag = "kind", content = "gap", rename_all = "snake_case")]
pub enum Evidence {
    /// No verdict at all.
    None(Gap),
    /// The app stopped recording trades since the scan (an app restart, a
    /// new game log): verdicts are ones the player may want to check.
    Unwatched,
    /// Every trade was recorded, but the scan is older than
    /// [`SCAN_TRUSTED_MS`]: verdicts are ones the player may want to check.
    WatchedOld,
    Watched,
}

impl Default for Evidence {
    fn default() -> Self {
        Self::None(Gap::NoScan)
    }
}

/// What the app knows about the scan it judges against.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct EvidenceFacts {
    /// A game scan is recorded.
    pub scan: bool,
    /// The scan judged against is the newest recorded.
    pub latest: bool,
    pub attempt_failed: bool,
    /// Whether the game is logged in to the signed-in market account; `None`
    /// when the log has named no account this run.
    #[serde(default)]
    pub same_account: Option<bool>,
    /// The game said the inventory changed outside a trade since the walk
    /// began.
    pub inventory_changed: bool,
    /// Every trade since the scan is recorded (the trade allowance still
    /// follows the log from it).
    pub monitoring: bool,
    /// When the scan was taken, epoch ms.
    #[serde(default)]
    pub taken_at: Option<i64>,
    /// Epoch ms.
    pub now: i64,
}

/// The evidence `facts` give. The first that applies wins: any gap, then
/// lost monitoring at any scan age, then a watched scan's age. An old scan is
/// never silent: it only makes every verdict one to check. A stamp after
/// `now` means a clock moved, so nothing says how old the scan is.
pub fn evidence(facts: &EvidenceFacts) -> Evidence {
    let gap = if !facts.scan {
        Some(Gap::NoScan)
    } else if !facts.latest {
        Some(Gap::NotLatest)
    } else if facts.attempt_failed {
        Some(Gap::AttemptFailed)
    } else if facts.same_account == Some(false) {
        Some(Gap::OtherAccount)
    } else if facts.inventory_changed {
        Some(Gap::InventoryChanged)
    } else {
        None
    };
    if let Some(gap) = gap {
        return Evidence::None(gap);
    }
    // A log that has named no account cannot vouch that the trades it
    // recorded were this inventory's.
    if !facts.monitoring || facts.same_account.is_none() {
        return Evidence::Unwatched;
    }
    let fresh = facts
        .taken_at
        .is_some_and(|at| at <= facts.now && facts.now - at <= SCAN_TRUSTED_MS);
    if fresh {
        Evidence::Watched
    } else {
        Evidence::WatchedOld
    }
}

/// What is wrong with an order's quantity.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum QuantityKind {
    /// The scan, less the copies given since, holds none.
    NotOwned,
    /// It lists more than the scan, less the copies given since, holds.
    Excess,
    /// It fits the tradeable copies, but not those the keep rules leave.
    Kept,
    /// It fits on its own, but the item's other listings (a set listing's
    /// parts among them) already take some: which to lower is the player's
    /// call.
    OverListed,
    /// A ranked listing above the copies at its rank not in use. The scan may
    /// have missed some, so it is only ever advice.
    RankShort,
}

/// One own order measured against the scan.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct OrderQuantity {
    pub kind: Option<QuantityKind>,
    pub listed: u32,
    /// The most the order can list, set with a kind: 0 for `not_owned`.
    pub fits: Option<u32>,
    /// Tradeable copies the scan found for it (whole sets for a set); `None`
    /// when the scan cannot say.
    pub scanned: Option<u32>,
    /// Copies given since the scan that count against it.
    pub given: u32,
    /// Of `given`, copies the log did not place at its rank or variant.
    pub unsure: u32,
    /// A kind the app can vouch for: the scan is watched and no trade since
    /// moved this item, so a fix may be offered in one click. A kind without
    /// it is one the player may want to check.
    pub certain: bool,
}

/// How many own listings were measured against the scan, of the listings it
/// could measure. A listing made or raised since the scan counts in `of`
/// only: the next scan measures it. One the scan never counts the way it is
/// named - a rank-0 listing of a ranked item, a variant it cannot tell apart -
/// is in neither, since no scan would check it.
#[derive(Debug, Clone, Copy, Default, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct ListingsChecked {
    pub count: u32,
    pub of: u32,
}

/// [`ListingsChecked`] for `orders`, the verdicts [`orders`] gave; none
/// when nothing was judged.
pub(super) fn checked(
    input: &HoldingsInput,
    orders: &BTreeMap<String, OrderQuantity>,
    latest: bool,
) -> ListingsChecked {
    let mut checked = ListingsChecked::default();
    if !judged(input, latest) {
        return checked;
    }
    for order in input.orders.iter().flatten() {
        let Some(verdict) = orders.get(&order.id) else {
            continue;
        };
        let measured = verdict.scanned.is_some();
        let measurable = measured
            || (touched(input, order)
                && input
                    .items
                    .get(&order.slug)
                    .is_some_and(|facts| facts.scanned)
                && measure(input, order).is_some_and(|m| m.scanned.is_some()));
        checked.count += u32::from(measured);
        checked.of += u32::from(measurable);
    }
    checked
}

/// Every own order's verdict, by order id. `kept` are holdings' kept
/// listings; `latest` whether the rows are the latest scan's.
pub(super) fn orders(
    input: &HoldingsInput,
    kept: &[KeptListing],
    latest: bool,
) -> BTreeMap<String, OrderQuantity> {
    let judged = judged(input, latest);
    input
        .orders
        .iter()
        .flatten()
        .filter(|order| !order.id.is_empty())
        .map(|order| (order.id.clone(), quantity(input, kept, order, judged)))
        .collect()
}

fn judged(input: &HoldingsInput, latest: bool) -> bool {
    latest && !matches!(input.evidence, Evidence::None(_))
}

/// Whether `order` may list copies the scan never saw: absent from the book
/// read before the walk or raised since, else created after the walk began
/// or at a time nothing says. A reprice at the same quantity changes neither.
fn touched(input: &HoldingsInput, order: &Listing) -> bool {
    match &input.book_at_scan {
        Some(book) => book
            .get(&order.id)
            .is_none_or(|before| order.quantity > *before),
        None => match (order.created_at, input.started_at) {
            (Some(created), Some(began)) => created.saturating_add(ORDER_CLOCK_SKEW_MS) > began,
            _ => true,
        },
    }
}

/// What the scan and the trades say about one order's item.
struct Measure {
    scanned: Option<u32>,
    given: u32,
    unsure: u32,
    /// The slugs whose trades bear on it: the item, and a set's parts.
    slugs: Vec<String>,
}

impl Measure {
    fn have(&self) -> Option<u32> {
        self.scanned.map(|n| n.saturating_sub(self.given))
    }
}

/// Tradeable copies on the rows `keep` picks, `None` when there is no such
/// row.
fn tradeable(rows: &[HeldRow], keep: impl Fn(&HeldRow) -> bool) -> Option<u32> {
    rows.iter().filter(|row| keep(row)).fold(None, |sum, row| {
        let held_back = if row.rank.is_some() {
            row.in_use
        } else {
            row.leveled
        };
        Some(
            sum.unwrap_or(0)
                .saturating_add(row.count.saturating_sub(held_back)),
        )
    })
}

/// Whether a scan without a row of the item says the player has none: it
/// reads the item's section, can put a count against it, saw nothing it
/// could not name, and no trade since moved an item nothing names.
fn absent_is_none(input: &HoldingsInput, facts: &ItemFacts, relic_refinement: bool) -> bool {
    facts.scanned
        && (relic_refinement || facts.named)
        && input.unresolved == Some(0)
        && !input.window.unnamed
}

/// `None` when the scan does not count the order's item the way the order
/// names it.
fn measure(input: &HoldingsInput, order: &Listing) -> Option<Measure> {
    let facts = input.items.get(&order.slug)?;
    let slug = order.slug.as_str();
    let given = input.window.given.get(slug).cloned().unwrap_or_default();
    let single = |scanned: Option<u32>, given: u32, unsure: u32| Measure {
        scanned,
        given,
        unsure,
        slugs: vec![order.slug.clone()],
    };
    if let Some(rank) = order.rank.filter(|rank| *rank > 0) {
        let scanned = tradeable(&input.rows, |row| {
            row.slug == slug && row.rank == Some(rank)
        })
        .or_else(|| absent_is_none(input, facts, false).then_some(0));
        return Some(single(
            scanned,
            given.at(rank).saturating_add(given.copies),
            given.copies,
        ));
    }
    // The scan misses rank-0 copies kept in Upgrades.
    if facts.ranked {
        return None;
    }
    let unranked = |row: &HeldRow| row.rank.is_none() && row.slug == slug;
    if is_set(slug) {
        let parts = recipe(input, slug).ok()?;
        let (mut scanned, mut have) = (Some(u32::MAX), Some(u32::MAX));
        for (part, count) in parts {
            let count = (*count).max(1);
            let part_facts = input.items.get(part)?;
            let copies = tradeable(&input.rows, |row| {
                row.rank.is_none() && row.subtype.is_none() && &row.slug == part
            })
            .or_else(|| absent_is_none(input, part_facts, false).then_some(0));
            let gone = input.window.given.get(part).map_or(0, TradedCopies::total);
            scanned = scanned.zip(copies).map(|(least, n)| least.min(n / count));
            have = have
                .zip(copies)
                .map(|(least, n)| least.min(n.saturating_sub(gone) / count));
        }
        let given = scanned
            .zip(have)
            .map_or(0, |(scanned, have)| scanned - have);
        return Some(Measure {
            scanned,
            given,
            unsure: 0,
            slugs: std::iter::once(slug)
                .chain(parts.keys().map(String::as_str))
                .map(str::to_owned)
                .collect(),
        });
    }
    let total = given.total();
    match order.subtype.as_deref() {
        // The log names a relic or a fish without its refinement or size, so
        // every copy given counts against each and none is placed for sure.
        Some(refinement) if is_relic(slug) => {
            let scanned = tradeable(&input.rows, |row| {
                unranked(row) && row.subtype.as_deref() == Some(refinement)
            })
            .or_else(|| absent_is_none(input, facts, true).then_some(0));
            Some(single(scanned, total, total))
        }
        // Of the other priced variants only fish sizes are judged: the
        // market's data names one of a part's two paths, so the scan may not
        // count the version this order is for.
        Some(size)
            if crate::inventory::fish_size_index(size).is_some()
                && priced_variant(&input.items, slug, size) =>
        {
            let scanned = tradeable(&input.rows, |row| {
                unranked(row) && row.subtype.as_deref() == Some(size)
            })
            .or_else(|| absent_is_none(input, facts, false).then_some(0));
            Some(single(scanned, total, total))
        }
        Some(_) => None,
        None if is_relic(slug) || !facts.subtypes.is_empty() => None,
        None => {
            let scanned = tradeable(&input.rows, |row| unranked(row) && row.subtype.is_none())
                .or_else(|| absent_is_none(input, facts, false).then_some(0));
            Some(single(scanned, total, 0))
        }
    }
}

fn quantity(
    input: &HoldingsInput,
    kept: &[KeptListing],
    order: &Listing,
    judged: bool,
) -> OrderQuantity {
    let mut verdict = OrderQuantity {
        kind: None,
        listed: order.quantity,
        fits: None,
        scanned: None,
        given: 0,
        unsure: 0,
        certain: false,
    };
    // Without evidence the scan's counts describe no listing, so none is
    // reported: a reader would take them as checked.
    let Some(measured) = input
        .items
        .get(&order.slug)
        .filter(|facts| facts.scanned && judged && !touched(input, order))
        .and_then(|_| measure(input, order))
    else {
        return verdict;
    };
    verdict.scanned = measured.scanned;
    verdict.given = measured.given;
    verdict.unsure = measured.unsure;
    let window = &input.window;
    let received = measured
        .slugs
        .iter()
        .any(|slug| window.received.contains(slug));
    let ranked = order.rank.is_some_and(|rank| rank > 0);
    match measured.have().filter(|_| !received) {
        Some(have) if ranked && order.quantity > have => {
            verdict.kind = Some(QuantityKind::RankShort);
            verdict.fits = Some(have);
        }
        Some(0) if !ranked => {
            verdict.kind = Some(QuantityKind::NotOwned);
            verdict.fits = Some(0);
        }
        Some(have) if !ranked && order.quantity > have => {
            verdict.kind = Some(QuantityKind::Excess);
            verdict.fits = Some(have);
        }
        _ => {}
    }
    if verdict.kind.is_none() {
        if let Some(listing) = kept.iter().find(|k| {
            k.slug == order.slug
                && if ranked {
                    k.rank == order.rank
                } else {
                    k.rank.is_none() && k.subtype == order.subtype
                }
        }) {
            verdict.kind = Some(if listing.overlisted {
                QuantityKind::OverListed
            } else {
                QuantityKind::Kept
            });
            verdict.fits = Some(listing.fits);
        }
    }
    // The scan may miss ranked copies, and a rank-up is no trade.
    verdict.certain = verdict.kind.is_some()
        && !ranked
        && input.evidence == Evidence::Watched
        && !window.unnamed
        && !measured.slugs.iter().any(|slug| window.touches(slug));
    verdict
}

#[cfg(test)]
mod tests {
    use super::super::{holdings, Keep, Recipe, Scan};
    use super::*;
    use crate::listing::{
        assess_listing, assess_listings, check_lines, CheckLine, HealthInput, HealthKind,
        HealthPrefs,
    };
    use serde_json::{json, Value};

    fn fixture(name: &str) -> Value {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/order-verdict")
            .join(name);
        serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
    }

    /// A case's input: the file's base with the case's keys over it.
    fn input_of(base: &Value, case: &Value) -> HoldingsInput {
        let mut input = base.clone();
        for (key, value) in case["input"].as_object().unwrap() {
            input[key] = value.clone();
        }
        serde_json::from_value(input).unwrap()
    }

    /// serde_json keeps `3` and `3.0` apart; the page does not.
    fn as_f64(value: Value) -> Value {
        match value {
            Value::Number(n) => json!(n.as_f64()),
            Value::Array(items) => items.into_iter().map(as_f64).collect(),
            Value::Object(fields) => fields.into_iter().map(|(k, v)| (k, as_f64(v))).collect(),
            other => other,
        }
    }

    fn muted(case: &Value) -> Vec<HealthKind> {
        crate::listing::muted_in_setting(Some(
            &json!({ "muted": case.get("muted").cloned().unwrap_or(json!([])) }).to_string(),
        ))
    }

    /// The listing as the page hands it to the health check, carrying its
    /// native verdict.
    fn health_input(listing: &Listing, verdict: &OrderQuantity) -> HealthInput {
        let request: crate::listing::HealthRequest = serde_json::from_value(json!({
            "orders": [{
                "id": listing.id, "slug": listing.slug, "name": listing.slug,
                "quantity": listing.quantity, "type": "sell", "rank": listing.rank,
                "subtype": listing.subtype, "verdict": verdict,
            }],
            "prefs": {},
        }))
        .unwrap();
        request.orders.into_iter().next().unwrap()
    }

    fn prefs(muted: &[HealthKind]) -> HealthPrefs {
        HealthPrefs {
            rule: crate::listing::PriceRule {
                basis: None,
                offset: 0.0,
            },
            tolerance: 0.0,
            muted: muted.to_vec(),
        }
    }

    fn issues(
        input: &HoldingsInput,
        verdicts: &BTreeMap<String, OrderQuantity>,
        muted: &[HealthKind],
    ) -> Vec<Value> {
        let prefs = prefs(muted);
        input
            .orders
            .iter()
            .flatten()
            .filter_map(|listing| Some(health_input(listing, verdicts.get(&listing.id)?)))
            .flat_map(|o| assess_listing(&o, &prefs))
            .map(|issue| {
                json!({ "id": issue.id, "kind": issue.kind, "current": issue.current,
                    "suggested": issue.suggested, "fixable": issue.fixable, "certain": issue.certain })
            })
            .collect()
    }

    #[test]
    fn order_verdicts_match_the_fixture() {
        let file = fixture("cases.json");
        let cases = file["cases"].as_array().unwrap();
        assert!(
            cases.len() >= 25,
            "the order-verdict fixture lost its cases"
        );
        for case in cases {
            let name = case["name"].as_str().unwrap();
            let input = input_of(&file["base"], case);
            let held = holdings(&input);
            let expect = &case["expect"];
            // Numbers as JSON reads them: the fixture's 2 against Rust's 2_u32.
            let actual: Value =
                serde_json::from_str(&serde_json::to_string(&held.orders).unwrap()).unwrap();
            assert_eq!(actual, expect["orders"], "{name}: verdicts");
            let muted = muted(case);
            assert_eq!(
                as_f64(Value::from(issues(&input, &held.orders, &muted))),
                as_f64(expect["issues"].clone()),
                "{name}: health issues"
            );
            if let Some(checked) = expect.get("owned_checked") {
                let orders: Vec<_> = input
                    .orders
                    .iter()
                    .flatten()
                    .filter_map(|listing| {
                        Some(health_input(listing, held.orders.get(&listing.id)?))
                    })
                    .collect();
                assert_eq!(
                    Value::from(assess_listings(&orders, &prefs(&muted)).owned_checked),
                    *checked,
                    "{name}: owned checked"
                );
            }
            if let Some(lines) = expect.get("lines") {
                let actual = check_lines(
                    input.orders.as_deref().unwrap_or_default(),
                    &held.orders,
                    &muted,
                );
                assert_eq!(
                    &serde_json::to_value(actual).unwrap(),
                    lines,
                    "{name}: trade check lines"
                );
            }
        }
    }

    #[test]
    fn evidence_matches_the_fixture() {
        for case in fixture("evidence.json")["cases"].as_array().unwrap() {
            let facts: EvidenceFacts = serde_json::from_value(case["facts"].clone()).unwrap();
            assert_eq!(
                serde_json::to_value(evidence(&facts)).unwrap(),
                case["expect"],
                "{}",
                case["name"]
            );
        }
    }

    /// Past three listings named, the rest share one line, sure or not; a
    /// ranked listing short of its rank is never a line.
    #[test]
    fn the_trade_check_names_three_listings_and_points_to_my_orders_for_the_rest() {
        let listing = |id: &str| Listing {
            id: id.into(),
            slug: id.into(),
            subtype: None,
            rank: None,
            quantity: 2,
            created_at: None,
        };
        let verdict = |kind, certain| OrderQuantity {
            kind: Some(kind),
            listed: 2,
            fits: Some(1),
            scanned: Some(1),
            given: 0,
            unsure: 0,
            certain,
        };
        let listings: Vec<Listing> = ["a", "b", "c", "d", "e", "f"].map(listing).into();
        let mut verdicts = BTreeMap::from([
            ("a".to_owned(), verdict(QuantityKind::Excess, true)),
            ("b".to_owned(), verdict(QuantityKind::Kept, true)),
            ("c".to_owned(), verdict(QuantityKind::RankShort, false)),
            ("d".to_owned(), verdict(QuantityKind::NotOwned, true)),
            ("e".to_owned(), verdict(QuantityKind::Excess, false)),
        ]);
        let item = |id: &str, kind| CheckLine::Item {
            id: id.into(),
            kind,
        };
        assert_eq!(
            check_lines(&listings, &verdicts, &[]),
            [
                item("a", QuantityKind::Excess),
                item("b", QuantityKind::Kept),
                item("d", QuantityKind::NotOwned),
                CheckLine::MayBeOff { count: 2 },
            ]
        );
        verdicts.insert("f".into(), verdict(QuantityKind::OverListed, true));
        assert_eq!(
            check_lines(&listings, &verdicts, &[]),
            [
                item("a", QuantityKind::Excess),
                item("b", QuantityKind::Kept),
                item("d", QuantityKind::NotOwned),
                CheckLine::More { count: 3 },
            ]
        );
        assert_eq!(
            check_lines(&listings, &verdicts, &[HealthKind::KeptQty]),
            [
                item("a", QuantityKind::Excess),
                item("d", QuantityKind::NotOwned),
                item("f", QuantityKind::OverListed),
                CheckLine::MayBeOff { count: 2 },
            ]
        );
    }

    /// One unranked item, every way its scan, keep rule, trades and order
    /// book can combine.
    fn grid() -> Vec<HoldingsInput> {
        let mut out = Vec::new();
        for count in 0..=3_u32 {
            for leveled in 0..=count.min(1) {
                for listed in 1..=4_u32 {
                    for reserve in 0..=2_u32 {
                        for given in 0..=2_u32 {
                            for settling in 0..=1_u32 {
                                for received in [false, true] {
                                    for raised in [false, true] {
                                        out.push(one_item(
                                            count, leveled, listed, reserve, given, settling,
                                            received, raised,
                                        ));
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        out
    }

    #[allow(clippy::too_many_arguments)]
    fn one_item(
        count: u32,
        leveled: u32,
        listed: u32,
        reserve: u32,
        given: u32,
        settling: u32,
        received: bool,
        raised: bool,
    ) -> HoldingsInput {
        let moved = |copies| {
            (copies > 0)
                .then(|| {
                    (
                        "barrel".to_owned(),
                        TradedCopies {
                            copies,
                            ranks: BTreeMap::new(),
                        },
                    )
                })
                .into_iter()
                .collect()
        };
        HoldingsInput {
            rows: (count > 0)
                .then(|| HeldRow {
                    key: "barrel|".into(),
                    slug: "barrel".into(),
                    subtype: None,
                    rank: None,
                    count,
                    leveled,
                    in_use: 0,
                })
                .into_iter()
                .collect(),
            items: BTreeMap::from([(
                "barrel".to_owned(),
                ItemFacts {
                    scanned: true,
                    named: true,
                    ..ItemFacts::default()
                },
            )]),
            recipes: BTreeMap::<String, Recipe>::new(),
            keep: Keep {
                reserve_copies: 0,
                ranked: false,
                reserves: BTreeMap::from([("barrel".to_owned(), reserve)]),
                goal: None,
            },
            window: TradeWindow {
                given: moved(given),
                settling: moved(settling),
                received: received.then(|| "barrel".to_owned()).into_iter().collect(),
                unnamed: false,
            },
            orders: Some(vec![Listing {
                id: "o1".into(),
                slug: "barrel".into(),
                subtype: None,
                rank: None,
                quantity: listed,
                created_at: None,
            }]),
            orders_error: None,
            scan: Scan::Latest,
            book_at_scan: Some(BTreeMap::from([(
                "o1".to_owned(),
                if raised { listed - 1 } else { listed },
            )])),
            started_at: None,
            evidence: Evidence::Watched,
            unresolved: Some(0),
        }
    }

    fn verdict(input: &HoldingsInput) -> OrderQuantity {
        holdings(input).orders["o1"].clone()
    }

    #[test]
    fn a_verdict_never_flags_a_listing_that_fits_and_is_sure_only_when_watched_and_untouched() {
        for input in grid() {
            let watched = verdict(&input);
            let window = &input.window;
            let raised = input.book_at_scan.as_ref().unwrap()["o1"] < watched.listed;
            let row = input.rows.first();
            let tradeable = row.map_or(0, |row| row.count - row.leveled);
            let given = window.given.get("barrel").map_or(0, |g| g.copies);
            let case = format!("{:?} {:?} -> {watched:?}", input.rows, input.window);
            if raised {
                assert_eq!(watched.kind, None, "touched: {case}");
            }
            if matches!(
                watched.kind,
                Some(QuantityKind::NotOwned | QuantityKind::Excess)
            ) {
                assert!(
                    watched.listed > tradeable.saturating_sub(given),
                    "fits: {case}"
                );
                assert!(!window.received.contains("barrel"), "received: {case}");
                assert_eq!(
                    watched.fits,
                    Some(tradeable.saturating_sub(given)),
                    "{case}"
                );
            }
            if matches!(
                watched.kind,
                Some(QuantityKind::Kept | QuantityKind::OverListed)
            ) {
                assert!(watched.fits < Some(watched.listed), "kept fits: {case}");
            }
            if watched.certain {
                assert!(!window.touches("barrel"), "certain while traded: {case}");
            }
            for evidence in [Evidence::Unwatched, Evidence::WatchedOld] {
                let unsure = verdict(&HoldingsInput {
                    evidence,
                    ..input.clone()
                });
                assert_eq!(
                    unsure.kind, watched.kind,
                    "{evidence:?} keeps the kind: {case}"
                );
                assert!(!unsure.certain, "{evidence:?} is never sure: {case}");
            }
            for gap in [Gap::NoScan, Gap::OtherAccount] {
                let silent = verdict(&HoldingsInput {
                    evidence: Evidence::None(gap),
                    ..input.clone()
                });
                assert_eq!(
                    (silent.kind, silent.certain),
                    (None, false),
                    "{gap:?}: {case}"
                );
            }
            let prefs = HealthPrefs {
                rule: crate::listing::PriceRule {
                    basis: None,
                    offset: 0.0,
                },
                tolerance: 0.0,
                muted: Vec::new(),
            };
            let listing = &input.orders.as_ref().unwrap()[0];
            for issue in assess_listing(&health_input(listing, &watched), &prefs) {
                assert!(
                    issue.fixable == Some(false) || watched.certain,
                    "fixable unsure: {case}"
                );
                // Only a listing of nothing owned is fixed by deleting it.
                assert!(
                    issue.fixable == Some(false)
                        || issue.suggested > 0.0
                        || watched.kind == Some(QuantityKind::NotOwned),
                    "fixable to nothing: {case}"
                );
            }
        }
    }

    /// Every kept-copy verdict holdings gave as a kept listing, it gives on
    /// the order, and no other.
    #[test]
    fn kept_verdicts_are_the_kept_listings() {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/holdings");
        let mut checked = 0;
        for path in std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
        {
            let case: Value =
                serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
            let mut input: HoldingsInput = serde_json::from_value(case["input"].clone()).unwrap();
            let Some(orders) = input.orders.as_mut() else {
                continue;
            };
            for (at, order) in orders.iter_mut().enumerate() {
                order.id = format!("o{at}");
            }
            input.book_at_scan = Some(orders.iter().map(|o| (o.id.clone(), o.quantity)).collect());
            input.evidence = Evidence::Watched;
            input.unresolved = Some(0);
            for facts in input.items.values_mut() {
                facts.scanned = true;
            }
            let held = holdings(&input);
            let from_orders: BTreeSet<(String, Option<String>, u32, bool)> = input
                .orders
                .iter()
                .flatten()
                .filter_map(|order| {
                    // No order is judged while one cannot be placed.
                    let verdict = held.orders.get(&order.id)?;
                    let overlisted = match verdict.kind? {
                        QuantityKind::Kept => false,
                        QuantityKind::OverListed => true,
                        _ => return None,
                    };
                    Some((
                        order.slug.clone(),
                        order.subtype.clone(),
                        verdict.fits?,
                        overlisted,
                    ))
                })
                .collect();
            let kept: BTreeSet<(String, Option<String>, u32, bool)> = held
                .kept_listings
                .iter()
                .map(|k| (k.slug.clone(), k.subtype.clone(), k.fits, k.overlisted))
                .collect();
            assert_eq!(from_orders, kept, "{}", path.display());
            checked += usize::from(!kept.is_empty());
        }
        assert!(checked >= 3, "no holdings case lists kept copies");
    }
}
