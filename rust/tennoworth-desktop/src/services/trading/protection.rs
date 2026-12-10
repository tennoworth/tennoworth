use std::collections::BTreeMap;

use market_domain::limits::MAX_PROTECTED;
use serde::{Deserialize, Serialize};

use crate::persistence::Db;
use crate::services::market::sellables::MarketData;

const KEY: &str = "protected-selling-plan-v1";
/// The global "keep N copies" row. Only [`reserve_copies`] reads it and only
/// [`set_reserve_copies`] writes it; the generic settings commands refuse it.
pub(crate) const RESERVE_COPIES: &str = "reserve-copies";

/// The global keep-copies reserve: 0 when unset. This setting is what stops a
/// listing from taking the copies the player keeps, so a value that is not a
/// whole number is an error in every reader, never a silent 0. A whole number
/// above [`MAX_PROTECTED`] reads as the cap: older builds stored any size, and
/// a player who typed a huge count meant "keep them all".
pub(crate) fn reserve_copies(db: &Db) -> Result<u32, String> {
    let Some(raw) = db.get_setting(RESERVE_COPIES).map_err(|e| e.to_string())? else {
        return Ok(0);
    };
    let digits = raw.trim();
    // Those builds wrote a count of 21 or more digits in exponent form.
    if digits.contains('e')
        && digits
            .parse::<f64>()
            .is_ok_and(|n| n.is_finite() && n >= 1e21)
    {
        return Ok(MAX_PROTECTED);
    }
    if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return Err("The keep-copy setting is invalid. Set how many copies to keep again.".into());
    }
    Ok(digits
        .parse::<u32>()
        .map_or(MAX_PROTECTED, |n| n.min(MAX_PROTECTED)))
}

pub(crate) fn set_reserve_copies(db: &Db, count: u32) -> Result<(), String> {
    if count > MAX_PROTECTED {
        return Err(format!("Keep from 0 to {MAX_PROTECTED} copies."));
    }
    db.set_setting(RESERVE_COPIES, &count.to_string())
        .map_err(|e| e.to_string())
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProtectionPlan {
    pub reserves: BTreeMap<String, u32>,
    pub goal: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
pub struct Allocation {
    pub owned: u32,
    pub protected: u32,
    /// Local protection only; never authorizes posting without current orders.
    pub estimated: Option<u32>,
    pub listed: Option<u32>,
    pub available: Option<u32>,
    /// Copies on the item's own open sell orders, read with `listed` from the
    /// same orders: set listings stay sets rather than counting toward their
    /// parts. A listing send replaces that order's quantity, so the review
    /// starts at these plus `available`.
    #[serde(default)]
    pub own_listed: Option<u32>,
    /// Copies on the item's own open orders for each size priced apart (a
    /// fish's), which `own_listed` leaves out: a send for a size replaces
    /// that size's order. Empty when no such order is open or the orders are
    /// unknown.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub own_listed_variants: BTreeMap<String, u32>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GuidanceInventory {
    pub snapshot_id: Option<i64>,
    pub items: BTreeMap<String, GuidanceOwned>,
    /// Ranked copies by slug and rank. Kept apart from `items`, which count
    /// unranked copies only.
    #[serde(default)]
    pub ranked: BTreeMap<String, BTreeMap<u32, GuidanceRanked>>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GuidanceRanked {
    pub count: u32,
    pub in_use: u32,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GuidanceOwned {
    pub count: u32,
    pub leveled: u32,
}

#[derive(Serialize)]
pub struct ProtectionState {
    pub plan: ProtectionPlan,
    pub snapshot_id: Option<i64>,
    pub items: BTreeMap<String, Allocation>,
    /// Ranked copies by slug and rank. Their protected copies are the ones in
    /// use: the keep-copy setting and reserves protect unranked copies.
    /// Empty when the latest scan predates ranked rows.
    pub ranked: BTreeMap<String, BTreeMap<u32, Allocation>>,
    pub issues: Vec<String>,
    /// The goal's recipe no longer resolves against the market data. Guidance
    /// still estimates, keeping the parts the recipe still names, but nothing
    /// is available to list until the player reviews the goal.
    pub goal_unresolved: bool,
    /// Whether any allocation, unranked or ranked, keeps and lists more copies
    /// than the scan holds. The keep status reads this instead of repeating
    /// the test, so a new kind of allocation is covered where it is made.
    pub conflicts: bool,
}

fn over_owned(row: &Allocation) -> bool {
    row.protected.saturating_add(row.listed.unwrap_or(0)) > row.owned
}

fn any_over_owned(
    items: &BTreeMap<String, Allocation>,
    ranked: &BTreeMap<String, BTreeMap<u32, Allocation>>,
) -> bool {
    items.values().any(over_owned) || ranked.values().flat_map(BTreeMap::values).any(over_owned)
}

/// Copies already listed: unranked by slug, with set listings expanded into
/// their parts, and ranked by slug and rank. `own` holds each unranked item's
/// own orders without a subtype and `own_variants` its orders for a size
/// priced apart, by size - the ones a listing send replaces; a set's stay
/// under the set, which no item row reads.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Listed {
    pub items: BTreeMap<String, u32>,
    pub own: BTreeMap<String, u32>,
    pub own_variants: BTreeMap<String, BTreeMap<String, u32>>,
    pub ranked: BTreeMap<String, BTreeMap<u32, u32>>,
}

impl Listed {
    fn ranked(&self, slug: &str, rank: u32) -> u32 {
        self.ranked
            .get(slug)
            .and_then(|ranks| ranks.get(&rank))
            .copied()
            .unwrap_or(0)
    }
}

impl ProtectionPlan {
    pub fn active(&self, db: &Db) -> Result<bool, String> {
        Ok(self != &Self::default() || reserve_copies(db)? > 0)
    }
    pub fn load(db: &Db) -> Result<Self, String> {
        match db.get_setting(KEY).map_err(|e| e.to_string())? {
            Some(raw) => serde_json::from_str(&raw).map_err(|_| {
                "Protected plan could not be read. Review protection before selling.".into()
            }),
            None => Ok(Self::default()),
        }
    }

    pub fn save(&self, db: &Db, market: &MarketData) -> Result<(), String> {
        // A stored reserve for an item that has since left the market protects
        // nothing. Dropping it when it comes back unchanged keeps such an entry
        // (including one folded from the old per-item keeps) from blocking every
        // later save, while a newly chosen unknown item is still refused.
        let stored = Self::load(db).unwrap_or_default();
        let mut plan = self.clone();
        plan.reserves.retain(|slug, count| {
            market.has_item(slug) || stored.reserves.get(slug) != Some(count)
        });
        plan.validate_and_store(db, market)
    }

    fn validate_and_store(&self, db: &Db, market: &MarketData) -> Result<(), String> {
        if self.reserves.len() > 1000
            || self.reserves.iter().any(|(slug, count)| {
                !valid_slug(slug) || *count > MAX_PROTECTED || !market.has_item(slug)
            })
        {
            return Err(
                "Choose valid market items and protection quantities from 0 to 1000000.".into(),
            );
        }
        self.requirements(market)?;
        let raw = serde_json::to_string(self).map_err(|e| e.to_string())?;
        db.set_setting(KEY, &raw).map_err(|e| e.to_string())
    }

    /// The copies to keep, and whether the goal's recipe resolved. Without it
    /// the goal keeps the parts its recipe still names, for guidance only.
    fn guidance_requirements(
        &self,
        market: &MarketData,
        issues: &mut Vec<String>,
    ) -> (BTreeMap<String, u32>, bool) {
        match self.requirements(market) {
            Ok(required) => (required, false),
            Err(error) => {
                issues.push(error);
                let mut required = self.reserves.clone();
                for (slug, quantity) in self
                    .goal
                    .as_deref()
                    .map(|goal| market.known_recipe_parts(goal))
                    .unwrap_or_default()
                {
                    let count = required.entry(slug).or_default();
                    *count = count.saturating_add(quantity);
                }
                (required, true)
            }
        }
    }

    pub fn requirements(&self, market: &MarketData) -> Result<BTreeMap<String, u32>, String> {
        let mut requirements = self.reserves.clone();
        if let Some(goal) = &self.goal {
            for (slug, quantity) in market.set_recipe(goal)? {
                let count = requirements.entry(slug).or_default();
                *count = count
                    .checked_add(quantity)
                    .ok_or("Protected quantity exceeds supported limits.")?;
            }
        }
        Ok(requirements)
    }
}

fn valid_slug(slug: &str) -> bool {
    // Catalog-derived identifiers include punctuation and Unicode. They are map
    // keys; saved reserves additionally require market membership.
    !slug.is_empty() && slug.len() <= 512 && !slug.chars().any(char::is_control)
}

pub fn allocate(
    owned: u32,
    unavailable: u32,
    global_keep: u32,
    reserved: u32,
    listed: Option<u32>,
) -> Allocation {
    let protected = global_keep.max(unavailable.saturating_add(reserved));
    Allocation {
        owned,
        protected,
        estimated: Some(owned.saturating_sub(protected)),
        listed,
        available: listed.map(|listed| owned.saturating_sub(protected).saturating_sub(listed)),
        own_listed: None,
        own_listed_variants: BTreeMap::new(),
    }
}

/// Expand existing set listings into the same component pool as part listings.
pub fn listed_components(body: &serde_json::Value, market: &MarketData) -> Result<Listed, String> {
    struct Unconstrained;
    impl market_domain::orders::ItemConstraints for Unconstrained {
        fn accepts(&self, _: &str, _: Option<u64>, _: Option<&str>) -> bool {
            true
        }
    }
    let decoded = wfm_trading::orders::decode::decode_orders(body, &Unconstrained)
        .map_err(|error| error.to_string())?;
    // The decoder proves each row's shape; the slug the catalogue attached is
    // read from the same rows by order id.
    let slugs: BTreeMap<&str, &str> = body
        .get("data")
        .and_then(|data| {
            data.as_array()
                .or_else(|| data.get("sell").and_then(|rows| rows.as_array()))
        })
        .ok_or("Current sell orders are unavailable.")?
        .iter()
        .filter_map(|row| {
            let id = row.get("id")?.as_str()?;
            let slug = row.get("item")?.get("slug")?.as_str()?;
            (!slug.is_empty()).then_some((id, slug))
        })
        .collect();
    let mut listed = Listed::default();
    for row in decoded.orders {
        let market_domain::orders::OrderRow::Supported(order) = row else {
            return Err("An existing order could not be decoded.".into());
        };
        if order.side != market_domain::orders::OrderSide::Sell {
            continue;
        }
        let slug = *slugs
            .get(order.id.as_str())
            .ok_or("An existing order has no resolved item identity.")?;
        let quantity = u32::try_from(order.quantity)
            .map_err(|_| "An existing order has an invalid quantity.")?;
        if let Some(rank) = order.rank.filter(|rank| *rank > 0) {
            let rank = u32::try_from(rank).map_err(|_| "An existing order has an invalid rank.")?;
            let value = listed
                .ranked
                .entry(slug.to_owned())
                .or_default()
                .entry(rank)
                .or_default();
            *value = value
                .checked_add(quantity)
                .ok_or("Listed quantity exceeds supported limits.")?;
            continue;
        }
        // A send replaces the order with its own subtype: none for most
        // items, the size for a fish size priced apart. A crafted or
        // blueprint order is never sent, so it stays apart.
        let own = match order.subtype.as_deref() {
            None => Some(listed.own.entry(slug.to_owned()).or_default()),
            Some(subtype) if market.prices_variant(slug, subtype) => Some(
                listed
                    .own_variants
                    .entry(slug.to_owned())
                    .or_default()
                    .entry(subtype.to_owned())
                    .or_default(),
            ),
            Some(_) => None,
        };
        if let Some(own) = own {
            *own = own
                .checked_add(quantity)
                .ok_or("Listed quantity exceeds supported limits.")?;
        }
        let parts = if slug.ends_with("_set") {
            market.set_recipe(slug)?
        } else {
            BTreeMap::from([(slug.to_owned(), 1)])
        };
        for (part, count) in parts {
            let quantity = quantity
                .checked_mul(count)
                .ok_or("Listed quantity exceeds supported limits.")?;
            let value = listed.items.entry(part).or_default();
            *value = value
                .checked_add(quantity)
                .ok_or("Listed quantity exceeds supported limits.")?;
        }
    }
    Ok(listed)
}

pub fn state(
    db: &Db,
    market: &MarketData,
    orders: Result<serde_json::Value, String>,
) -> Result<ProtectionState, String> {
    let plan = ProtectionPlan::load(db)?;
    let snapshot_id = db
        .list_snapshots(1)
        .map_err(|e| e.to_string())?
        .first()
        .map(|s| s.id);
    let mut issues = Vec::new();
    let (required, goal_unresolved) = plan.guidance_requirements(market, &mut issues);
    let listed = match orders.and_then(|body| listed_components(&body, market)) {
        Ok(listed) => Some(listed),
        Err(error) => {
            issues.push(error);
            None
        }
    };
    if snapshot_id.is_none() {
        issues.push("Scan inventory before allocating copies.".into());
    }
    let global = reserve_copies(db)?;
    let mut items = BTreeMap::new();
    for (slug, (owned, unavailable)) in market.owned_quantities(db)? {
        let required_count = required.get(&slug).copied().unwrap_or(0);
        let mut row = allocate(
            owned,
            unavailable,
            global,
            required_count,
            listed
                .as_ref()
                .map(|l| l.items.get(&slug).copied().unwrap_or(0)),
        );
        row.own_listed = listed
            .as_ref()
            .map(|l| l.own.get(&slug).copied().unwrap_or(0));
        row.own_listed_variants = listed
            .as_ref()
            .and_then(|l| l.own_variants.get(&slug).cloned())
            .unwrap_or_default();
        if goal_unresolved || snapshot_id.is_none() {
            row.available = None;
        }
        if snapshot_id.is_none() {
            row.estimated = None;
        }
        if over_owned(&row) {
            issues.push(format!("{slug}: protected and listed copies exceed the current inventory; review existing orders."));
        }
        items.insert(slug, row);
    }
    for (slug, &count) in &required {
        if count > 0 && !items.contains_key(slug) {
            issues.push(format!(
                "{slug}: {count} protected copies are not present in the confirmed inventory."
            ));
            items.insert(
                slug.clone(),
                Allocation {
                    owned: 0,
                    protected: count,
                    estimated: snapshot_id.map(|_| 0),
                    listed: listed
                        .as_ref()
                        .map(|l| l.items.get(slug).copied().unwrap_or(0)),
                    available: snapshot_id
                        .filter(|_| !goal_unresolved)
                        .and(listed.as_ref().map(|_| 0)),
                    own_listed: listed
                        .as_ref()
                        .map(|l| l.own.get(slug).copied().unwrap_or(0)),
                    own_listed_variants: listed
                        .as_ref()
                        .and_then(|l| l.own_variants.get(slug).cloned())
                        .unwrap_or_default(),
                },
            );
        }
    }
    let mut ranked = BTreeMap::<String, BTreeMap<u32, Allocation>>::new();
    for (slug, ranks) in market.owned_ranked_quantities(db)?.unwrap_or_default() {
        for (rank, (owned, in_use)) in ranks {
            let mut row = allocate(
                owned,
                in_use,
                0,
                0,
                listed.as_ref().map(|l| l.ranked(&slug, rank)),
            );
            // A ranked order is never a set's, so every listed copy is its own.
            row.own_listed = row.listed;
            if goal_unresolved || snapshot_id.is_none() {
                row.available = None;
            }
            if snapshot_id.is_none() {
                row.estimated = None;
            }
            if over_owned(&row) {
                issues.push(format!("{slug} rank {rank}: copies in use and listed exceed the current inventory; review existing orders."));
            }
            ranked.entry(slug.clone()).or_default().insert(rank, row);
        }
    }
    Ok(ProtectionState {
        conflicts: any_over_owned(&items, &ranked),
        plan,
        snapshot_id,
        items,
        ranked,
        issues,
        goal_unresolved,
    })
}

/// Advisory input cannot create a trusted snapshot or authorize a mutation.
pub fn guidance_state(
    db: &Db,
    market: &MarketData,
    orders: Result<serde_json::Value, String>,
    inventory: GuidanceInventory,
) -> Result<ProtectionState, String> {
    if inventory.items.len() > 100_000
        || inventory
            .items
            .iter()
            .any(|(slug, row)| !valid_slug(slug) || row.leveled > row.count)
        || inventory.ranked.iter().any(|(slug, ranks)| {
            !valid_slug(slug)
                || ranks
                    .iter()
                    .any(|(rank, row)| *rank == 0 || row.in_use > row.count)
        })
    {
        return Err(
            "Inventory quantities are invalid. Scan again or restore a valid backup.".into(),
        );
    }
    let plan = ProtectionPlan::load(db)?;
    if validate_snapshot(db, inventory.snapshot_id).is_ok() {
        let native = state(db, market, orders)?;
        let native_owned = market.owned_quantities(db)?;
        let verified = inventory.snapshot_id == native.snapshot_id
            && validate_snapshot(db, inventory.snapshot_id).is_ok()
            && inventory
                .items
                .keys()
                .filter(|slug| market.has_item(slug))
                .count()
                == native_owned.len()
            && inventory
                .items
                .iter()
                .filter(|(slug, _)| market.has_item(slug))
                .all(|(slug, row)| {
                    native_owned
                        .get(slug)
                        .is_some_and(|(count, _)| *count == row.count)
                })
            && ranked_counts_match(&inventory.ranked, &native.ranked, market);
        if verified {
            return Ok(native);
        }
    }
    let mut issues = Vec::new();
    let (requirements, goal_unresolved) = plan.guidance_requirements(market, &mut issues);
    let global = reserve_copies(db)?;
    let ranked = inventory
        .ranked
        .into_iter()
        .map(|(slug, ranks)| {
            let known = market.has_item(&slug);
            let ranks = ranks
                .into_iter()
                .map(|(rank, owned)| {
                    let mut row = allocate(owned.count, owned.in_use, 0, 0, None);
                    if !known {
                        row.estimated = None;
                    }
                    (rank, row)
                })
                .collect();
            (slug, ranks)
        })
        .collect();
    let items = inventory
        .items
        .into_iter()
        .map(|(slug, owned)| {
            let mut row = allocate(
                owned.count,
                owned.leveled,
                global,
                requirements.get(&slug).copied().unwrap_or(0),
                None,
            );
            if !market.has_item(&slug) {
                row.estimated = None;
            }
            (slug, row)
        })
        .collect();
    Ok(ProtectionState {
        conflicts: any_over_owned(&items, &ranked),
        plan,
        snapshot_id: None,
        items,
        ranked,
        issues,
        goal_unresolved,
    })
}

/// Whether the displayed ranked copies are the latest scan's, for market items.
fn ranked_counts_match(
    shown: &BTreeMap<String, BTreeMap<u32, GuidanceRanked>>,
    native: &BTreeMap<String, BTreeMap<u32, Allocation>>,
    market: &MarketData,
) -> bool {
    let shown: BTreeMap<(&str, u32), u32> = shown
        .iter()
        .filter(|(slug, _)| market.has_item(slug))
        .flat_map(|(slug, ranks)| {
            ranks
                .iter()
                .map(move |(rank, row)| ((slug.as_str(), *rank), row.count))
        })
        .collect();
    let native: BTreeMap<(&str, u32), u32> = native
        .iter()
        .flat_map(|(slug, ranks)| {
            ranks
                .iter()
                .map(move |(rank, row)| ((slug.as_str(), *rank), row.owned))
        })
        .collect();
    shown == native
}

pub fn validate_snapshot(db: &Db, snapshot_id: Option<i64>) -> Result<(), String> {
    let latest = db
        .list_snapshots(1)
        .map_err(|e| e.to_string())?
        .into_iter()
        .next();
    if !latest
        .is_some_and(|snapshot| snapshot.source == "memory" && Some(snapshot.id) == snapshot_id)
    {
        return Err(
            "Inventory changed or is not a verified game scan. Scan again and prepare a new batch."
                .into(),
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn listed_components_refuses_an_odd_row_instead_of_partial_protection() {
        let market: MarketData =
            serde_json::from_value(serde_json::json!({"items":{"part":{}}})).unwrap();
        let row = serde_json::json!({"id":"a","itemId":"item","type":"sell","platinum":10,"quantity":2,"item":{"slug":"part"}});
        assert_eq!(
            listed_components(&serde_json::json!({"data":[row.clone()]}), &market)
                .unwrap()
                .items["part"],
            2
        );
        for odd in [
            serde_json::json!({"id":"odd","itemId":"item","type":"sell","platinum":10}),
            serde_json::json!({"id":"odd","itemId":"item","type":"auction","platinum":10,"quantity":1}),
        ] {
            assert!(
                listed_components(&serde_json::json!({"data":[row.clone(),odd]}), &market).is_err()
            );
        }
        assert!(listed_components(&serde_json::json!({"data":{"sell":[]}}), &market).is_err());
    }

    #[test]
    fn own_listed_counts_only_the_order_a_send_replaces() {
        let market = serde_json::from_value(serde_json::json!({"items":{"receiver":{}}})).unwrap();
        let order = |id: &str, quantity: u32, subtype: Option<&str>| {
            let mut row = serde_json::json!({"id":id,"itemId":"receiver","platinum":10,"item":{"slug":"receiver"},"quantity":quantity});
            if let Some(subtype) = subtype {
                row["subtype"] = serde_json::json!(subtype);
            }
            row
        };
        // A crafted order is another listing: the send names no subtype.
        let listed = listed_components(
            &serde_json::json!({"data":{"sell":[order("plain", 2, None), order("crafted", 3, Some("crafted"))],"buy":[]}}),
            &market,
        )
        .unwrap();
        assert_eq!(listed.own["receiver"], 2);
        assert_eq!(listed.items["receiver"], 5);
    }
    #[test]
    fn set_listings_consume_the_same_component_quantities_as_the_selector() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/trade-session/sets.json"
        ))
        .unwrap();
        let parts: BTreeMap<String, u32> =
            serde_json::from_value(fixture["parts"].clone()).unwrap();
        let owned: BTreeMap<String, u32> =
            serde_json::from_value(fixture["owned"].clone()).unwrap();
        let market = serde_json::from_value(serde_json::json!({"items":{"barrel":{},"receiver":{},"blueprint":{}},
            "set_to_parts":{"example_set":{"parts":parts.iter().map(|(slug,count)| serde_json::json!({"slug":slug,"quantity":count})).collect::<Vec<_>>()}}
        })).unwrap();
        let listed = listed_components(&serde_json::json!({"data":{"sell":[{"id":"set", "itemId":"set", "platinum":10, "item":{"slug":"example_set"},"quantity":fixture["expected_sets"]}],"buy":[]}}), &market).unwrap();
        let left: BTreeMap<String, u32> = owned
            .into_iter()
            .map(|(slug, count)| {
                let remain = count - listed.items[&slug];
                (slug, remain)
            })
            .collect();
        assert_eq!(
            serde_json::to_value(left).unwrap(),
            fixture["expected_left"]
        );
        // The parts have no orders of their own: a send for one creates an
        // order rather than replacing the set's.
        assert!(parts.keys().all(|part| !listed.own.contains_key(part)));
        assert_eq!(
            parts.values().sum::<u32>(),
            fixture["trade_slots"].as_u64().unwrap() as u32
        );
    }
    #[test]
    fn guidance_matches_preview_fixture_and_uses_the_displayed_inventory() {
        #[derive(Deserialize)]
        struct Case {
            name: String,
            native_count: u32,
            input_count: u32,
            leveled: u32,
            reserved: u32,
            keep: u32,
            goal: bool,
            request_id: Option<i64>,
            source: String,
            orders: bool,
            record: bool,
            expected_snapshot_id: Option<i64>,
            expected: Allocation,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/protection/guidance.json"
        ))
        .unwrap();
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": { "part": {} },
            "path_to_info": { "/Lotus/Part": { "name": "Part", "slug": "part" } },
            "set_to_parts": { "test_set": { "parts": [{ "slug": "part", "quantity": 2 }] } }
        }))
        .unwrap();
        for case in cases {
            let db = Db::open(std::path::Path::new(":memory:")).unwrap();
            if case.record {
                db.insert_snapshot(
                    &case.source,
                    None,
                    None,
                    &[crate::persistence::SnapshotItem {
                        slug: "/Lotus/Part".into(),
                        count: i64::from(case.native_count),
                        leveled: i64::from(case.leveled),
                    }],
                )
                .unwrap();
            }
            db.set_setting("reserve-copies", &case.keep.to_string())
                .unwrap();
            ProtectionPlan {
                reserves: BTreeMap::from([("part".into(), case.reserved)]),
                goal: case.goal.then(|| "test_set".into()),
            }
            .save(&db, &market)
            .unwrap();
            let input = GuidanceInventory {
                snapshot_id: case.request_id,
                ranked: BTreeMap::new(),
                items: BTreeMap::from([(
                    "part".into(),
                    GuidanceOwned {
                        count: case.input_count,
                        leveled: case.leveled,
                    },
                )]),
            };
            let orders = if case.orders {
                Ok(serde_json::json!({"data":{"sell":[],"buy":[]}}))
            } else {
                Err("Disconnected".into())
            };
            let result = guidance_state(&db, &market, orders, input).unwrap();
            assert_eq!(
                result.snapshot_id, case.expected_snapshot_id,
                "{}",
                case.name
            );
            assert_eq!(result.items["part"], case.expected, "{}", case.name);
        }
    }

    #[test]
    fn catalog_identifiers_do_not_invalidate_other_inventory_quantities() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let slugs = [
            "part",
            "zid-an-osbok",
            "summoner’s_wrath",
            "la_cathédrale_scene",
            "nihils_oubliette_(key)",
        ];
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": slugs.iter().map(|slug| (*slug, serde_json::json!({}))).collect::<BTreeMap<_, _>>()
        })).unwrap();
        ProtectionPlan {
            reserves: slugs.iter().map(|slug| ((*slug).into(), 1)).collect(),
            goal: None,
        }
        .save(&db, &market)
        .unwrap();
        let input = GuidanceInventory {
            snapshot_id: None,
            ranked: BTreeMap::new(),
            items: slugs
                .iter()
                .chain(["unknown/codex_item"].iter())
                .map(|slug| {
                    (
                        (*slug).into(),
                        GuidanceOwned {
                            count: 4,
                            leveled: 1,
                        },
                    )
                })
                .collect(),
        };
        let result = guidance_state(&db, &market, Err("Disconnected".into()), input).unwrap();
        for slug in slugs {
            assert_eq!(result.items[slug].estimated, Some(2));
            assert_eq!(result.items[slug].available, None);
        }
        assert_eq!(result.items["unknown/codex_item"].estimated, None);
        assert!(ProtectionPlan {
            reserves: BTreeMap::from([("unknown/codex_item".into(), 1)]),
            goal: None
        }
        .save(&db, &market)
        .is_err());
        db.set_setting(
            KEY,
            r#"{"reserves":{"unknown/codex_item":2,"retired_part":1},"goal":null}"#,
        )
        .unwrap();
        let mut carried = ProtectionPlan::load(&db).unwrap();
        carried.reserves.insert(slugs[0].into(), 1);
        carried.save(&db, &market).unwrap();
        assert_eq!(
            ProtectionPlan::load(&db).unwrap().reserves,
            BTreeMap::from([(slugs[0].to_string(), 1)])
        );
        db.set_setting(KEY, r#"{"reserves":{"unknown/codex_item":2},"goal":null}"#)
            .unwrap();
        let changed = ProtectionPlan {
            reserves: BTreeMap::from([("unknown/codex_item".into(), 3)]),
            goal: None,
        };
        assert!(changed.save(&db, &market).is_err());
        let invalid = GuidanceInventory {
            snapshot_id: None,
            ranked: BTreeMap::new(),
            items: BTreeMap::from([(
                "part".into(),
                GuidanceOwned {
                    count: 1,
                    leveled: 2,
                },
            )]),
        };
        assert!(guidance_state(&db, &market, Err("Disconnected".into()), invalid).is_err());
    }

    #[test]
    fn non_market_inventory_does_not_break_verified_scan_identity() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": { "part": {} }, "path_to_info": { "/Lotus/Part": { "name": "Part", "slug": "part" } }
        })).unwrap();
        let id = db
            .insert_snapshot(
                "memory",
                None,
                None,
                &[crate::persistence::SnapshotItem {
                    slug: "/Lotus/Part".into(),
                    count: 4,
                    leveled: 0,
                }],
            )
            .unwrap();
        let mut input = GuidanceInventory {
            snapshot_id: Some(id),
            ranked: BTreeMap::new(),
            items: BTreeMap::from([
                (
                    "part".into(),
                    GuidanceOwned {
                        count: 4,
                        leveled: 0,
                    },
                ),
                (
                    "non_market_item".into(),
                    GuidanceOwned {
                        count: 50,
                        leveled: 0,
                    },
                ),
            ]),
        };
        let result = guidance_state(
            &db,
            &market,
            Ok(serde_json::json!({"data":{"sell":[],"buy":[]}})),
            input.clone(),
        )
        .unwrap();
        assert_eq!(result.snapshot_id, Some(id));
        assert_eq!(result.items["part"].available, Some(4));
        input.items.get_mut("part").unwrap().count = 5;
        let changed = guidance_state(
            &db,
            &market,
            Ok(serde_json::json!({"data":{"sell":[],"buy":[]}})),
            input,
        )
        .unwrap();
        assert_eq!(changed.snapshot_id, None);
        assert_eq!(changed.items["part"].available, None);
    }

    #[test]
    fn listing_identity_requires_the_latest_memory_scan() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        assert!(validate_snapshot(&db, None).is_err());
        let first = db.insert_snapshot("memory", None, None, &[]).unwrap();
        assert!(validate_snapshot(&db, Some(first)).is_ok());
        let second = db.insert_snapshot("memory", None, None, &[]).unwrap();
        assert!(validate_snapshot(&db, Some(first)).is_err());
        assert!(validate_snapshot(&db, Some(second)).is_ok());
        let imported = db.insert_snapshot("import", None, None, &[]).unwrap();
        assert!(validate_snapshot(&db, Some(imported)).is_err());
        assert!(validate_snapshot(&db, None).is_err());
    }

    #[test]
    fn allocation_matches_preview_fixture() {
        #[derive(Deserialize)]
        struct Case {
            owned: u32,
            unavailable: u32,
            global_keep: u32,
            reserved: u32,
            listed: Option<u32>,
            expected: Allocation,
        }
        let cases: Vec<Case> = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/protection/allocation.json"
        ))
        .unwrap();
        for row in cases {
            assert_eq!(
                allocate(
                    row.owned,
                    row.unavailable,
                    row.global_keep,
                    row.reserved,
                    row.listed
                ),
                row.expected
            );
        }
    }
    #[test]
    fn named_goals_reserve_unbuilt_copies_in_addition_to_untradeable_items() {
        assert_eq!(allocate(5, 0, 0, 2, Some(1)).available, Some(2));
        assert_eq!(allocate(5, 2, 1, 2, Some(1)).available, Some(0));
        assert_eq!(allocate(5, 1, 3, 0, Some(1)).available, Some(1));
        assert_eq!(allocate(1, 0, 0, 2, Some(0)).available, Some(0));
        assert_eq!(allocate(5, 0, 0, 2, None).available, None);
    }
    #[test]
    fn estimates_require_valid_local_protection_but_not_current_orders() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": { "test_part": {} },
            "path_to_info": { "/Lotus/Test": { "name": "Test Part", "slug": "test_part" } }
        }))
        .unwrap();
        let plan = ProtectionPlan {
            reserves: BTreeMap::from([("test_part".into(), 2)]),
            goal: None,
        };
        plan.save(&db, &market).unwrap();
        let missing = state(&db, &market, Err("Disconnected".into())).unwrap();
        assert_eq!(missing.items["test_part"].estimated, None);
        db.insert_snapshot(
            "memory",
            None,
            None,
            &[crate::persistence::SnapshotItem {
                slug: "/Lotus/Test".into(),
                count: 7,
                leveled: 2,
            }],
        )
        .unwrap();
        db.set_setting("reserve-copies", "1").unwrap();
        let offline = state(&db, &market, Err("Disconnected".into())).unwrap();
        assert_eq!(offline.items["test_part"].estimated, Some(3));
        assert_eq!(offline.items["test_part"].available, None);
        assert_eq!(offline.items["test_part"].listed, None);
        db.set_setting(KEY, r#"{"reserves":{},"goal":"unknown_set"}"#)
            .unwrap();
        let invalid = state(&db, &market, Ok(serde_json::json!({ "sell_orders": [] }))).unwrap();
        assert!(invalid.goal_unresolved);
        assert_eq!(invalid.items["test_part"].estimated, Some(5));
        assert_eq!(invalid.items["test_part"].available, None);
        db.set_setting("reserve-copies", "bad").unwrap();
        assert!(state(&db, &market, Err("Disconnected".into())).is_err());
    }

    /// The snapshot dropped one part of the goal's set: guidance keeps the
    /// part it still names, and nothing is available to list.
    #[test]
    fn a_goal_that_stops_resolving_keeps_guidance_and_blocks_listing() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": { "barrel": {}, "spare": {} },
            "path_to_info": {
                "/Lotus/Barrel": { "name": "Barrel", "slug": "barrel" },
                "/Lotus/Spare": { "name": "Spare", "slug": "spare" }
            },
            "set_to_parts": { "test_set": { "parts": [
                { "slug": "barrel", "quantity": 1 },
                { "slug": "dropped_part", "quantity": 1 }
            ] } }
        }))
        .unwrap();
        db.set_setting(KEY, r#"{"reserves":{},"goal":"test_set"}"#)
            .unwrap();
        let item = |slug: &str, count| crate::persistence::SnapshotItem {
            slug: slug.into(),
            count,
            leveled: 0,
        };
        db.record_snapshot(
            "memory",
            None,
            &[item("/Lotus/Barrel", 3), item("/Lotus/Spare", 2)],
            &[crate::persistence::SnapshotRank {
                slug: "/Lotus/Spare".into(),
                rank: 5,
                count: 1,
                in_use: 0,
            }],
        )
        .unwrap();
        let orders = || Ok(serde_json::json!({"data":{"sell":[],"buy":[]}}));
        let checked = state(&db, &market, orders()).unwrap();
        assert!(checked.goal_unresolved);
        assert!(checked
            .issues
            .iter()
            .any(|issue| issue.contains("test_set")));
        let row = |slug: &str| {
            let row = &checked.items[slug];
            (row.protected, row.estimated, row.available)
        };
        assert_eq!(row("barrel"), (1, Some(2), None));
        assert_eq!(row("spare"), (0, Some(2), None));
        let ranked = &checked.ranked["spare"][&5];
        assert_eq!((ranked.estimated, ranked.available), (Some(1), None));

        // The webview's own counts, when they are not the latest scan's.
        let guided = guidance_state(
            &db,
            &market,
            orders(),
            GuidanceInventory {
                snapshot_id: None,
                items: BTreeMap::from([(
                    "barrel".into(),
                    GuidanceOwned {
                        count: 3,
                        leveled: 0,
                    },
                )]),
                ranked: BTreeMap::new(),
            },
        )
        .unwrap();
        assert!(guided.goal_unresolved);
        assert_eq!(guided.items["barrel"].estimated, Some(2));

        db.set_setting(KEY, r#"{"reserves":{},"goal":null}"#)
            .unwrap();
        let resolved = state(&db, &market, orders()).unwrap();
        assert!(!resolved.goal_unresolved);
        assert_eq!(resolved.items["barrel"].available, Some(3));
    }

    #[test]
    fn corrupt_protection_is_not_an_empty_plan() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        assert_eq!(
            ProtectionPlan::load(&db).unwrap(),
            ProtectionPlan::default()
        );
        db.set_setting(KEY, "{bad").unwrap();
        assert!(ProtectionPlan::load(&db).is_err());
    }

    #[test]
    fn keep_copies_has_one_reading() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        assert_eq!(reserve_copies(&db), Ok(0));
        assert!(!ProtectionPlan::default().active(&db).unwrap());
        // Older builds stored any non-negative size; a huge one keeps them all.
        for (raw, read) in [
            ("0", 0),
            ("3", 3),
            (" 3 ", 3),
            ("1000000", MAX_PROTECTED),
            ("1000001", MAX_PROTECTED),
            ("99999999999999999999999", MAX_PROTECTED),
            ("1e+23", MAX_PROTECTED),
        ] {
            db.set_setting(RESERVE_COPIES, raw).unwrap();
            assert_eq!(reserve_copies(&db), Ok(read), "{raw:?}");
        }
        assert!(ProtectionPlan::default().active(&db).unwrap());
        // Each of these once read as 0 in the Sell table, as protected in this
        // check, or as 2 in the webview.
        for raw in ["", "-1", "+3", "2abc", "1.5", "1e3", "-1e+23", "inf", "bad"] {
            db.set_setting(RESERVE_COPIES, raw).unwrap();
            assert!(reserve_copies(&db).is_err(), "{raw:?}");
            assert!(ProtectionPlan::default().active(&db).is_err(), "{raw:?}");
        }
        assert!(set_reserve_copies(&db, MAX_PROTECTED + 1).is_err());
        assert!(
            reserve_copies(&db).is_err(),
            "a refused write leaves the row alone"
        );
        set_reserve_copies(&db, 4).unwrap();
        assert_eq!(reserve_copies(&db), Ok(4));
    }
}
