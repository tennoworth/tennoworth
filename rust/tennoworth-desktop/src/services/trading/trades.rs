//! What happens when EE.log confirms a trade: record it in the ledger, tell
//! the user, and - for a SALE, when a WFM login is unlocked and the setting
//! allows - adjust the matching WFM listing so it doesn't keep advertising a
//! copy that just left the inventory ("sold-detection auto-close").
//!
//! The adjustment is deliberately conservative: it only ever DECREASES a
//! listing's quantity by the number sold (deleting it when that reaches
//! zero), only on `sell` orders whose item name matches an item we gave away
//! in a trade where we received plat, and never touches price or visibility.
//! EE.log names a ranked mod with its rank ("Infernum (RARE RANK 0)"), so
//! those adjust the order of that rank. It names an arcane by name alone; when
//! the latest scan found that item at a single rank, the copy traded was at
//! that rank. One found at more than one rank waits for the scan after the
//! sale, which a trade brings forward when automatic scanning is on: if
//! exactly one rank lost exactly the copies given away, they sold at that rank
//! ([`settle_after_scan`]). An item the scan never saw, and every relic
//! refinement or other variant, is never adjusted. A
//! ranked mod that also comes in variants (`regular`/`atragraph`) is matched
//! by its rank alone, since the log names no variant. An item is adjusted only
//! when exactly one matching sell order exists, so listing both variants of
//! one rank leaves both alone.
//!
//! The game has no set item: a prime set leaves as its parts in one trade
//! window. When those parts make a complete set and the user lists that set,
//! the set listing is the one reduced, and the parts' own listings are left
//! alone. Without a set listing the parts adjust their own listings as before.

use crate::services::unix_now;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use tauri::{AppHandle, Emitter, Manager};
use wfm_trading::orders::listing::{
    delete_order, list_user_order_rows, update_order, Unlocked, UpdateRequest,
};

use market_domain::ledger::{trade_lines, ItemDirection, LedgerItem, LedgerLine, LedgerSet};

use crate::game_events::{GameEvent, GameEvents};
use crate::persistence::Db;
use crate::services::diagnostics::{ComponentState, Fault, Problem, ProblemCode};
use crate::services::game_log::eelog::{GapKind, TradeEvent, TradeItem};
use crate::services::game_log::recording::{RecordingState, RecordingStop};
use crate::services::wfm::session::WfmSession;

pub const EVENT_TRADE_DETECTED: &str = "trade-detected";
/// Setting key; "off" disables the WFM adjustment. Anything else (incl.
/// unset) = on - the feature is the point of watching the log.
pub const SETTING_AUTO_CLOSE: &str = "auto-close-sold";

#[derive(Debug, Clone, serde::Serialize)]
pub struct TradeDetected {
    pub id: i64,
    pub trade: TradeEvent,
    /// Listings adjusted: (item name, new quantity or 0 = deleted).
    pub adjusted: Vec<(String, i64)>,
}

/// Display-name → slug over the WFM catalog, lowercase keys. The game prints
/// WFM's own display names ("Primed Flow", "Lith C5 Relic"), so a
/// case-insensitive exact match is the right join; no fuzzy matching, by
/// design (see module doc).
pub fn name_to_slug(unlocked: &Unlocked) -> BTreeMap<String, String> {
    unlocked
        .catalog
        .iter()
        .map(|(slug, c)| (c.display_name.to_lowercase(), slug.clone()))
        .collect()
}

/// What a WFM order identity carries beyond the slug.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// A rank, which EE.log prints for mods and arcanes. A ranked mod with
    /// variants is one too: the rank is what the log can name.
    Ranked,
    /// A refinement or other variant, which EE.log never prints.
    Subtyped,
}

/// Slugs whose WFM order identity includes a rank or variant. Guessing one
/// can decrement a different mod rank or relic refinement than the one the
/// player actually traded, so a sale adjusts these only when the log names it.
/// A rank outweighs variants: the log prints it, and the one-matching-order
/// rule keeps two variants listed at that rank apart.
pub(crate) fn tiered_slugs(unlocked: &Unlocked) -> BTreeMap<String, Tier> {
    unlocked
        .catalog
        .iter()
        .filter_map(|(slug, item)| {
            let tier = if item.max_rank.is_some() {
                Tier::Ranked
            } else if !item.subtypes.is_empty() {
                Tier::Subtyped
            } else {
                return None;
            };
            Some((slug.clone(), tier))
        })
        .collect()
}

/// EE.log names a mod or arcane with its rarity and rank, as in
/// "Infernum (RARE RANK 0)"; other items by name alone. Returns the bare name
/// and the rank when the line has one.
pub fn split_rank(name: &str) -> (&str, Option<u64>) {
    let name = name.trim();
    let parsed = name
        .strip_suffix(')')
        .and_then(|rest| rest.rsplit_once(" ("))
        .and_then(|(base, tag)| {
            let mut words = tag.split_whitespace().rev();
            let rank = words.next()?.parse::<u64>().ok()?;
            (words.next()? == "RANK").then_some(())?;
            let rarity: Vec<&str> = words.collect();
            let is_rarity = !rarity.is_empty()
                && rarity
                    .iter()
                    .all(|w| w.chars().all(|c| c.is_ascii_uppercase()));
            is_rarity.then_some((base.trim_end(), rank))
        });
    match parsed {
        Some((base, rank)) => (base, Some(rank)),
        None => (name, None),
    }
}

/// Why a sale of an item owned at several ranks waits: the scan after it shows
/// which rank the copy left ([`settled_by_scan`]).
const SETTLED_BY_NEXT_SCAN: &str =
    "owned at more than one rank, so the next scan will show which rank sold";

/// Why a sale's rank is not taken from the last scan: the log shows the
/// inventory changed after it ([`uncertain_ranks`]).
const CHANGED_SINCE_SCAN: &str =
    "the inventory changed since the last scan, so its rank is unknown";

/// The ranks a scan before the trade found each item at, 0 for unranked copies
/// ([`reference_ranks`]). Empty when that scan predates ranked copies, so
/// nothing is inferred from it. An item with an empty set is one the scan is
/// known to be out of date for.
pub type ScannedRanks = BTreeMap<String, BTreeSet<u64>>;

/// The order a given trade line can adjust: its slug and, for a ranked item,
/// the rank the log printed. EE.log names an arcane without its rank, so when
/// the scan before the trade found the item at one rank only, the copy traded
/// was at that rank. `Err` names why the line cannot be matched.
fn sold_identity<'a>(
    name: &str,
    names: &'a BTreeMap<String, String>,
    tiers: &BTreeMap<String, Tier>,
    scanned: &ScannedRanks,
) -> Result<(&'a String, Option<u64>), &'static str> {
    let (base, rank) = split_rank(name);
    let slug = names
        .get(&base.to_lowercase())
        .ok_or("item could not be resolved")?;
    match tiers.get(slug) {
        None => Ok((slug, None)),
        Some(Tier::Ranked) => match rank {
            Some(rank) => Ok((slug, Some(rank))),
            None => match scanned
                .get(slug)
                .map(|ranks| ranks.iter().collect::<Vec<_>>())
            {
                Some(ranks) if ranks.is_empty() => Err(CHANGED_SINCE_SCAN),
                Some(ranks) if ranks.len() == 1 => Ok((slug, ranks.first().map(|r| **r))),
                Some(ranks) if ranks.len() > 1 => Err(SETTLED_BY_NEXT_SCAN),
                _ => Err("rank is unknown"),
            },
        },
        Some(Tier::Subtyped) => Err("refinement or variant is unknown"),
    }
}

/// The ranks each item was owned at, 0 for unranked copies, for
/// [`sold_identity`]. Every copy counts, in use or not: a wider set of ranks
/// can only stop an inference, never make a wrong one.
fn ranks_of(copies: &RankCopies) -> ScannedRanks {
    copies
        .iter()
        .map(|(slug, ranks)| {
            let owned: BTreeSet<u64> = ranks
                .iter()
                .filter(|(_, n)| **n > 0)
                .map(|(rank, _)| *rank)
                .collect();
            (slug.clone(), owned)
        })
        .filter(|(_, owned)| !owned.is_empty())
        .collect()
}

/// The ranks trade `id`'s rank-less lines are read against: those of the
/// newest scan last confirmed before the trade began (`observed_after`), and
/// of every scan since. A later scan may or may not include the trade, and a
/// scan repeated after it keeps an inventory first seen earlier, so no one of
/// them alone says which copy was sold; together they can only widen the
/// ranks, which stops an inference rather than making a wrong one. Items whose
/// rank the scans cannot tell ([`uncertain_ranks`]) map to an empty set. Empty
/// when no scan is old enough or one has no ranks; `by_slug` keys a scan's
/// copies by slug.
#[allow(
    clippy::too_many_arguments,
    reason = "each input is one fact the inference rests on"
)]
fn reference_ranks(
    db: &Db,
    items: &[TradeItem],
    id: i64,
    observed_after: i64,
    names: &BTreeMap<String, String>,
    tiers: &BTreeMap<String, Tier>,
    fused_at: i64,
    by_slug: impl Fn(&crate::persistence::RankCounts) -> RankCopies,
) -> ScannedRanks {
    let Ok(Some((reference, taken_at))) = db.snapshot_taken_by(observed_after) else {
        return ScannedRanks::new();
    };
    let mut scanned = ScannedRanks::new();
    let mut scan = db.latest_snapshot_id().ok().flatten();
    while let Some(id) = scan.filter(|id| *id >= reference) {
        let Ok(Some(counts)) = db.snapshot_rank_counts(id) else {
            return ScannedRanks::new();
        };
        for (slug, ranks) in ranks_of(&by_slug(&counts)) {
            scanned.entry(slug).or_default().extend(ranks);
        }
        scan = db.previous_snapshot_id(id).ok().flatten();
    }
    let received = received_since(db, taken_at, id, names);
    for slug in uncertain_ranks(items, names, tiers, fused_at > taken_at, &received) {
        scanned.insert(slug, BTreeSet::new());
    }
    scanned
}

/// The items a trade gave (`items`) without a logged rank whose rank the
/// reference scan can no longer tell: the log showed a fusion after it
/// (`fused`), or copies of the item were received since (`received`), which
/// can add a rank.
fn uncertain_ranks(
    items: &[TradeItem],
    names: &BTreeMap<String, String>,
    tiers: &BTreeMap<String, Tier>,
    fused: bool,
    received: &BTreeSet<String>,
) -> BTreeSet<String> {
    items
        .iter()
        .filter(|item| item.direction == "given")
        .filter_map(|item| {
            let (base, rank) = split_rank(&item.name);
            let slug = names.get(&base.to_lowercase())?;
            (rank.is_none() && tiers.get(slug) == Some(&Tier::Ranked)).then_some(slug)
        })
        .filter(|slug| fused || received.contains(*slug))
        .cloned()
        .collect()
}

/// Slugs received in trades recorded after `since` and before trade `id`: a
/// copy received after the trade cannot have been the one it gave.
fn received_since(
    db: &Db,
    since: i64,
    id: i64,
    names: &BTreeMap<String, String>,
) -> BTreeSet<String> {
    db.trades_between(since, i64::MAX)
        .unwrap_or_default()
        .iter()
        .filter(|row| row.id < id)
        .flat_map(|row| &row.items)
        .filter(|item| item.direction == "received")
        .filter_map(|item| names.get(&split_rank(&item.name).0.to_lowercase()).cloned())
        .collect()
}

/// How long, in seconds, a sale's adjustment waits for another order change
/// to finish.
static CLAIM_WAIT_SECS: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(60);

/// For the desktop probe, which holds the account to check what a sale says
/// when the wait runs out, and should not take a minute doing it.
pub fn shorten_claim_wait() {
    CLAIM_WAIT_SECS.store(2, std::sync::atomic::Ordering::SeqCst);
}

fn claim_wait() -> std::time::Duration {
    std::time::Duration::from_secs(CLAIM_WAIT_SECS.load(std::sync::atomic::Ordering::SeqCst))
}

/// Why a sale or a scan changes no listing: the game is on another account.
const OTHER_ACCOUNT: &str = "This trade was on a different game account than your warframe.market login, so no listing was changed.";

/// The ranks trade `row`'s rank-less lines were read against when it was
/// recorded ([`reference_ranks`]), so a later reading of the trade agrees with
/// its own adjustment. `fused_at` is the last fusion the log showed; one after
/// the trade can only leave its rank unknown.
pub(crate) fn recorded_ranks(
    db: &Db,
    row: &crate::persistence::TradeRow,
    names: &BTreeMap<String, String>,
    tiers: &BTreeMap<String, Tier>,
    fused_at: i64,
    by_slug: impl Fn(&crate::persistence::RankCounts) -> RankCopies,
) -> ScannedRanks {
    let observed_after = db
        .trade_observed_after(row.id)
        .ok()
        .flatten()
        .unwrap_or(row.at);
    reference_ranks(
        db,
        &row.items,
        row.id,
        observed_after,
        names,
        tiers,
        fused_at,
        by_slug,
    )
}

/// How one copy given in a trade counts against the sell listings, for the
/// trade check.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum SoldCopy {
    /// Sold at this rank, as the log printed it or the scans before it imply;
    /// `None` for an item without ranks.
    At(String, Option<u64>),
    /// A ranked item sold at a rank neither the log nor the scans tell.
    Unnamed(String),
    /// A ranked item whose sale waits for the next scan to show the rank
    /// ([`SETTLED_BY_NEXT_SCAN`]); the sale notice already said so.
    WaitsForScan(String),
}

/// What the trade line `name` sold, judged the way the sale's own adjustment
/// judged it ([`sold_identity`]), against the ranks that trade was read
/// against ([`recorded_ranks`]). `None` for an item the catalog cannot name.
pub(crate) fn sold_copy(
    name: &str,
    names: &BTreeMap<String, String>,
    tiers: &BTreeMap<String, Tier>,
    scanned: &ScannedRanks,
) -> Option<SoldCopy> {
    match sold_identity(name, names, tiers, scanned) {
        Ok((slug, rank)) => Some(SoldCopy::At(slug.clone(), rank)),
        Err(reason) => {
            let slug = names.get(&split_rank(name).0.to_lowercase())?.clone();
            Some(if reason == SETTLED_BY_NEXT_SCAN {
                SoldCopy::WaitsForScan(slug)
            } else {
                SoldCopy::Unnamed(slug)
            })
        }
    }
}

/// From when the trades since the latest scan count, in unix seconds; `None`
/// before the first scan or when it cannot be read. A sale while that scan
/// walked memory may or may not be in its counts, so the window opens when
/// the walk began, when this run saw it ([`note_scan_started`]): a copy
/// counted twice only warns, a copy missed hides an oversold listing.
pub(crate) fn since_latest_scan(db: &Db) -> Option<i64> {
    counted_from(db, scan_started)
}

fn counted_from(db: &Db, scan_start: impl Fn(i64) -> Option<i64>) -> Option<i64> {
    let id = db.latest_snapshot_id().ok()??;
    let taken_at = db.latest_snapshot_taken_at().ok()??;
    Some(scan_start(id).map_or(taken_at, |start| start.min(taken_at)))
}

/// One of the user's sell orders, as much of it as the adjustment needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnSellOrder {
    pub id: String,
    pub slug: String,
    pub rank: Option<u64>,
    pub quantity: i64,
    /// The asking price of one copy.
    pub platinum: u64,
}

/// Refused rows stay untouched while independently decoded orders can be adjusted.
pub fn own_sell_orders(body: &serde_json::Value, unlocked: &Unlocked) -> Vec<OwnSellOrder> {
    own_sell_orders_with_log(body, unlocked, |reason| {
        eprintln!("auto-close: skipping {reason}")
    })
}

fn own_sell_orders_with_log(
    body: &serde_json::Value,
    unlocked: &Unlocked,
    mut refused: impl FnMut(&str),
) -> Vec<OwnSellOrder> {
    use market_domain::orders::{OrderRow, OrderSide};
    let rows = match wfm_trading::orders::listing::decode_user_order_rows(unlocked, body) {
        Ok(rows) => rows,
        Err(error) => {
            refused(&error.to_string());
            return Vec::new();
        }
    };
    rows.into_iter()
        .filter_map(|row| {
            let order = match row {
                OrderRow::Supported(order) => order,
                OrderRow::Unsupported(row) | OrderRow::Ambiguous(row) => {
                    refused(&row.reason);
                    return None;
                }
            };
            if order.side != OrderSide::Sell {
                return None;
            }
            let Some(meta) = unlocked.id_to_item.get(&order.item_id) else {
                refused("sell order with unresolved item identity");
                return None;
            };
            let Ok(quantity) = i64::try_from(order.quantity) else {
                refused("sell order with quantity outside supported limits");
                return None;
            };
            Some(OwnSellOrder {
                id: order.id,
                slug: meta.slug.clone(),
                rank: order.rank,
                quantity,
                platinum: order.platinum,
            })
        })
        .collect()
}

/// One side of a trade with each complete set in `sets` read as one line.
pub(crate) fn side_lines(
    items: &[TradeItem],
    sets: &[LedgerSet],
    side: ItemDirection,
) -> Vec<LedgerLine> {
    let items: Vec<LedgerItem> = items
        .iter()
        .filter_map(|item| {
            let direction = match item.direction.as_str() {
                "given" => ItemDirection::Given,
                "received" => ItemDirection::Received,
                _ => return None,
            };
            Some(LedgerItem {
                name: item.name.clone(),
                qty: item.qty as f64,
                direction,
            })
        })
        .collect();
    trade_lines(&items, sets)
        .into_iter()
        .filter(|line| match line {
            LedgerLine::Item { direction, .. } | LedgerLine::Set { direction, .. } => {
                *direction == side
            }
        })
        .collect()
}

/// The sets the user has a sell listing for: only those are read as sets
/// when a sale is matched to listings, so parts sold without a set listing
/// still reduce their own.
pub(crate) fn listed_sets(sets: &[LedgerSet], listed: impl Fn(&str) -> bool) -> Vec<LedgerSet> {
    sets.iter()
        .filter(|set| listed(&set.slug))
        .cloned()
        .collect()
}

/// A given line's display name, the order identity it matches (or why it
/// cannot), and the copies given.
type GivenLine = (String, Result<(String, Option<u64>), &'static str>, i64);

/// What a sale gave, as order identities: a listed set by its slug, every
/// other item as its name resolves. `Err` names why an item cannot be matched.
fn given_identities(
    trade: &TradeEvent,
    names: &BTreeMap<String, String>,
    orders: &[OwnSellOrder],
    tiers: &BTreeMap<String, Tier>,
    scanned: &ScannedRanks,
    sets: &[LedgerSet],
) -> Vec<GivenLine> {
    let sets = listed_sets(sets, |slug| orders.iter().any(|o| o.slug == slug));
    side_lines(&trade.items, &sets, ItemDirection::Given)
        .into_iter()
        .map(|line| match line {
            LedgerLine::Set {
                slug, name, qty, ..
            } => (name, Ok((slug, None)), qty as i64),
            LedgerLine::Item { name, qty, .. } => {
                let identity =
                    sold_identity(&name, names, tiers, scanned).map(|(s, r)| (s.clone(), r));
                (name, identity, qty as i64)
            }
        })
        .collect()
}

/// Decide the adjustments for a trade without touching the network: for each
/// item we GAVE in a SALE, the matching own sell order's new quantity
/// (0 = delete). Pure, tested.
pub fn plan_adjustments(
    trade: &TradeEvent,
    names: &BTreeMap<String, String>,
    orders: &[OwnSellOrder],
    tiers: &BTreeMap<String, Tier>,
    scanned: &ScannedRanks,
    sets: &[LedgerSet],
) -> Vec<(OwnSellOrder, i64)> {
    if trade.kind != "sale" {
        return vec![];
    }

    let mut sold_by_identity = BTreeMap::<(String, Option<u64>), i64>::new();
    for (_, identity, qty) in given_identities(trade, names, orders, tiers, scanned, sets) {
        let Ok(identity) = identity else {
            continue;
        };
        *sold_by_identity.entry(identity).or_default() += qty;
    }

    let mut unique_order = BTreeMap::<(&str, Option<u64>), Option<&OwnSellOrder>>::new();
    for order in orders {
        unique_order
            .entry((&order.slug, order.rank))
            .and_modify(|candidate| *candidate = None)
            .or_insert(Some(order));
    }

    sold_by_identity
        .into_iter()
        .filter_map(|((slug, rank), sold)| {
            let order = unique_order
                .get(&(slug.as_str(), rank))
                .copied()
                .flatten()?;
            Some((order.clone(), (order.quantity - sold).max(0)))
        })
        .collect()
}

fn adjustment_follow_up(
    trade: &TradeEvent,
    names: &BTreeMap<String, String>,
    orders: &[OwnSellOrder],
    tiers: &BTreeMap<String, Tier>,
    scanned: &ScannedRanks,
    sets: &[LedgerSet],
) -> Vec<String> {
    given_identities(trade, names, orders, tiers, scanned, sets)
        .into_iter()
        .filter_map(|(name, identity, _)| {
            let reason = match identity {
                Err(reason) => Some(reason),
                Ok((slug, rank))
                    if orders
                        .iter()
                        .filter(|o| o.slug == slug && o.rank == rank)
                        .count()
                        > 1 =>
                {
                    Some("multiple matching sell orders")
                }
                Ok(_) => None,
            }?;
            Some(if reason == SETTLED_BY_NEXT_SCAN {
                format!("{name}: {reason}.")
            } else {
                format!("{name}: {reason}; review My Orders.")
            })
        })
        .collect()
}

/// Whether a per-order WFM status may be reported to the user as an adjustment
/// that happened. The transport's `Ok` only says the request was sent; a status of
/// `pending` or `uncertain_mutation` means the outcome is unknown, and claiming it
/// as applied tells the user their listing changed when nothing confirmed it.
fn mutation_accepted(status: &str) -> bool {
    // Only a literal "ok" is WFM confirming the change. Anything else - a rejected
    // request, a queued one that was never sent, or an ambiguous transport outcome -
    // leaves the listing as it was.
    status == "ok"
}

/// What the ledger did with one confirmed trade. The tailer retries anything that
/// is not acknowledged, so "already known" counts as success: re-offering a trade
/// must not become a second adjustment or a duplicate row.
pub enum LedgerOutcome {
    /// Stored; the automatic adjustment and notification follow from here.
    Recorded,
    /// This log position was already recorded - the identity a retry arrives on.
    AlreadyKnown,
    /// The write failed. The event must be offered again.
    Failed(String),
}

fn unavailable_adjustment_follow_up(
    error: &crate::contracts::command_error::CmdError,
) -> &'static str {
    match error.code {
        "busy" => "Another order change was still running, so the sold listing was not adjusted. Review My Orders after it finishes.",
        "needs_login" | "needs_unlock" => "Sign in or unlock your market login to review sell orders.",
        _ => "Could not adjust the sold listing automatically. Review My Orders.",
    }
}

/// Record the trade, then adjust and notify on a thread of its own. Called
/// from the tailer thread.
pub fn handle_trade(
    app: &AppHandle,
    trade: TradeEvent,
    position: crate::services::game_log::eelog::LogPosition,
) -> LedgerOutcome {
    let db = app.state::<Db>();
    let now = unix_now();
    let id = match db.insert_trade(&trade, now, &position) {
        Ok(Some(id)) => id,
        Ok(None) => return LedgerOutcome::AlreadyKnown,
        Err(e) => return LedgerOutcome::Failed(e.to_string()),
    };
    if let Some(scanner) = app.try_state::<crate::services::inventory::auto_scan::AutoScanState>() {
        scanner.note(crate::services::inventory::auto_scan::Nudge::Trade);
    }
    let _ = app.emit(
        crate::services::game_log::allowance::EVENT_ALLOWANCE_CHANGED,
        (),
    );
    // The adjustment talks to warframe.market and may wait for another order
    // change, so it runs off the tailer: every other reader of the log would
    // wait behind it. Without a thread it runs here, late rather than never.
    let spawned = {
        let (app, trade, position) = (app.clone(), trade.clone(), position.clone());
        std::thread::Builder::new()
            .name("sale-follow-up".into())
            .spawn(move || follow_up_trade(&app, id, trade, &position, now))
    };
    if let Err(e) = spawned {
        eprintln!("tennoworth: following up the recorded trade on the log reader: {e}");
        follow_up_trade(app, id, trade, &position, now);
    }
    LedgerOutcome::Recorded
}

/// Adjust the listings a recorded trade sold from, and tell the user.
fn follow_up_trade(
    app: &AppHandle,
    id: i64,
    trade: TradeEvent,
    position: &crate::services::game_log::eelog::LogPosition,
    now: i64,
) {
    let db = app.state::<Db>();
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let sets = market.ledger_sets();
    let mut adjusted: Vec<(String, i64)> = Vec::new();
    let mut follow_up: Vec<String> = Vec::new();

    let auto_close_on = auto_close_on(&db);
    if trade.kind == "sale" && !auto_close_on {
        follow_up.push("Automatic listing adjustment is off. Review your sell orders.".into());
    }
    if trade.kind == "sale" && auto_close_on {
        let session = app.state::<Arc<WfmSession>>();
        // A completion can land while a reviewed batch is mid-flight, and that
        // batch reconciled against the orders this adjustment is about to
        // change. Taking the account here stops the two interleaving. Another
        // change in progress is waited out; past the wait the sale stays
        // recorded but the listing needs manual review: trade deduplication
        // will not run this adjustment again.
        let mutations =
            crate::services::trading::order_mutations::OrderMutations::new(Arc::clone(&session));
        // Bound before the branch: an `if let` scrutinee's temporary outlives
        // the binding, so the guard would be dropped after the coordinator it
        // borrows from.
        let claim = mutations.begin_waiting(claim_wait());
        if let Ok((_guard, unlocked)) = claim {
            let elsewhere =
                crate::services::game_log::reactions::playing_as(&unlocked) == Some(false);
            match (!elsewhere).then(|| list_user_order_rows(&unlocked)) {
                None => follow_up.push(OTHER_ACCOUNT.into()),
                Some(Ok(body)) => {
                    let orders = own_sell_orders(&body, &unlocked);
                    let names = name_to_slug(&unlocked);
                    let tiers = tiered_slugs(&unlocked);
                    let scanned = reference_ranks(
                        &db,
                        &trade.items,
                        id,
                        position.observed_after,
                        &names,
                        &tiers,
                        crate::services::game_log::reactions::fused_at(),
                        |counts| market.copies_by_slug(&counts.copies),
                    );
                    follow_up.extend(adjustment_follow_up(
                        &trade, &names, &orders, &tiers, &scanned, &sets,
                    ));
                    let plan = plan_adjustments(&trade, &names, &orders, &tiers, &scanned, &sets);
                    let (done, review) = apply_adjustments(&unlocked, plan, |order| {
                        sets.iter()
                            .find(|set| set.slug == order.slug)
                            .map(|set| set.name.clone())
                            .or_else(|| {
                                trade
                                    .items
                                    .iter()
                                    .find(|i| {
                                        names.get(&split_rank(&i.name).0.to_lowercase())
                                            == Some(&order.slug)
                                    })
                                    .map(|i| i.name.clone())
                            })
                            .unwrap_or_else(|| order.slug.clone())
                    });
                    adjusted.extend(done);
                    follow_up.extend(review);
                    if !adjusted.is_empty() {
                        let _ = db.mark_trade_wfm_closed(id);
                    }
                }
                Some(Err(e)) => {
                    follow_up.push("Could not check sell orders. Review My Orders.".into());
                    eprintln!("tennoworth: auto-close: could not list orders: {e}");
                }
            }
        } else if let Err(error) = claim {
            follow_up.push(unavailable_adjustment_follow_up(&error).into());
        }
    }

    // Tell the user.
    let title = match trade.kind.as_str() {
        "sale" => format!("Sold for {}p", trade.plat),
        "purchase" => format!("Bought for {}p", trade.plat),
        _ => "Trade completed".to_string(),
    };
    let what = trade_summary(&trade, &sets);
    let mut body = format!("{} - with {}", what.join(", "), trade.partner);
    if !adjusted.is_empty() {
        let n = adjusted.len();
        body.push_str(&format!(
            " · {} WFM listing{} updated",
            n,
            if n == 1 { "" } else { "s" }
        ));
    }
    if !follow_up.is_empty() {
        body.push_str(&format!(" · {}", follow_up.join(" ")));
    }
    crate::services::notifications::send(
        app,
        crate::services::notifications::Candidate::once(
            format!("trade:{id}"),
            "trades",
            title,
            body,
            if follow_up.is_empty() {
                "ledger"
            } else {
                "orders"
            },
            now,
        ),
    );
    let _ = app.emit(
        EVENT_TRADE_DETECTED,
        TradeDetected {
            id,
            trade,
            adjusted,
        },
    );
}

/// Whether a sale may adjust listings: on unless the user turned it off.
pub(crate) fn auto_close_on(db: &Db) -> bool {
    db.get_setting(SETTING_AUTO_CLOSE)
        .ok()
        .flatten()
        .map(|v| v != "off")
        .unwrap_or(true)
}

/// Carry out planned adjustments. Returns the listings changed, named by
/// `name_of` with their new quantity, and what the user should review.
fn apply_adjustments(
    unlocked: &Unlocked,
    plan: Vec<(OwnSellOrder, i64)>,
    name_of: impl Fn(&OwnSellOrder) -> String,
) -> (Vec<(String, i64)>, Vec<String>) {
    let mut adjusted = Vec::new();
    let mut follow_up = Vec::new();
    for (order, new_qty) in plan {
        // A delete answers with plain Ok; an update carries a per-order
        // status that has to be read before anything is claimed.
        let outcome: Result<bool, anyhow::Error> = if new_qty == 0 {
            delete_order(unlocked, &order.id).map(|()| true)
        } else {
            update_order(
                unlocked,
                &order.id,
                &UpdateRequest {
                    platinum: None,
                    quantity: Some(new_qty as u32),
                    visible: None,
                    rank: None,
                },
            )
            .map(|result| mutation_accepted(&result.status))
        };
        match outcome {
            Ok(false) => follow_up.push(format!(
                "{}: listing update was not confirmed; review My Orders.",
                order.slug
            )),
            Ok(true) => adjusted.push((name_of(&order), new_qty)),
            Err(e) => {
                follow_up.push(format!(
                    "{}: listing update failed; review My Orders.",
                    order.slug
                ));
                eprintln!("tennoworth: auto-close of {} failed: {e}", order.slug)
            }
        }
    }
    (adjusted, follow_up)
}

/// When each scan this run began walking memory, by snapshot id. A snapshot
/// records when it was taken; only the start says which trades the walk may
/// have caught. A scan from an earlier run is not here, and its window starts
/// where it was taken, as before.
static SCAN_STARTS: std::sync::Mutex<BTreeMap<i64, i64>> = std::sync::Mutex::new(BTreeMap::new());

/// Snapshot `id` came from a scan that began at `started_at`; a repeat of the
/// same inventory moves it.
pub fn note_scan_started(id: i64, started_at: i64) {
    crate::poison::guard(&SCAN_STARTS).insert(id, started_at);
}

fn scan_started(id: i64) -> Option<i64> {
    crate::poison::guard(&SCAN_STARTS).get(&id).copied()
}

/// An earlier scan a new one is compared with.
struct Baseline {
    counts: crate::persistence::RankCounts,
    /// When that scan began walking memory, or when it was recorded if that is
    /// unknown: the log's changes from then on may be missing from it.
    since: i64,
    /// The trades recorded after it, up to the new scan's start.
    rows: Vec<crate::persistence::TradeRow>,
}

/// What a new scan is compared with, for [`settle_after_scan`].
struct SettleWindow {
    /// The scan before the new one.
    previous: Baseline,
    /// The sales still open from while that scan walked memory, and the scan
    /// before it. Such a sale may or may not show in the previous scan, so the
    /// items it gave without a rank are compared across it instead.
    across: Option<(Vec<crate::persistence::TradeRow>, Baseline)>,
}

/// Snapshot `id` as a [`Baseline`] for a scan that began at `started_at`.
fn baseline(
    db: &Db,
    id: i64,
    started_at: i64,
    scan_start: &impl Fn(i64) -> Option<i64>,
) -> Option<Baseline> {
    let counts = db.snapshot_rank_counts(id).ok()??;
    let rows = db.trades_between(counts.taken_at, started_at).ok()?;
    Some(Baseline {
        since: scan_start(id).unwrap_or(counts.taken_at),
        counts,
        rows,
    })
}

/// The scans to compare snapshot `id` against, and the trades since each, for
/// a scan that began at `started_at`; `scan_start` gives when an earlier scan
/// began walking, when known.
fn settle_window(
    db: &Db,
    id: i64,
    started_at: i64,
    scan_start: impl Fn(i64) -> Option<i64>,
) -> Option<SettleWindow> {
    let previous_id = db.previous_snapshot_id(id).ok()??;
    let previous = baseline(db, previous_id, started_at, &scan_start)?;
    let walked: Vec<_> = scan_start(previous_id)
        .and_then(|start| db.trades_between(start, previous.counts.taken_at).ok())
        .unwrap_or_default()
        .into_iter()
        .filter(open_sale)
        .collect();
    let across = if walked.is_empty() {
        None
    } else {
        db.previous_snapshot_id(previous_id)
            .ok()
            .flatten()
            .and_then(|earlier| baseline(db, earlier, started_at, &scan_start))
            .map(|earlier| (walked, earlier))
    };
    Some(SettleWindow { previous, across })
}

/// Whether `row` is a sale whose listing a scan may still adjust: not
/// adjusted yet, and recorded as it happened. A sale read from the log after
/// the fact still took its copies away, and they count against a scan's
/// change, but it is never settled: the player may have changed its listing
/// by hand before the app started.
fn open_sale(row: &crate::persistence::TradeRow) -> bool {
    row.kind == "sale" && !row.wfm_closed && !row.replayed
}

/// The ranked items `row` gave without a logged rank.
fn rankless_given<'a>(
    row: &'a crate::persistence::TradeRow,
    names: &'a BTreeMap<String, String>,
    tiers: &'a BTreeMap<String, Tier>,
) -> impl Iterator<Item = &'a String> + 'a {
    row.items.iter().filter_map(move |item| {
        let (base, rank) = split_rank(&item.name);
        let slug = names.get(&base.to_lowercase())?;
        (item.direction == "given" && rank.is_none() && tiers.get(slug) == Some(&Tier::Ranked))
            .then_some(slug)
    })
}

/// Copies by rank, keyed by market slug, as one scan saw them.
pub type RankCopies = BTreeMap<String, BTreeMap<u64, i64>>;

/// What a scan settled: the sale lines as one sale, the rank each item settled
/// at, ready for [`plan_adjustments`], and the trades those lines came from.
#[derive(Debug, Default)]
struct Settled {
    sold: Vec<TradeItem>,
    ranks: ScannedRanks,
    trades: BTreeSet<i64>,
}

/// The sales scan `after` settles from `window`, each item against one
/// earlier scan ([`settled_by_scan`]). An item given without a rank in a sale
/// still open from the previous scan's walk is compared with the scan before
/// that one; every other item with the previous scan, so a sale of one item
/// during the walk never holds back another. `fused_at` is the last fusion the
/// log showed; `by_slug` keys a scan's copies by slug.
fn settle(
    window: &SettleWindow,
    after: &RankCopies,
    names: &BTreeMap<String, String>,
    tiers: &BTreeMap<String, Tier>,
    fused_at: i64,
    by_slug: impl Fn(&crate::persistence::RankCounts) -> RankCopies,
) -> Settled {
    let walked: BTreeSet<String> = window
        .across
        .iter()
        .flat_map(|(rows, _)| rows)
        .flat_map(|row| rankless_given(row, names, tiers))
        .cloned()
        .collect();
    let mut out = settled_by_scan(
        &window.previous.rows,
        names,
        tiers,
        &by_slug(&window.previous.counts),
        after,
        fused_at >= window.previous.since,
        |slug| !walked.contains(slug),
    );
    if let Some((_, earlier)) = &window.across {
        let across = settled_by_scan(
            &earlier.rows,
            names,
            tiers,
            &by_slug(&earlier.counts),
            after,
            fused_at >= earlier.since,
            |slug| walked.contains(slug),
        );
        out.sold.extend(across.sold);
        out.ranks.extend(across.ranks);
        out.trades.extend(across.trades);
    }
    out
}

/// The sales a new scan settles. A sale logged without a rank, of an item the
/// scan before it found at more than one rank, adjusted nothing
/// ([`SETTLED_BY_NEXT_SCAN`]). Comparing that scan with the next one shows
/// which rank the copies left: when exactly one rank changed, by exactly the
/// copies given away between the two scans, they were sold at that rank.
/// Anything else - a rank-up, copies received, a second rank changing, a copy
/// given with its rank logged - leaves the listings alone. So does a fusion
/// the log showed since the earlier scan began (`fused`): it can move a copy
/// to a rank neither scan saw it at, and the one rank that changed is then not
/// the rank sold. Only the items `include` accepts are considered.
///
/// Every copy given between the scans counts against the change, but only a
/// sale whose listing was not adjusted yet, here or when it happened, settles.
fn settled_by_scan(
    rows: &[crate::persistence::TradeRow],
    names: &BTreeMap<String, String>,
    tiers: &BTreeMap<String, Tier>,
    before: &RankCopies,
    after: &RankCopies,
    fused: bool,
    include: impl Fn(&str) -> bool,
) -> Settled {
    let mut out = Settled::default();
    if fused {
        return out;
    }
    let none = BTreeMap::new();
    let owned_ranks = |slug: &str| {
        before
            .get(slug)
            .unwrap_or(&none)
            .values()
            .filter(|n| **n > 0)
            .count()
    };
    let mut pending = BTreeMap::<String, (i64, Vec<TradeItem>, BTreeSet<i64>)>::new();
    let mut given = BTreeMap::<String, i64>::new();
    for row in rows {
        for item in &row.items {
            if item.direction != "given" || item.qty <= 0 {
                continue;
            }
            let (base, rank) = split_rank(&item.name);
            let Some(slug) = names.get(&base.to_lowercase()).filter(|s| include(s)) else {
                continue;
            };
            *given.entry(slug.clone()).or_default() += item.qty;
            if open_sale(row)
                && rank.is_none()
                && tiers.get(slug) == Some(&Tier::Ranked)
                && owned_ranks(slug) > 1
            {
                let slot = pending.entry(slug.clone()).or_default();
                slot.0 += item.qty;
                slot.1.push(item.clone());
                slot.2.insert(row.id);
            }
        }
    }
    for (slug, (qty, items, trades)) in pending {
        if given.get(&slug) != Some(&qty) {
            continue;
        }
        let was = before.get(&slug).unwrap_or(&none);
        let now = after.get(&slug).unwrap_or(&none);
        let changed: Vec<(u64, i64)> = was
            .keys()
            .chain(now.keys())
            .collect::<BTreeSet<_>>()
            .into_iter()
            .map(|rank| {
                let delta =
                    now.get(rank).copied().unwrap_or(0) - was.get(rank).copied().unwrap_or(0);
                (*rank, delta)
            })
            .filter(|(_, delta)| *delta != 0)
            .collect();
        if let [(rank, delta)] = changed[..] {
            if delta == -qty {
                out.ranks.insert(slug, BTreeSet::from([rank]));
                out.sold.extend(items);
                out.trades.extend(trades);
            }
        }
    }
    out
}

/// After a scan records a new snapshot: adjust the listings of sales that
/// waited for it ([`settled_by_scan`]), and say so. `started_at` is when the
/// scan began, so a trade during its walk waits for the scan after. Blocking;
/// every failure only skips the adjustment, which the sale's own notification
/// already asked the user to watch for.
pub fn settle_after_scan(app: &AppHandle, snapshot_id: i64, started_at: i64) {
    let db = app.state::<Db>();
    if !auto_close_on(&db) {
        return;
    }
    let Some(window) = settle_window(&db, snapshot_id, started_at, scan_started) else {
        return;
    };
    let Ok(Some(after)) = db.snapshot_rank_counts(snapshot_id) else {
        return;
    };
    let open = |rows: &[crate::persistence::TradeRow]| rows.iter().any(open_sale);
    if !open(&window.previous.rows) && !window.across.as_ref().is_some_and(|(_, e)| open(&e.rows)) {
        return;
    }
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let after = market.copies_by_slug(&after.copies);

    let session = app.state::<Arc<WfmSession>>();
    let mutations =
        crate::services::trading::order_mutations::OrderMutations::new(Arc::clone(&session));
    let claim = mutations.begin_waiting(claim_wait());
    let Ok((_guard, unlocked)) = claim else {
        eprintln!(
            "tennoworth: a scan could not settle earlier sales: market login unavailable or busy"
        );
        return;
    };
    if crate::services::game_log::reactions::playing_as(&unlocked) == Some(false) {
        return;
    }
    let names = name_to_slug(&unlocked);
    let tiers = tiered_slugs(&unlocked);
    let settled = settle(
        &window,
        &after,
        &names,
        &tiers,
        crate::services::game_log::reactions::fused_at(),
        |counts| market.copies_by_slug(&counts.copies),
    );
    if settled.sold.is_empty() {
        return;
    }
    let sold = TradeEvent {
        partner: String::new(),
        kind: "sale".into(),
        plat: 0,
        items: settled.sold,
        log_stamp: None,
    };
    let orders = match list_user_order_rows(&unlocked) {
        Ok(body) => own_sell_orders(&body, &unlocked),
        Err(e) => {
            eprintln!("tennoworth: a scan could not settle earlier sales: {e}");
            return;
        }
    };
    let plan = plan_adjustments(&sold, &names, &orders, &tiers, &settled.ranks, &[]);
    if plan.is_empty() {
        return;
    }
    let (adjusted, follow_up) = apply_adjustments(&unlocked, plan, |order| {
        let name = sold
            .items
            .iter()
            .find(|i| names.get(&i.name.to_lowercase()) == Some(&order.slug))
            .map(|i| i.name.clone())
            .unwrap_or_else(|| order.slug.clone());
        match order.rank {
            Some(rank) => format!("{name} · rank {rank}"),
            None => name,
        }
    });
    if !adjusted.is_empty() {
        for id in &settled.trades {
            let _ = db.mark_trade_wfm_closed(*id);
        }
    }
    let mut lines: Vec<String> = adjusted
        .iter()
        .map(|(name, left)| match left {
            0 => format!("{name}: listing removed"),
            n => format!("{name}: {n} left"),
        })
        .collect();
    lines.extend(follow_up);
    if lines.is_empty() {
        return;
    }
    crate::services::notifications::send(
        app,
        crate::services::notifications::Candidate::once(
            format!("trade-settled:{snapshot_id}"),
            "trades",
            "Listing updated after your scan".into(),
            format!("Your scan showed which rank sold. {}", lines.join(" · ")),
            "orders",
            unix_now(),
        ),
    );
}

/// Why the trades left are uncertain after the log could not be followed.
const MONITORING_INTERRUPTED: &str =
    "Log monitoring was interrupted; scan again to confirm remaining trades.";

/// Why the trades left are uncertain after a confirmed trade never completed.
const UNCONFIRMED_TRADE: &str =
    "A trade you confirmed was not seen completing; scan again to confirm remaining trades.";

/// A trade the player confirmed was never seen completing. Usually the other
/// player cancelled; if it went through, the Ledger is missing it. Only sent
/// when no automatic scan will settle it.
fn unconfirmed_trade(app: &AppHandle) {
    let now = unix_now();
    crate::services::notifications::send(
        app,
        crate::services::notifications::Candidate::once(
            format!("trade-unconfirmed:{now}"),
            "trades",
            "A confirmed trade did not complete".into(),
            "If the other player cancelled, there is nothing to do. If the trade went through, the Ledger is missing it and your trades left may be off until the next scan.".into(),
            "ledger",
            now,
        ),
    );
}

/// What a notification says changed hands: the side the user parted with
/// (received, for a purchase), named the way the Ledger reads it, so a
/// complete set is the set rather than its parts.
fn trade_summary(trade: &TradeEvent, sets: &[LedgerSet]) -> Vec<String> {
    let side = if trade.kind == "purchase" {
        ItemDirection::Received
    } else {
        ItemDirection::Given
    };
    side_lines(&trade.items, sets, side)
        .into_iter()
        .map(|line| {
            let (name, qty) = match line {
                LedgerLine::Item { name, qty, .. } | LedgerLine::Set { name, qty, .. } => {
                    (name, qty)
                }
            };
            if qty > 1.0 {
                format!("{name} ×{qty}")
            } else {
                name
            }
        })
        .collect()
}

/// Surface a trade the ledger could not store. Called once per blocked event,
/// not once per retry: an unacknowledged trade is re-offered every poll, so
/// reporting each attempt would flood the log and the notification inbox.
///
/// The notification is supplementary history, not proof the user saw anything -
/// delivering it goes through the same database that just failed.
fn report_ledger_blocked(
    app: &AppHandle,
    error: &str,
    position: &crate::services::game_log::eelog::LogPosition,
) {
    eprintln!("tennoworth: trade recording paused; ledger insert failed: {error}");
    // The failed transaction is also the one that advances the allowance, so the
    // figure on screen is now behind it. Best effort: the same database may
    // refuse this marking too, and nothing can restore the tracked figure
    // afterwards - a new scan is what confirms the remaining trades.
    match app.state::<Db>().allowance_gap(MONITORING_INTERRUPTED) {
        Ok(true) => {
            let _ = app.emit(
                crate::services::game_log::allowance::EVENT_ALLOWANCE_CHANGED,
                (),
            );
        }
        Ok(false) => {}
        Err(e) => eprintln!("tennoworth: could not mark the trade allowance uncertain: {e}"),
    }
    crate::services::notifications::send(
        app,
        crate::services::notifications::Candidate::once(
            format!("ledger-blocked:{}:{}", position.session, position.end),
            "trades",
            "Trade recording paused".into(),
            format!(
                "A completed trade could not be saved. It is being retried, and later trades \
                 wait behind it, so the ledger and automatic listing updates are delayed. \
                 Remaining trades may be stale - scan again to confirm them. Restarting can \
                 lose the pending record. ({error})"
            ),
            "ledger",
            unix_now(),
        ),
    );
}

static RECORDING: Fault = Fault::new();

pub fn recording_health() -> ComponentState {
    RECORDING.state()
}

pub(crate) fn recording_problem(state: &RecordingState) -> Option<Problem> {
    match state {
        RecordingState::Off | RecordingState::Recording => None,
        RecordingState::Paused(RecordingStop::Ledger { .. }) => {
            Some(Problem::new(ProblemCode::LedgerBlocked))
        }
        RecordingState::Paused(RecordingStop::Log { .. }) => {
            Some(Problem::new(ProblemCode::LogUnreadable))
        }
    }
}

/// Publish this poll's recording health, emitting only on a transition - the
/// tailer polls four times a second and every listener would otherwise wake to
/// news that nothing changed.
fn announce_recording(
    app: &AppHandle,
    outcome: &crate::services::game_log::recording::PollOutcome,
    recorder: &crate::services::game_log::recording::Recorder,
) {
    if let Some(state) = crate::services::game_log::recording::observe(recorder, outcome) {
        match recording_problem(&state) {
            Some(problem) => RECORDING.failed(problem),
            None => RECORDING.worked(),
        }
        let _ = app.emit(EVENT_RECORDING_CHANGED, ());
    }
}

/// Emitted when recording health changes, so a ledger surface that is already
/// open updates without waiting for its next poll. The state is also readable on
/// demand through `eelog_status`, which is what a surface mounting later uses -
/// an event alone cannot answer "what is true now".
pub const EVENT_RECORDING_CHANGED: &str = "recording-changed";

/// How often to look for EE.log again while it cannot be found: the game may
/// not have run yet on this machine, or a Steam library may still be mounting.
const LOOK_AGAIN: std::time::Duration = std::time::Duration::from_secs(30);

/// EE.log, once it can be found. Blocking.
fn wait_for_log() -> std::path::PathBuf {
    let mut said = false;
    loop {
        if let Some(path) = crate::services::game_log::eelog::locate_log() {
            return path;
        }
        if !std::mem::replace(&mut said, true) {
            eprintln!("tennoworth: EE.log not found yet - looking again every {} s (set TENNOWORTH_EELOG to override)", LOOK_AGAIN.as_secs());
        }
        std::thread::sleep(LOOK_AGAIN);
    }
}

/// What became of one trade the tailer offered to the ledger.
#[derive(Debug, PartialEq)]
struct Offered {
    /// The ledger has it; the tailer may move on.
    accepted: bool,
    /// A trade from before the app started was stored, so the trades left
    /// changed.
    earlier_recorded: bool,
    /// The ledger refused a trade it had not refused before: say so once.
    newly_blocked: Option<String>,
}

/// Offer one trade to the ledger. A trade from before the app started goes
/// into the ledger only: nobody is told, no listing changes and no scan is
/// nudged, since it was over when the app started. A live one goes through
/// `live`. Either way a refusal holds every later trade behind it, so both
/// pause recording in `outcome` and ask for the blocked notice.
fn offer_trade(
    db: &Db,
    trade: TradeEvent,
    position: &crate::services::game_log::eelog::LogPosition,
    replayed: bool,
    live: impl FnOnce(TradeEvent) -> LedgerOutcome,
    blocked: &mut Option<(String, u64)>,
    outcome: &mut crate::services::game_log::recording::PollOutcome,
) -> Offered {
    let result = match replayed {
        true => match db.insert_replayed_trade(&trade, position.observed_after, position) {
            Ok(Some(_)) => LedgerOutcome::Recorded,
            Ok(None) => LedgerOutcome::AlreadyKnown,
            Err(e) => LedgerOutcome::Failed(e.to_string()),
        },
        false => live(trade),
    };
    match result {
        LedgerOutcome::Failed(error) => {
            let id = (position.session.clone(), position.end);
            let newly_blocked = (blocked.as_ref() != Some(&id)).then(|| error.clone());
            *blocked = Some(id);
            outcome.ledger_error = Some(error);
            Offered {
                accepted: false,
                earlier_recorded: false,
                newly_blocked,
            }
        }
        recorded => {
            *blocked = None;
            outcome.accepted();
            Offered {
                accepted: true,
                earlier_recorded: replayed && matches!(recorded, LedgerOutcome::Recorded),
                newly_blocked: None,
            }
        }
    }
}

/// Tail EE.log on a thread of its own, once it can be found, publishing its
/// path to [`EeLogState`](crate::services::game_log::state::EeLogState),
/// recording health to `recorder` and every line to `game_events`. Until it is
/// found the SPA shows the "not found" state via `eelog_status`.
pub fn start_tailer(
    app: AppHandle,
    recorder: Arc<crate::services::game_log::recording::Recorder>,
    game_events: Arc<GameEvents>,
) {
    let spawned = std::thread::Builder::new()
        .name("eelog-tailer".into())
        .spawn(move || {
            let path = wait_for_log();
            eprintln!("tennoworth: tailing EE.log at {}", path.display());
            if let Some(state) = app.try_state::<crate::services::game_log::state::EeLogState>() {
                state.set_path(path.clone());
            }
            let reward_path = path.clone();
            let reward_events = game_events.clone();
            if let Err(error) = std::thread::Builder::new()
                .name("reward-log-watcher".into())
                .spawn(move || {
                    crate::services::game_log::eelog::watch_recent_text(
                        &reward_path,
                        std::time::Duration::from_millis(250),
                        move |text| reward_events.publish(GameEvent::RecentLog(text)),
                    );
                })
            {
                eprintln!("tennoworth: reward log watcher failed to start: {error}");
            }
            let p = path;
            let line_events = game_events;
            let mut blocked: Option<(String, u64)> = None;
            // Both callbacks describe the same poll, so the outcome is shared
            // rather than owned by either closure.
            let outcome = std::cell::RefCell::new(
                crate::services::game_log::recording::PollOutcome::default(),
            );
            let recorder = recorder.clone();
            let on_line = |line: &str| {
                if let Some(crate::services::game_log::signals::GameSignal::Language(language)) =
                    crate::services::game_log::signals::classify(line)
                {
                    outcome.borrow_mut().language(language);
                    announce_recording(&app, &outcome.borrow(), &recorder);
                }
                line_events.publish(GameEvent::LogLine(line));
            };
            crate::services::game_log::eelog::tail_forever_with_lines(
                &p,
                // Reward choices live for only 15 seconds. A two-second poll
                // let the retry hotkey beat the automatic trigger and start a
                // scan before the four slot markers had arrived.
                std::time::Duration::from_millis(250),
                on_line,
                |offer| crate::services::trading::trade_check::trade_offered(&app, offer),
                |trade, position, replayed| {
                    let offered = offer_trade(
                        &app.state::<Db>(),
                        trade,
                        &position,
                        replayed,
                        |trade| handle_trade(&app, trade, position.clone()),
                        &mut blocked,
                        &mut outcome.borrow_mut(),
                    );
                    if let Some(error) = &offered.newly_blocked {
                        report_ledger_blocked(&app, error, &position);
                    }
                    if offered.earlier_recorded {
                        let _ = app.emit(
                            crate::services::game_log::allowance::EVENT_ALLOWANCE_CHANGED,
                            (),
                        );
                    }
                    announce_recording(&app, &outcome.borrow(), &recorder);
                    offered.accepted
                },
                |kind| {
                    let reason = if kind == GapKind::Unconfirmed {
                        // The log reads fine, so the recording warning, if
                        // any, stays as it was. With automatic scanning on,
                        // the scan that ends the trading session settles the
                        // trades left, so there is nothing to ask the player.
                        let settled = app
                            .try_state::<crate::services::inventory::auto_scan::AutoScanState>()
                            .is_some_and(|scanner| scanner.trade_lost());
                        if !settled {
                            unconfirmed_trade(&app);
                        }
                        UNCONFIRMED_TRADE
                    } else {
                        outcome.borrow_mut().log_error = match kind.is_unread() {
                            true => kind.explanation().map(str::to_string),
                            // Rotation is what the game does on every restart;
                            // it is not a fault and must not leave a warning
                            // on screen.
                            false => None,
                        };
                        announce_recording(&app, &outcome.borrow(), &recorder);
                        MONITORING_INTERRUPTED
                    };
                    if app.state::<Db>().allowance_gap(reason).unwrap_or(false) {
                        let _ = app.emit(
                            crate::services::game_log::allowance::EVENT_ALLOWANCE_CHANGED,
                            (),
                        );
                    }
                },
                || {
                    outcome.borrow_mut().log_error = None;
                    announce_recording(&app, &outcome.borrow(), &recorder);
                },
                |earlier| {
                    crate::services::game_log::reactions::earlier(
                        earlier,
                        game_acquisition::scan::find_wf_pid().is_some(),
                        on_line,
                        |offer| crate::services::trading::trade_check::trade_offered(&app, offer),
                    )
                },
            );
        });
    if let Err(e) = spawned {
        eprintln!("tennoworth: eelog tailer thread failed to start: {e}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::trading::order_mutations::OrderMutations;
    use std::sync::atomic::{AtomicU32, Ordering};
    use wfm_trading::market::catalog::WfmCatalogItem;

    // Most cases here have no sets in play; the set cases call the module's
    // functions directly.
    fn plan_adjustments(
        trade: &TradeEvent,
        names: &BTreeMap<String, String>,
        orders: &[OwnSellOrder],
        tiers: &BTreeMap<String, Tier>,
    ) -> Vec<(OwnSellOrder, i64)> {
        super::plan_adjustments(trade, names, orders, tiers, &ScannedRanks::new(), &[])
    }

    fn adjustment_follow_up(
        trade: &TradeEvent,
        names: &BTreeMap<String, String>,
        orders: &[OwnSellOrder],
        tiers: &BTreeMap<String, Tier>,
    ) -> Vec<String> {
        super::adjustment_follow_up(trade, names, orders, tiers, &ScannedRanks::new(), &[])
    }

    fn nova_set() -> market_domain::ledger::LedgerSet {
        market_domain::ledger::LedgerSet {
            slug: "nova_prime_set".into(),
            name: "Nova Prime Set".into(),
            parts: ["Blueprint", "Chassis", "Neuroptics", "Systems"]
                .iter()
                .map(|part| market_domain::ledger::LedgerSetPart {
                    names: vec![format!("nova prime {}", part.to_lowercase())],
                    component: (*part).into(),
                    quantity: 1.0,
                })
                .collect(),
        }
    }

    fn nova_names() -> BTreeMap<String, String> {
        let mut m = names();
        for part in ["blueprint", "chassis", "neuroptics", "systems"] {
            m.insert(format!("nova prime {part}"), format!("nova_prime_{part}"));
        }
        m
    }

    fn nova_sale() -> TradeEvent {
        sale(vec![
            ("Nova Prime Blueprint", 1, "given"),
            ("Nova Prime Chassis", 1, "given"),
            ("Nova Prime Neuroptics", 1, "given"),
            ("Nova Prime Systems", 1, "given"),
        ])
    }

    #[test]
    fn a_set_sold_as_its_parts_reduces_the_set_listing_not_the_parts() {
        let orders = vec![
            order("o1", "nova_prime_set", 2),
            order("o2", "nova_prime_blueprint", 1),
        ];
        let sets = [nova_set()];
        let plan = super::plan_adjustments(
            &nova_sale(),
            &nova_names(),
            &orders,
            &untiered(),
            &ScannedRanks::new(),
            &sets,
        );
        assert_eq!(plan, vec![(order("o1", "nova_prime_set", 2), 1)]);
        assert!(super::adjustment_follow_up(
            &nova_sale(),
            &nova_names(),
            &orders,
            &untiered(),
            &ScannedRanks::new(),
            &sets
        )
        .is_empty());
    }

    #[test]
    fn parts_without_a_set_listing_reduce_their_own_listings() {
        let orders = vec![order("o2", "nova_prime_blueprint", 1)];
        let plan = super::plan_adjustments(
            &nova_sale(),
            &nova_names(),
            &orders,
            &untiered(),
            &ScannedRanks::new(),
            &[nova_set()],
        );
        assert_eq!(plan, vec![(order("o2", "nova_prime_blueprint", 1), 0)]);
    }

    #[test]
    fn an_incomplete_set_never_touches_the_set_listing() {
        let orders = vec![
            order("o1", "nova_prime_set", 1),
            order("o2", "nova_prime_blueprint", 1),
        ];
        let three = sale(vec![
            ("Nova Prime Blueprint", 1, "given"),
            ("Nova Prime Chassis", 1, "given"),
            ("Nova Prime Neuroptics", 1, "given"),
        ]);
        let plan = super::plan_adjustments(
            &three,
            &nova_names(),
            &orders,
            &untiered(),
            &ScannedRanks::new(),
            &[nova_set()],
        );
        assert_eq!(plan, vec![(order("o2", "nova_prime_blueprint", 1), 0)]);
    }

    #[test]
    fn the_notification_names_a_complete_set_and_any_spare_part() {
        let mut t = nova_sale();
        t.items.push(TradeItem {
            name: "Nova Prime Systems".into(),
            qty: 1,
            direction: "given".into(),
        });
        assert_eq!(
            trade_summary(&t, &[nova_set()]),
            vec![
                "Nova Prime Set".to_string(),
                "Nova Prime Systems".to_string()
            ]
        );
        assert_eq!(trade_summary(&t, &[]).len(), 5);
        t.kind = "purchase".into();
        assert!(trade_summary(&t, &[nova_set()]).is_empty());
    }

    fn names() -> BTreeMap<String, String> {
        let mut m = BTreeMap::new();
        m.insert("primed flow".into(), "primed_flow".into());
        m.insert("lith c5 relic".into(), "lith_c5_relic".into());
        m.insert("loki prime set".into(), "loki_prime_set".into());
        m.insert("ash prime set".into(), "ash_prime_set".into());
        m
    }
    fn untiered() -> BTreeMap<String, Tier> {
        BTreeMap::new()
    }
    fn order(id: &str, slug: &str, q: i64) -> OwnSellOrder {
        OwnSellOrder {
            id: id.into(),
            slug: slug.into(),
            rank: None,
            quantity: q,
            platinum: 10,
        }
    }
    fn ranked_order(id: &str, slug: &str, rank: u64, q: i64) -> OwnSellOrder {
        OwnSellOrder {
            rank: Some(rank),
            ..order(id, slug, q)
        }
    }
    fn tiers(entries: &[(&str, Tier)]) -> BTreeMap<String, Tier> {
        entries
            .iter()
            .map(|(slug, tier)| (slug.to_string(), *tier))
            .collect()
    }
    fn sale(items: Vec<(&str, i64, &str)>) -> TradeEvent {
        TradeEvent {
            partner: "Buyer".into(),
            kind: "sale".into(),
            plat: 40,
            items: items
                .into_iter()
                .map(|(n, q, d)| TradeItem {
                    name: n.into(),
                    qty: q,
                    direction: d.into(),
                })
                .collect(),
            log_stamp: None,
        }
    }

    /// A trade from before the app started that the ledger refuses holds every
    /// live trade behind it, so it must pause recording and raise the notice
    /// exactly as a refused live trade does.
    #[test]
    fn a_refused_earlier_trade_pauses_recording_like_a_live_one() {
        use crate::services::game_log::eelog::LogPosition;
        use crate::services::game_log::recording::PollOutcome;
        let db = Db::open_in_memory().unwrap();
        let at = |end| LogPosition {
            session: "log".into(),
            start: end - 1,
            end,
            observed_after: 1_000,
        };
        // The ledger refuses a kind it does not know.
        let refused = TradeEvent {
            kind: "unknown".into(),
            ..sale(vec![("Primed Flow", 1, "given")])
        };
        let mut blocked = None;
        let mut outcome = PollOutcome::default();
        let no_live = |_: TradeEvent| -> LedgerOutcome { panic!("an earlier trade is never live") };

        let first = offer_trade(
            &db,
            refused.clone(),
            &at(10),
            true,
            no_live,
            &mut blocked,
            &mut outcome,
        );
        assert!(!first.accepted);
        assert!(first.newly_blocked.is_some(), "the refusal is announced");
        assert!(matches!(outcome.stop(), Some(RecordingStop::Ledger { .. })));
        // Retried on the next poll: still paused, but announced only once.
        let again = offer_trade(
            &db,
            refused,
            &at(10),
            true,
            no_live,
            &mut blocked,
            &mut outcome,
        );
        assert_eq!(again.newly_blocked, None);
        assert!(matches!(outcome.stop(), Some(RecordingStop::Ledger { .. })));

        let stored = sale(vec![("Primed Flow", 1, "given")]);
        let recorded = offer_trade(
            &db,
            stored.clone(),
            &at(20),
            true,
            no_live,
            &mut blocked,
            &mut outcome,
        );
        assert_eq!(
            recorded,
            Offered {
                accepted: true,
                earlier_recorded: true,
                newly_blocked: None
            }
        );
        assert_eq!(outcome.stop(), None, "an accepted trade resumes recording");
        let known = offer_trade(
            &db,
            stored,
            &at(20),
            true,
            no_live,
            &mut blocked,
            &mut outcome,
        );
        assert!(known.accepted && !known.earlier_recorded);
        assert_eq!(db.list_trades(10).unwrap().len(), 1);
        assert_eq!(db.list_trades(10).unwrap()[0].at, 1_000, "timed by the log");
    }

    #[test]
    fn reviewed_batch_contention_leaves_auto_adjustment_for_manual_review() {
        static N: AtomicU32 = AtomicU32::new(0);
        let path = std::env::temp_dir().join(format!(
            "trade-contention-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let session = Arc::new(WfmSession::for_test(path));
        let listing = OrderMutations::new(Arc::clone(&session));
        let automatic = OrderMutations::new(Arc::clone(&session));
        let _batch = listing.begin_only().unwrap();

        let error = automatic.begin().err().unwrap();
        let follow_up = unavailable_adjustment_follow_up(&error);
        assert_eq!(error.code, "busy");
        assert!(follow_up.contains("Review My Orders"), "{follow_up}");
        assert!(!follow_up.contains("Sign in"), "{follow_up}");
        assert!(!follow_up.contains("next pass"), "{follow_up}");
        assert!(!follow_up.contains("updated"), "{follow_up}");
    }

    #[test]
    fn unavailable_adjustment_distinguishes_auth_from_other_failures() {
        for error in [
            crate::contracts::command_error::CmdError::needs_login(),
            crate::contracts::command_error::CmdError::needs_unlock(),
        ] {
            assert!(unavailable_adjustment_follow_up(&error).contains("Sign in or unlock"));
        }
        let error = crate::contracts::command_error::CmdError::internal("temporary failure");
        assert!(unavailable_adjustment_follow_up(&error).contains("Review My Orders"));
        assert!(!unavailable_adjustment_follow_up(&error).contains("Sign in"));
    }

    #[test]
    fn follow_up_identifies_unresolved_tiers_and_ambiguous_orders() {
        let trade = TradeEvent {
            partner: "Buyer".into(),
            kind: "sale".into(),
            plat: 30,
            log_stamp: None,
            items: vec![
                TradeItem {
                    name: "Primed Flow".into(),
                    qty: 1,
                    direction: "given".into(),
                },
                TradeItem {
                    name: "Unknown".into(),
                    qty: 1,
                    direction: "given".into(),
                },
                TradeItem {
                    name: "Part".into(),
                    qty: 1,
                    direction: "given".into(),
                },
            ],
        };
        let names = BTreeMap::from([
            ("primed flow".into(), "primed_flow".into()),
            ("part".into(), "part".into()),
        ]);
        let orders = vec![
            OwnSellOrder {
                id: "a".into(),
                slug: "part".into(),
                rank: None,
                quantity: 2,
                platinum: 10,
            },
            OwnSellOrder {
                id: "b".into(),
                slug: "part".into(),
                rank: None,
                quantity: 1,
                platinum: 10,
            },
        ];
        let messages = adjustment_follow_up(
            &trade,
            &names,
            &orders,
            &tiers(&[("primed_flow", Tier::Ranked)]),
        );
        assert_eq!(messages.len(), 3);
        assert!(messages.iter().all(|s| s.contains("review My Orders")));
        assert!(messages.iter().any(|s| s.contains("rank is unknown")));
        assert!(messages.iter().any(|s| s.contains("could not be resolved")));
        assert!(messages.iter().any(|s| s.contains("multiple matching")));
    }

    #[test]
    fn a_sale_decrements_the_matching_listing_and_deletes_at_zero() {
        let orders = vec![
            order("o1", "loki_prime_set", 3),
            order("o2", "ash_prime_set", 1),
        ];
        let plan = plan_adjustments(
            &sale(vec![
                ("Loki Prime Set", 1, "given"),
                ("Ash Prime Set", 1, "given"),
            ]),
            &names(),
            &orders,
            &untiered(),
        );
        assert_eq!(
            plan,
            vec![
                (order("o2", "ash_prime_set", 1), 0),
                (order("o1", "loki_prime_set", 3), 2),
            ]
        );
    }

    #[test]
    fn purchases_trades_received_items_and_unknown_names_adjust_nothing() {
        let orders = vec![order("o1", "primed_flow", 3)];
        let mut t = sale(vec![("Primed Flow", 1, "given")]);
        t.kind = "purchase".into();
        assert!(plan_adjustments(&t, &names(), &orders, &untiered()).is_empty());
        assert!(plan_adjustments(
            &sale(vec![("Primed Flow", 1, "received")]),
            &names(),
            &orders,
            &untiered(),
        )
        .is_empty());
        assert!(plan_adjustments(
            &sale(vec![("Some Unlisted Thing", 1, "given")]),
            &names(),
            &orders,
            &untiered(),
        )
        .is_empty());
        assert!(plan_adjustments(
            &sale(vec![("Primed Flow", 1, "given")]),
            &names(),
            &[],
            &untiered(),
        )
        .is_empty());
    }

    #[test]
    fn multiple_orders_for_one_slug_are_ambiguous_and_adjust_nothing() {
        let orders = vec![
            order("o1", "loki_prime_set", 1),
            order("o2", "loki_prime_set", 4),
        ];
        let plan = plan_adjustments(
            &sale(vec![("Loki Prime Set", 1, "given")]),
            &names(),
            &orders,
            &untiered(),
        );
        assert!(plan.is_empty());
    }

    #[test]
    fn ranked_and_subtyped_items_are_never_inferred_from_a_name_only_trade() {
        let orders = vec![
            order("rank-0", "primed_flow", 3),
            order("radiant", "lith_c5_relic", 2),
        ];
        let tiered = tiers(&[
            ("primed_flow", Tier::Ranked),
            ("lith_c5_relic", Tier::Subtyped),
        ]);
        let plan = plan_adjustments(
            &sale(vec![
                ("Primed Flow", 1, "given"),
                ("Lith C5 Relic", 1, "given"),
            ]),
            &names(),
            &orders,
            &tiered,
        );
        assert!(plan.is_empty());
    }

    #[test]
    fn a_tiered_item_does_not_block_an_unambiguous_untiered_adjustment() {
        let orders = vec![
            order("rank-0", "primed_flow", 3),
            order("set", "loki_prime_set", 2),
        ];
        let tiered = tiers(&[("primed_flow", Tier::Ranked)]);
        let plan = plan_adjustments(
            &sale(vec![
                ("Primed Flow", 1, "given"),
                ("Loki Prime Set", 1, "given"),
            ]),
            &names(),
            &orders,
            &tiered,
        );
        assert_eq!(plan, vec![(order("set", "loki_prime_set", 2), 1)]);
    }

    #[test]
    fn catalog_metadata_marks_ranked_and_subtyped_items_as_tiered() {
        let mut catalog = BTreeMap::new();
        catalog.insert(
            "primed_flow".into(),
            WfmCatalogItem {
                item_id: "mod".into(),
                bulk_tradable: false,
                session_supported: true,
                display_name: "Primed Flow".into(),
                max_rank: Some(10),
                subtypes: vec![],
            },
        );
        catalog.insert(
            "lith_c5_relic".into(),
            WfmCatalogItem {
                item_id: "relic".into(),
                bulk_tradable: true,
                session_supported: false,
                display_name: "Lith C5 Relic".into(),
                max_rank: None,
                subtypes: vec!["intact".into(), "radiant".into()],
            },
        );
        catalog.insert(
            "streamline".into(),
            WfmCatalogItem {
                item_id: "variant-mod".into(),
                bulk_tradable: false,
                session_supported: true,
                display_name: "Streamline".into(),
                max_rank: Some(5),
                subtypes: vec!["regular".into(), "atragraph".into()],
            },
        );
        catalog.insert(
            "loki_prime_set".into(),
            WfmCatalogItem {
                item_id: "set".into(),
                bulk_tradable: false,
                session_supported: false,
                display_name: "Loki Prime Set".into(),
                max_rank: None,
                subtypes: vec![],
            },
        );
        let unlocked = Unlocked {
            jwt: "test".into(),
            username: "test".into(),
            ingame_name: None,
            platform: "pc".into(),
            catalog: Arc::new(catalog),
            id_to_item: Arc::new(BTreeMap::new()),
        };
        assert_eq!(
            tiered_slugs(&unlocked),
            tiers(&[
                ("lith_c5_relic", Tier::Subtyped),
                ("primed_flow", Tier::Ranked),
                ("streamline", Tier::Ranked)
            ]),
        );
    }

    #[test]
    fn split_rank_reads_the_rarity_and_rank_the_game_prints() {
        // Lines as EE.log wrote them for real mod sales.
        assert_eq!(split_rank("Infernum (RARE RANK 0)"), ("Infernum", Some(0)));
        assert_eq!(
            split_rank("Brood's Oversurge (RARE RANK 0)"),
            ("Brood's Oversurge", Some(0))
        );
        assert_eq!(
            split_rank("Primed Flow (LEGENDARY RANK 10)"),
            ("Primed Flow", Some(10))
        );
        assert_eq!(split_rank(" Lith C5 Relic "), ("Lith C5 Relic", None));
        // Anything that is not exactly "(RARITY RANK n)" stays part of the name.
        assert_eq!(split_rank("Thing (RANK 3)"), ("Thing (RANK 3)", None));
        assert_eq!(
            split_rank("Thing (Rare Rank 3)"),
            ("Thing (Rare Rank 3)", None)
        );
        assert_eq!(
            split_rank("Thing (RARE RANK x)"),
            ("Thing (RARE RANK x)", None)
        );
    }

    #[test]
    fn a_ranked_sale_adjusts_the_order_of_the_rank_it_names() {
        let tiered = tiers(&[("infernum", Tier::Ranked)]);
        let infernum = BTreeMap::from([("infernum".to_string(), "infernum".to_string())]);
        // Three single-copy sales, as logged, clear the rank-0 listing of three.
        let orders = vec![
            ranked_order("r0", "infernum", 0, 3),
            ranked_order("r5", "infernum", 5, 1),
        ];
        let three = sale(vec![
            ("Infernum (RARE RANK 0)", 1, "given"),
            ("Infernum (RARE RANK 0)", 1, "given"),
            ("Infernum (RARE RANK 0)", 1, "given"),
        ]);
        assert_eq!(
            plan_adjustments(&three, &infernum, &orders, &tiered),
            vec![(ranked_order("r0", "infernum", 0, 3), 0)]
        );
        assert!(adjustment_follow_up(&three, &infernum, &orders, &tiered).is_empty());
        // A rank with no order of that rank, or no rank at all, adjusts nothing.
        for line in ["Infernum (RARE RANK 3)", "Infernum"] {
            let one = sale(vec![(line, 1, "given")]);
            assert!(
                plan_adjustments(&one, &infernum, &orders, &tiered).is_empty(),
                "{line}"
            );
        }
        // A relic stays untouched even if a line carried a rank.
        let relic = sale(vec![("Lith C5 Relic (RARE RANK 0)", 1, "given")]);
        let relic_orders = vec![order("relic", "lith_c5_relic", 2)];
        assert!(plan_adjustments(
            &relic,
            &names(),
            &relic_orders,
            &tiers(&[("lith_c5_relic", Tier::Subtyped)])
        )
        .is_empty());
    }

    /// `trades` as recorded rows, none adjusted yet.
    fn rows_of(trades: &[TradeEvent]) -> Vec<crate::persistence::TradeRow> {
        trades
            .iter()
            .zip(1..)
            .map(|(trade, id)| crate::persistence::TradeRow {
                id,
                at: 0,
                partner: trade.partner.clone(),
                kind: trade.kind.clone(),
                plat: trade.plat,
                items: trade.items.clone(),
                log_stamp: trade.log_stamp.clone(),
                wfm_closed: false,
                reading: None,
                replayed: false,
            })
            .collect()
    }

    /// A scan's copies by slug, where a path `slug@rank` holds copies at
    /// that rank and a bare slug copies at rank 0.
    fn by_slug_at(counts: &crate::persistence::RankCounts) -> RankCopies {
        let mut out = RankCopies::new();
        for (path, ranks) in &counts.copies {
            let (slug, at) = path.split_once('@').unwrap_or((path, "0"));
            for n in ranks.values() {
                *out.entry(slug.into())
                    .or_default()
                    .entry(at.parse().unwrap())
                    .or_default() += n;
            }
        }
        out
    }

    #[test]
    fn the_scan_after_a_sale_settles_which_rank_sold() {
        let tiered = tiers(&[("longbow_sharpshot", Tier::Ranked)]);
        let names = BTreeMap::from([(
            "longbow sharpshot".to_string(),
            "longbow_sharpshot".to_string(),
        )]);
        let copies = |ranks: &[(u64, i64)]| {
            RankCopies::from([(
                "longbow_sharpshot".to_string(),
                ranks.iter().copied().collect(),
            )])
        };
        // Owned at rank 0 and rank 5, so the sale itself adjusted nothing.
        let before = copies(&[(0, 5), (5, 2)]);
        let sold = sale(vec![("Longbow Sharpshot", 1, "given")]);
        let settle_from =
            |before: &RankCopies, trades: &[TradeEvent], after: &RankCopies, fused| {
                settled_by_scan(
                    &rows_of(trades),
                    &names,
                    &tiered,
                    before,
                    after,
                    fused,
                    |_| true,
                )
            };
        let settle =
            |trades: &[TradeEvent], after: &RankCopies| settle_from(&before, trades, after, false);

        // One rank-5 copy left: the sale was at rank 5, and its listing drops.
        let settled = settle(std::slice::from_ref(&sold), &copies(&[(0, 5), (5, 1)]));
        assert_eq!(settled.sold, sold.items);
        assert_eq!(settled.trades, BTreeSet::from([1]));
        assert_eq!(
            settled.ranks,
            ScannedRanks::from([("longbow_sharpshot".into(), BTreeSet::from([5]))])
        );
        let orders = vec![
            ranked_order("r0", "longbow_sharpshot", 0, 3),
            ranked_order("r5", "longbow_sharpshot", 5, 2),
        ];
        let lines = sale(
            settled
                .sold
                .iter()
                .map(|i| (i.name.as_str(), i.qty, "given"))
                .collect(),
        );
        assert_eq!(
            super::plan_adjustments(&lines, &names, &orders, &tiered, &settled.ranks, &[]),
            vec![(ranked_order("r5", "longbow_sharpshot", 5, 2), 1)]
        );
        // Two sales between the scans, both from rank 0.
        let settled = settle(&[sold.clone(), sold.clone()], &copies(&[(0, 3), (5, 2)]));
        assert_eq!(settled.sold.len(), 2);
        assert_eq!(settled.trades, BTreeSet::from([1, 2]));
        assert_eq!(settled.ranks["longbow_sharpshot"], BTreeSet::from([0]));

        // Anything the change does not explain leaves the listings alone.
        for (trades, after) in [
            // Nothing changed: the scan missed the trade.
            (vec![sold.clone()], copies(&[(0, 5), (5, 2)])),
            // Two ranks changed: a rank-up, or copies received.
            (vec![sold.clone()], copies(&[(0, 2), (5, 3)])),
            // One rank changed, by more than was sold.
            (vec![sold.clone()], copies(&[(0, 3), (5, 2)])),
            // The copies given include one traded away for no plat.
            (
                vec![
                    sold.clone(),
                    TradeEvent {
                        kind: "trade".into(),
                        ..sold.clone()
                    },
                ],
                copies(&[(0, 3), (5, 2)]),
            ),
        ] {
            let settled = settle(&trades, &after);
            assert!(settled.sold.is_empty(), "{after:?}");
            assert!(settled.ranks.is_empty(), "{after:?}");
        }
        // A sale already adjusted is not adjusted again, but its copies still
        // count against the change: two copies left, and one rank-0 copy
        // explains only one of them.
        let mut rows = rows_of(&[sold.clone(), sold.clone()]);
        rows[0].wfm_closed = true;
        let after = copies(&[(0, 4), (5, 2)]);
        let settled = settled_by_scan(&rows, &names, &tiered, &before, &after, false, |_| true);
        assert!(settled.sold.is_empty());
        rows[0].wfm_closed = false;
        let after = copies(&[(0, 3), (5, 2)]);
        let settled = settled_by_scan(&rows, &names, &tiered, &before, &after, false, |_| true);
        assert_eq!(settled.trades, BTreeSet::from([1, 2]));
        // A fusion since the earlier scan can have moved a copy between
        // ranks, so the one rank that changed need not be the rank sold.
        let settled = settle_from(
            &before,
            std::slice::from_ref(&sold),
            &copies(&[(0, 5), (5, 1)]),
            true,
        );
        assert!(settled.sold.is_empty());
        assert!(settled.ranks.is_empty());
        // Owned at one rank before: the sale already used it, so the scan has
        // nothing left to settle.
        let settled = settle_from(
            &copies(&[(0, 5)]),
            std::slice::from_ref(&sold),
            &copies(&[(0, 4)]),
            false,
        );
        assert!(settled.sold.is_empty());
        // A mod whose rank the log printed was never waiting.
        let settled = settle(
            &[sale(vec![("Longbow Sharpshot (RARE RANK 5)", 1, "given")])],
            &copies(&[(0, 5), (5, 1)]),
        );
        assert!(settled.sold.is_empty());
    }

    /// Three scans: recorded at 10:00, at 10:31 after a walk from 10:30, and
    /// at 11:00, with the given copies (`slug@rank`) of each.
    struct ThreeScans {
        db: Db,
        third: i64,
    }

    const TEN: i64 = 1796464800; // 2026-12-05T10:00:00Z

    impl ThreeScans {
        fn new(scans: [&[(&str, i64)]; 3]) -> (Self, impl Fn(i64) -> Option<i64>) {
            let db = Db::open_in_memory().unwrap();
            let mut ids = Vec::new();
            for (stamp, items) in [
                "2026-12-05T10:00:00Z",
                "2026-12-05T10:31:00Z",
                "2026-12-05T11:00:00Z",
            ]
            .into_iter()
            .zip(scans)
            {
                let items: Vec<_> = items
                    .iter()
                    .map(|(slug, count)| crate::persistence::SnapshotItem {
                        slug: slug.to_string(),
                        count: *count,
                        leveled: 0,
                    })
                    .collect();
                ids.push(
                    db.insert_snapshot("memory", Some(stamp), None, &items)
                        .unwrap(),
                );
            }
            let second = ids[1];
            let walk = move |id| (id == second).then_some(TEN + 30 * 60);
            (Self { db, third: ids[2] }, walk)
        }

        /// A trade recorded `minutes` past ten.
        fn trade(&self, minutes: f64, items: Vec<(&str, i64, &str)>) -> i64 {
            let end = self.db.list_trades(100).unwrap().len() as u64 + 1;
            let position = crate::services::game_log::eelog::LogPosition {
                session: "s".into(),
                start: end - 1,
                end,
                observed_after: 0,
            };
            self.db
                .insert_trade(&sale(items), TEN + (minutes * 60.0) as i64, &position)
                .unwrap()
                .unwrap()
        }

        fn settle(&self, walk: impl Fn(i64) -> Option<i64>) -> Settled {
            let window = settle_window(&self.db, self.third, TEN + 60 * 60, walk).unwrap();
            let after = by_slug_at(&self.db.snapshot_rank_counts(self.third).unwrap().unwrap());
            let names = BTreeMap::from([
                ("arcane energize".to_string(), "arcane_energize".to_string()),
                ("forma".to_string(), "forma".to_string()),
            ]);
            let tiered = tiers(&[("arcane_energize", Tier::Ranked)]);
            settle(&window, &after, &names, &tiered, 0, by_slug_at)
        }
    }

    #[test]
    fn a_sale_during_a_scans_walk_is_settled_across_that_scan() {
        // Energize at rank 0 and rank 3. One sells while the second scan
        // walks memory, and that scan does not show it.
        let (scans, walk) = ThreeScans::new([
            &[("arcane_energize", 2), ("arcane_energize@3", 1)],
            &[("arcane_energize", 2), ("arcane_energize@3", 1)],
            &[("arcane_energize", 2)],
        ]);
        let during = scans.trade(30.5, vec![("Arcane Energize", 1, "given")]);
        let settled = scans.settle(&walk);
        assert_eq!(settled.trades, BTreeSet::from([during]));
        assert_eq!(settled.ranks["arcane_energize"], BTreeSet::from([3]));
        // Without the walk's start, it is compared with the second scan only,
        // which the sale may predate: nothing settles.
        assert!(scans.settle(|_| None).sold.is_empty());
        // Once adjusted, it is not compared again.
        scans.db.mark_trade_wfm_closed(during).unwrap();
        assert!(scans.settle(&walk).sold.is_empty());
    }

    #[test]
    fn another_items_sale_during_a_walk_does_not_hold_a_sale_back() {
        // The first scan finds Energize at rank 0 x2 and rank 3 x1. Sale A at
        // 10:10 was settled at rank 0 by the second scan. During that scan's
        // walk an unlisted Forma sells, and nothing is adjusted for it. Sale B
        // at 10:45 is of Energize at rank 3.
        let (scans, walk) = ThreeScans::new([
            &[("arcane_energize", 2), ("arcane_energize@3", 1)],
            &[("arcane_energize", 1), ("arcane_energize@3", 1)],
            &[("arcane_energize", 1)],
        ]);
        let a = scans.trade(10.0, vec![("Arcane Energize", 1, "given")]);
        scans.db.mark_trade_wfm_closed(a).unwrap();
        scans.trade(30.5, vec![("Forma", 1, "given")]);
        let b = scans.trade(45.0, vec![("Arcane Energize", 1, "given")]);
        let settled = scans.settle(&walk);
        assert_eq!(settled.trades, BTreeSet::from([b]));
        assert_eq!(settled.ranks["arcane_energize"], BTreeSet::from([3]));
    }

    /// A sale read from the log after the fact is in the ledger, but a scan
    /// never adjusts a listing for it: the player may already have.
    #[test]
    fn a_scan_never_settles_a_sale_read_from_the_log_after_the_fact() {
        let db = Db::open_in_memory().unwrap();
        let tiered = tiers(&[("primed_flow", Tier::Ranked)]);
        let names = BTreeMap::from([("primed flow".to_string(), "primed_flow".to_string())]);
        let copies = |ranks: &[(u64, i64)]| {
            RankCopies::from([("primed_flow".to_string(), ranks.iter().copied().collect())])
        };
        // R0 and R10 owned, and one R10 gone by the next scan.
        let (before, after) = (copies(&[(0, 1), (10, 2)]), copies(&[(0, 1), (10, 1)]));
        let position = |end| crate::services::game_log::eelog::LogPosition {
            session: "s".into(),
            start: end - 1,
            end,
            observed_after: 0,
        };
        let sold = sale(vec![("Primed Flow", 1, "given")]);
        let settles = |rows: &[crate::persistence::TradeRow]| {
            !settled_by_scan(rows, &names, &tiered, &before, &after, false, |_| true)
                .sold
                .is_empty()
        };

        db.insert_replayed_trade(&sold, 100, &position(1)).unwrap();
        let replayed = db.trades_between(0, 200).unwrap();
        assert!(replayed[0].replayed);
        assert!(!replayed.iter().any(open_sale));
        assert!(!settles(&replayed));

        // The same sale recorded as it happened is settled at R10.
        let live = Db::open_in_memory().unwrap();
        live.insert_trade(&sold, 100, &position(1)).unwrap();
        let recorded = live.trades_between(0, 200).unwrap();
        assert!(recorded.iter().any(open_sale));
        assert!(settles(&recorded));
    }

    #[test]
    fn a_rank_is_not_taken_from_a_scan_the_log_shows_is_out_of_date() {
        let tiered = tiers(&[
            ("longbow_sharpshot", Tier::Ranked),
            ("serration", Tier::Ranked),
        ]);
        let names = BTreeMap::from([
            (
                "longbow sharpshot".to_string(),
                "longbow_sharpshot".to_string(),
            ),
            ("serration".to_string(), "serration".to_string()),
            ("forma".to_string(), "forma".to_string()),
        ]);
        let sold = sale(vec![
            ("Longbow Sharpshot", 1, "given"),
            ("Serration (RARE RANK 3)", 1, "given"),
            ("Forma", 1, "given"),
            ("Serration", 1, "received"),
        ]);
        let uncertain = |fused, received: &[&str]| {
            let received = received.iter().map(|s| s.to_string()).collect();
            uncertain_ranks(&sold.items, &names, &tiered, fused, &received)
        };
        let arcane = BTreeSet::from(["longbow_sharpshot".to_string()]);
        // Nothing since the scan: its ranks still hold.
        assert!(uncertain(false, &[]).is_empty());
        // Only the item given without its rank is affected; a printed rank
        // and an unranked item need no scan.
        assert_eq!(uncertain(true, &[]), arcane);
        assert_eq!(uncertain(false, &["longbow_sharpshot"]), arcane);
        // Copies of another item received change nothing for this one.
        assert!(uncertain(false, &["serration"]).is_empty());
    }

    #[test]
    fn a_sale_reads_its_rank_from_the_scan_that_finished_before_it() {
        let db = Db::open_in_memory().unwrap();
        let ten = 1796464800; // 2026-12-05T10:00:00Z
        let item = |slug: &str, count| crate::persistence::SnapshotItem {
            slug: slug.into(),
            count,
            leveled: 0,
        };
        // The first scan found the arcane at rank 0 only. The second, recorded
        // at 10:31, no longer has it: its walk caught the sale.
        db.insert_snapshot(
            "memory",
            Some("2026-12-05T10:00:00Z"),
            None,
            &[item("longbow_sharpshot", 1)],
        )
        .unwrap();
        db.insert_snapshot(
            "memory",
            Some("2026-12-05T10:31:00Z"),
            None,
            &[item("forma", 1)],
        )
        .unwrap();
        let tiered = tiers(&[("longbow_sharpshot", Tier::Ranked)]);
        let names = BTreeMap::from([(
            "longbow sharpshot".to_string(),
            "longbow_sharpshot".to_string(),
        )]);
        let sold = sale(vec![("Longbow Sharpshot", 1, "given")]);
        // A path "slug@rank" stands for copies at that rank.
        let by_slug = |counts: &crate::persistence::RankCounts| -> RankCopies {
            let mut out = RankCopies::new();
            for (path, ranks) in &counts.copies {
                let (slug, at) = path.split_once('@').unwrap_or((path, "0"));
                for n in ranks.values() {
                    *out.entry(slug.into())
                        .or_default()
                        .entry(at.parse().unwrap())
                        .or_default() += n;
                }
            }
            out
        };
        let ranks = |observed_after: i64, fused_at: i64| -> Option<BTreeSet<u64>> {
            reference_ranks(
                &db,
                &sold.items,
                i64::MAX,
                observed_after,
                &names,
                &tiered,
                fused_at,
                by_slug,
            )
            .get("longbow_sharpshot")
            .cloned()
        };
        let rank_zero = Some(BTreeSet::from([0]));

        // The trade began at 10:30, before the second scan finished: the first
        // scan says which copy left, though the second has none.
        assert_eq!(ranks(ten + 30 * 60, 0), rank_zero);
        // After the second scan, it is the one that counts.
        assert_eq!(ranks(ten + 32 * 60, 0), None);
        // A third scan, recorded later, finds a rank-3 copy: from the first
        // scan alone the trade still looks like rank 0, but the copy may have
        // been ranked before the trade, so the rank waits for a scan.
        db.insert_snapshot(
            "memory",
            Some("2026-12-05T10:40:00Z"),
            None,
            &[item("longbow_sharpshot@3", 1)],
        )
        .unwrap();
        assert_eq!(ranks(ten + 30 * 60, 0), Some(BTreeSet::from([0, 3])));
        assert_eq!(ranks(ten + 35 * 60, 0), Some(BTreeSet::from([3])));
        // No scan finished before the trade: nothing is inferred.
        assert_eq!(ranks(ten - 1, 0), None);
        // A fusion after the scan leaves the rank unknown; one before it does
        // not.
        let wider = Some(BTreeSet::from([0, 3]));
        assert_eq!(ranks(ten + 30 * 60, ten + 5), Some(BTreeSet::new()));
        assert_eq!(ranks(ten + 30 * 60, ten - 5), wider);
        // So do copies received since the scan.
        let position = crate::services::game_log::eelog::LogPosition {
            session: "s".into(),
            start: 0,
            end: 1,
            observed_after: ten,
        };
        db.insert_trade(
            &sale(vec![("Longbow Sharpshot", 1, "received")]),
            ten + 60,
            &position,
        )
        .unwrap();
        assert_eq!(ranks(ten + 30 * 60, 0), Some(BTreeSet::new()));
    }

    #[test]
    fn a_recorded_sale_is_read_later_as_its_adjustment_read_it() {
        let db = Db::open_in_memory().unwrap();
        let ten = 1796464800; // 2026-12-05T10:00:00Z
        let item = |slug: &str, count| crate::persistence::SnapshotItem {
            slug: slug.into(),
            count,
            leveled: 0,
        };
        // The arcane at rank 0 only; the scan at 10:31 caught the sale.
        db.insert_snapshot(
            "memory",
            Some("2026-12-05T10:00:00Z"),
            None,
            &[item("longbow_sharpshot", 1)],
        )
        .unwrap();
        db.insert_snapshot(
            "memory",
            Some("2026-12-05T10:31:00Z"),
            None,
            &[item("forma", 1)],
        )
        .unwrap();
        let tiered = tiers(&[("longbow_sharpshot", Tier::Ranked)]);
        let names = BTreeMap::from([(
            "longbow sharpshot".to_string(),
            "longbow_sharpshot".to_string(),
        )]);
        let by_slug = |counts: &crate::persistence::RankCounts| -> RankCopies {
            counts
                .copies
                .iter()
                .map(|(path, ranks)| (path.clone(), BTreeMap::from([(0, ranks.values().sum())])))
                .collect()
        };
        let mut end = 0;
        let mut record = |items: Vec<(&str, i64, &str)>, observed_after: i64, at: i64| {
            end += 1;
            let position = crate::services::game_log::eelog::LogPosition {
                session: "s".into(),
                start: end - 1,
                end,
                observed_after,
            };
            db.insert_trade(&sale(items), at, &position)
                .unwrap()
                .unwrap()
        };
        // The trade began before the second scan finished and was recorded
        // after it: its adjustment read the first scan, not the second.
        let sold = record(
            vec![("Longbow Sharpshot", 1, "given")],
            ten + 30 * 60,
            ten + 32 * 60,
        );
        // A copy received after the sale cannot have been the one it gave.
        record(
            vec![("Longbow Sharpshot", 1, "received")],
            ten + 33 * 60,
            ten + 33 * 60,
        );
        let later = record(
            vec![("Longbow Sharpshot", 1, "given")],
            ten + 34 * 60,
            ten + 34 * 60,
        );
        let copy = |id: i64| {
            let row = db
                .trades_between(0, i64::MAX)
                .unwrap()
                .into_iter()
                .find(|row| row.id == id)
                .unwrap();
            let ranks = recorded_ranks(&db, &row, &names, &tiered, 0, by_slug);
            sold_copy(&row.items[0].name, &names, &tiered, &ranks)
        };
        assert_eq!(
            copy(sold),
            Some(SoldCopy::At("longbow_sharpshot".into(), Some(0)))
        );
        // The sale after that copy arrived could not tell its rank.
        assert_eq!(
            copy(later),
            Some(SoldCopy::Unnamed("longbow_sharpshot".into()))
        );
    }

    #[test]
    fn an_arcane_logged_without_a_rank_takes_the_only_rank_the_scan_found() {
        // EE.log names an arcane by name alone: "Longbow Sharpshot", with no
        // rarity or rank, unlike a mod.
        let tiered = tiers(&[("longbow_sharpshot", Tier::Ranked)]);
        let names = BTreeMap::from([(
            "longbow sharpshot".to_string(),
            "longbow_sharpshot".to_string(),
        )]);
        let sold = sale(vec![("Longbow Sharpshot", 1, "given")]);
        let scan = |ranks: &[u64]| {
            ScannedRanks::from([(
                "longbow_sharpshot".to_string(),
                ranks.iter().copied().collect(),
            )])
        };
        let plan = |orders: &[OwnSellOrder], scanned: &ScannedRanks| {
            super::plan_adjustments(&sold, &names, orders, &tiered, scanned, &[])
        };
        let follow_up = |orders: &[OwnSellOrder], scanned: &ScannedRanks| {
            super::adjustment_follow_up(&sold, &names, orders, &tiered, scanned, &[])
        };

        // Only unranked copies owned: the sold copy was rank 0, so the rank-0
        // listing of one goes, and a rank-5 listing is left alone.
        let orders = vec![
            ranked_order("r0", "longbow_sharpshot", 0, 1),
            ranked_order("r5", "longbow_sharpshot", 5, 2),
        ];
        assert_eq!(
            plan(&orders, &scan(&[0])),
            vec![(ranked_order("r0", "longbow_sharpshot", 0, 1), 0)]
        );
        assert!(follow_up(&orders, &scan(&[0])).is_empty());
        // Only rank-5 copies owned: the rank-5 listing drops by one.
        assert_eq!(
            plan(&orders, &scan(&[5])),
            vec![(ranked_order("r5", "longbow_sharpshot", 5, 2), 1)]
        );

        // Owned at two ranks: the copy could be either, so nothing changes and
        // the user is told why.
        assert!(plan(&orders, &scan(&[0, 5])).is_empty());
        assert_eq!(
            follow_up(&orders, &scan(&[0, 5])),
            vec!["Longbow Sharpshot: owned at more than one rank, so the next scan will show which rank sold."]
        );
        // No scan with ranks, or one that never saw it: nothing is inferred.
        let unseen = ScannedRanks::from([("other".to_string(), BTreeSet::from([0]))]);
        for scanned in [ScannedRanks::new(), unseen] {
            assert!(plan(&orders, &scanned).is_empty());
            assert_eq!(
                follow_up(&orders, &scanned),
                vec!["Longbow Sharpshot: rank is unknown; review My Orders."]
            );
        }
        // A scan the log shows is out of date for the item: nothing is
        // inferred, and the user is told why.
        assert!(plan(&orders, &scan(&[])).is_empty());
        assert_eq!(
            follow_up(&orders, &scan(&[])),
            vec!["Longbow Sharpshot: the inventory changed since the last scan, so its rank is unknown; review My Orders."]
        );
        // The inferred rank has no listing: nothing to adjust.
        assert!(plan(
            &[ranked_order("r5", "longbow_sharpshot", 5, 2)],
            &scan(&[0])
        )
        .is_empty());
    }

    #[test]
    fn a_ranked_mod_with_variants_adjusts_its_only_listing_at_that_rank() {
        let tiered = tiers(&[("streamline", Tier::Ranked)]);
        let streamline = BTreeMap::from([("streamline".to_string(), "streamline".to_string())]);
        let sold = sale(vec![("Streamline (COMMON RANK 0)", 1, "given")]);
        // One listing at rank 0, whichever variant it is, is the one reduced.
        let one = vec![
            ranked_order("atragraph-0", "streamline", 0, 2),
            ranked_order("regular-5", "streamline", 5, 1),
        ];
        assert_eq!(
            plan_adjustments(&sold, &streamline, &one, &tiered),
            vec![(ranked_order("atragraph-0", "streamline", 0, 2), 1)]
        );
        // Both variants listed at rank 0: the log cannot say which one left.
        let both = vec![
            ranked_order("regular-0", "streamline", 0, 2),
            ranked_order("atragraph-0", "streamline", 0, 2),
        ];
        assert!(plan_adjustments(&sold, &streamline, &both, &tiered).is_empty());
        assert_eq!(
            adjustment_follow_up(&sold, &streamline, &both, &tiered),
            vec!["Streamline (COMMON RANK 0): multiple matching sell orders; review My Orders."]
        );
    }

    #[test]
    fn repeated_trade_lines_are_aggregated_before_one_adjustment() {
        let orders = vec![order("o1", "loki_prime_set", 5)];
        let plan = plan_adjustments(
            &sale(vec![
                ("Loki Prime Set", 1, "given"),
                ("Loki Prime Set", 2, "given"),
            ]),
            &names(),
            &orders,
            &untiered(),
        );
        assert_eq!(plan, vec![(order("o1", "loki_prime_set", 5), 2)]);
    }

    #[test]
    fn repeated_lines_do_not_make_ambiguous_orders_safe_to_adjust() {
        let orders = vec![
            order("o1", "loki_prime_set", 2),
            order("o2", "loki_prime_set", 5),
        ];
        let plan = plan_adjustments(
            &sale(vec![
                ("Loki Prime Set", 1, "given"),
                ("loki prime set", 9, "given"),
            ]),
            &names(),
            &orders,
            &untiered(),
        );
        assert!(plan.is_empty());
    }

    #[test]
    fn own_sell_orders_reads_valid_siblings_and_logs_refused_rows() {
        use wfm_trading::market::catalog::ItemMeta;
        let unlocked = Unlocked {
            jwt: String::new(),
            username: "fixture".into(),
            ingame_name: None,
            platform: "pc".into(),
            catalog: Arc::new(BTreeMap::new()),
            id_to_item: Arc::new(BTreeMap::from([(
                "item".into(),
                ItemMeta {
                    name: "Part".into(),
                    slug: "part".into(),
                },
            )])),
        };
        for body in [
            serde_json::json!({"data":{"sell":[
                {"id":"a","itemId":"item","platinum":10,"quantity":2},
                {"id":"odd","itemId":"item","platinum":10},
                {"id":"conflict","itemId":"item","type":"buy","platinum":10,"quantity":1}
            ],"buy":[]}}),
            serde_json::json!({"data":[
                {"id":"a","itemId":"item","type":"sell","platinum":10,"quantity":2},
                {"id":"odd","itemId":"item","type":"sell","platinum":10},
                {"id":"conflict","itemId":"item","type":"auction","platinum":10,"quantity":1}
            ]}),
        ] {
            let mut logs = Vec::new();
            let orders =
                own_sell_orders_with_log(&body, &unlocked, |reason| logs.push(reason.to_owned()));
            assert_eq!(orders, vec![order("a", "part", 2)]);
            assert_eq!(logs.len(), 2);
            assert!(
                logs.iter().any(|line| line.contains("quantity")),
                "{logs:?}"
            );
        }
    }

    /// A trade is only "adjusted" when WFM said so. The transport answers `Ok` for a
    /// request it managed to send, so reading that as success marks the trade closed
    /// and tells the user their listing changed while it still shows the old quantity.
    #[test]
    fn only_a_confirmed_status_counts_as_an_applied_adjustment() {
        assert!(mutation_accepted("ok"));
        assert!(
            !mutation_accepted("pending"),
            "a request that was not accepted is not an applied adjustment"
        );
        assert!(
            !mutation_accepted("uncertain_mutation"),
            "an ambiguous mutation is not an applied adjustment"
        );
        assert!(!mutation_accepted("error"));
    }

    #[test]
    fn trades_since_the_latest_scan_count_from_when_its_walk_began() {
        let db = Db::open_in_memory().unwrap();
        assert_eq!(counted_from(&db, |_| None), None);
        db.insert_snapshot("memory", Some("2026-12-05T10:00:00Z"), None, &[])
            .unwrap();
        let latest = db
            .insert_snapshot("memory", Some("2026-12-05T10:31:00Z"), None, &[])
            .unwrap();
        let taken_at = 1_796_466_660;
        assert_eq!(counted_from(&db, |_| None), Some(taken_at));
        // The walk began a minute before the snapshot was recorded.
        let walk = |id| (id == latest).then_some(taken_at - 60);
        assert_eq!(counted_from(&db, walk), Some(taken_at - 60));
    }
}
