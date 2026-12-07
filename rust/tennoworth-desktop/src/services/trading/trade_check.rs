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
//! ledger recorded since. A sale whose rank the next scan settles is left out
//! while automatic scanning is on: that scan adjusts the listing itself.
//! Nothing is changed; the player is told only when something needs attention.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use market_domain::listing::{assess_listings, HealthInput, HealthKind, HealthPrefs, PriceRule};
use market_domain::orders::OrderSide;
use tauri::{AppHandle, Manager};

use super::trades::{OwnSellOrder, SoldCopy, Tier};
use crate::persistence::Db;

/// Remaining trades at or below this are worth a word before trading.
const FEW_TRADES_LEFT: u32 = 2;

/// How long one trading visit lasts: the trading post and the trade window
/// seconds apart, or a run of trades with one buyer, say the same thing once.
const ONE_VISIT: Duration = Duration::from_secs(2 * 60);

/// The webview's Listing health preferences; the verdicts muted there are
/// muted here too.
const SETTING_LISTING_HEALTH: &str = "listing-health";

/// Copies given since the last scan: slug → rank as logged → copies. `None`
/// is a copy the log named without a rank.
pub(crate) type SoldSince = BTreeMap<String, BTreeMap<Option<u64>, u32>>;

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

/// What one listing can be measured against: the copies the last scan found
/// at its rank, and those given since. `unsure` of the copies given are of a
/// ranked item the log named without its rank: they may or may not have been
/// at this rank.
struct Holding {
    scanned: u32,
    sold: u32,
    unsure: u32,
}

impl Holding {
    /// The listing of `order`, or `None` when the scan does not count it the
    /// way the listing names it: sets, relics and items with variants, and a
    /// ranked listing when the scan predates ranked copies. A ranked item
    /// logged without its rank counts against every rank, so the check may
    /// warn but never hides a problem; the warning says it may.
    fn of(
        order: &OwnSellOrder,
        unranked: &BTreeMap<String, u32>,
        ranked: Option<&BTreeMap<String, BTreeMap<u32, u32>>>,
        sold: &SoldSince,
        tiers: &BTreeMap<String, Tier>,
    ) -> Option<Self> {
        if order.slug.ends_with("_set")
            || order.slug.ends_with("_relic")
            || tiers.get(&order.slug) == Some(&Tier::Subtyped)
        {
            return None;
        }
        let none = BTreeMap::new();
        let gone = sold.get(&order.slug).unwrap_or(&none);
        let count = |rank: Option<u64>| gone.get(&rank).copied().unwrap_or(0);
        // For an item without ranks the log's name is the whole answer.
        let unsure = if tiers.get(&order.slug) == Some(&Tier::Ranked) {
            count(None)
        } else {
            0
        };
        Some(match order.rank {
            None | Some(0) => Self {
                scanned: unranked.get(&order.slug).copied().unwrap_or(0),
                sold: count(None) + count(Some(0)),
                unsure,
            },
            Some(rank) => {
                let at = u32::try_from(rank).ok()?;
                Self {
                    scanned: ranked?
                        .get(&order.slug)
                        .and_then(|ranks| ranks.get(&at))
                        .copied()
                        .unwrap_or(0),
                    sold: count(Some(rank)) + unsure,
                    unsure,
                }
            }
        })
    }

    fn owned(&self) -> u32 {
        self.scanned.saturating_sub(self.sold)
    }
}

/// Sell listings that ask for more copies than the player has, as lines for
/// the player. `unranked` is slug → copies the last scan found; `ranked` is
/// slug → rank → copies, `None` when the scan predates ranked copies. `sold`
/// is what left in trades since. The verdict is Listing health's own
/// ([`assess_listings`]), so the kinds the player muted there (`muted`) stay
/// quiet here too.
pub(crate) fn listing_problems(
    orders: &[OwnSellOrder],
    unranked: &BTreeMap<String, u32>,
    ranked: Option<&BTreeMap<String, BTreeMap<u32, u32>>>,
    sold: &SoldSince,
    tiers: &BTreeMap<String, Tier>,
    muted: &[HealthKind],
    display: impl Fn(&str) -> String,
) -> Vec<String> {
    let measured: Vec<(&OwnSellOrder, Holding)> = orders
        .iter()
        .filter_map(|order| Some((order, Holding::of(order, unranked, ranked, sold, tiers)?)))
        .collect();
    let inputs: Vec<HealthInput> = measured
        .iter()
        .enumerate()
        .map(|(at, (order, holding))| HealthInput {
            id: at.to_string(),
            slug: order.slug.clone(),
            name: display(&order.slug),
            platinum: None,
            quantity: Some(order.quantity as f64),
            side: Some(OrderSide::Sell),
            per_trade: None,
            vol: None,
            live: None,
            owned: Some(f64::from(holding.owned())),
            stats: None,
        })
        .collect();
    let prefs = HealthPrefs {
        rule: PriceRule {
            basis: None,
            offset: 0.0,
        },
        tolerance: 0.0,
        muted: muted.to_vec(),
    };
    assess_listings(&inputs, &prefs)
        .issues
        .iter()
        .filter(|issue| matches!(issue.kind, HealthKind::ExcessQty | HealthKind::NotOwned))
        .filter_map(|issue| {
            let (order, holding) = measured.get(issue.id.parse::<usize>().ok()?)?;
            Some(problem_line(order, holding, tiers, &issue.name))
        })
        .collect()
}

/// How a listing short of copies is put to the player.
fn problem_line(
    order: &OwnSellOrder,
    holding: &Holding,
    tiers: &BTreeMap<String, Tier>,
    display: &str,
) -> String {
    let name = match order.rank {
        Some(rank) if tiers.get(&order.slug) == Some(&Tier::Ranked) => {
            format!("{display} · rank {rank}")
        }
        _ => display.to_string(),
    };
    let listed = if order.quantity == 1 {
        String::new()
    } else {
        format!(" ×{}", order.quantity)
    };
    // Short on the scan alone, before any copy of unknown rank: a fact, so
    // the scan is what the line names.
    let scan_short = i64::from(holding.scanned) < order.quantity;
    if holding.sold == 0 || (holding.sold == holding.unsure && scan_short) {
        return match holding.scanned {
            0 => format!("{name} is listed, but your last scan found none"),
            n => format!("{name} is listed{listed}, but your last scan found {n}"),
        };
    }
    let left = match holding.owned() {
        0 => "none".to_string(),
        n => n.to_string(),
    };
    if holding.unsure > 0 {
        // A guess must read as one: the copy may have left from another rank,
        // and the listing may be fine.
        return format!(
            "{name} is listed{listed}, but trades since your last scan may leave {left}: \
             the game log does not say which rank sold"
        );
    }
    format!("{name} is listed{listed}, but trades since your last scan leave {left}")
}

/// What `trades` (kind, item) gave away, by slug and rank. `copy` says what a
/// trade line sold ([`super::trades::sold_copy`]). When `scan_settles`, the
/// next scan is coming and will adjust the listing of a sale that waits for
/// it, so that sale is left out: the sale notice already said the app will fix
/// the listing, and the trade check must not tell the player to.
pub(crate) fn given_away<'a>(
    trades: impl IntoIterator<Item = (&'a str, &'a crate::contracts::trading::TradeItem)>,
    copy: impl Fn(&str) -> Option<SoldCopy>,
    scan_settles: bool,
) -> SoldSince {
    let mut sold = SoldSince::new();
    for (kind, item) in trades {
        if item.direction != "given" || item.qty <= 0 {
            continue;
        }
        let (slug, rank) = match copy(&item.name) {
            None => continue,
            Some(SoldCopy::At(slug, rank)) => (slug, rank),
            Some(SoldCopy::WaitsForScan(_)) if scan_settles && kind == "sale" => continue,
            Some(SoldCopy::Unnamed(slug) | SoldCopy::WaitsForScan(slug)) => (slug, None),
        };
        let copies = u32::try_from(item.qty).unwrap_or(u32::MAX);
        let slot = sold.entry(slug).or_default().entry(rank).or_default();
        *slot = slot.saturating_add(copies);
    }
    sold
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
    let tiers = super::trades::tiered_slugs(&unlocked);
    let scanned = super::trades::scanned_ranks(&market, db);
    let scan_settles = super::trades::auto_close_on(db)
        && app
            .try_state::<crate::services::inventory::auto_scan::AutoScanState>()
            .is_some_and(|scanner| scanner.settings().enabled);
    let sold = match db.latest_snapshot_taken_at() {
        Ok(Some(taken_at)) => db
            .trades_between(taken_at, now)
            .map(|trades| {
                given_away(
                    trades.iter().flat_map(|trade| {
                        trade.items.iter().map(|item| (trade.kind.as_str(), item))
                    }),
                    |name| super::trades::sold_copy(name, &names, &tiers, &scanned),
                    scan_settles,
                )
            })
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
    let muted = market_domain::listing::muted_in_setting(
        db.get_setting(SETTING_LISTING_HEALTH)
            .ok()
            .flatten()
            .as_deref(),
    );
    listing_problems(
        &orders,
        &unranked,
        ranked.as_ref(),
        &sold,
        &tiers,
        &muted,
        |slug| {
            unlocked
                .catalog
                .get(slug)
                .map(|item| item.display_name.clone())
                .unwrap_or_else(|| slug.to_string())
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn order(slug: &str, rank: Option<u64>, quantity: i64) -> OwnSellOrder {
        OwnSellOrder {
            id: slug.into(),
            slug: slug.into(),
            rank,
            quantity,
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
            listing_problems(
                &orders,
                &unranked,
                Some(&ranked),
                &none,
                &tiers(),
                &[],
                display
            ),
            vec![
                "arcane energize · rank 5 is listed ×2, but your last scan found 1",
                "primed chamber · rank 3 is listed, but your last scan found none",
            ]
        );
        // Without ranked copies in the scan, ranked listings are not judged.
        assert_eq!(
            listing_problems(&orders, &unranked, None, &none, &tiers(), &[], display),
            Vec::<String>::new()
        );
    }

    #[test]
    fn a_sale_of_unknown_rank_is_worded_as_a_guess() {
        // Energize at rank 0 ×3 and rank 5 ×1, both listed; one copy sold
        // and the log did not say which rank.
        let unranked = BTreeMap::from([("arcane_energize".to_string(), 3)]);
        let ranked = BTreeMap::from([("arcane_energize".to_string(), BTreeMap::from([(5, 1)]))]);
        let sold = SoldSince::from([("arcane_energize".to_string(), BTreeMap::from([(None, 1)]))]);
        let orders = [
            order("arcane_energize", Some(0), 3),
            order("arcane_energize", Some(5), 1),
            order("arcane_energize", Some(3), 1),
        ];
        assert_eq!(
            listing_problems(
                &orders,
                &unranked,
                Some(&ranked),
                &sold,
                &tiers(),
                &[],
                display
            ),
            vec![
                "arcane energize · rank 0 is listed ×3, but trades since your last scan may \
                 leave 2: the game log does not say which rank sold",
                "arcane energize · rank 5 is listed, but trades since your last scan may leave \
                 none: the game log does not say which rank sold",
                // The scan found none at rank 3 whichever rank sold: a fact.
                "arcane energize · rank 3 is listed, but your last scan found none",
            ]
        );
    }

    #[test]
    fn what_the_player_muted_in_listing_health_stays_quiet() {
        let unranked = BTreeMap::from([("burston_prime_blueprint".to_string(), 1)]);
        let orders = [
            order("burston_prime_blueprint", None, 3),
            order("primed_chamber", Some(0), 1),
        ];
        let none = SoldSince::new();
        let problems = |muted: &[HealthKind]| {
            listing_problems(&orders, &unranked, None, &none, &tiers(), muted, display)
        };
        assert_eq!(
            problems(&[HealthKind::ExcessQty]),
            vec!["primed chamber · rank 0 is listed, but your last scan found none"]
        );
        assert_eq!(
            problems(&[HealthKind::NotOwned, HealthKind::Overpriced]),
            vec!["burston prime blueprint is listed ×3, but your last scan found 1"]
        );
        assert_eq!(
            problems(&[HealthKind::ExcessQty, HealthKind::NotOwned]),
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
            listing_problems(
                &orders,
                &unranked,
                Some(&ranked),
                &sold,
                &tiers(),
                &[],
                display
            ),
            vec![
                "burston prime blueprint is listed ×2, but trades since your last scan leave 1",
                "arcane energize · rank 5 is listed, but trades since your last scan may leave \
                 none: the game log does not say which rank sold",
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
                &[],
                display
            ),
            Vec::<String>::new()
        );
    }

    fn item(name: &str, qty: i64, direction: &str) -> crate::contracts::trading::TradeItem {
        crate::contracts::trading::TradeItem {
            name: name.into(),
            qty,
            direction: direction.into(),
        }
    }

    #[test]
    fn copies_given_away_count_at_the_rank_the_sale_was_matched_to() {
        let names = BTreeMap::from([
            ("primed flow".to_string(), "primed_flow".to_string()),
            ("arcane energize".to_string(), "arcane_energize".to_string()),
            ("arcane grace".to_string(), "arcane_grace".to_string()),
            (
                "burston prime blueprint".to_string(),
                "burston_prime_blueprint".to_string(),
            ),
        ]);
        let mut tiers = tiers();
        tiers.insert("primed_flow".into(), Tier::Ranked);
        tiers.insert("arcane_grace".into(), Tier::Ranked);
        // Energize was scanned at two ranks, Grace at one.
        let scanned = crate::services::trading::trades::ScannedRanks::from([
            ("arcane_energize".to_string(), BTreeSet::from([0, 5])),
            ("arcane_grace".to_string(), BTreeSet::from([0])),
        ]);
        let trades = [
            ("sale", item("Primed Flow (LEGENDARY RANK 10)", 1, "given")),
            ("sale", item("Arcane Grace", 1, "given")),
            ("sale", item("Arcane Energize", 2, "given")),
            ("sale", item("Platinum", 30, "received")),
            ("sale", item("Burston Prime Blueprint", 1, "given")),
            ("sale", item("Unknown Thing", 1, "given")),
            ("trade", item("Arcane Energize", 1, "given")),
            ("purchase", item("Arcane Energize", 4, "received")),
        ];
        let copy = |name: &str| {
            crate::services::trading::trades::sold_copy(name, &names, &tiers, &scanned)
        };
        let given = |scan_settles| {
            given_away(
                trades.iter().map(|(kind, item)| (*kind, item)),
                copy,
                scan_settles,
            )
        };
        // Without a scan coming, the Energize sale counts at an unknown rank.
        assert_eq!(
            given(false),
            SoldSince::from([
                ("primed_flow".to_string(), BTreeMap::from([(Some(10), 1)])),
                ("arcane_grace".to_string(), BTreeMap::from([(Some(0), 1)])),
                ("arcane_energize".to_string(), BTreeMap::from([(None, 3)])),
                (
                    "burston_prime_blueprint".to_string(),
                    BTreeMap::from([(None, 1)])
                ),
            ])
        );
        // With one coming, that sale's listing is the scan's to settle; the
        // copy given outside a sale is not, so it still counts.
        assert_eq!(
            given(true),
            SoldSince::from([
                ("primed_flow".to_string(), BTreeMap::from([(Some(10), 1)])),
                ("arcane_grace".to_string(), BTreeMap::from([(Some(0), 1)])),
                ("arcane_energize".to_string(), BTreeMap::from([(None, 1)])),
                (
                    "burston_prime_blueprint".to_string(),
                    BTreeMap::from([(None, 1)])
                ),
            ])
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
