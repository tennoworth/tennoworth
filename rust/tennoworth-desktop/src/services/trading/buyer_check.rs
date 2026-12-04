//! When a buyer turns up - a whisper tab opens, or someone the player is
//! whispering joins the squad - check what they are about to trade for before
//! the trade window opens: whether each sell listing still has the copies the
//! last scan found, and whether the player has trades left today.
//!
//! The log names the buyer, never what they asked for, so every listing is
//! checked. Nothing is changed; the player is told only when something needs
//! attention.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use super::trades::{OwnSellOrder, Tier};
use crate::persistence::Db;

/// How soon the same buyer can prompt another check: a whisper tab and a squad
/// join a minute apart are one conversation.
const SAME_BUYER: Duration = Duration::from_secs(10 * 60);
/// Remaining trades at or below this are worth a word before trading.
const FEW_TRADES_LEFT: u32 = 2;

/// How long a whisper tab marks its player as a buyer, so their squad join is
/// read as the trade about to happen rather than ordinary co-op.
const WHISPER_MEMORY: Duration = Duration::from_secs(30 * 60);

static RECENT: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
static WHISPERED: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());
static JOINED: Mutex<BTreeMap<String, Instant>> = Mutex::new(BTreeMap::new());

/// Whether a check for `buyer` at `now` is new: not one checked within
/// [`SAME_BUYER`]. Records it when it is.
fn first_in_a_while(recent: &mut BTreeMap<String, Instant>, buyer: &str, now: Instant) -> bool {
    recent.retain(|_, at| now.saturating_duration_since(*at) < SAME_BUYER);
    if recent.contains_key(buyer) {
        return false;
    }
    recent.insert(buyer.to_string(), now);
    true
}

/// Sell listings that ask for more copies than the last scan found, as lines
/// for the player. `unranked` is slug → copies; `ranked` is slug → rank →
/// copies, `None` when the scan predates ranked copies. Sets, relics and
/// items with variants are skipped: the scan does not count them the way a
/// listing names them.
pub(crate) fn listing_problems(
    orders: &[OwnSellOrder],
    unranked: &BTreeMap<String, u32>,
    ranked: Option<&BTreeMap<String, BTreeMap<u32, u32>>>,
    tiers: &BTreeMap<String, Tier>,
    display: impl Fn(&str) -> String,
) -> Vec<String> {
    let mut problems = Vec::new();
    for order in orders {
        if order.slug.ends_with("_set")
            || order.slug.ends_with("_relic")
            || tiers.get(&order.slug) == Some(&Tier::Subtyped)
        {
            continue;
        }
        let owned = match order.rank {
            None | Some(0) => unranked.get(&order.slug).copied().unwrap_or(0),
            Some(rank) => {
                let Some(ranked) = ranked else {
                    continue;
                };
                let Ok(rank) = u32::try_from(rank) else {
                    continue;
                };
                ranked
                    .get(&order.slug)
                    .and_then(|ranks| ranks.get(&rank))
                    .copied()
                    .unwrap_or(0)
            }
        };
        if i64::from(owned) >= order.quantity {
            continue;
        }
        let name = match order.rank {
            Some(rank) if tiers.get(&order.slug) == Some(&Tier::Ranked) => {
                format!("{} · rank {rank}", display(&order.slug))
            }
            _ => display(&order.slug),
        };
        problems.push(match owned {
            0 => format!("{name} is listed, but your last scan found none"),
            n => format!(
                "{name} is listed ×{}, but your last scan found {n}",
                order.quantity
            ),
        });
    }
    problems
}

/// A whisper tab opened with `buyer`: check, at most once per buyer in
/// [`SAME_BUYER`].
pub fn whisper_opened(app: &AppHandle, buyer: &str) {
    let now = Instant::now();
    crate::poison::guard(&WHISPERED).insert(buyer.to_string(), now);
    if first_in_a_while(&mut crate::poison::guard(&RECENT), buyer, now) {
        spawn_check(app);
    }
}

/// `player` joined the squad. Someone whispered in the last
/// [`WHISPER_MEMORY`] is coming to trade, so check again just before it, once
/// per join; anyone else is ordinary co-op.
pub fn squad_joined(app: &AppHandle, player: &str) {
    let now = Instant::now();
    let whispered = {
        let mut whispered = crate::poison::guard(&WHISPERED);
        whispered.retain(|_, at| now.saturating_duration_since(*at) < WHISPER_MEMORY);
        whispered.contains_key(player)
    };
    if whispered && first_in_a_while(&mut crate::poison::guard(&JOINED), player, now) {
        spawn_check(app);
    }
}

/// Check on a thread of its own: it may wait on warframe.market.
fn spawn_check(app: &AppHandle) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name("buyer-check".into())
        .spawn(move || check(&app));
    if let Err(e) = spawned {
        eprintln!("tennoworth: buyer check failed to start: {e}");
    }
}

fn check(app: &AppHandle) {
    let db = app.state::<Db>();
    let now = crate::services::unix_now();
    let mut lines = Vec::new();
    if let Some(left) = db.trade_allowance(now).ok().and_then(|view| view.remaining) {
        if left <= FEW_TRADES_LEFT {
            lines.push(match left {
                0 => "You have no trades left today".to_string(),
                1 => "You have 1 trade left today".to_string(),
                n => format!("You have {n} trades left today"),
            });
        }
    }
    lines.extend(listing_lines(app, &db));
    if lines.is_empty() {
        return;
    }
    crate::services::notifications::send(
        app,
        crate::services::notifications::Candidate::once(
            format!("buyer-check:{now}"),
            "trades",
            "Before you trade".into(),
            format!("{}.", lines.join(" · ")),
            "orders",
            now,
        ),
    );
}

/// The listing problems, or none when the market login is locked or the
/// listings cannot be read: this check never asks for anything.
fn listing_lines(app: &AppHandle, db: &Db) -> Vec<String> {
    let session = app.state::<Arc<crate::services::wfm::session::WfmSession>>();
    let Ok(unlocked) = session.require_unlocked() else {
        return Vec::new();
    };
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let Ok(unranked) = market.owned_quantities(db) else {
        return Vec::new();
    };
    let unranked: BTreeMap<String, u32> = unranked
        .into_iter()
        .map(|(slug, (owned, _))| (slug, owned))
        .collect();
    let ranked = market
        .owned_ranked_quantities(db)
        .ok()
        .flatten()
        .map(|ranked| {
            ranked
                .into_iter()
                .map(|(slug, ranks)| {
                    let ranks = ranks
                        .into_iter()
                        .map(|(rank, (owned, _))| (rank, owned))
                        .collect();
                    (slug, ranks)
                })
                .collect::<BTreeMap<_, BTreeMap<_, _>>>()
        });
    let body = match wfm_trading::orders::listing::list_user_order_rows(&unlocked) {
        Ok(body) => body,
        Err(e) => {
            eprintln!("tennoworth: buyer check could not read listings: {e}");
            return Vec::new();
        }
    };
    let orders = super::trades::own_sell_orders(&body, &unlocked);
    let tiers = super::trades::tiered_slugs(&unlocked);
    listing_problems(&orders, &unranked, ranked.as_ref(), &tiers, |slug| {
        unlocked
            .catalog
            .get(slug)
            .map(|item| item.display_name.clone())
            .unwrap_or_else(|| slug.to_string())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(slug: &str, rank: Option<u64>, quantity: i64) -> OwnSellOrder {
        OwnSellOrder {
            id: slug.into(),
            slug: slug.into(),
            rank,
            quantity,
        }
    }

    #[test]
    fn listings_asking_for_more_than_the_scan_found_are_named() {
        let tiers = BTreeMap::from([
            ("arcane_energize".to_string(), Tier::Ranked),
            ("glappid".to_string(), Tier::Subtyped),
        ]);
        let unranked = BTreeMap::from([
            ("arcane_energize".to_string(), 3),
            ("burston_prime_blueprint".to_string(), 1),
        ]);
        let ranked = BTreeMap::from([("arcane_energize".to_string(), BTreeMap::from([(5, 1)]))]);
        let orders = [
            order("arcane_energize", Some(0), 3),
            order("arcane_energize", Some(5), 2),
            order("burston_prime_blueprint", None, 1),
            order("primed_chamber", Some(3), 1),
            order("nova_prime_set", None, 1),
            order("glappid", None, 9),
        ];
        let display = |slug: &str| slug.replace('_', " ");
        assert_eq!(
            listing_problems(&orders, &unranked, Some(&ranked), &tiers, display),
            vec![
                "arcane energize · rank 5 is listed ×2, but your last scan found 1",
                "primed chamber is listed, but your last scan found none",
            ]
        );
        // Without ranked copies in the scan, ranked listings are not judged.
        assert_eq!(
            listing_problems(&orders, &unranked, None, &tiers, display),
            Vec::<String>::new()
        );
    }

    #[test]
    fn the_same_buyer_is_checked_once_in_a_while() {
        let mut recent = BTreeMap::new();
        let now = Instant::now();
        assert!(first_in_a_while(&mut recent, "Buyer", now));
        assert!(!first_in_a_while(
            &mut recent,
            "Buyer",
            now + Duration::from_secs(60)
        ));
        assert!(first_in_a_while(
            &mut recent,
            "Other",
            now + Duration::from_secs(60)
        ));
        assert!(first_in_a_while(&mut recent, "Buyer", now + SAME_BUYER));
    }
}
