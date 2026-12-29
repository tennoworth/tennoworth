//! Which owned rows can be listed or protected, and how many copies each may
//! offer. One owner for the question every listing surface asks: the Sell
//! view, the review, the Keep editor and the native send check all read
//! [`holdings`], so a view cannot offer what the send check refuses.
//!
//! Pure: the desktop gathers the scan's rows, the keep settings, the recipes
//! and the account's orders, and calls it; the browser preview calls it the
//! same way through `market-domain-wasm`.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

mod verdict;
pub use verdict::{
    evidence, Evidence, EvidenceFacts, Gap, ListingsChecked, OrderQuantity, QuantityKind,
    TradeWindow, TradedCopies, ORDER_CLOCK_SKEW_MS, SCAN_TRUSTED_MS,
};

/// One owned row, keyed as the Sell view keys it (`inventory::owned_key`).
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct HeldRow {
    pub key: String,
    pub slug: String,
    #[serde(default)]
    pub subtype: Option<String>,
    /// Set on ranked copies above rank 0.
    #[serde(default)]
    pub rank: Option<u32>,
    pub count: u32,
    /// Unranked copies that carry progress and cannot be traded.
    #[serde(default)]
    pub leveled: u32,
    /// Ranked copies a loadout equips, or whose use the scan could not rule out.
    #[serde(default)]
    pub in_use: u32,
}

/// What the market snapshot says about one item. An item absent from
/// [`HoldingsInput::items`] is not on the market.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct ItemFacts {
    /// The variants priced apart (a fish's sizes, a part's versions).
    #[serde(default)]
    pub subtypes: Vec<String>,
    /// The one rank above 0 the snapshot prices.
    #[serde(default)]
    pub priced_rank: Option<u32>,
    /// A mod or arcane: the scan misses its rank-0 copies kept in `Upgrades`,
    /// so a listing at rank 0 is never judged against it. Unlike the facts
    /// below, false is the side that judges, so a producer that cannot tell
    /// must also leave `scanned` false.
    #[serde(default)]
    pub ranked: bool,
    /// The scan reads the section the game keeps it in
    /// (`inventory::scan_reads`): false for Ayatan sculptures and every other
    /// item its market tags place outside, whose listings are never judged.
    #[serde(default)]
    pub scanned: bool,
    /// A DE path names it, so the scan can put a count against it: a complete
    /// scan without one found none (`inventory::absent_means_none`).
    #[serde(default)]
    pub named: bool,
}

impl ItemFacts {
    /// From a snapshot item: its variants priced apart and its `ranked` tier.
    /// That tier's rank is the priced one only above 0; a rank that is not a
    /// whole number prices nothing apart.
    pub fn from_snapshot(subtypes: Vec<String>, ranked: Option<&serde_json::Value>) -> Self {
        Self {
            subtypes,
            ranked: ranked.is_some_and(|tier| !tier.is_null()),
            scanned: false,
            named: false,
            priced_rank: ranked
                .and_then(|tier| tier.get("rank"))
                .and_then(serde_json::Value::as_u64)
                .and_then(|rank| u32::try_from(rank).ok())
                .filter(|rank| *rank > 0),
        }
    }
}

/// A snapshot item as the webview holds it, for [`row_identities`].
#[derive(Debug, Clone, Default, Deserialize, Serialize, TS)]
pub struct SnapshotTiers {
    #[serde(default)]
    pub subtypes: Vec<String>,
    #[serde(default)]
    #[ts(type = "unknown")]
    pub ranked: Option<serde_json::Value>,
}

/// An owned row, by what decides its identity.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct IdentityRow {
    pub slug: String,
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default)]
    pub rank: Option<u32>,
}

/// Rows to name, and the snapshot items they may be; a slug missing from
/// `items` is off the market.
#[derive(Debug, Clone, Deserialize, Serialize, TS)]
pub struct IdentityRequest {
    pub rows: Vec<IdentityRow>,
    pub items: BTreeMap<String, SnapshotTiers>,
}

/// Each row's [`Identity`] before holdings have answered: the webview counts
/// only listable rows as having copies it does not know yet.
pub fn row_identities(request: &IdentityRequest) -> Vec<Identity> {
    let items: BTreeMap<String, ItemFacts> = request
        .items
        .iter()
        .map(|(slug, tiers)| {
            (
                slug.clone(),
                ItemFacts::from_snapshot(tiers.subtypes.clone(), tiers.ranked.as_ref()),
            )
        })
        .collect();
    request
        .rows
        .iter()
        .map(|row| row_identity(&items, &row.slug, row.subtype.as_deref(), row.rank))
        .collect()
}

/// A set's recipe. `error` says why it does not resolve whole; `parts` then
/// holds the parts the market still names.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct Recipe {
    pub parts: BTreeMap<String, u32>,
    #[serde(default)]
    pub error: Option<String>,
}

/// The player's keep rules.
#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct Keep {
    /// Copies of every unranked item kept back.
    #[serde(default)]
    pub reserve_copies: u32,
    /// Whether as many ranked copies of each mod and arcane are kept as well,
    /// all ranks above 0 together and apart from the unranked ones.
    #[serde(default)]
    pub ranked: bool,
    /// Unranked copies of a named item kept back on top of the leveled ones.
    #[serde(default)]
    pub reserves: BTreeMap<String, u32>,
    /// A set whose recipe's parts are kept back.
    #[serde(default)]
    pub goal: Option<String>,
}

/// One of the account's open sell orders.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct Listing {
    /// The market's order id, which [`Holdings::orders`] keys its verdicts
    /// by. A listing without one (a batch's projected send) gets none.
    #[serde(default)]
    pub id: String,
    pub slug: String,
    #[serde(default)]
    pub subtype: Option<String>,
    /// Above 0 only: holdings keeps rank-0 copies with the unranked ones, as
    /// the scan does.
    #[serde(default)]
    pub rank: Option<u32>,
    pub quantity: u32,
    /// When the market says the order was created, epoch ms. Never when it
    /// last changed: every reprice moves that.
    #[serde(default)]
    pub created_at: Option<i64>,
}

/// A listing a batch would send. Each replaces the account's own order with
/// the same slug, subtype and rank.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct Send {
    pub slug: String,
    #[serde(default)]
    pub subtype: Option<String>,
    #[serde(default)]
    pub rank: Option<u32>,
    pub quantity: u32,
}

/// Whose rows these are.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum Scan {
    /// No scan was recorded: nothing can be placed.
    Missing,
    /// The latest recorded game scan.
    Latest,
    /// Rows the view shows that are not the latest scan's: estimates only.
    Unverified,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct HoldingsInput {
    pub rows: Vec<HeldRow>,
    pub items: BTreeMap<String, ItemFacts>,
    /// Every set the goal or an open order names.
    #[serde(default)]
    pub recipes: BTreeMap<String, Recipe>,
    #[serde(default)]
    pub keep: Keep,
    /// What the trades since the scan moved (`Db::trades_since_scan`).
    #[serde(default)]
    pub window: TradeWindow,
    /// `None` when the orders could not be read; `orders_error` says why.
    #[serde(default)]
    pub orders: Option<Vec<Listing>>,
    #[serde(default)]
    pub orders_error: Option<String>,
    pub scan: Scan,
    /// Each order's quantity in the account's order book as last read before
    /// the scan's walk began, by order id; `None` when no such read is kept.
    #[serde(default)]
    pub book_at_scan: Option<BTreeMap<String, u32>>,
    /// When the scan's walk began, epoch ms: with no `book_at_scan`, an order
    /// created after it may list copies the scan never saw.
    #[serde(default)]
    pub started_at: Option<i64>,
    /// Whether the scan still says what the player owns.
    #[serde(default)]
    pub evidence: Evidence,
    /// Inventory entries the scan saw that resolve to no slug, such as a relic
    /// newer than the bundled catalogue; `None` when that is unknown, as for a
    /// scan restored from disk. An entry that resolves to an item off the
    /// market is named and does not count. Any count leaves absent items
    /// unknown, which is all a relic's absence rests on.
    #[serde(default)]
    pub unresolved: Option<u32>,
}

/// The copies of one item (or one rank of it) and where they go.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct Allocation {
    pub owned: u32,
    pub protected: u32,
    /// Local protection only; never authorizes posting without current orders.
    pub estimated: Option<u32>,
    pub listed: Option<u32>,
    pub available: Option<u32>,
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
    }
}

#[cfg(test)]
impl Allocation {
    /// Kept and listed copies the scan does not hold.
    fn over_owned(&self) -> bool {
        self.protected.saturating_add(self.listed.unwrap_or(0)) > self.owned
    }
}

/// Whether the holdings conflict for sure, and whether they may. Keeping
/// more than the scan holds is the keep rules' own conflict; a listing past
/// what is owned is its order's verdict, so the Keep status says what My
/// orders and the trade check say: sure where the verdict is certain, one to
/// check where it has a kind it cannot vouch for, nothing where it has none.
/// An item the market does not know cannot be listed, so keeping more of it
/// than is held is nothing to review.
fn conflicts(
    items: &BTreeMap<String, Allocation>,
    known: impl Fn(&str) -> bool,
    ranked: &BTreeMap<String, BTreeMap<u32, Allocation>>,
    orders: &BTreeMap<String, OrderQuantity>,
) -> (bool, bool) {
    let keeps_over = items
        .iter()
        .filter(|(slug, _)| known(slug))
        .map(|(_, row)| row)
        .chain(ranked.values().flat_map(BTreeMap::values))
        .any(|row| row.protected > row.owned);
    let judged = || orders.values().filter(|order| order.kind.is_some());
    let sure = keeps_over || judged().any(|order| order.certain);
    (sure, !sure && judged().next().is_some())
}

/// Whether a row can be offered for listing, and if not, why.
#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq, TS)]
#[serde(rename_all = "snake_case")]
pub enum Identity {
    Listable,
    Set,
    Relic,
    NotInMarket,
    /// Ranked copies at a rank the market does not price.
    UnpricedRank,
    /// A subtype that is not a variant priced apart (a relic refinement).
    UnpricedVariant,
    /// The market sells the item in variants and nothing says which this is.
    UnknownVariant,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct RowHolding {
    pub slug: String,
    /// Set on ranked copies: the allocation is that rank's.
    pub rank: Option<u32>,
    pub identity: Identity,
    /// This row's share of the allocation's `estimated`, for guidance.
    pub estimated: Option<u32>,
    /// This row's share of the allocation's `available`: the copies a send
    /// may add to the row's own order. `None` when that is unknown.
    pub free: Option<u32>,
    /// Copies on this row's own order, which a send replaces. `None` when the
    /// orders are unread.
    pub own_listed: Option<u32>,
}

/// Something the player should know. [`Issue::message`] words it.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Issue {
    /// The goal's recipe does not resolve whole.
    Goal {
        message: String,
    },
    /// The orders could not be read or understood.
    Orders {
        message: String,
    },
    NoScan,
    /// Kept copies of an allocation exceed the copies held. A listing past
    /// them is its order's verdict to report, never an issue here.
    OverOwned {
        slug: String,
        rank: Option<u32>,
    },
    /// Copies kept of an item the scan does not hold.
    MissingProtected {
        slug: String,
        count: u32,
    },
    /// A rule for an item the market data dropped. Nothing of it can be
    /// listed, so there is nothing to review; the rule holds again when the
    /// item returns.
    NotOnMarket {
        slug: String,
        count: u32,
    },
}

impl Issue {
    pub fn message(&self) -> String {
        match self {
            Self::Goal { message } | Self::Orders { message } => message.clone(),
            Self::NoScan => "Scan inventory before allocating copies.".into(),
            Self::OverOwned { slug, rank: None } => {
                format!("{slug}: kept copies exceed the current inventory; review what you keep.")
            }
            Self::OverOwned {
                slug,
                rank: Some(rank),
            } => format!("{slug} rank {rank}: copies in use exceed the current inventory."),
            Self::MissingProtected { slug, count } => {
                format!("{slug}: {count} kept copies are not present in the confirmed inventory.")
            }
            Self::NotOnMarket { slug, count } => {
                format!("{slug}: not on the market now. Your rule to keep {count} stays saved.")
            }
        }
    }
}

/// An own order that lists copies it cannot sell alongside the account's
/// other orders: on its own it fits the copies the scan can trade, but not
/// the ones left once kept copies and the item's other listings (a set
/// listing's parts among them) are set aside.
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct KeptListing {
    pub slug: String,
    pub subtype: Option<String>,
    /// Set for an order of ranked copies.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rank: Option<u32>,
    pub listed: u32,
    /// The most this order can list and leave every kept copy and every
    /// other listing alone.
    pub fits: u32,
    /// The item's listings together list more copies than the scan can
    /// trade, kept copies aside: which listing to lower is the player's call,
    /// so nothing offers a one-click cut.
    pub overlisted: bool,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq, TS)]
pub struct Holdings {
    /// Unranked copies by slug, a fish's sizes together.
    pub items: BTreeMap<String, Allocation>,
    /// Ranked copies by slug and rank.
    pub ranked: BTreeMap<String, BTreeMap<u32, Allocation>>,
    /// Each row by its key.
    pub rows: BTreeMap<String, RowHolding>,
    /// Slugs the Keep editor can protect: unranked market items, a fish by
    /// its item rather than its sizes.
    pub protectable: Vec<String>,
    /// Whether any allocation keeps more copies than the scan holds, or an
    /// order's verdict is certain ([`OrderQuantity::certain`]).
    pub conflicts: bool,
    /// Whether some order has a verdict the app cannot vouch for: one the
    /// player may want to check. False whenever `conflicts` is true.
    pub may_conflict: bool,
    /// Whether there are listings but no order could be measured against
    /// the scan (no evidence, or a listing that cannot be placed): the Keep
    /// status must not read that as "nothing wrong".
    pub listings_unchecked: bool,
    /// Why `listings_unchecked`, when the scan's evidence says (the game
    /// says the inventory changed since it, say); `None` for listings the
    /// app could not place.
    pub unchecked_why: Option<Gap>,
    /// How many listings the scan measured, of those it could: fewer means
    /// some were made or raised since it, and the Keep status must say so
    /// rather than call the listings checked.
    pub listings_checked: ListingsChecked,
    /// The goal's recipe does not resolve whole: estimates keep the parts it
    /// still names, and nothing is available.
    pub goal_unresolved: bool,
    pub issues: Vec<Issue>,
    /// Listable rows whose copies could not be placed.
    pub unknown: u32,
    /// Listable rows placed without current orders.
    pub unchecked: u32,
    /// Own orders that list kept copies, which the order verdicts read.
    /// Empty while the goal is unresolved. Not sent: [`Holdings::orders`]
    /// is every reader's answer.
    #[serde(skip)]
    #[ts(skip)]
    pub kept_listings: Vec<KeptListing>,
    /// Each own order's quantity against the scan, by order id. Empty while
    /// the orders are unread, and when any listing cannot be placed (a set
    /// whose recipe does not resolve): a reader shows that as unchecked, not
    /// as nothing wrong.
    pub orders: BTreeMap<String, OrderQuantity>,
    /// Copies on each own set order, by set slug. A scan holds a set only as
    /// its parts, so no row carries them, but a send for the set replaces
    /// the order and must keep them. An order that lists kept copies counts
    /// only the copies that fit beside what is kept.
    pub own_sets: BTreeMap<String, u32>,
}

fn is_set(slug: &str) -> bool {
    slug.ends_with("_set")
}

fn is_relic(slug: &str) -> bool {
    slug.ends_with("_relic")
}

fn priced_variant(items: &BTreeMap<String, ItemFacts>, slug: &str, subtype: &str) -> bool {
    items
        .get(slug)
        .is_some_and(|item| item.subtypes.iter().any(|s| s == subtype))
}

fn identity(input: &HoldingsInput, row: &HeldRow) -> Identity {
    row_identity(&input.items, &row.slug, row.subtype.as_deref(), row.rank)
}

/// Whether an item the market sells in variants is named without saying which:
/// a listing of it would offer buyers a guess.
fn unnamed_variant(items: &BTreeMap<String, ItemFacts>, slug: &str, subtype: Option<&str>) -> bool {
    subtype.is_none()
        && items
            .get(slug)
            .is_some_and(|item| !item.subtypes.is_empty())
}

/// Whether a row of `slug` at `subtype` and `rank` can be listed, and if
/// not, why.
pub fn row_identity(
    items: &BTreeMap<String, ItemFacts>,
    slug: &str,
    subtype: Option<&str>,
    rank: Option<u32>,
) -> Identity {
    let Some(item) = items.get(slug) else {
        return Identity::NotInMarket;
    };
    if is_set(slug) {
        return Identity::Set;
    }
    if is_relic(slug) {
        return Identity::Relic;
    }
    if let Some(subtype) = subtype {
        if !item.subtypes.iter().any(|s| s == subtype) {
            return Identity::UnpricedVariant;
        }
    }
    if unnamed_variant(items, slug, subtype) {
        return Identity::UnknownVariant;
    }
    match rank {
        Some(rank) if item.priced_rank != Some(rank) => Identity::UnpricedRank,
        _ => Identity::Listable,
    }
}

/// Copies of a row that cannot be traded: leveled or in use, or every copy of
/// an item traded since the scan.
fn unavailable(input: &HoldingsInput, row: &HeldRow) -> u32 {
    if input.window.traded(&row.slug) {
        row.count
    } else if row.rank.is_some() {
        row.in_use.min(row.count)
    } else {
        row.leveled.min(row.count)
    }
}

/// Whether the row counts toward an unranked allocation.
fn allocated_unranked(row: &HeldRow) -> bool {
    row.rank.is_none() && !is_set(&row.slug) && !is_relic(&row.slug)
}

/// Copies already listed: unranked by slug, with set listings expanded into
/// their parts, and ranked by slug and rank. `own` holds each unranked item's
/// own orders without a subtype and `own_variants` its orders for a variant
/// priced apart, by variant - the ones a listing send replaces; a set's stay
/// under the set, which no item row reads.
#[derive(Debug, Default, PartialEq, Eq)]
struct Listed {
    items: BTreeMap<String, u32>,
    own: BTreeMap<String, u32>,
    own_variants: BTreeMap<String, BTreeMap<String, u32>>,
    ranked: BTreeMap<String, BTreeMap<u32, u32>>,
    /// Of `ranked`, the orders a ranked row's send replaces: not an Atragraph
    /// listing, which uses up copies but is another order.
    own_ranked: BTreeMap<String, BTreeMap<u32, u32>>,
}

const LISTED_LIMIT: &str = "Listed quantity exceeds supported limits.";

fn add(value: &mut u32, quantity: u32) -> Result<(), String> {
    *value = value.checked_add(quantity).ok_or(LISTED_LIMIT)?;
    Ok(())
}

fn recipe<'a>(input: &'a HoldingsInput, set: &str) -> Result<&'a BTreeMap<String, u32>, String> {
    match input.recipes.get(set) {
        Some(Recipe { parts, error: None }) if !parts.is_empty() => Ok(parts),
        Some(Recipe {
            error: Some(error), ..
        }) => Err(error.clone()),
        _ => Err(format!(
            "Recipe for {set} is unresolved; keep its protection until reviewed."
        )),
    }
}

/// How many of the item's scanned copies an unranked order can use up. A
/// blueprint listing takes no built part and a crafted one no blueprint, so
/// such an order takes only copies held in its own version: one put up in the
/// wrong version must not hold back the copies it does not describe.
fn copies_taken(input: &HoldingsInput, order: &Listing) -> u32 {
    let version = order
        .subtype
        .as_deref()
        .filter(|s| crate::inventory::is_build_version(s) && !is_set(&order.slug))
        .filter(|s| priced_variant(&input.items, &order.slug, s));
    let Some(version) = version else {
        return order.quantity;
    };
    order.quantity.min(sum(input
        .rows
        .iter()
        .filter(|row| {
            row.rank.is_none() && row.slug == order.slug && row.subtype.as_deref() == Some(version)
        })
        .map(|row| row.count.saturating_sub(unavailable(input, row)))))
}

fn listed(input: &HoldingsInput, orders: &[Listing]) -> Result<Listed, String> {
    let mut listed = Listed::default();
    for order in orders {
        if let Some(rank) = order.rank.filter(|rank| *rank > 0) {
            let own = order.subtype.is_none().then_some(&mut listed.own_ranked);
            for ranks in std::iter::once(&mut listed.ranked).chain(own) {
                let slot = ranks.entry(order.slug.clone()).or_default();
                add(slot.entry(rank).or_default(), order.quantity)?;
            }
            continue;
        }
        // A send replaces the order with its own subtype: none for most
        // items, the variant for one priced apart.
        let own = match order.subtype.as_deref() {
            None => Some(listed.own.entry(order.slug.clone()).or_default()),
            Some(subtype) if priced_variant(&input.items, &order.slug, subtype) => Some(
                listed
                    .own_variants
                    .entry(order.slug.clone())
                    .or_default()
                    .entry(subtype.to_owned())
                    .or_default(),
            ),
            Some(_) => None,
        };
        if let Some(own) = own {
            add(own, order.quantity)?;
        }
        let single = BTreeMap::from([(order.slug.clone(), 1)]);
        let parts = if is_set(&order.slug) {
            recipe(input, &order.slug)?
        } else {
            &single
        };
        let taken = copies_taken(input, order);
        for (part, count) in parts {
            let quantity = taken.checked_mul(*count).ok_or(LISTED_LIMIT)?;
            add(listed.items.entry(part.clone()).or_default(), quantity)?;
        }
    }
    Ok(listed)
}

/// The copies the keep rules hold back per item, and whether the goal's
/// recipe resolved. Without it the goal keeps the parts its recipe still
/// names, for guidance only.
fn requirements(input: &HoldingsInput, issues: &mut Vec<Issue>) -> (BTreeMap<String, u32>, bool) {
    let mut required = input.keep.reserves.clone();
    let Some(goal) = &input.keep.goal else {
        return (required, false);
    };
    let (parts, error) = match input.recipes.get(goal) {
        Some(recipe) => (recipe.parts.clone(), recipe.error.clone()),
        None => (
            BTreeMap::new(),
            Some(format!(
                "Recipe for {goal} is unresolved; keep its protection until reviewed."
            )),
        ),
    };
    let error = error.or_else(|| {
        parts.is_empty().then(|| {
            format!("Recipe for {goal} is unresolved; keep its protection until reviewed.")
        })
    });
    let mut overflow = false;
    for (slug, quantity) in parts {
        let count = required.entry(slug).or_default();
        overflow |= count.checked_add(quantity).is_none();
        *count = count.saturating_add(quantity);
    }
    let error =
        error.or_else(|| overflow.then(|| "Protected quantity exceeds supported limits.".into()));
    match error {
        Some(message) => {
            issues.push(Issue::Goal { message });
            (required, true)
        }
        None => (required, false),
    }
}

/// Ranked copies by item and rank: how many are owned, and how many of those
/// cannot be traded.
type RankedCopies<'a> = BTreeMap<(&'a str, u32), (u32, u32)>;

/// Spare ranked copies kept, by item and rank, empty unless the player keeps
/// ranked copies too. The number then applies to an item's ranked copies on
/// their own, beside the unranked ones it already keeps. Copies in use count
/// toward it first, since the player has those anyway; then the highest rank
/// is kept, which cost the most Endo or duplicates to make.
fn ranked_kept<'a>(keep: &Keep, copies: &RankedCopies<'a>) -> BTreeMap<(&'a str, u32), u32> {
    let mut spares = BTreeMap::new();
    if !keep.ranked {
        return spares;
    }
    let mut left = BTreeMap::<&str, u32>::new();
    for ((slug, _), (_, in_use)) in copies {
        let left = left.entry(*slug).or_insert(keep.reserve_copies);
        *left = left.saturating_sub(*in_use);
    }
    for ((slug, rank), (owned, in_use)) in copies.iter().rev() {
        let left = left.entry(*slug).or_default();
        let kept = owned.saturating_sub(*in_use).min(*left);
        *left -= kept;
        spares.insert((*slug, *rank), kept);
    }
    spares
}

fn sum(values: impl Iterator<Item = u32>) -> u32 {
    values.fold(0, u32::saturating_add)
}

/// Each row's copies, and which rows can be listed or protected.
pub fn holdings(input: &HoldingsInput) -> Holdings {
    let mut issues = Vec::new();
    let (required, goal_unresolved) = requirements(input, &mut issues);
    let listed = match &input.orders {
        Some(orders) => match listed(input, orders) {
            Ok(listed) => Some(listed),
            Err(message) => {
                issues.push(Issue::Orders { message });
                None
            }
        },
        // Estimates from unverified rows never read orders.
        None if input.scan == Scan::Unverified => None,
        None => {
            issues.push(Issue::Orders {
                message: input
                    .orders_error
                    .clone()
                    .unwrap_or_else(|| "Current orders are unavailable.".into()),
            });
            None
        }
    };
    let latest = input.scan == Scan::Latest;
    let missing = input.scan == Scan::Missing;
    if missing {
        issues.push(Issue::NoScan);
    }
    let known = |slug: &str| input.items.contains_key(slug);
    let settle = |row: &mut Allocation| {
        if goal_unresolved || missing {
            row.available = None;
        }
        if missing {
            row.estimated = None;
        }
    };

    let mut ranked_owned = RankedCopies::new();
    for row in &input.rows {
        if let Some(rank) = row.rank {
            let slot = ranked_owned.entry((row.slug.as_str(), rank)).or_default();
            slot.0 = slot.0.saturating_add(row.count);
            slot.1 = slot.1.saturating_add(unavailable(input, row));
        }
    }
    let ranked_kept = ranked_kept(&input.keep, &ranked_owned);

    let mut items = BTreeMap::<String, Allocation>::new();
    let mut unranked = BTreeMap::<&str, (u32, u32)>::new();
    for row in input.rows.iter().filter(|row| allocated_unranked(row)) {
        let slot = unranked.entry(row.slug.as_str()).or_default();
        slot.0 = slot.0.saturating_add(row.count);
        slot.1 = slot.1.saturating_add(unavailable(input, row));
    }
    let unavailable_by_slug: BTreeMap<&str, u32> = unranked
        .iter()
        .map(|(slug, (_, gone))| (*slug, *gone))
        .collect();
    for (slug, (owned, unavailable)) in unranked {
        let mut row = allocate(
            owned,
            unavailable,
            input.keep.reserve_copies,
            required.get(slug).copied().unwrap_or(0),
            listed
                .as_ref()
                .map(|l| l.items.get(slug).copied().unwrap_or(0)),
        );
        settle(&mut row);
        if !known(slug) {
            row.estimated = None;
            row.available = None;
        }
        if known(slug) && row.protected > row.owned {
            issues.push(Issue::OverOwned {
                slug: slug.to_owned(),
                rank: None,
            });
        }
        items.insert(slug.to_owned(), row);
    }
    // Copies kept of an item the latest scan does not hold hold nothing back,
    // but the player is told and nothing of it can be listed.
    if latest || missing {
        for (slug, &count) in &required {
            if count == 0 || items.contains_key(slug) {
                continue;
            }
            if known(slug) {
                issues.push(Issue::MissingProtected {
                    slug: slug.clone(),
                    count,
                });
            }
            items.insert(
                slug.clone(),
                Allocation {
                    owned: 0,
                    protected: count,
                    estimated: (!missing).then_some(0),
                    listed: listed
                        .as_ref()
                        .map(|l| l.items.get(slug).copied().unwrap_or(0)),
                    available: (!missing && !goal_unresolved)
                        .then_some(())
                        .and(listed.as_ref().map(|_| 0)),
                },
            );
        }
    }

    for (slug, &count) in &input.keep.reserves {
        if count > 0 && !known(slug) {
            issues.push(Issue::NotOnMarket {
                slug: slug.clone(),
                count,
            });
        }
    }

    let mut ranked = BTreeMap::<String, BTreeMap<u32, Allocation>>::new();
    for (&(slug, rank), &(owned, in_use)) in &ranked_owned {
        let rank_listed = listed.as_ref().map(|l| {
            l.ranked
                .get(slug)
                .and_then(|ranks| ranks.get(&rank))
                .copied()
                .unwrap_or(0)
        });
        let mut row = allocate(
            owned,
            in_use,
            0,
            ranked_kept.get(&(slug, rank)).copied().unwrap_or(0),
            rank_listed,
        );
        settle(&mut row);
        if !known(slug) {
            row.estimated = None;
            row.available = None;
        }
        if row.protected > row.owned {
            issues.push(Issue::OverOwned {
                slug: slug.to_owned(),
                rank: Some(rank),
            });
        }
        ranked.entry(slug.to_owned()).or_default().insert(rank, row);
    }

    let rows = share(input, listed.as_ref(), &items, &ranked);
    let listable = || {
        rows.values()
            .filter(|row| row.identity == Identity::Listable)
    };
    let unknown =
        u32::try_from(listable().filter(|row| row.estimated.is_none()).count()).unwrap_or(u32::MAX);
    let unchecked =
        u32::try_from(listable().filter(|row| row.free.is_none()).count()).unwrap_or(u32::MAX);
    let protectable: BTreeSet<String> = input
        .rows
        .iter()
        .filter(|row| allocated_unranked(row) && known(&row.slug))
        .map(|row| row.slug.clone())
        .collect();
    // An unresolved goal keeps the parts its recipe still names only until
    // the player reviews it, so no listing is cut to that estimate.
    let kept_listings = listed
        .as_ref()
        .filter(|_| !goal_unresolved)
        .map(|listed| {
            let mut kept = kept(input, listed, &items, &unavailable_by_slug);
            kept.extend(kept_ranked(&ranked, &ranked_owned));
            kept
        })
        .unwrap_or_default();
    // A set order that lists kept copies keeps only what fits: a send at
    // its full quantity would be refused, and the review must not open at
    // a number the check rejects.
    let own_sets = listed
        .as_ref()
        .map(|listed| {
            listed
                .own
                .iter()
                .filter(|(slug, quantity)| is_set(slug) && **quantity > 0)
                .map(|(slug, quantity)| {
                    let fits = kept_listings
                        .iter()
                        .find(|kept| &kept.slug == slug && kept.subtype.is_none())
                        .map_or(*quantity, |kept| kept.fits);
                    (slug.clone(), fits.min(*quantity))
                })
                .collect()
        })
        .unwrap_or_default();
    let orders = listed
        .as_ref()
        .map(|_| verdict::orders(input, &kept_listings, latest))
        .unwrap_or_default();
    let (conflicts, may_conflict) = conflicts(&items, known, &ranked, &orders);
    let listings_unchecked = input.orders.as_ref().is_some_and(|own| !own.is_empty())
        && (matches!(input.evidence, Evidence::None(_)) || orders.is_empty());
    let listings_checked = verdict::checked(input, &orders, latest);
    let unchecked_why = match input.evidence {
        Evidence::None(gap) if listings_unchecked => Some(gap),
        _ => None,
    };
    Holdings {
        items,
        ranked,
        rows,
        protectable: protectable.into_iter().collect(),
        conflicts,
        may_conflict,
        listings_unchecked,
        unchecked_why,
        listings_checked,
        goal_unresolved,
        issues,
        unknown,
        unchecked,
        kept_listings,
        orders,
        own_sets,
    }
}

/// Own unranked orders, sets included, that list copies a keep rule holds
/// or another of the account's listings already takes. One that lists more
/// than the scan can trade on its own is not one: My orders already calls it
/// more than owned. Each order's `fits` assumes the item's other orders stay
/// as listed, so two orders of one item (a fish's sizes) each answer as if
/// the other were not cut: the desktop recomputes against fresh orders before
/// every cut.
fn kept(
    input: &HoldingsInput,
    listed: &Listed,
    items: &BTreeMap<String, Allocation>,
    unavailable: &BTreeMap<&str, u32>,
) -> Vec<KeptListing> {
    let own = listed
        .own
        .iter()
        .map(|(slug, quantity)| (slug, None, *quantity))
        .chain(listed.own_variants.iter().flat_map(|(slug, sizes)| {
            sizes
                .iter()
                .map(move |(size, quantity)| (slug, Some(size), *quantity))
        }));
    own.filter(|(_, _, quantity)| *quantity > 0)
        .filter_map(|(slug, subtype, quantity)| {
            // The copies one listed copy takes: a set's parts, or the item.
            let single = BTreeMap::from([(slug.clone(), 1)]);
            let parts = if is_set(slug) {
                recipe(input, slug).ok()?
            } else {
                &single
            };
            let (mut fits, mut room, mut alone) = (u32::MAX, u32::MAX, u32::MAX);
            for (part, count) in parts {
                let count = (*count).max(1);
                let allocation = items.get(part)?;
                let others = allocation
                    .listed?
                    .saturating_sub(quantity.checked_mul(count)?);
                let tradeable = allocation
                    .owned
                    .saturating_sub(unavailable.get(part.as_str()).copied().unwrap_or(0));
                fits = fits.min(
                    allocation
                        .owned
                        .saturating_sub(allocation.protected)
                        .saturating_sub(others)
                        / count,
                );
                room = room.min(tradeable.saturating_sub(others) / count);
                alone = alone.min(tradeable / count);
            }
            let overlisted = quantity > room;
            (quantity > fits && quantity <= alone).then(|| KeptListing {
                slug: slug.clone(),
                subtype: subtype.cloned(),
                rank: None,
                listed: quantity,
                fits: fits.min(room),
                overlisted,
            })
        })
        .collect()
}

/// Own orders of ranked copies that list spares the keep number holds: they
/// fit the copies not in use, but not the ones left beside what is kept.
fn kept_ranked(
    ranked: &BTreeMap<String, BTreeMap<u32, Allocation>>,
    copies: &RankedCopies,
) -> Vec<KeptListing> {
    ranked
        .iter()
        .flat_map(|(slug, ranks)| ranks.iter().map(move |(rank, row)| (slug, *rank, row)))
        .filter_map(|(slug, rank, row)| {
            let (_, in_use) = copies.get(&(slug.as_str(), rank))?;
            let listed = row.listed?;
            let fits = row.owned.saturating_sub(row.protected);
            (listed > fits && listed <= row.owned.saturating_sub(*in_use)).then(|| KeptListing {
                slug: slug.clone(),
                subtype: None,
                rank: Some(rank),
                listed,
                fits,
                overlisted: false,
            })
        })
        .collect()
}

/// Rows that share an allocation (a fish's sizes) take from it in key order.
/// Each takes no more than its own tradeable copies less its own listing, so
/// a row plus its own order never exceeds the copies it holds.
fn share(
    input: &HoldingsInput,
    listed: Option<&Listed>,
    items: &BTreeMap<String, Allocation>,
    ranked: &BTreeMap<String, BTreeMap<u32, Allocation>>,
) -> BTreeMap<String, RowHolding> {
    // Rows that share an allocation take from it in turn, so the order decides
    // who gets the free copies. A fish's largest size, its most valuable, goes
    // first, and a keep rule holds back the cheapest. Key order put the large
    // size first under one fish naming and last under the other.
    let size = |row: &HeldRow| {
        row.subtype
            .as_deref()
            .and_then(crate::inventory::fish_size_index)
    };
    let mut sorted: Vec<&HeldRow> = input.rows.iter().collect();
    sorted.sort_by(|a, b| {
        (a.slug.as_str(), a.rank)
            .cmp(&(b.slug.as_str(), b.rank))
            .then(size(b).cmp(&size(a)))
            .then(a.key.cmp(&b.key))
    });
    // What is left of each allocation's (available, estimated).
    let mut left = BTreeMap::<(&str, Option<u32>), (Option<u32>, Option<u32>)>::new();
    let mut out = BTreeMap::new();
    for row in sorted {
        let identity = identity(input, row);
        let own_listed = listed.map(|l| match (row.rank, row.subtype.as_deref()) {
            (Some(rank), _) => l
                .own_ranked
                .get(&row.slug)
                .and_then(|ranks| ranks.get(&rank))
                .copied()
                .unwrap_or(0),
            (None, None) => l.own.get(&row.slug).copied().unwrap_or(0),
            (None, Some(subtype)) => l
                .own_variants
                .get(&row.slug)
                .and_then(|sizes| sizes.get(subtype))
                .copied()
                .unwrap_or(0),
        });
        let (free, estimated) = if identity == Identity::Listable {
            let allocation = match row.rank {
                Some(rank) => ranked.get(&row.slug).and_then(|ranks| ranks.get(&rank)),
                None => items.get(&row.slug),
            };
            let slot = left
                .entry((row.slug.as_str(), row.rank))
                .or_insert_with(|| allocation.map_or((None, None), |a| (a.available, a.estimated)));
            let tradeable = row.count.saturating_sub(unavailable(input, row));
            let free = slot
                .0
                .map(|remaining| remaining.min(tradeable.saturating_sub(own_listed.unwrap_or(0))));
            let estimated = slot.1.map(|remaining| remaining.min(tradeable));
            slot.0 = slot.0.zip(free).map(|(r, f)| r - f);
            slot.1 = slot.1.zip(estimated).map(|(r, e)| r - e);
            (free, estimated)
        } else {
            (Some(0), Some(0))
        };
        out.insert(
            row.key.clone(),
            RowHolding {
                slug: row.slug.clone(),
                rank: row.rank,
                identity,
                estimated,
                free,
                own_listed,
            },
        );
    }
    out
}

/// Why a batch cannot be sent. [`SendRefusal::message`] words it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SendRefusal {
    Orders(String),
    /// A subtype that is not priced apart, or a ranked set.
    Identity,
    /// An item the market sells in variants, sent without saying which.
    UnknownVariant {
        slug: String,
    },
    Recipe(String),
    NoScan,
    NoRankedCopies {
        slug: String,
        rank: u32,
    },
    RankedOver {
        slug: String,
        rank: u32,
    },
    NoInventory {
        slug: String,
    },
    Over {
        slug: String,
    },
    /// More of one variant than that variant's tradeable copies.
    RowOver {
        slug: String,
        subtype: Option<String>,
    },
}

impl SendRefusal {
    pub fn message(&self) -> String {
        match self {
            Self::Orders(message) | Self::Recipe(message) => message.clone(),
            Self::Identity => "Only confirmed items can be listed from here. Review the item identity before listing.".into(),
            Self::UnknownVariant { slug } => format!("{slug}: warframe.market sells this in more than one version (blueprint or crafted, or by size), and the scan does not say which one you have. Scan again and list it from Sell, or list it on warframe.market."),
            Self::NoScan => "Scan inventory before listing.".into(),
            Self::NoRankedCopies { slug, rank } => format!(
                "{slug} rank {rank}: no confirmed ranked copies for this listing. Scan again."
            ),
            Self::RankedOver { slug, rank } => format!("{slug} rank {rank}: the batch would list copies in use, kept or already listed. Scan and review again."),
            Self::NoInventory { slug } => format!("{slug}: no confirmed inventory for this listing."),
            Self::Over { slug } => format!("{slug}: the batch would list kept or already listed copies. Scan and review again."),
            Self::RowOver { slug, subtype } => match subtype {
                Some(subtype) => format!("{slug} ({subtype}): the batch would list more copies than the scan holds. Scan and review again."),
                None => format!("{slug}: the batch would list more copies than the scan holds. Scan and review again."),
            },
        }
    }
}

impl std::fmt::Display for SendRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message())
    }
}

fn rank_of(rank: Option<u32>) -> Option<u32> {
    rank.filter(|rank| *rank > 0)
}

/// [`holdings`] over the orders with `sends` projected in (each send replaces
/// the own order with the same slug, subtype and rank), then each send's
/// checks: its allocation keeps and lists no more than the scan holds, and no
/// send lists more of one row than that row's tradeable copies.
pub fn check_send(input: &HoldingsInput, sends: &[Send]) -> Result<(), SendRefusal> {
    // A fish size's copies are the fish's, so it is checked against the
    // item; a relic refinement has no such count in the scan.
    if sends.iter().any(|send| {
        send.subtype
            .as_deref()
            .is_some_and(|subtype| !priced_variant(&input.items, &send.slug, subtype))
            || (rank_of(send.rank).is_some() && is_set(&send.slug))
    }) {
        return Err(SendRefusal::Identity);
    }
    if let Some(send) = sends
        .iter()
        .find(|send| unnamed_variant(&input.items, &send.slug, send.subtype.as_deref()))
    {
        return Err(SendRefusal::UnknownVariant {
            slug: send.slug.clone(),
        });
    }
    let Some(orders) = &input.orders else {
        return Err(SendRefusal::Orders(
            input
                .orders_error
                .clone()
                .unwrap_or_else(|| "Current orders are unavailable.".into()),
        ));
    };
    let same = |order: &Listing, send: &Send| {
        order.slug == send.slug
            && rank_of(order.rank) == rank_of(send.rank)
            && order.subtype == send.subtype
    };
    let mut projected: Vec<Listing> = orders
        .iter()
        .filter(|order| !sends.iter().any(|send| same(order, send)))
        .cloned()
        .collect();
    projected.extend(sends.iter().map(|send| Listing {
        id: String::new(),
        slug: send.slug.clone(),
        subtype: send.subtype.clone(),
        rank: rank_of(send.rank),
        quantity: send.quantity,
        created_at: None,
    }));
    let projected_input = HoldingsInput {
        orders: Some(projected),
        ..input.clone()
    };
    let state = holdings(&projected_input);
    if input.scan != Scan::Latest {
        return Err(SendRefusal::NoScan);
    }
    for send in sends {
        if let Some(rank) = rank_of(send.rank) {
            let row = state
                .ranked
                .get(&send.slug)
                .and_then(|ranks| ranks.get(&rank))
                .ok_or_else(|| SendRefusal::NoRankedCopies {
                    slug: send.slug.clone(),
                    rank,
                })?;
            if row.available.is_none()
                || row.protected.saturating_add(row.listed.unwrap_or(u32::MAX)) > row.owned
            {
                return Err(SendRefusal::RankedOver {
                    slug: send.slug.clone(),
                    rank,
                });
            }
            continue;
        }
        let single = BTreeMap::from([(send.slug.clone(), 1)]);
        let parts = if is_set(&send.slug) {
            recipe(input, &send.slug).map_err(SendRefusal::Recipe)?
        } else {
            &single
        };
        for slug in parts.keys() {
            let row = state
                .items
                .get(slug)
                .ok_or_else(|| SendRefusal::NoInventory { slug: slug.clone() })?;
            if row.available.is_none()
                || row.protected.saturating_add(row.listed.unwrap_or(u32::MAX)) > row.owned
            {
                return Err(SendRefusal::Over { slug: slug.clone() });
            }
        }
        if !is_set(&send.slug) {
            let tradeable = sum(input
                .rows
                .iter()
                .filter(|row| {
                    row.rank.is_none() && row.slug == send.slug && row.subtype == send.subtype
                })
                .map(|row| row.count.saturating_sub(unavailable(input, row))));
            if send.quantity > tradeable {
                return Err(SendRefusal::RowOver {
                    slug: send.slug.clone(),
                    subtype: send.subtype.clone(),
                });
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    #[derive(Deserialize)]
    struct Case {
        name: String,
        input: HoldingsInput,
        expect: Value,
        today_start: BTreeMap<String, u32>,
        #[serde(default)]
        intended: Vec<String>,
    }

    fn cases() -> Vec<Case> {
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/holdings");
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "json"))
            .collect();
        files.sort();
        assert!(files.len() >= 20, "the holdings fixture lost its cases");
        files
            .iter()
            .map(|path| {
                serde_json::from_str(&std::fs::read_to_string(path).unwrap())
                    .unwrap_or_else(|e| panic!("{}: {e}", path.display()))
            })
            .collect()
    }

    /// Every key the fixture names matches; keys it leaves out are not checked.
    fn matches(name: &str, path: &str, actual: &Value, expected: &Value) {
        match expected {
            Value::Object(fields) => {
                for (key, value) in fields {
                    let got = actual.get(key).unwrap_or(&Value::Null);
                    matches(name, &format!("{path}.{key}"), got, value);
                }
                if let Value::Object(got) = actual {
                    if path.ends_with(".items")
                        || path.ends_with(".rows")
                        || path.ends_with(".ranked")
                    {
                        let extra: Vec<_> =
                            got.keys().filter(|k| !fields.contains_key(*k)).collect();
                        assert!(extra.is_empty(), "{name}: {path} has unexpected {extra:?}");
                    }
                }
            }
            _ => assert_eq!(actual, expected, "{name}: {path}"),
        }
    }

    #[derive(Deserialize)]
    struct MarketTierFixture {
        cases: Vec<MarketTierCase>,
    }

    #[derive(Deserialize)]
    struct MarketTierCase {
        name: String,
        item: SnapshotTiers,
        #[serde(default)]
        subtype: Option<String>,
        #[serde(default)]
        rank: Option<u32>,
        expect: MarketTierExpect,
    }

    #[derive(Deserialize)]
    struct MarketTierExpect {
        #[serde(rename = "pricedVariant")]
        priced_variant: bool,
        #[serde(rename = "rankTier")]
        rank_tier: Option<String>,
        #[serde(rename = "pricedRank")]
        priced_rank: Option<u32>,
        ranked: bool,
    }

    #[test]
    fn market_tier_selection_matches_the_shared_fixture() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/market-tiers/cases.json");
        let fixture: MarketTierFixture = serde_json::from_str(
            &std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display())),
        )
        .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        assert!(!fixture.cases.is_empty());
        for case in fixture.cases {
            let facts =
                ItemFacts::from_snapshot(case.item.subtypes.clone(), case.item.ranked.as_ref());
            assert_eq!(facts.subtypes, case.item.subtypes, "{}", case.name);
            assert_eq!(
                facts.priced_rank, case.expect.priced_rank,
                "{}: priced rank",
                case.name
            );
            assert_eq!(
                facts.ranked, case.expect.ranked,
                "{}: ranked flag",
                case.name
            );
            let mut items = BTreeMap::new();
            items.insert("item".to_string(), facts);
            let priced = case
                .subtype
                .as_deref()
                .is_some_and(|subtype| priced_variant(&items, "item", subtype));
            assert_eq!(
                priced, case.expect.priced_variant,
                "{}: priced variant",
                case.name
            );
            if let Some(subtype) = case.subtype.as_deref() {
                let identity = row_identity(&items, "item", Some(subtype), None);
                assert_eq!(
                    matches!(identity, Identity::Listable),
                    case.expect.priced_variant,
                    "{}: subtype identity {identity:?}",
                    case.name
                );
            }
            let variant = case.item.subtypes.first().map(String::as_str);
            if variant.is_some() {
                assert_eq!(
                    row_identity(&items, "item", None, case.rank),
                    Identity::UnknownVariant,
                    "{}: sold in variants, named without one",
                    case.name
                );
            }
            let identity = row_identity(&items, "item", variant, case.rank);
            let tier = match identity {
                Identity::Listable => Some(if case.rank.unwrap_or(0) == 0 {
                    "entry"
                } else {
                    "ranked"
                }),
                _ => None,
            };
            assert_eq!(
                tier,
                case.expect.rank_tier.as_deref(),
                "{}: rank tier from {identity:?}",
                case.name
            );
        }
    }

    /// The Keep editor tells the player which number applies, so its words and
    /// its note on a covered rule are read from the same cases.
    #[test]
    fn the_larger_keep_number_applies_as_the_editor_says() {
        #[derive(Deserialize)]
        struct Larger {
            cases: Vec<LargerCase>,
        }
        #[derive(Deserialize)]
        struct LargerCase {
            name: String,
            every: u32,
            leveled: u32,
            goal_parts: u32,
            rule: u32,
            kept: u32,
            covered: bool,
        }
        let fixture: Larger = serde_json::from_str(include_str!(
            "../../../tests/fixtures/keep-settings/larger-number.json"
        ))
        .unwrap();
        for case in fixture.cases {
            let kept = |rule| {
                allocate(100, case.leveled, case.every, case.goal_parts + rule, None).protected
            };
            assert_eq!(kept(case.rule), case.kept, "{}", case.name);
            assert_eq!(kept(case.rule) == kept(0), case.covered, "{}", case.name);
        }
    }

    #[test]
    fn a_new_rule_starts_where_native_keeps_the_item_without_a_conflict() {
        #[derive(Deserialize)]
        struct Starts {
            cases: Vec<StartCase>,
        }
        #[derive(Deserialize)]
        struct StartCase {
            name: String,
            every: u32,
            count: u32,
            leveled: u32,
            set_parts: u32,
            traded: bool,
            native: Value,
            start: u32,
        }
        let fixture: Starts = serde_json::from_str(include_str!(
            "../../../tests/fixtures/keep-settings/new-rule-start.json"
        ))
        .unwrap();
        for case in fixture.cases {
            let given = if case.traded {
                serde_json::json!({"part": {"copies": 1}})
            } else {
                serde_json::json!({})
            };
            let answer = |every: u32, rule: u32| {
                let input: HoldingsInput = serde_json::from_value(serde_json::json!({
                    "rows": [{"key": "part|", "slug": "part", "count": case.count, "leveled": case.leveled}],
                    "items": {"part": {}, "test_set": {}},
                    "recipes": {"test_set": {"parts": {"part": case.set_parts}}},
                    "keep": {
                        "reserve_copies": every,
                        "reserves": {"part": rule},
                        "goal": (case.set_parts > 0).then_some("test_set"),
                    },
                    "window": {"given": given},
                    "orders": [],
                    "scan": "latest",
                }))
                .unwrap();
                let held = holdings(&input);
                (held.items["part"].clone(), held.conflicts)
            };
            let (now, _) = answer(case.every, 0);
            assert_eq!(
                serde_json::json!({"owned": now.owned, "protected": now.protected}),
                case.native,
                "{}",
                case.name
            );
            let (kept, conflicts) = answer(case.every, case.start);
            // Copies of every item past what is owned conflicts by itself.
            assert_eq!(conflicts, case.every > now.owned, "{}", case.name);
            if now.protected < now.owned {
                assert_eq!(kept.protected, now.protected + 1, "{}", case.name);
                let (less, _) = answer(case.every, case.start - 1);
                assert_eq!(less.protected, now.protected, "{}", case.name);
                continue;
            }
            assert_eq!(kept.protected, now.protected, "{}", case.name);
            // Lowering Copies of every item to 0 still keeps every copy, and
            // one more would be past the copies owned.
            let (alone, conflicts) = answer(0, case.start);
            assert_eq!(alone.protected, now.owned, "{}", case.name);
            assert!(!conflicts, "{}", case.name);
            assert!(answer(0, case.start + 1).1, "{}", case.name);
        }
    }

    #[test]
    fn holdings_match_the_fixture() {
        for case in cases() {
            let held = holdings(&case.input);
            let mut actual = serde_json::to_value(&held).unwrap();
            // Not sent, but the order verdicts read it, so the cases pin it.
            actual["kept_listings"] = serde_json::to_value(&held.kept_listings).unwrap();
            let mut expected = case.expect.clone();
            let sends = expected.as_object_mut().unwrap().remove("sends");
            matches(&case.name, "", &actual, &expected);
            for check in sends.unwrap().as_array().unwrap() {
                let sends: Vec<Send> = serde_json::from_value(check["send"].clone()).unwrap();
                let ok = check["ok"].as_bool().unwrap();
                let result = check_send(&case.input, &sends);
                assert_eq!(
                    result.is_ok(),
                    ok,
                    "{}: {sends:?} gave {result:?}",
                    case.name
                );
            }
        }
    }

    /// Keeping ranked copies too only ever holds more back: it frees no copy
    /// that was kept without it, ranked or not, listed or not.
    #[test]
    fn keeping_ranked_copies_never_offers_a_copy_kept_without_it() {
        let mut held_more = 0;
        for case in cases() {
            for reserve in [case.input.keep.reserve_copies, 1, 3] {
                let keep = |ranked| {
                    let mut input = case.input.clone();
                    input.keep.reserve_copies = reserve;
                    input.keep.ranked = ranked;
                    let held = holdings(&input);
                    (input, held)
                };
                let ((off, without), (on, with)) = (keep(false), keep(true));
                let name = format!("{}, keeping {reserve}", case.name);
                assert_eq!(with.items, without.items, "{name}: unranked copies");
                for row in &case.input.rows {
                    let (a, b) = (&with.rows[&row.key], &without.rows[&row.key]);
                    assert!(
                        a.free <= b.free && a.estimated <= b.estimated,
                        "{name}: {} offers {:?}, {:?} without",
                        row.key,
                        a.free,
                        b.free
                    );
                    held_more += u32::from(a.free < b.free);
                    for quantity in 1..=row.count.min(6) {
                        let send = [send_of(row, quantity)];
                        assert!(
                            check_send(&on, &send).is_err() || check_send(&off, &send).is_ok(),
                            "{name}: {send:?} is accepted only with ranked copies kept"
                        );
                    }
                }
            }
        }
        assert!(held_more > 0, "no case has a ranked copy to keep");
    }

    fn send_of(row: &HeldRow, quantity: u32) -> Send {
        Send {
            slug: row.slug.clone(),
            subtype: row.subtype.clone(),
            rank: row.rank,
            quantity,
        }
    }

    fn unavailable_copies(input: &HoldingsInput, row: &HeldRow) -> u32 {
        super::unavailable(input, row)
    }

    /// The view offers what the send check accepts, and no more.
    #[test]
    fn what_is_offered_is_what_a_send_may_list() {
        for case in cases() {
            let held = holdings(&case.input);
            let conflicting = |row: &RowHolding| match row.rank {
                Some(rank) => held.ranked[&row.slug][&rank].over_owned(),
                None => held.items[&row.slug].over_owned(),
            };
            // 1. Every listable row at what it offers, together.
            let batch: Vec<(&HeldRow, u32)> = case
                .input
                .rows
                .iter()
                .filter_map(|row| {
                    let holding = &held.rows[&row.key];
                    let offer = holding.free? + holding.own_listed?;
                    (holding.identity == Identity::Listable && offer > 0 && !conflicting(holding))
                        .then_some((row, offer))
                })
                .collect();
            let sends: Vec<Send> = batch.iter().map(|(row, n)| send_of(row, *n)).collect();
            if !sends.is_empty() {
                assert_eq!(
                    check_send(&case.input, &sends),
                    Ok(()),
                    "{}: the full batch",
                    case.name
                );
            }
            // 2. One copy more on any row of it is refused.
            for (i, (row, _)) in batch.iter().enumerate() {
                let mut more = sends.clone();
                more[i].quantity += 1;
                assert!(
                    check_send(&case.input, &more).is_err(),
                    "{}: {} one over",
                    case.name,
                    row.key
                );
            }
            for row in &case.input.rows {
                let holding = &held.rows[&row.key];
                // 3. A row that is not listable offers nothing and cannot be sent.
                if holding.identity != Identity::Listable {
                    assert_eq!(
                        (holding.free, holding.estimated),
                        (Some(0), Some(0)),
                        "{}: {}",
                        case.name,
                        row.key
                    );
                    if !matches!(holding.identity, Identity::Set | Identity::UnpricedRank) {
                        assert!(
                            check_send(&case.input, &[send_of(row, 1)]).is_err(),
                            "{}: {}",
                            case.name,
                            row.key
                        );
                    }
                }
                // 4. A row and its own order never exceed its tradeable copies,
                // unless the listing already did before the app sent anything.
                let tradeable = row.count - unavailable_copies(&case.input, row);
                let over = holding.identity == Identity::Listable && conflicting(holding);
                assert!(
                    over || holding.free.unwrap_or(0) + holding.own_listed.unwrap_or(0)
                        <= tradeable,
                    "{}: {} offers more than it holds",
                    case.name,
                    row.key
                );
                // 5. No row starts lower than develop started it, except the
                // changes the case names.
                if !case.intended.contains(&row.key) {
                    let start = holding.free.unwrap_or(0) + holding.own_listed.unwrap_or(0);
                    let before = case.today_start.get(&row.key).copied().unwrap_or(0);
                    assert!(
                        start >= before,
                        "{}: {} starts at {start}, was {before}",
                        case.name,
                        row.key
                    );
                }
            }
            // 6. A set offered at the copies its parts have free, plus those
            // on its own order, is a send the check accepts: the send replaces
            // the order, so starting at the free copies alone would lower it.
            for (set, own) in &held.own_sets {
                let Some(parts) = case.input.recipes.get(set) else {
                    continue;
                };
                let free = parts
                    .parts
                    .iter()
                    .map(|(part, count)| {
                        let free = case
                            .input
                            .rows
                            .iter()
                            .filter(|row| &row.slug == part)
                            .filter_map(|row| held.rows[&row.key].free)
                            .sum::<u32>();
                        free / count
                    })
                    .min()
                    .unwrap_or(0);
                let send = Send {
                    slug: set.clone(),
                    subtype: None,
                    rank: None,
                    quantity: free + own,
                };
                assert_eq!(
                    check_send(&case.input, &[send]),
                    Ok(()),
                    "{}: {set} at {free} free and {own} listed",
                    case.name
                );
            }
        }
    }
}
