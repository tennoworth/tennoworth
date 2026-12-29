use std::collections::BTreeMap;

use market_domain::limits::MAX_PROTECTED;
use market_domain::orders::OwnSellBook;
use serde::{Deserialize, Serialize};

use crate::persistence::Db;
use crate::services::market::sellables::MarketData;
use crate::services::wfm::session::WfmSession;

const KEY: &str = "protected-selling-plan-v1";

/// How long the last orders read stands in for the account's orders where
/// nothing reads them (the tray, the evening digest).
const RECENT_ORDERS: std::time::Duration = std::time::Duration::from_secs(30 * 60);

/// The sell orders of the account signed in to `session`, as the app last read
/// them whole, while recent: the tray and the digest offer what Sell offers
/// without a request of their own. A later read with an order left out does
/// not replace it. `None` while signed out.
pub fn signed_in_orders(session: &WfmSession) -> Option<Vec<Listing>> {
    let signed_in = session.require_signed_in().ok()?;
    let book = signed_in.reads.whole_orders(RECENT_ORDERS)?;
    book.holdings().ok()
}

pub fn app_orders(app: &tauri::AppHandle) -> Option<Vec<Listing>> {
    use tauri::Manager;
    let session = app.try_state::<std::sync::Arc<WfmSession>>()?;
    signed_in_orders(&session)
}

/// The global "keep N copies" row. Only [`parse_reserve`] reads it and only
/// [`save_keep_rules`] writes it; the generic settings commands refuse it.
pub(crate) const RESERVE_COPIES: &str = "reserve-copies";

/// The global keep-copies reserve: 0 when unset. This setting is what stops a
/// listing from taking the copies the player keeps, so a value that is not a
/// whole number is an error in every reader, never a silent 0. A whole number
/// above [`MAX_PROTECTED`] reads as the cap: older builds stored any size, and
/// a player who typed a huge count meant "keep them all".
pub(crate) fn reserve_copies(db: &Db) -> Result<u32, String> {
    parse_reserve(db.get_setting(RESERVE_COPIES).map_err(|e| e.to_string())?)
}

fn parse_reserve(stored: Option<String>) -> Result<u32, String> {
    let Some(raw) = stored else {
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

/// Whether as many ranked copies of each mod and arcane are kept too. Its own row,
/// so a count saved before the choice existed keeps its meaning.
pub(crate) const RESERVE_RANKED: &str = "reserve-ranked-copies";

/// Off when unset. Like the count, a value that cannot be read is an error in
/// every reader: read as off, it would offer the ranked copies the player
/// asked to keep.
fn reserve_ranked(db: &Db) -> Result<bool, String> {
    parse_ranked(db.get_setting(RESERVE_RANKED).map_err(|e| e.to_string())?)
}

fn parse_ranked(stored: Option<String>) -> Result<bool, String> {
    match stored.as_deref() {
        None | Some("false") => Ok(false),
        Some("true") => Ok(true),
        Some(_) => Err(
            "The setting for keeping ranked mods and arcanes is invalid. Save your keep rules again."
                .into(),
        ),
    }
}

fn reserve_row(count: u32) -> Result<String, String> {
    if count > MAX_PROTECTED {
        return Err(format!("Keep from 0 to {MAX_PROTECTED} copies."));
    }
    Ok(count.to_string())
}

/// What the Keep editor saves in one press: the item rules and crafting goal,
/// the copies kept of every item, and whether ranked mods and arcanes are kept
/// too. All are stored or none is, so a refused save never leaves half of what the player asked to keep. A part the
/// editor leaves out keeps its stored value.
pub(crate) fn save_keep_rules(
    db: &Db,
    market: &MarketData,
    plan: Option<&ProtectionPlan>,
    keep_copies: Option<u32>,
    keep_ranked: Option<bool>,
) -> Result<(), String> {
    db.change_settings(KEY, |stored| {
        let mut rows = Vec::new();
        if let Some(plan) = plan {
            let stored = ProtectionPlan::parse(stored).unwrap_or_default();
            rows.push((KEY, plan.checked_row(&stored, market)?));
        }
        if let Some(count) = keep_copies {
            rows.push((RESERVE_COPIES, reserve_row(count)?));
        }
        if let Some(ranked) = keep_ranked {
            rows.push((RESERVE_RANKED, ranked.to_string()));
        }
        Ok(rows)
    })
}

/// What the Keep editor starts from. A stored setting that cannot be read is
/// null, and never hides the others.
#[derive(Debug, Serialize, ts_rs::TS, PartialEq, Eq)]
pub struct KeepSettings {
    pub plan: Option<ProtectionPlan>,
    pub keep_copies: Option<u32>,
    /// Whether as many ranked copies of each mod and arcane are kept too.
    pub keep_ranked: Option<bool>,
}

/// The saved keep settings alone: no inventory, prices or warframe.market
/// orders. A store that does not answer is an error, not an unreadable setting.
pub(crate) fn keep_settings(db: &Db) -> Result<KeepSettings, String> {
    let read = |key| db.get_setting(key).map_err(|e| e.to_string());
    Ok(KeepSettings {
        plan: ProtectionPlan::parse(read(KEY)?).ok(),
        keep_copies: parse_reserve(read(RESERVE_COPIES)?).ok(),
        keep_ranked: parse_ranked(read(RESERVE_RANKED)?).ok(),
    })
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, ts_rs::TS, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct ProtectionPlan {
    pub reserves: BTreeMap<String, u32>,
    pub goal: Option<String>,
}

pub use market_domain::holdings::Allocation;
use market_domain::holdings::{HeldRow, Holdings, HoldingsInput, Issue, Listing, RowHolding, Scan};

/// The rows the Sell view shows, for estimates when they are not the latest
/// scan's, and to confirm that they are.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct GuidanceInventory {
    pub snapshot_id: Option<i64>,
    pub rows: Vec<HeldRow>,
    /// The scan before's rows of the items that changed since, to value both
    /// scans alike.
    #[serde(default)]
    pub previous: Vec<HeldRow>,
}

#[derive(Serialize)]
pub struct ProtectionState {
    pub plan: ProtectionPlan,
    /// Whether as many ranked copies of each mod and arcane are kept too.
    pub keep_ranked: bool,
    pub snapshot_id: Option<i64>,
    pub items: BTreeMap<String, Allocation>,
    /// Ranked copies by slug and rank. Their protected copies are the ones in
    /// use, and with `keep_ranked` the spares the keep-copy setting holds;
    /// item rules protect unranked copies.
    /// Empty when the latest scan predates ranked rows.
    pub ranked: BTreeMap<String, BTreeMap<u32, Allocation>>,
    pub issues: Vec<String>,
    /// The goal's recipe no longer resolves against the market data. Guidance
    /// still estimates, keeping the parts the recipe still names, but nothing
    /// is available to list until the player reviews the goal.
    pub goal_unresolved: bool,
    /// Whether any allocation, unranked or ranked, keeps more copies than the
    /// scan holds, or keeps and lists more on a scan the app vouches for
    /// (`Holdings::conflicts`). The keep status reads this instead of
    /// repeating the test, so a new kind of allocation is covered where it
    /// is made.
    pub conflicts: bool,
    /// Whether listings may exceed the copies owned, on a scan the app
    /// vouches for only in part: the keep status says to check, as My orders
    /// does.
    pub may_conflict: bool,
    /// Listings no order verdict could measure (`Holdings::listings_unchecked`).
    pub listings_unchecked: bool,
    /// Listings the scan measured, of those it could
    /// (`Holdings::listings_checked`).
    pub listings_checked: market_domain::holdings::ListingsChecked,
    /// Why the listings went unchecked, when the scan says
    /// (`Holdings::unchecked_why`).
    pub unchecked_why: Option<market_domain::holdings::Gap>,
    /// Each row's share of its allocation, by the row's key.
    pub rows: BTreeMap<String, RowHolding>,
    /// Slugs the Keep editor can protect.
    pub protectable: Vec<String>,
    /// Listable rows whose copies could not be placed.
    pub unknown: u32,
    /// Listable rows placed without current orders.
    pub unchecked: u32,
    /// Copies on each own set order, which a send for the set keeps.
    pub own_sets: BTreeMap<String, u32>,
    /// Shares of [`GuidanceInventory::previous`]'s rows, by the same listings,
    /// trades and keep rules as `rows`.
    pub previous: BTreeMap<String, RowHolding>,
}

impl ProtectionPlan {
    pub fn active(&self, db: &Db) -> Result<bool, String> {
        reserve_ranked(db)?;
        Ok(self != &Self::default() || reserve_copies(db)? > 0)
    }
    pub fn load(db: &Db) -> Result<Self, String> {
        Self::parse(db.get_setting(KEY).map_err(|e| e.to_string())?)
    }

    fn parse(stored: Option<String>) -> Result<Self, String> {
        match stored {
            Some(raw) => serde_json::from_str(&raw).map_err(|_| {
                "Protected plan could not be read. Review protection before selling.".into()
            }),
            None => Ok(Self::default()),
        }
    }

    #[cfg(test)]
    pub fn save(&self, db: &Db, market: &MarketData) -> Result<(), String> {
        save_keep_rules(db, market, Some(self), None, None)
    }

    /// The row that replaces `stored` with this plan, or why it is refused.
    fn checked_row(&self, stored: &Self, market: &MarketData) -> Result<String, String> {
        // The market data can drop an item for a while. Its rule stays saved,
        // so its copies are still kept when it returns; only a new or changed
        // rule has to name an item the market knows.
        let kept_missing = |slug: &str, count: u32| {
            !market.has_item(slug) && stored.reserves.get(slug) == Some(&count)
        };
        if self.reserves.len() > 1000
            || self.reserves.iter().any(|(slug, count)| {
                !kept_missing(slug, *count)
                    && (!valid_slug(slug) || *count > MAX_PROTECTED || !market.has_item(slug))
            })
        {
            return Err(
                "Choose valid market items and protection quantities from 0 to 1000000.".into(),
            );
        }
        // The saved goal may stop resolving when the market data drops a part.
        // The player still wants its parts, and listing waits while it is
        // unresolved, so it stays saved rather than blocking every other rule.
        // Only a newly chosen goal has to resolve.
        let kept_unresolved = self.goal == stored.goal
            && self
                .goal
                .as_deref()
                .is_some_and(|goal| market.set_recipe(goal).is_err());
        if !kept_unresolved {
            self.requirements(market)?;
        }
        serde_json::to_string(self).map_err(|e| e.to_string())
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

/// The account's sell orders in a body the session already read whole and
/// labelled with its catalogue's slugs (`list_user_orders`,
/// `cached_user_orders`, the plan executor's read), so the slug is the one the
/// row carries.
pub fn sell_book(body: &serde_json::Value) -> Result<OwnSellBook, String> {
    struct Unconstrained;
    impl market_domain::orders::ItemConstraints for Unconstrained {
        fn accepts(&self, _: &str, _: Option<u64>, _: Option<&str>) -> bool {
            true
        }
    }
    let rows = wfm_trading::orders::decode::decode_order_rows(body, &Unconstrained)
        .map_err(|error| error.to_string())?;
    let slugs: BTreeMap<&str, &str> = body
        .get("data")
        .and_then(|data| {
            data.as_array()
                .or_else(|| data.get("sell").and_then(|rows| rows.as_array()))
        })
        .into_iter()
        .flatten()
        .filter_map(|row| {
            let item_id = row.get("itemId")?.as_str()?;
            let slug = row.get("item")?.get("slug")?.as_str()?;
            (!slug.is_empty()).then_some((item_id, slug))
        })
        .collect();
    Ok(market_domain::orders::own_sell_book(rows, |item_id| {
        slugs.get(item_id).map(|slug| (*slug).to_owned())
    }))
}

/// The account's open sell orders, as holdings reads them. Any order that
/// cannot be read fails the whole read: a partial book would under-count what
/// is listed.
pub fn own_sells(body: &serde_json::Value) -> Result<Vec<Listing>, String> {
    sell_book(body)?.holdings()
}

/// Everything holdings reads, gathered for the rows, what the trades since
/// the scan moved and what it could not name (as [`MarketData::held_rows`]
/// reads them). `slugs` are further items whose market facts a caller needs,
/// such as a batch's. No order is judged until a caller applies a
/// [`super::verdicts::Judge`].
pub fn holdings_input(
    db: &Db,
    market: &MarketData,
    plan: &ProtectionPlan,
    held: crate::services::market::sellables::Held,
    orders: Result<Vec<Listing>, String>,
    scan: Scan,
    slugs: &[&str],
) -> Result<HoldingsInput, String> {
    let crate::services::market::sellables::Held {
        rows,
        window,
        unresolved,
    } = held;
    let (orders, orders_error) = match orders {
        Ok(orders) => (Some(orders), None),
        Err(error) => (None, Some(error)),
    };
    let mut recipes = BTreeMap::new();
    let sets = plan
        .goal
        .iter()
        .map(String::as_str)
        .chain(orders.iter().flatten().map(|order| order.slug.as_str()))
        .chain(slugs.iter().copied())
        .filter(|slug| plan.goal.as_deref() == Some(*slug) || slug.ends_with("_set"));
    for set in sets {
        recipes
            .entry(set.to_owned())
            .or_insert_with(|| market.holdings_recipe(set));
    }
    let named: std::collections::BTreeSet<&str> = rows
        .iter()
        .map(|row| row.slug.as_str())
        .chain(orders.iter().flatten().map(|order| order.slug.as_str()))
        .chain(plan.reserves.keys().map(String::as_str))
        .chain(
            recipes
                .values()
                .flat_map(|recipe| recipe.parts.keys().map(String::as_str)),
        )
        .chain(slugs.iter().copied())
        .collect();
    let items = market.item_facts(named);
    Ok(HoldingsInput {
        rows,
        items,
        recipes,
        keep: market_domain::holdings::Keep {
            reserve_copies: reserve_copies(db)?,
            ranked: reserve_ranked(db)?,
            reserves: plan.reserves.clone(),
            goal: plan.goal.clone(),
        },
        window,
        orders,
        orders_error,
        scan,
        book_at_scan: None,
        started_at: None,
        evidence: market_domain::holdings::Evidence::default(),
        unresolved,
    })
}

fn protection_state(
    plan: ProtectionPlan,
    keep_ranked: bool,
    snapshot_id: Option<i64>,
    holdings: Holdings,
    previous: BTreeMap<String, RowHolding>,
) -> ProtectionState {
    ProtectionState {
        plan,
        keep_ranked,
        snapshot_id,
        items: holdings.items,
        ranked: holdings.ranked,
        issues: holdings.issues.iter().map(Issue::message).collect(),
        goal_unresolved: holdings.goal_unresolved,
        conflicts: holdings.conflicts,
        may_conflict: holdings.may_conflict,
        listings_unchecked: holdings.listings_unchecked,
        listings_checked: holdings.listings_checked,
        unchecked_why: holdings.unchecked_why,
        rows: holdings.rows,
        protectable: holdings.protectable,
        unknown: holdings.unknown,
        unchecked: holdings.unchecked,
        own_sets: holdings.own_sets,
        previous,
    }
}

fn latest_snapshot(db: &Db) -> Result<Option<i64>, String> {
    Ok(db
        .list_snapshots(1)
        .map_err(|e| e.to_string())?
        .first()
        .map(|s| s.id))
}

/// What the previous scan's rows could sell under `input`'s listings, trades
/// and keep rules.
fn previous_shares(
    input: &HoldingsInput,
    market: &MarketData,
    rows: Vec<HeldRow>,
) -> BTreeMap<String, RowHolding> {
    if rows.is_empty() {
        return BTreeMap::new();
    }
    let mut before = input.clone();
    before.items.extend(
        market.item_facts(
            rows.iter()
                .map(|row| row.slug.as_str())
                .collect::<std::collections::BTreeSet<_>>(),
        ),
    );
    before.rows = rows;
    market_domain::holdings::holdings(&before).rows
}

/// `read` keeps a whole read of `orders` for the sign-in they were read
/// with, when they were read for one; `judge` says how far the conflicts of
/// listings with the scan are sure. `previous` is
/// [`GuidanceInventory::previous`].
pub fn state(
    db: &Db,
    market: &MarketData,
    orders: Result<serde_json::Value, String>,
    judge: &super::verdicts::Judge,
    previous: Vec<HeldRow>,
) -> Result<ProtectionState, String> {
    let plan = ProtectionPlan::load(db)?;
    let snapshot_id = latest_snapshot(db)?;
    let held = market.held_rows(db)?;
    let scan = if snapshot_id.is_some() {
        Scan::Latest
    } else {
        Scan::Missing
    };
    let orders = orders
        .and_then(|body| sell_book(&body))
        .and_then(|book| book.holdings());
    let mut input = holdings_input(db, market, &plan, held, orders, scan, &[])?;
    judge.apply(&mut input);
    let holdings = market_domain::holdings::holdings(&input);
    let previous = previous_shares(&input, market, previous);
    Ok(protection_state(
        plan,
        input.keep.ranked,
        snapshot_id,
        holdings,
        previous,
    ))
}

/// The rows a scan and the Sell view are compared on: market items that can
/// have an allocation.
fn compared(rows: &[HeldRow], market: &MarketData) -> BTreeMap<String, u32> {
    rows.iter()
        .filter(|row| {
            market.has_item(&row.slug)
                && !row.slug.ends_with("_set")
                && !row.slug.ends_with("_relic")
        })
        .map(|row| (row.key.clone(), row.count))
        .collect()
}

fn valid_rows(rows: &[HeldRow]) -> bool {
    let mut keys = std::collections::BTreeSet::new();
    rows.len() <= 100_000
        && rows.iter().all(|row| {
            valid_slug(&row.slug)
                && row.key.len() <= 1024
                && keys.insert(row.key.as_str())
                && match row.rank {
                    Some(rank) => rank != 0 && row.in_use <= row.count,
                    None => row.leveled <= row.count,
                }
        })
}

/// Advisory input cannot create a trusted snapshot or authorize a mutation.
pub fn guidance_state(
    db: &Db,
    market: &MarketData,
    orders: Result<serde_json::Value, String>,
    inventory: GuidanceInventory,
    judge: &super::verdicts::Judge,
) -> Result<ProtectionState, String> {
    if !valid_rows(&inventory.rows) || !valid_rows(&inventory.previous) {
        return Err(
            "Inventory quantities are invalid. Scan again or restore a valid backup.".into(),
        );
    }
    let plan = ProtectionPlan::load(db)?;
    let snapshot_id = latest_snapshot(db)?;
    if snapshot_id.is_some() && validate_snapshot(db, inventory.snapshot_id).is_ok() {
        let held = market.held_rows(db)?;
        if compared(&inventory.rows, market) == compared(&held.rows, market) {
            return state(db, market, orders, judge, inventory.previous);
        }
    }
    let input = holdings_input(
        db,
        market,
        &plan,
        crate::services::market::sellables::Held {
            rows: inventory.rows,
            window: Default::default(),
            unresolved: None,
        },
        Err(String::new()),
        Scan::Unverified,
        &[],
    )?;
    let holdings = market_domain::holdings::holdings(&input);
    let previous = previous_shares(&input, market, inventory.previous);
    Ok(protection_state(
        plan,
        input.keep.ranked,
        None,
        holdings,
        previous,
    ))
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
    use market_domain::holdings::allocate;
    /// Holdings over `orders`, with 100 copies of each `slugs` item held.
    fn listed(market: &MarketData, slugs: &[&str], orders: &serde_json::Value) -> Holdings {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let rows = slugs
            .iter()
            .map(|slug| HeldRow {
                key: market_domain::inventory::owned_key(slug, None, None),
                slug: (*slug).into(),
                subtype: None,
                rank: None,
                count: 100,
                leveled: 0,
                in_use: 0,
            })
            .collect();
        let input = holdings_input(
            &db,
            market,
            &ProtectionPlan::default(),
            crate::services::market::sellables::Held {
                rows,
                ..Default::default()
            },
            own_sells(orders),
            Scan::Latest,
            &[],
        )
        .unwrap();
        market_domain::holdings::holdings(&input)
    }

    #[test]
    fn an_odd_order_refuses_the_whole_book_instead_of_partial_protection() {
        let market: MarketData =
            serde_json::from_value(serde_json::json!({"items":{"part":{}}})).unwrap();
        let row = serde_json::json!({"id":"a","itemId":"item","type":"sell","platinum":10,"quantity":2,"item":{"slug":"part"}});
        assert_eq!(
            listed(
                &market,
                &["part"],
                &serde_json::json!({"data":[row.clone()]})
            )
            .items["part"]
                .listed,
            Some(2)
        );
        for odd in [
            serde_json::json!({"id":"odd","itemId":"item","type":"sell","platinum":10}),
            serde_json::json!({"id":"odd","itemId":"item","type":"auction","platinum":10,"quantity":1}),
        ] {
            assert!(own_sells(&serde_json::json!({"data":[row.clone(),odd]})).is_err());
        }
        assert!(own_sells(&serde_json::json!({"data":{"sell":[]}})).is_err());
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
        // An order in a version the snapshot does not price is another listing.
        let held = listed(
            &market,
            &["receiver"],
            &serde_json::json!({"data":{"sell":[order("plain", 2, None), order("crafted", 3, Some("crafted"))],"buy":[]}}),
        );
        assert_eq!(held.rows["receiver|"].own_listed, Some(2));
        assert_eq!(held.items["receiver"].listed, Some(5));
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
        let held = listed(
            &market,
            &["barrel", "receiver", "blueprint"],
            &serde_json::json!({"data":{"sell":[{"id":"set", "itemId":"set", "platinum":10, "item":{"slug":"example_set"},"quantity":fixture["expected_sets"]}],"buy":[]}}),
        );
        let left: BTreeMap<String, u32> = owned
            .into_iter()
            .map(|(slug, count)| {
                let remain = count - held.items[&slug].listed.unwrap();
                (slug, remain)
            })
            .collect();
        assert_eq!(
            serde_json::to_value(left).unwrap(),
            fixture["expected_left"]
        );
        // The parts have no orders of their own: a send for one creates an
        // order rather than replacing the set's.
        assert!(parts
            .keys()
            .all(|part| held.rows[&format!("{part}|")].own_listed == Some(0)));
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
                previous: vec![],
                snapshot_id: case.request_id,
                rows: vec![HeldRow {
                    key: market_domain::inventory::owned_key("part", None, None),
                    slug: ("part").into(),
                    subtype: None,
                    rank: None,
                    count: case.input_count,
                    leveled: case.leveled,
                    in_use: 0,
                }],
            };
            let orders = if case.orders {
                Ok(serde_json::json!({"data":{"sell":[],"buy":[]}}))
            } else {
                Err("Disconnected".into())
            };
            let result = guidance_state(&db, &market, orders, input, &Default::default()).unwrap();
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
            previous: vec![],
            snapshot_id: None,
            rows: slugs
                .iter()
                .chain(["unknown/codex_item"].iter())
                .map(|slug| HeldRow {
                    key: market_domain::inventory::owned_key(slug, None, None),
                    slug: (*slug).into(),
                    subtype: None,
                    rank: None,
                    count: 4,
                    leveled: 1,
                    in_use: 0,
                })
                .collect(),
        };
        let result = guidance_state(
            &db,
            &market,
            Err("Disconnected".into()),
            input,
            &Default::default(),
        )
        .unwrap();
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
            BTreeMap::from([
                ("unknown/codex_item".into(), 2),
                ("retired_part".into(), 1),
                (slugs[0].to_string(), 1)
            ])
        );
        // The item is back in the market data: its rule still holds its copies.
        let returned: MarketData =
            serde_json::from_value(serde_json::json!({ "items": { "retired_part": {} } })).unwrap();
        let held = guidance_state(
            &db,
            &returned,
            Err("Disconnected".into()),
            GuidanceInventory {
                previous: vec![],
                snapshot_id: None,
                rows: vec![HeldRow {
                    key: market_domain::inventory::owned_key("retired_part", None, None),
                    slug: "retired_part".into(),
                    subtype: None,
                    rank: None,
                    count: 4,
                    leveled: 0,
                    in_use: 0,
                }],
            },
            &Default::default(),
        )
        .unwrap();
        assert_eq!(held.items["retired_part"].protected, 1);
        assert_eq!(held.items["retired_part"].estimated, Some(3));
        // The player can still let such a rule go.
        carried.reserves.remove("retired_part");
        carried.save(&db, &market).unwrap();
        assert_eq!(ProtectionPlan::load(&db).unwrap(), carried);
        db.set_setting(KEY, r#"{"reserves":{"unknown/codex_item":2},"goal":null}"#)
            .unwrap();
        let changed = ProtectionPlan {
            reserves: BTreeMap::from([("unknown/codex_item".into(), 3)]),
            goal: None,
        };
        assert!(changed.save(&db, &market).is_err());
        let invalid = GuidanceInventory {
            previous: vec![],
            snapshot_id: None,
            rows: vec![HeldRow {
                key: market_domain::inventory::owned_key("part", None, None),
                slug: ("part").into(),
                subtype: None,
                rank: None,
                count: 1,
                leveled: 2,
                in_use: 0,
            }],
        };
        assert!(guidance_state(
            &db,
            &market,
            Err("Disconnected".into()),
            invalid,
            &Default::default()
        )
        .is_err());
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
            previous: vec![],
            snapshot_id: Some(id),
            rows: vec![
                HeldRow {
                    key: market_domain::inventory::owned_key("part", None, None),
                    slug: ("part").into(),
                    subtype: None,
                    rank: None,
                    count: 4,
                    leveled: 0,
                    in_use: 0,
                },
                HeldRow {
                    key: market_domain::inventory::owned_key("non_market_item", None, None),
                    slug: ("non_market_item").into(),
                    subtype: None,
                    rank: None,
                    count: 50,
                    leveled: 0,
                    in_use: 0,
                },
            ],
        };
        let result = guidance_state(
            &db,
            &market,
            Ok(serde_json::json!({"data":{"sell":[],"buy":[]}})),
            input.clone(),
            &Default::default(),
        )
        .unwrap();
        assert_eq!(result.snapshot_id, Some(id));
        assert_eq!(result.items["part"].available, Some(4));
        input.rows[0].count = 5;
        let changed = guidance_state(
            &db,
            &market,
            Ok(serde_json::json!({"data":{"sell":[],"buy":[]}})),
            input,
            &Default::default(),
        )
        .unwrap();
        assert_eq!(changed.snapshot_id, None);
        assert_eq!(changed.items["part"].available, None);
    }

    #[test]
    fn the_scan_before_is_shared_out_by_the_same_listings_and_keep_rules() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        keep_every(&db, 1).unwrap();
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": { "part": {}, "gone": {} },
            "path_to_info": { "/Lotus/Part": { "name": "Part", "slug": "part" } }
        }))
        .unwrap();
        let id = db
            .insert_snapshot(
                "memory",
                None,
                None,
                &[crate::persistence::SnapshotItem {
                    slug: "/Lotus/Part".into(),
                    count: 7,
                    leveled: 0,
                }],
            )
            .unwrap();
        let row = |slug: &str, count| HeldRow {
            key: market_domain::inventory::owned_key(slug, None, None),
            slug: slug.into(),
            subtype: None,
            rank: None,
            count,
            leveled: 0,
            in_use: 0,
        };
        let orders = || {
            Ok(
                serde_json::json!({"data":{"sell":[{"id":"a","itemId":"part","type":"sell","platinum":10,"quantity":2,"item":{"slug":"part"}}],"buy":[]}}),
            )
        };
        let read = |snapshot_id, orders, previous| {
            guidance_state(
                &db,
                &market,
                orders,
                GuidanceInventory {
                    snapshot_id,
                    rows: vec![row("part", 7)],
                    previous,
                },
                &Default::default(),
            )
        };
        let before = || vec![row("part", 5), row("gone", 4)];
        let state = read(Some(id), orders(), before()).unwrap();
        assert_eq!(state.rows["part|"].free, Some(4));
        assert_eq!(state.previous["part|"].free, Some(2));
        assert_eq!(state.previous["gone|"].free, Some(3));
        // The current rows answer the same whether or not a scan went before.
        let alone = read(Some(id), orders(), vec![]).unwrap();
        assert!(alone.previous.is_empty());
        assert_eq!(alone.rows, state.rows);
        assert_eq!(alone.protectable, state.protectable);
        // Without the orders both are estimates.
        let estimated = read(None, Err("not read".into()), before()).unwrap();
        assert_eq!(estimated.rows["part|"].estimated, Some(6));
        assert_eq!(estimated.previous["part|"].estimated, Some(4));
        assert_eq!(estimated.previous["part|"].free, None);
        assert!(read(Some(id), orders(), vec![row("part", 1), row("part", 1)]).is_err());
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
        let missing = state(
            &db,
            &market,
            Err("Disconnected".into()),
            &Default::default(),
            vec![],
        )
        .unwrap();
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
        let offline = state(
            &db,
            &market,
            Err("Disconnected".into()),
            &Default::default(),
            vec![],
        )
        .unwrap();
        assert_eq!(offline.items["test_part"].estimated, Some(3));
        assert_eq!(offline.items["test_part"].available, None);
        assert_eq!(offline.items["test_part"].listed, None);
        db.set_setting(KEY, r#"{"reserves":{},"goal":"unknown_set"}"#)
            .unwrap();
        let invalid = state(
            &db,
            &market,
            Ok(serde_json::json!({ "sell_orders": [] })),
            &Default::default(),
            vec![],
        )
        .unwrap();
        assert!(invalid.goal_unresolved);
        assert_eq!(invalid.items["test_part"].estimated, Some(5));
        assert_eq!(invalid.items["test_part"].available, None);
        db.set_setting("reserve-copies", "bad").unwrap();
        assert!(state(
            &db,
            &market,
            Err("Disconnected".into()),
            &Default::default(),
            vec![],
        )
        .is_err());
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
        let checked = state(&db, &market, orders(), &Default::default(), vec![]).unwrap();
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
                previous: vec![],
                snapshot_id: None,
                rows: vec![HeldRow {
                    key: market_domain::inventory::owned_key("barrel", None, None),
                    slug: ("barrel").into(),
                    subtype: None,
                    rank: None,
                    count: 3,
                    leveled: 0,
                    in_use: 0,
                }],
            },
            &Default::default(),
        )
        .unwrap();
        assert!(guided.goal_unresolved);
        assert_eq!(guided.items["barrel"].estimated, Some(2));

        db.set_setting(KEY, r#"{"reserves":{},"goal":null}"#)
            .unwrap();
        let resolved = state(&db, &market, orders(), &Default::default(), vec![]).unwrap();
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
    fn keep_rules_save_together_or_not_at_all() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market: MarketData =
            serde_json::from_value(serde_json::json!({ "items": { "barrel": {} } })).unwrap();
        let plan = |slug: &str, count| ProtectionPlan {
            reserves: BTreeMap::from([(slug.into(), count)]),
            goal: None,
        };
        save_keep_rules(&db, &market, Some(&plan("barrel", 3)), Some(2), None).unwrap();
        let stored = || (ProtectionPlan::load(&db).unwrap(), reserve_copies(&db));
        assert_eq!(stored(), (plan("barrel", 3), Ok(2)));

        // Either half being refused leaves both as they were.
        assert!(save_keep_rules(&db, &market, Some(&plan("unknown", 1)), Some(5), None).is_err());
        assert!(save_keep_rules(
            &db,
            &market,
            Some(&plan("barrel", 1)),
            Some(MAX_PROTECTED + 1),
            None
        )
        .is_err());
        assert_eq!(stored(), (plan("barrel", 3), Ok(2)));

        // A half the editor leaves out keeps its stored value.
        save_keep_rules(&db, &market, None, Some(4), None).unwrap();
        assert_eq!(stored(), (plan("barrel", 3), Ok(4)));
        save_keep_rules(&db, &market, Some(&plan("barrel", 1)), None, None).unwrap();
        assert_eq!(stored(), (plan("barrel", 1), Ok(4)));
    }

    /// Saves the copies kept of every item alone, as the Keep editor does when
    /// nothing else changed.
    fn keep_every(db: &Db, count: u32) -> Result<(), String> {
        let market = serde_json::from_value(serde_json::json!({ "items": {} })).unwrap();
        save_keep_rules(db, &market, None, Some(count), None)
    }

    /// Settings saved by the released app open in the Keep editor and save
    /// again without losing or loosening a rule, one whose item left the
    /// market data included.
    #[test]
    fn settings_from_the_released_app_survive_the_keep_editor() {
        #[derive(Deserialize)]
        struct Released {
            rows: BTreeMap<String, String>,
            market: serde_json::Value,
            settings: Settings,
        }
        #[derive(Deserialize)]
        struct Settings {
            plan: ProtectionPlan,
            keep_copies: u32,
        }
        let released: Released = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/keep-settings/released.json"
        ))
        .unwrap();
        let market: MarketData = serde_json::from_value(released.market).unwrap();
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        for (key, raw) in &released.rows {
            db.set_setting(key, raw).unwrap();
        }
        let rows = || -> BTreeMap<String, String> {
            [KEY, RESERVE_COPIES]
                .into_iter()
                .map(|key| (key.into(), db.get_setting(key).unwrap().unwrap()))
                .collect()
        };
        let read = keep_settings(&db).unwrap();
        assert_eq!(read.plan.as_ref(), Some(&released.settings.plan));
        assert_eq!(read.keep_copies, Some(released.settings.keep_copies));
        assert_eq!(rows(), released.rows, "reading changes nothing");

        // Save without an edit: the plan goes back as it was read.
        save_keep_rules(&db, &market, read.plan.as_ref(), None, None).unwrap();
        assert_eq!(rows(), released.rows);

        // One edit moves that value alone.
        save_keep_rules(&db, &market, read.plan.as_ref(), Some(3), None).unwrap();
        let mut edited = released.rows.clone();
        edited.insert(RESERVE_COPIES.into(), "3".into());
        assert_eq!(rows(), edited);
        let mut plan = released.settings.plan;
        plan.reserves.insert("akbolto_prime_receiver".into(), 1);
        save_keep_rules(&db, &market, Some(&plan), None, None).unwrap();
        assert_eq!(ProtectionPlan::load(&db).unwrap(), plan);
        assert_eq!(reserve_copies(&db), Ok(3));
    }

    /// A set the player is building loses a part in the market data. The saved
    /// goal goes on being kept, so it must not stop the player from keeping
    /// more of everything else.
    #[test]
    fn a_saved_goal_that_stopped_resolving_does_not_block_other_rules() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market: MarketData = serde_json::from_value(serde_json::json!({
            "items": { "barrel": {}, "spare": {} },
            "path_to_info": { "/Lotus/Spare": { "name": "Spare", "slug": "spare" } },
            "set_to_parts": {
                "test_set": { "parts": [{ "slug": "dropped_part", "quantity": 1 }] },
                "other_set": { "parts": [{ "slug": "dropped_part", "quantity": 1 }] }
            }
        }))
        .unwrap();
        db.set_setting(KEY, r#"{"reserves":{},"goal":"test_set"}"#)
            .unwrap();
        db.insert_snapshot(
            "memory",
            None,
            None,
            &[crate::persistence::SnapshotItem {
                slug: "/Lotus/Spare".into(),
                count: 9,
                leveled: 0,
            }],
        )
        .unwrap();
        let plan = |goal: &str| ProtectionPlan {
            reserves: BTreeMap::from([("spare".into(), 3)]),
            goal: Some(goal.into()),
        };
        save_keep_rules(&db, &market, Some(&plan("test_set")), Some(2), None).unwrap();
        assert_eq!(ProtectionPlan::load(&db).unwrap(), plan("test_set"));
        assert_eq!(reserve_copies(&db), Ok(2));

        // Listing stays paused, for items the goal does not name too.
        let orders = Ok(serde_json::json!({"data":{"sell":[],"buy":[]}}));
        let held = state(&db, &market, orders, &Default::default(), vec![]).unwrap();
        assert!(held.goal_unresolved);
        assert_eq!(held.items["spare"].available, None);

        // Choosing a goal that cannot be worked out is still refused.
        assert!(save_keep_rules(&db, &market, Some(&plan("other_set")), Some(5), None).is_err());
        assert_eq!(ProtectionPlan::load(&db).unwrap(), plan("test_set"));
        assert_eq!(reserve_copies(&db), Ok(2));
        db.set_setting(KEY, r#"{"reserves":{},"goal":null}"#)
            .unwrap();
        assert!(save_keep_rules(&db, &market, Some(&plan("test_set")), None, None).is_err());
    }

    #[test]
    fn an_unreadable_keep_setting_does_not_hide_the_other() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let plan = ProtectionPlan {
            reserves: BTreeMap::from([("barrel".into(), 3)]),
            goal: Some("test_set".into()),
        };
        let read = |plan: &Option<ProtectionPlan>, keep_copies, keep_ranked| {
            Ok(KeepSettings {
                plan: plan.clone(),
                keep_copies,
                keep_ranked,
            })
        };
        assert_eq!(
            keep_settings(&db),
            read(&Some(ProtectionPlan::default()), Some(0), Some(false))
        );
        db.set_setting(KEY, &serde_json::to_string(&plan).unwrap())
            .unwrap();
        db.set_setting(RESERVE_COPIES, "bad").unwrap();
        assert_eq!(keep_settings(&db), read(&Some(plan), None, Some(false)));
        db.set_setting(KEY, "{bad").unwrap();
        db.set_setting(RESERVE_COPIES, "2").unwrap();
        db.set_setting(RESERVE_RANKED, "bad").unwrap();
        assert_eq!(keep_settings(&db), read(&None, Some(2), None));
        db.set_setting(RESERVE_RANKED, "true").unwrap();
        assert_eq!(keep_settings(&db), read(&None, Some(2), Some(true)));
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
        // None of these may read as 0 in the Sell table, as protected in this
        // check, or as 2 in the webview.
        for raw in ["", "-1", "+3", "2abc", "1.5", "1e3", "-1e+23", "inf", "bad"] {
            db.set_setting(RESERVE_COPIES, raw).unwrap();
            assert!(reserve_copies(&db).is_err(), "{raw:?}");
            assert!(ProtectionPlan::default().active(&db).is_err(), "{raw:?}");
        }
        assert!(keep_every(&db, MAX_PROTECTED + 1).is_err());
        assert!(
            reserve_copies(&db).is_err(),
            "a refused write leaves the row alone"
        );
        keep_every(&db, 4).unwrap();
        assert_eq!(reserve_copies(&db), Ok(4));
    }

    /// One spare top-rank arcane, the player keeping one copy of every item.
    fn one_ranked_spare() -> (Db, MarketData) {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market = serde_json::from_value(serde_json::json!({
            "items": { "arcane_energize": { "ranked": { "rank": 5 }, "tags": ["arcane_enhancement"] } },
            "path_to_info": { "/Lotus/Arcane": { "name": "Arcane Energize", "slug": "arcane_energize" } }
        }))
        .unwrap();
        db.set_setting(RESERVE_COPIES, "1").unwrap();
        db.record_snapshot(
            "memory",
            None,
            &[],
            &[crate::persistence::SnapshotRank {
                slug: "/Lotus/Arcane".into(),
                rank: 5,
                count: 1,
                in_use: 0,
            }],
        )
        .unwrap();
        (db, market)
    }

    #[test]
    fn keeping_ranked_copies_is_off_until_chosen_and_never_guessed() {
        let (db, market) = one_ranked_spare();
        let read = || {
            let orders = Ok(serde_json::json!({"data":{"sell":[],"buy":[]}}));
            state(&db, &market, orders, &Default::default(), vec![])
        };
        let free =
            || read().map(|state| (state.keep_ranked, state.rows["arcane_energize||5"].free));
        // A player from an older build has no such row: the spare is offered
        // as before, and saving other rules stores no choice for them.
        assert_eq!(free(), Ok((false, Some(1))));
        save_keep_rules(&db, &market, None, Some(1), None).unwrap();
        assert_eq!(db.get_setting(RESERVE_RANKED).unwrap(), None);
        save_keep_rules(&db, &market, None, None, Some(true)).unwrap();
        assert_eq!(free(), Ok((true, Some(0))));
        assert_eq!(reserve_copies(&db), Ok(1));
        save_keep_rules(&db, &market, None, None, Some(false)).unwrap();
        assert_eq!(free(), Ok((false, Some(1))));
        // Unreadable is neither on nor off: nothing is offered or listed.
        for raw in ["", "1", "TRUE", "bad"] {
            db.set_setting(RESERVE_RANKED, raw).unwrap();
            assert!(read().is_err(), "{raw:?}");
            assert!(ProtectionPlan::default().active(&db).is_err(), "{raw:?}");
            assert!(
                market.latest_holdings(&db, Some(vec![])).is_err(),
                "{raw:?}"
            );
        }
        save_keep_rules(&db, &market, None, None, Some(true)).unwrap();
        assert_eq!(free(), Ok((true, Some(0))));
    }

    #[test]
    fn a_refused_save_leaves_the_ranked_choice_alone() {
        let (db, market) = one_ranked_spare();
        assert!(save_keep_rules(&db, &market, None, Some(MAX_PROTECTED + 1), Some(true)).is_err());
        assert_eq!(reserve_ranked(&db), Ok(false));
    }

    fn one_sell() -> Vec<Listing> {
        vec![Listing {
            id: "o".into(),
            slug: "arcane_energize".into(),
            subtype: None,
            rank: Some(5),
            quantity: 1,
            created_at: None,
        }]
    }

    fn unlocked_as(username: &str) -> wfm_trading::orders::listing::Unlocked {
        wfm_trading::orders::listing::Unlocked {
            jwt: "jwt.header.body.sig".into(),
            username: username.into(),
            ingame_name: None,
            platform: "pc".into(),
            catalog: std::sync::Arc::default(),
            id_to_item: std::sync::Arc::default(),
        }
    }

    fn session_as(username: &str) -> WfmSession {
        let path =
            std::env::temp_dir().join(format!("protection-{username}-{}.enc", std::process::id()));
        let session = WfmSession::for_test(path);
        session.debug_set_unlocked(unlocked_as(username));
        session
    }

    #[test]
    fn the_tray_reads_only_the_orders_read_for_the_current_sign_in() {
        let book = || {
            sell_book(
                &serde_json::json!({"data":[{"id":"o","itemId":"arcane","type":"sell","platinum":40,
                "quantity":1,"rank":5,"item":{"slug":"arcane_energize"}}]}),
            )
            .unwrap()
        };
        let session = session_as("tray-reads-a");
        assert_eq!(signed_in_orders(&session), None);
        let a = session.require_signed_in().unwrap();
        a.reads.start_read().keep(book());
        assert_eq!(signed_in_orders(&session), Some(one_sell()));

        session.debug_set_unlocked(unlocked_as("tray-reads-b"));
        assert_eq!(signed_in_orders(&session), None);
        // A's read finishing after the sign-in as B.
        a.reads.start_read().keep(book());
        assert_eq!(signed_in_orders(&session), None);

        let b = session.require_signed_in().unwrap();
        b.reads.start_read().keep(book());
        assert_eq!(signed_in_orders(&session), Some(one_sell()));
    }

    #[test]
    fn the_tray_takes_no_read_with_an_order_left_out() {
        let session = session_as("tray-partial");
        let reads = &session.require_signed_in().unwrap().reads;
        let mut book = sell_book(&serde_json::json!({"data":[
            {"id":"o","itemId":"arcane","type":"sell","platinum":40,"quantity":1,"rank":5,
                "item":{"slug":"arcane_energize"}},
            {"id":"lost","itemId":"unknown","type":"sell","platinum":40,"quantity":1}
        ]}))
        .unwrap();
        assert_eq!(book.left_out.len(), 1);
        reads.start_read().keep(book.clone());
        assert_eq!(signed_in_orders(&session), None);
        book.left_out.clear();
        reads.start_read().keep(book);
        assert_eq!(signed_in_orders(&session), Some(one_sell()));
    }

    #[test]
    fn a_read_with_an_order_left_out_leaves_the_tray_the_last_whole_one() {
        let session = session_as("tray-whole-then-partial");
        let reads = &session.require_signed_in().unwrap().reads;
        let whole = sell_book(&serde_json::json!({"data":[
            {"id":"o","itemId":"arcane","type":"sell","platinum":40,"quantity":1,"rank":5,
                "item":{"slug":"arcane_energize"}}
        ]}))
        .unwrap();
        reads.start_read().keep(whole);
        let partial = sell_book(&serde_json::json!({"data":[
            {"id":"o","itemId":"arcane","type":"sell","platinum":40,"quantity":1,"rank":5,
                "item":{"slug":"arcane_energize"}},
            {"id":"new","itemId":"unknown","type":"sell","platinum":40,"quantity":1}
        ]}))
        .unwrap();
        reads.start_read().keep(partial.clone());

        assert_eq!(signed_in_orders(&session), Some(one_sell()));
        assert_eq!(
            reads.orders(RECENT_ORDERS).as_deref(),
            Some(&partial),
            "the trade check still sees the newest read"
        );
    }
}
