//! Whether the player's sell listings still match what they own, checked when
//! it matters: as a trade is about to start, and after a scan changes the
//! answer.
//!
//! A trade is about to start when the trade window opens, or a moment before
//! when the dojo's trading post opens to pick a partner. Who the buyer is
//! changes nothing - every listing is checked - so nothing here reads chat or
//! keeps another player's name. The check reads the listings fresh each time:
//! a listing edited on the website never passes through the app.
//!
//! What the player owns is the last scan, less the copies given in trades the
//! ledger recorded since. Nothing is changed; the player is told only when
//! something needs attention.
//!
//! When the trade dialog shows a sale, its price is held against what the
//! player's own listings ask for the items given, before they press OK.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tauri::{AppHandle, Manager};

use super::trades::{OwnSellOrder, Tier};
use crate::persistence::Db;
use crate::services::game_log::eelog::TradeEvent;

/// Remaining trades at or below this are worth a word before trading.
const FEW_TRADES_LEFT: u32 = 2;

/// How long one trading visit lasts: the trading post and the trade window
/// seconds apart, or a run of trades with one buyer, say the same thing once.
const ONE_VISIT: Duration = Duration::from_secs(2 * 60);

/// Copies given since the last scan: slug → rank as logged → copies. `None`
/// is a copy the log named without a rank.
pub(crate) type SoldSince = BTreeMap<String, BTreeMap<Option<u64>, u32>>;

/// A sale paying under this share, in percent, of what the player's own
/// listings ask for the items given is worth a second look before accepting:
/// a mistyped price, or a buyer who swapped in a lower one.
const PRICE_FLOOR_PERCENT: u64 = 70;

/// The listings the last check read, and when: the price check at the trade
/// dialog reuses them, since the player may confirm within a second.
static LAST_ORDERS: Mutex<Option<(Instant, Vec<OwnSellOrder>)>> = Mutex::new(None);

/// What the last trade check said, and when.
static LAST_TRADE: Mutex<Option<(Instant, Vec<String>)>> = Mutex::new(None);
/// What the last early warning said; empty once the listings were fine again.
static LAST_WARNED: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// Whether a trade check saying `lines` at `now` is worth showing: something
/// needs attention, and it was not already said during this visit. Records it
/// when it is.
fn worth_telling(
    last: &mut Option<(Instant, Vec<String>)>,
    lines: &[String],
    now: Instant,
) -> bool {
    if lines.is_empty() {
        return false;
    }
    if let Some((at, said)) = last.as_ref() {
        if now.saturating_duration_since(*at) < ONE_VISIT && said.as_slice() == lines {
            return false;
        }
    }
    *last = Some((now, lines.to_vec()));
    true
}

/// Whether listing problems found after a scan are news: some, and not the
/// ones last warned about. Records them either way, so a problem fixed and
/// then back is news again.
fn newly_found(last: &mut Vec<String>, lines: Vec<String>) -> bool {
    let news = !lines.is_empty() && *last != lines;
    *last = lines;
    news
}

/// Sell listings that ask for more copies than the player has, as lines for
/// the player. `unranked` is slug → copies the last scan found; `ranked` is
/// slug → rank → copies, `None` when the scan predates ranked copies. `sold`
/// is what left in trades since; a ranked item logged without its rank counts
/// against every rank, so the check may warn but never hides a problem. Sets,
/// relics and items with variants are skipped: the scan does not count them
/// the way a listing names them.
pub(crate) fn listing_problems(
    orders: &[OwnSellOrder],
    unranked: &BTreeMap<String, u32>,
    ranked: Option<&BTreeMap<String, BTreeMap<u32, u32>>>,
    sold: &SoldSince,
    tiers: &BTreeMap<String, Tier>,
    display: impl Fn(&str) -> String,
) -> Vec<String> {
    let none = BTreeMap::new();
    let mut problems = Vec::new();
    for order in orders {
        if order.slug.ends_with("_set")
            || order.slug.ends_with("_relic")
            || tiers.get(&order.slug) == Some(&Tier::Subtyped)
        {
            continue;
        }
        let gone = sold.get(&order.slug).unwrap_or(&none);
        let count = |rank: Option<u64>| gone.get(&rank).copied().unwrap_or(0);
        let (scanned, sold_here) = match order.rank {
            None | Some(0) => (
                unranked.get(&order.slug).copied().unwrap_or(0),
                count(None) + count(Some(0)),
            ),
            Some(rank) => {
                let Some(ranked) = ranked else {
                    continue;
                };
                let Ok(at) = u32::try_from(rank) else {
                    continue;
                };
                let unnamed = if tiers.get(&order.slug) == Some(&Tier::Ranked) {
                    count(None)
                } else {
                    0
                };
                (
                    ranked
                        .get(&order.slug)
                        .and_then(|ranks| ranks.get(&at))
                        .copied()
                        .unwrap_or(0),
                    count(Some(rank)) + unnamed,
                )
            }
        };
        let owned = scanned.saturating_sub(sold_here);
        if i64::from(owned) >= order.quantity {
            continue;
        }
        let name = match order.rank {
            Some(rank) if tiers.get(&order.slug) == Some(&Tier::Ranked) => {
                format!("{} · rank {rank}", display(&order.slug))
            }
            _ => display(&order.slug),
        };
        let listed = if order.quantity == 1 {
            String::new()
        } else {
            format!(" ×{}", order.quantity)
        };
        problems.push(match (sold_here, owned) {
            (0, 0) => format!("{name} is listed, but your last scan found none"),
            (0, n) => format!("{name} is listed{listed}, but your last scan found {n}"),
            (_, 0) => {
                format!("{name} is listed{listed}, but trades since your last scan leave none")
            }
            (_, n) => {
                format!("{name} is listed{listed}, but trades since your last scan leave {n}")
            }
        });
    }
    problems
}

/// What the traded `items` gave away, by slug and logged rank. `names` maps a
/// lowercase display name to its slug; an item the catalog cannot name is
/// skipped.
pub(crate) fn given_away<'a>(
    items: impl IntoIterator<Item = &'a crate::contracts::trading::TradeItem>,
    names: &BTreeMap<String, String>,
) -> SoldSince {
    let mut sold = SoldSince::new();
    for item in items {
        if item.direction != "given" || item.qty <= 0 {
            continue;
        }
        let (base, rank) = super::trades::split_rank(&item.name);
        let Some(slug) = names.get(&base.to_lowercase()) else {
            continue;
        };
        let copies = u32::try_from(item.qty).unwrap_or(u32::MAX);
        let slot = sold
            .entry(slug.clone())
            .or_default()
            .entry(rank)
            .or_default();
        *slot = slot.saturating_add(copies);
    }
    sold
}

/// What a sale on offer pays against what the listings ask for the items it
/// gives, when it pays less than [`PRICE_FLOOR_PERCENT`] of that. An item
/// without a listing counts for nothing, and one logged without its rank at
/// its cheapest listing, so the asking total is never overstated.
pub(crate) fn price_warning(
    offer: &TradeEvent,
    orders: &[OwnSellOrder],
    names: &BTreeMap<String, String>,
) -> Option<String> {
    if offer.kind != "sale" {
        return None;
    }
    let mut asked = 0u64;
    let mut every_item_listed = true;
    for item in offer.items.iter().filter(|item| item.direction == "given") {
        let (base, rank) = super::trades::split_rank(&item.name);
        let price = names.get(&base.to_lowercase()).and_then(|slug| {
            orders
                .iter()
                .filter(|o| &o.slug == slug && (rank.is_none() || o.rank == rank))
                .map(|o| o.platinum)
                .min()
        });
        match price {
            Some(price) => asked += price * item.qty.max(0) as u64,
            None => every_item_listed = false,
        }
    }
    let paid = offer.plat.max(0) as u64;
    if asked == 0 || paid * 100 >= asked * PRICE_FLOOR_PERCENT {
        return None;
    }
    let what = if every_item_listed {
        "what you are giving"
    } else {
        "the listed items you are giving"
    };
    Some(format!(
        "This trade pays {paid}p; your listings ask {asked}p for {what}"
    ))
}

/// The trade dialog shows what is on offer: for a sale, check its price
/// against the listings on a thread of its own.
pub fn trade_offered(app: &AppHandle, offer: TradeEvent) {
    if offer.kind != "sale" {
        return;
    }
    spawn(app, "price-check", move |app| {
        let session = app.state::<Arc<crate::services::wfm::session::WfmSession>>();
        let Ok(unlocked) = session.require_unlocked() else {
            return;
        };
        if crate::services::game_log::reactions::playing_as(&unlocked.username) == Some(false) {
            return;
        }
        let cached = crate::poison::guard(&LAST_ORDERS)
            .as_ref()
            .filter(|(at, _)| at.elapsed() < ONE_VISIT)
            .map(|(_, orders)| orders.clone());
        let orders = match cached {
            Some(orders) => orders,
            None => match wfm_trading::orders::listing::list_user_order_rows(&unlocked) {
                Ok(body) => super::trades::own_sell_orders(&body, &unlocked),
                Err(e) => {
                    eprintln!("tennoworth: the price check could not read listings: {e}");
                    return;
                }
            },
        };
        let names = super::trades::name_to_slug(&unlocked);
        if let Some(line) = price_warning(&offer, &orders, &names) {
            let now = crate::services::unix_now();
            notify(
                app,
                "price-check",
                "Check the price before you accept",
                &[line],
                now,
            );
        }
    });
}

/// The trade window or the trading post opened: check on a thread of its own,
/// since it reads the listings from warframe.market.
pub fn trade_starting(app: &AppHandle) {
    spawn(app, "trade-check", |app| {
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
        lines.extend(listing_lines(app, &db, now));
        if !worth_telling(
            &mut crate::poison::guard(&LAST_TRADE),
            &lines,
            Instant::now(),
        ) {
            return;
        }
        notify(app, "trade-check", "Before you trade", &lines, now);
    });
}

/// A scan recorded a new inventory: say so when the listings no longer match
/// it, once per new set of problems. Blocking; the caller is already on a
/// thread of its own.
pub fn after_scan(app: &AppHandle) {
    let db = app.state::<Db>();
    let now = crate::services::unix_now();
    let lines = listing_lines(app, &db, now);
    if !newly_found(&mut crate::poison::guard(&LAST_WARNED), lines.clone()) {
        return;
    }
    let title = if lines.len() == 1 {
        "A listing needs attention"
    } else {
        "Listings need attention"
    };
    notify(app, "listing-check", title, &lines, now);
}

fn spawn(app: &AppHandle, name: &str, work: impl FnOnce(&AppHandle) + Send + 'static) {
    let app = app.clone();
    let spawned = std::thread::Builder::new()
        .name(name.into())
        .spawn(move || work(&app));
    if let Err(e) = spawned {
        eprintln!("tennoworth: {name} failed to start: {e}");
    }
}

fn notify(app: &AppHandle, key: &str, title: &str, lines: &[String], now: i64) {
    crate::services::notifications::send(
        app,
        crate::services::notifications::Candidate::once(
            format!("{key}:{now}"),
            "trades",
            title.into(),
            format!("{}.", lines.join(" · ")),
            "orders",
            now,
        ),
    );
}

/// The listing problems, or none when the market login is locked or the
/// listings cannot be read: this check never asks for anything.
fn listing_lines(app: &AppHandle, db: &Db, now: i64) -> Vec<String> {
    let session = app.state::<Arc<crate::services::wfm::session::WfmSession>>();
    let Ok(unlocked) = session.require_unlocked() else {
        return Vec::new();
    };
    // The game's inventory says nothing about another account's listings.
    if crate::services::game_log::reactions::playing_as(&unlocked.username) == Some(false) {
        return Vec::new();
    }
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
    let names = super::trades::name_to_slug(&unlocked);
    let sold = match db.latest_snapshot_taken_at() {
        Ok(Some(taken_at)) => db
            .trades_between(taken_at, now)
            .map(|trades| given_away(trades.iter().flat_map(|trade| &trade.items), &names))
            .unwrap_or_default(),
        _ => SoldSince::new(),
    };
    let body = match wfm_trading::orders::listing::list_user_order_rows(&unlocked) {
        Ok(body) => body,
        Err(e) => {
            eprintln!("tennoworth: the listing check could not read listings: {e}");
            return Vec::new();
        }
    };
    let orders = super::trades::own_sell_orders(&body, &unlocked);
    *crate::poison::guard(&LAST_ORDERS) = Some((Instant::now(), orders.clone()));
    let tiers = super::trades::tiered_slugs(&unlocked);
    listing_problems(&orders, &unranked, ranked.as_ref(), &sold, &tiers, |slug| {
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
            platinum: 50,
        }
    }

    fn tiers() -> BTreeMap<String, Tier> {
        BTreeMap::from([
            ("arcane_energize".to_string(), Tier::Ranked),
            ("primed_chamber".to_string(), Tier::Ranked),
            ("glappid".to_string(), Tier::Subtyped),
        ])
    }

    fn display(slug: &str) -> String {
        slug.replace('_', " ")
    }

    #[test]
    fn listings_asking_for_more_than_the_scan_found_are_named() {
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
        let none = SoldSince::new();
        assert_eq!(
            listing_problems(&orders, &unranked, Some(&ranked), &none, &tiers(), display),
            vec![
                "arcane energize · rank 5 is listed ×2, but your last scan found 1",
                "primed chamber · rank 3 is listed, but your last scan found none",
            ]
        );
        // Without ranked copies in the scan, ranked listings are not judged.
        assert_eq!(
            listing_problems(&orders, &unranked, None, &none, &tiers(), display),
            Vec::<String>::new()
        );
    }

    #[test]
    fn copies_traded_away_since_the_scan_no_longer_count() {
        let unranked = BTreeMap::from([("burston_prime_blueprint".to_string(), 2)]);
        let ranked = BTreeMap::from([(
            "arcane_energize".to_string(),
            BTreeMap::from([(0, 1), (5, 1)]),
        )]);
        let orders = [
            order("burston_prime_blueprint", None, 2),
            order("arcane_energize", Some(5), 1),
        ];
        // One blueprint sold, and an arcane the log named without its rank:
        // it may have been the rank 5 copy, so that listing is in doubt too.
        let sold = SoldSince::from([
            (
                "burston_prime_blueprint".to_string(),
                BTreeMap::from([(None, 1)]),
            ),
            ("arcane_energize".to_string(), BTreeMap::from([(None, 1)])),
        ]);
        assert_eq!(
            listing_problems(&orders, &unranked, Some(&ranked), &sold, &tiers(), display),
            vec![
                "burston prime blueprint is listed ×2, but trades since your last scan leave 1",
                "arcane energize · rank 5 is listed, but trades since your last scan leave none",
            ]
        );
        // A sale logged at another rank leaves the rank 5 listing alone.
        let elsewhere = SoldSince::from([(
            "arcane_energize".to_string(),
            BTreeMap::from([(Some(0), 1)]),
        )]);
        assert_eq!(
            listing_problems(
                &orders[1..],
                &unranked,
                Some(&ranked),
                &elsewhere,
                &tiers(),
                display
            ),
            Vec::<String>::new()
        );
    }

    #[test]
    fn only_copies_given_away_are_counted_by_slug_and_logged_rank() {
        let names = BTreeMap::from([
            ("primed flow".to_string(), "primed_flow".to_string()),
            ("arcane energize".to_string(), "arcane_energize".to_string()),
        ]);
        let item = |name: &str, qty: i64, direction: &str| crate::contracts::trading::TradeItem {
            name: name.into(),
            qty,
            direction: direction.into(),
        };
        let items = [
            item("Primed Flow (LEGENDARY RANK 10)", 1, "given"),
            item("Arcane Energize", 2, "given"),
            item("Platinum", 30, "received"),
            item("Arcane Energize", 1, "given"),
            item("Arcane Energize", 4, "received"),
            item("Unknown Thing", 1, "given"),
        ];
        assert_eq!(
            given_away(&items, &names),
            SoldSince::from([
                ("primed_flow".to_string(), BTreeMap::from([(Some(10), 1)])),
                ("arcane_energize".to_string(), BTreeMap::from([(None, 3)])),
            ])
        );
    }

    #[test]
    fn a_sale_far_under_the_listings_is_worth_a_second_look() {
        use crate::services::game_log::eelog::TradeItem;
        let names = BTreeMap::from([
            ("serration".to_string(), "serration".to_string()),
            ("primed flow".to_string(), "primed_flow".to_string()),
            ("forma".to_string(), "forma".to_string()),
        ]);
        // Each listing asks 50p a copy (`order`); rank 3 asks 20p.
        let orders = vec![
            order("serration", Some(0), 2),
            OwnSellOrder {
                platinum: 20,
                ..order("serration", Some(3), 1)
            },
            order("primed_flow", None, 1),
        ];
        let offer = |kind: &str, plat, items: &[(&str, i64, &str)]| TradeEvent {
            partner: "Buyer".into(),
            kind: kind.into(),
            plat,
            items: items
                .iter()
                .map(|(name, qty, direction)| TradeItem {
                    name: (*name).into(),
                    qty: *qty,
                    direction: (*direction).into(),
                })
                .collect(),
            log_stamp: None,
        };
        let warn = |event: &TradeEvent| price_warning(event, &orders, &names);

        // Two copies at 50p is 100p asked: 70p is fine, 69p is not.
        let two = [("Primed Flow", 2, "given"), ("Platinum", 69, "received")];
        assert_eq!(
            warn(&offer("sale", 69, &two)).as_deref(),
            Some("This trade pays 69p; your listings ask 100p for what you are giving")
        );
        assert_eq!(warn(&offer("sale", 70, &two)), None);
        // An unlisted item counts for nothing, and the line says so.
        assert_eq!(
            warn(&offer(
                "sale",
                30,
                &[("Primed Flow", 1, "given"), ("Forma", 3, "given")]
            ))
            .as_deref(),
            Some("This trade pays 30p; your listings ask 50p for the listed items you are giving")
        );
        // A logged rank picks its listing (rank 3 asks 20p, rank 0 50p); no
        // rank takes the cheapest.
        let one = |name, plat| warn(&offer("sale", plat, &[(name, 1, "given")]));
        assert!(one("Serration (RARE RANK 3)", 13).is_some());
        assert!(one("Serration (RARE RANK 3)", 14).is_none());
        assert!(one("Serration (RARE RANK 0)", 34).is_some());
        assert!(one("Serration (RARE RANK 0)", 35).is_none());
        assert!(one("Serration", 13).is_some());
        assert!(one("Serration", 14).is_none());
        // Nothing listed, received items, or not a sale: nothing to say.
        assert_eq!(warn(&offer("sale", 1, &[("Forma", 1, "given")])), None);
        assert_eq!(
            warn(&offer("sale", 1, &[("Primed Flow", 1, "received")])),
            None
        );
        assert_eq!(
            warn(&offer("trade", 0, &[("Primed Flow", 1, "given")])),
            None
        );
    }

    #[test]
    fn one_visit_says_the_same_thing_once() {
        let mut last = None;
        let now = Instant::now();
        let lines = vec!["x is listed, but your last scan found none".to_string()];
        assert!(!worth_telling(&mut last, &[], now));
        assert!(worth_telling(&mut last, &lines, now));
        // The trade window seconds after the trading post.
        assert!(!worth_telling(
            &mut last,
            &lines,
            now + Duration::from_secs(4)
        ));
        // Something changed mid-visit, such as a sale.
        let more = vec![lines[0].clone(), "You have 1 trade left today".to_string()];
        assert!(worth_telling(
            &mut last,
            &more,
            now + Duration::from_secs(30)
        ));
        // The next visit.
        assert!(worth_telling(
            &mut last,
            &more,
            now + Duration::from_secs(30) + ONE_VISIT
        ));
    }

    #[test]
    fn a_scan_warns_only_about_new_problems() {
        let mut last = Vec::new();
        let one = vec!["x is listed, but your last scan found none".to_string()];
        assert!(!newly_found(&mut last, Vec::new()));
        assert!(newly_found(&mut last, one.clone()));
        assert!(!newly_found(&mut last, one.clone()));
        // Fixed, then broken again.
        assert!(!newly_found(&mut last, Vec::new()));
        assert!(newly_found(&mut last, one));
    }
}
