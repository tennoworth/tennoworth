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
//! that rank. A ranked item at more than one rank, or one the scan never saw,
//! and every relic refinement or other variant, is never adjusted. A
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
use crate::services::game_log::eelog::{TradeEvent, TradeItem};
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
fn tiered_slugs(unlocked: &Unlocked) -> BTreeMap<String, Tier> {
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

/// The ranks the latest scan found each item at, 0 for unranked copies. Empty
/// when that scan predates ranked copies, so nothing is inferred from it.
pub type ScannedRanks = BTreeMap<String, BTreeSet<u64>>;

/// The order a given trade line can adjust: its slug and, for a ranked item,
/// the rank the log printed. EE.log names an arcane without its rank, so when
/// the latest scan found the item at one rank only, the copy traded was at
/// that rank. `Err` names why the line cannot be matched.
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
                Some(ranks) if ranks.len() == 1 => Ok((slug, ranks.first().map(|r| **r))),
                Some(ranks) if ranks.len() > 1 => {
                    Err("rank is unknown, and your last scan found it at more than one rank")
                }
                _ => Err("rank is unknown"),
            },
        },
        Some(Tier::Subtyped) => Err("refinement or variant is unknown"),
    }
}

/// The ranks of each item in the latest scan, for [`sold_identity`]. Every
/// copy counts, in use or not: a wider set of ranks can only stop an
/// inference, never make a wrong one. A scan without ranked copies yields
/// nothing.
fn scanned_ranks(market: &crate::services::market::sellables::MarketData, db: &Db) -> ScannedRanks {
    let (Ok(Some(ranked)), Ok(unranked)) = (
        market.owned_ranked_quantities(db),
        market.owned_quantities(db),
    ) else {
        return ScannedRanks::new();
    };
    let mut out = ScannedRanks::new();
    for (slug, (owned, _)) in unranked {
        if owned > 0 {
            out.entry(slug).or_default().insert(0);
        }
    }
    for (slug, ranks) in ranked {
        for (rank, (owned, _)) in ranks {
            if owned > 0 {
                out.entry(slug.clone()).or_default().insert(u64::from(rank));
            }
        }
    }
    out
}

/// One of the user's sell orders, as much of it as the adjustment needs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OwnSellOrder {
    pub id: String,
    pub slug: String,
    pub rank: Option<u64>,
    pub quantity: i64,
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
            Some(format!("{name}: {reason}; review My Orders."))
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

/// Record + notify + adjust. Blocking; called from the tailer thread.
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
        "busy" => "Another order change blocked the automatic adjustment for this sale. Review My Orders after it finishes; the sold listing was not adjusted.",
        "needs_login" | "needs_unlock" => "Sign in or unlock your market login to review sell orders.",
        _ => "Could not adjust the sold listing automatically. Review My Orders.",
    }
}

/// Record + notify + adjust. Blocking; called from the tailer thread.
pub fn handle_trade(
    app: &AppHandle,
    trade: TradeEvent,
    position: crate::services::game_log::eelog::LogPosition,
) -> LedgerOutcome {
    let db = app.state::<Db>();
    let now = unix_now();
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let sets = market.ledger_sets();
    let id = match db.insert_trade(&trade, now, &position) {
        Ok(Some(id)) => id,
        Ok(None) => return LedgerOutcome::AlreadyKnown,
        Err(e) => return LedgerOutcome::Failed(e.to_string()),
    };
    let _ = app.emit(
        crate::services::game_log::allowance::EVENT_ALLOWANCE_CHANGED,
        (),
    );
    let mut adjusted: Vec<(String, i64)> = Vec::new();
    let mut follow_up: Vec<String> = Vec::new();

    let auto_close_on = db
        .get_setting(SETTING_AUTO_CLOSE)
        .ok()
        .flatten()
        .map(|v| v != "off")
        .unwrap_or(true);
    if trade.kind == "sale" && !auto_close_on {
        follow_up.push("Automatic listing adjustment is off. Review your sell orders.".into());
    }
    if trade.kind == "sale" && auto_close_on {
        let session = app.state::<Arc<WfmSession>>();
        // A completion can land while a reviewed batch is mid-flight, and that
        // batch reconciled against the orders this adjustment is about to
        // change. Taking the account here stops the two interleaving. When
        // busy, the sale stays recorded but the listing needs manual review:
        // trade deduplication will not run this adjustment again.
        let mutations =
            crate::services::trading::order_mutations::OrderMutations::new(Arc::clone(&session));
        // Bound before the branch: an `if let` scrutinee's temporary outlives
        // the binding, so the guard would be dropped after the coordinator it
        // borrows from.
        let claim = mutations.begin();
        if let Ok((_guard, unlocked)) = claim {
            match list_user_order_rows(&unlocked) {
                Ok(body) => {
                    let orders = own_sell_orders(&body, &unlocked);
                    let names = name_to_slug(&unlocked);
                    let tiers = tiered_slugs(&unlocked);
                    let scanned = scanned_ranks(&market, &db);
                    follow_up.extend(adjustment_follow_up(
                        &trade, &names, &orders, &tiers, &scanned, &sets,
                    ));
                    for (order, new_qty) in
                        plan_adjustments(&trade, &names, &orders, &tiers, &scanned, &sets)
                    {
                        // A delete answers with plain Ok; an update carries a per-order
                        // status that has to be read before anything is claimed.
                        let outcome: Result<bool, anyhow::Error> = if new_qty == 0 {
                            delete_order(&unlocked, &order.id).map(|()| true)
                        } else {
                            update_order(
                                &unlocked,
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
                            Ok(false) => {
                                follow_up.push(format!(
                                    "{}: listing update was not confirmed; review My Orders.",
                                    order.slug
                                ));
                            }
                            Ok(true) => {
                                let set = sets.iter().find(|set| set.slug == order.slug);
                                let name = set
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
                                    .unwrap_or_else(|| order.slug.clone());
                                adjusted.push((name, new_qty));
                            }
                            Err(e) => {
                                follow_up.push(format!(
                                    "{}: listing update failed; review My Orders.",
                                    order.slug
                                ));
                                eprintln!("tennoworth: auto-close of {} failed: {e}", order.slug)
                            }
                        }
                    }
                    if !adjusted.is_empty() {
                        let _ = db.mark_trade_wfm_closed(id);
                    }
                }
                Err(e) => {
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
    LedgerOutcome::Recorded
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
    match app.state::<Db>().allowance_gap() {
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

/// Start tailing EE.log if it can be found, publishing recording health to
/// `recorder` and every line to `game_events`. Silent no-op otherwise (the SPA
/// shows the "not found" state via `eelog_status`).
pub fn start_tailer(
    app: AppHandle,
    recorder: Arc<crate::services::game_log::recording::Recorder>,
    game_events: Arc<GameEvents>,
) -> Option<std::path::PathBuf> {
    let path = crate::services::game_log::eelog::locate_log()?;
    let p = path.clone();
    let reward_path = path.clone();
    let line_events = game_events.clone();
    let spawned = std::thread::Builder::new()
        .name("eelog-tailer".into())
        .spawn(move || {
            let mut blocked: Option<(String, u64)> = None;
            // Both callbacks describe the same poll, so the outcome is shared
            // rather than owned by either closure.
            let outcome = std::cell::RefCell::new(
                crate::services::game_log::recording::PollOutcome::default(),
            );
            let recorder = recorder.clone();
            crate::services::game_log::eelog::tail_forever_with_lines(
                &p,
                // Reward choices live for only 15 seconds. A two-second poll
                // let the retry hotkey beat the automatic trigger and start a
                // scan before the four slot markers had arrived.
                std::time::Duration::from_millis(250),
                move |line| line_events.publish(GameEvent::LogLine(line)),
                |trade, position| match handle_trade(&app, trade, position.clone()) {
                    LedgerOutcome::Failed(error) => {
                        let id = (position.session.clone(), position.end);
                        if blocked.as_ref() != Some(&id) {
                            blocked = Some(id);
                            report_ledger_blocked(&app, &error, &position);
                        }
                        outcome.borrow_mut().ledger_error = Some(error);
                        announce_recording(&app, &outcome.borrow(), &recorder);
                        false
                    }
                    _ => {
                        blocked = None;
                        outcome.borrow_mut().accepted();
                        announce_recording(&app, &outcome.borrow(), &recorder);
                        true
                    }
                },
                |kind| {
                    outcome.borrow_mut().log_error = match kind.is_unread() {
                        true => kind.explanation().map(str::to_string),
                        // Rotation is what the game does on every restart; it is
                        // not a fault and must not leave a warning on screen.
                        false => None,
                    };
                    announce_recording(&app, &outcome.borrow(), &recorder);
                    if app.state::<Db>().allowance_gap().unwrap_or(false) {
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
            );
        });
    match spawned {
        Ok(_) => {
            if let Err(error) = std::thread::Builder::new()
                .name("reward-log-watcher".into())
                .spawn(move || {
                    crate::services::game_log::eelog::watch_recent_text(
                        &reward_path,
                        std::time::Duration::from_millis(250),
                        move |text| game_events.publish(GameEvent::RecentLog(text)),
                    );
                })
            {
                eprintln!("tennoworth: reward log watcher failed to start: {error}");
            }
            Some(path)
        }
        Err(e) => {
            eprintln!("tennoworth: eelog tailer thread failed to start: {e}");
            None
        }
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
            },
            OwnSellOrder {
                id: "b".into(),
                slug: "part".into(),
                rank: None,
                quantity: 1,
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
            vec!["Longbow Sharpshot: rank is unknown, and your last scan found it at more than one rank; review My Orders."]
        );
        // No scan with ranks, or a scan that never saw it: nothing is inferred.
        for scanned in [ScannedRanks::new(), scan(&[])] {
            assert!(plan(&orders, &scanned).is_empty());
            assert_eq!(
                follow_up(&orders, &scanned),
                vec!["Longbow Sharpshot: rank is unknown; review My Orders."]
            );
        }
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
}
