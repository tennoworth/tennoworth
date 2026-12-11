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
//! What the player owns is the last scan, without its leveled copies, which
//! cannot be traded, less the copies given in trades the ledger recorded
//! since, each at the rank recorded with the trade. A sale
//! line waiting for the next scan to show its rank is left out while
//! automatic scanning is on: that scan adjusts the listing itself.
//! Nothing is changed; the player is told only when something needs attention.
//!
//! When the trade dialog shows a sale, its price is held against what the
//! player's own listings ask for the items given, before they press OK.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use market_domain::listing::{assess_listings, HealthInput, HealthKind, HealthPrefs, PriceRule};
use market_domain::orders::{OrderSide, OwnSellOrder};
use tauri::{AppHandle, Manager};

use super::trades::Tier;
use crate::persistence::{Db, LineOutcome};
use crate::services::game_log::eelog::TradeEvent;
use crate::services::wfm::session::{SignedIn, WfmSession};

/// Remaining trades at or below this are worth a word before trading.
const FEW_TRADES_LEFT: u32 = 2;

/// How long one trading visit lasts: the trading post and the trade window
/// seconds apart, or a run of trades with one buyer, say the same thing once.
const ONE_VISIT: Duration = Duration::from_secs(2 * 60);

/// The webview's Listing health preferences; the verdicts muted there are
/// muted here too.
const SETTING_LISTING_HEALTH: &str = "listing-health";

/// Copies given since the last scan: slug → rank → copies. `None` is a copy
/// of an item without ranks, or of a ranked item that left at a rank nothing
/// recorded.
pub(crate) type SoldSince = BTreeMap<String, BTreeMap<Option<u64>, u32>>;

/// What trades since the last scan did to the copies it counted: the copies
/// given, and the items received, of which the scan's count is out of date.
#[derive(Debug, Default)]
pub(crate) struct SinceScan {
    pub given: SoldSince,
    pub received: BTreeSet<String>,
}

impl From<SoldSince> for SinceScan {
    fn from(given: SoldSince) -> Self {
        Self {
            given,
            received: BTreeSet::new(),
        }
    }
}

/// A sale paying under this share, in percent, of what the player's own
/// listings ask for the items given is worth a second look before accepting:
/// a mistyped price, or a buyer who swapped in a lower one.
const PRICE_FLOOR_PERCENT: u64 = 70;

/// What the checks last told the player. One record for both, so the notice
/// after a scan and the card before a trade never repeat each other within a
/// visit: arriving at a hub brings a scan seconds before the trading post
/// opens.
///
/// The listing problems the player last heard about belong to the account
/// whose listings they are, so they are kept with its sign-in
/// ([`super::AccountReads`]) and handed to each check as `heard`.
struct Told {
    /// The last notice's lines, and when it was sent.
    last: Option<(Instant, Vec<String>)>,
}

static TOLD: Mutex<Told> = Mutex::new(Told { last: None });

impl Told {
    /// Whether every one of `lines` was said within this visit.
    fn said_lately(&self, lines: &[String], now: Instant) -> bool {
        self.last.as_ref().is_some_and(|(at, said)| {
            now.saturating_duration_since(*at) < ONE_VISIT
                && lines.iter().all(|line| said.contains(line))
        })
    }

    fn tell(&mut self, lines: Vec<String>, now: Instant) -> Option<Vec<String>> {
        self.last = Some((now, lines.clone()));
        Some(lines)
    }

    /// The card before a trade: the trades left (`left`) and the listing
    /// `problems`, unless there is nothing to say or this visit already said
    /// all of it. `problems` is `None` when the listings could not be judged, which
    /// forgets nothing heard before.
    fn before_trade(
        &mut self,
        heard: &mut Vec<String>,
        left: Vec<String>,
        problems: Option<Vec<String>>,
        now: Instant,
    ) -> Option<Vec<String>> {
        let mut lines = left;
        if let Some(problems) = problems {
            lines.extend(problems.iter().cloned());
            *heard = problems;
        }
        if lines.is_empty() || self.said_lately(&lines, now) {
            return None;
        }
        self.tell(lines, now)
    }

    /// The notice after a scan: the listing `problems`, when they are news.
    /// They are news when there are some, they are not the ones last heard
    /// about, and this visit has not just said them. A problem fixed and then
    /// back is news again; `None`, listings that could not be judged, is
    /// neither.
    fn after_scan(
        &mut self,
        heard: &mut Vec<String>,
        problems: Option<Vec<String>>,
        now: Instant,
    ) -> Option<Vec<String>> {
        let problems = problems?;
        let news = !problems.is_empty() && problems != *heard && !self.said_lately(&problems, now);
        heard.clone_from(&problems);
        if !news {
            return None;
        }
        self.tell(problems, now)
    }
}

/// What one listing can be measured against: the copies the last scan found
/// at its rank that can be traded, those it found leveled (`held_back`), and
/// those given since. `unsure` of the copies given are of a ranked item the
/// log named without its rank: they may or may not have been at this rank.
struct Holding {
    scanned: u32,
    held_back: u32,
    sold: u32,
    unsure: u32,
}

impl Holding {
    /// The listing of `order`, or `None` when the scan does not count it the
    /// way the listing names it: sets, relics and items with variants, a
    /// rank 0 listing of a ranked item (the copies the game keeps at rank 0
    /// with the ranked ones go uncounted, so My orders judges none either), a
    /// ranked listing when the scan predates ranked copies, an item received
    /// since the scan, and an item the scan has no count of when that does not
    /// mean it found none (`finds_none`). A ranked item
    /// logged without its rank counts against every rank, so the check may
    /// warn but never hides a problem; the warning says it may.
    fn of(
        order: &OwnSellOrder,
        unranked: &BTreeMap<String, (u32, u32)>,
        ranked: Option<&BTreeMap<String, BTreeMap<u32, u32>>>,
        since: &SinceScan,
        tiers: &BTreeMap<String, Tier>,
        finds_none: &impl Fn(&str) -> bool,
    ) -> Option<Self> {
        if order.slug.ends_with("_set")
            || order.slug.ends_with("_relic")
            || tiers.get(&order.slug) == Some(&Tier::Subtyped)
            || since.received.contains(&order.slug)
        {
            return None;
        }
        let none = BTreeMap::new();
        let gone = since.given.get(&order.slug).unwrap_or(&none);
        let count = |rank: Option<u64>| gone.get(&rank).copied().unwrap_or(0);
        // For an item without ranks the log's name is the whole answer.
        let unsure = if tiers.get(&order.slug) == Some(&Tier::Ranked) {
            count(None)
        } else {
            0
        };
        let scanned = |count: Option<u32>| count.or_else(|| finds_none(&order.slug).then_some(0));
        Some(match order.rank {
            None | Some(0) => {
                if tiers.get(&order.slug) == Some(&Tier::Ranked) {
                    return None;
                }
                let (owned, leveled) = match unranked.get(&order.slug) {
                    Some(&(owned, leveled)) => (owned, leveled.min(owned)),
                    None => (scanned(None)?, 0),
                };
                Self {
                    scanned: owned - leveled,
                    held_back: leveled,
                    sold: count(None) + count(Some(0)),
                    unsure,
                }
            }
            Some(rank) => {
                let at = u32::try_from(rank).ok()?;
                Self {
                    held_back: 0,
                    scanned: scanned(
                        ranked?
                            .get(&order.slug)
                            .and_then(|ranks| ranks.get(&at))
                            .copied(),
                    )?,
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
/// the player. `unranked` is slug → (copies the last scan found, those of
/// them leveled, which cannot be traded); `ranked` is
/// slug → rank → copies, `None` when the scan predates ranked copies. `since`
/// is what trades since moved ([`since_scan`]). `finds_none` says whether a
/// scan without a count of a slug found none of it
/// ([`MarketData::scan_finds_none`]). The verdict is Listing health's own
/// ([`assess_listings`]), so the kinds the player muted there (`muted`) stay
/// quiet here too.
#[allow(
    clippy::too_many_arguments,
    reason = "each is one independent reading of the scan, the trades or the settings"
)]
pub(crate) fn listing_problems(
    orders: &[OwnSellOrder],
    unranked: &BTreeMap<String, (u32, u32)>,
    ranked: Option<&BTreeMap<String, BTreeMap<u32, u32>>>,
    since: &SinceScan,
    tiers: &BTreeMap<String, Tier>,
    finds_none: impl Fn(&str) -> bool,
    muted: &[HealthKind],
    display: impl Fn(&str) -> String,
) -> Vec<String> {
    let measured: Vec<(&OwnSellOrder, Holding)> = orders
        .iter()
        .filter_map(|order| {
            Some((
                order,
                Holding::of(order, unranked, ranked, since, tiers, &finds_none)?,
            ))
        })
        .collect();
    let inputs: Vec<HealthInput> = measured
        .iter()
        .enumerate()
        .map(|(at, (order, holding))| HealthInput {
            id: at.to_string(),
            slug: order.slug.clone(),
            name: display(&order.slug),
            platinum: None,
            quantity: Some(f64::from(order.quantity)),
            side: Some(OrderSide::Sell),
            per_trade: None,
            vol: None,
            live: None,
            rank: None,
            subtype: None,
            owned: Some(f64::from(holding.owned())),
            kept_fits: None,
            overlisted_fits: None,
            stats: None,
            tags: Vec::new(),
            created_at: None,
            verdict: None,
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
    // Leveled copies the game shows but will not trade: every count says it
    // counts only tradeable ones, so the line never blames the scan or a
    // trade for them.
    let tradeable = if holding.held_back > 0 {
        " tradeable"
    } else {
        ""
    };
    // Short on the scan alone, before any copy of unknown rank: a fact, so
    // the scan is what the line names.
    let scan_short = holding.scanned < order.quantity;
    if holding.sold == 0 || (holding.sold == holding.unsure && scan_short) {
        return match holding.scanned {
            0 => format!("{name} is listed, but your last scan found none{tradeable}"),
            n => format!("{name} is listed{listed}, but your last scan found {n}{tradeable}"),
        };
    }
    let left = match holding.owned() {
        0 => format!("none{tradeable}"),
        n => format!("{n}{tradeable}"),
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

/// What the trade `lines` (item, what became of its listing) gave away, by
/// slug and rank: the rank recorded with the line, else the one the log
/// printed. When `scan_settles`, the next scan is coming and will adjust the
/// listing of a line waiting for it, so that line is left out: the sale
/// notice already said the app will fix the listing, and the trade check must
/// not tell the player to.
pub(crate) fn given_away<'a>(
    lines: impl IntoIterator<
        Item = (
            &'a crate::contracts::trading::TradeItem,
            Option<LineOutcome>,
        ),
    >,
    names: &BTreeMap<String, String>,
    scan_settles: bool,
) -> SoldSince {
    let mut sold = SoldSince::new();
    for (item, outcome) in lines {
        if item.direction != "given" || item.qty <= 0 {
            continue;
        }
        let (base, logged) = super::trades::split_rank(&item.name);
        let Some(slug) = names.get(&base.to_lowercase()) else {
            continue;
        };
        if scan_settles && outcome == Some(LineOutcome::AwaitsScan) {
            continue;
        }
        let rank = outcome.and_then(LineOutcome::rank).or(logged);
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

/// What the trade `lines` since the scan moved: the copies given
/// ([`given_away`]), and the items received.
pub(crate) fn since_scan<'a>(
    lines: impl IntoIterator<
        Item = (
            &'a crate::contracts::trading::TradeItem,
            Option<LineOutcome>,
        ),
    >,
    names: &BTreeMap<String, String>,
    scan_settles: bool,
) -> SinceScan {
    let lines: Vec<_> = lines.into_iter().collect();
    let received = lines
        .iter()
        .filter(|(item, _)| item.direction == "received" && item.qty > 0)
        .filter_map(|(item, _)| {
            let (base, _) = super::trades::split_rank(&item.name);
            names.get(&base.to_lowercase()).cloned()
        })
        .collect();
    SinceScan {
        given: given_away(lines, names, scan_settles),
        received,
    }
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
        let Some(signed_in) = signed_in(app) else {
            return;
        };
        let unlocked = &signed_in.unlocked;
        if crate::services::game_log::reactions::playing_as(unlocked) == Some(false) {
            return;
        }
        let orders = match signed_in.reads.orders(ONE_VISIT) {
            Some(book) => book.orders.clone(),
            None => match wfm_trading::orders::listing::list_user_order_rows(unlocked) {
                Ok(body) => super::trades::own_sell_orders(&body, unlocked),
                Err(e) => {
                    eprintln!("tennoworth: the price check could not read listings: {e}");
                    return;
                }
            },
        };
        let names = super::trades::name_to_slug(unlocked);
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
        let mut left = Vec::new();
        if let Some(remaining) = db.trade_allowance(now).ok().and_then(|view| view.remaining) {
            if remaining <= FEW_TRADES_LEFT {
                left.push(match remaining {
                    0 => "You have no trades left today".to_string(),
                    1 => "You have 1 trade left today".to_string(),
                    n => format!("You have {n} trades left today"),
                });
            }
        }
        let signed_in = signed_in(app);
        let problems = signed_in
            .as_ref()
            .and_then(|signed_in| listing_lines(app, &db, signed_in));
        let told = tell(signed_in.as_ref(), |told, heard| {
            told.before_trade(heard, left, problems, Instant::now())
        });
        if let Some(lines) = told {
            notify(app, "trade-check", "Before you trade", &lines, now);
        }
    });
}

/// A scan recorded a new inventory: say so when the listings no longer match
/// it, once per new set of problems. Blocking; the caller is already on a
/// thread of its own.
pub fn after_scan(app: &AppHandle) {
    let db = app.state::<Db>();
    let now = crate::services::unix_now();
    let signed_in = signed_in(app);
    let problems = signed_in
        .as_ref()
        .and_then(|signed_in| listing_lines(app, &db, signed_in));
    let Some(lines) = tell(signed_in.as_ref(), |told, heard| {
        told.after_scan(heard, problems, Instant::now())
    }) else {
        return;
    };
    let title = if lines.len() == 1 {
        "A listing needs attention"
    } else {
        "Listings need attention"
    };
    notify(app, "listing-check", title, &lines, now);
}

fn signed_in(app: &AppHandle) -> Option<SignedIn> {
    app.try_state::<std::sync::Arc<WfmSession>>()?
        .require_signed_in()
        .ok()
}

/// Run one check's telling with what `signed_in`'s player last heard about.
/// Signed out there are no problems to hear about, only the trades left.
fn tell<R>(
    signed_in: Option<&SignedIn>,
    check: impl FnOnce(&mut Told, &mut Vec<String>) -> R,
) -> R {
    let mut nobody = Vec::new();
    let mut heard = signed_in.map(|signed_in| crate::poison::guard(&signed_in.reads.heard));
    let heard = heard.as_deref_mut().unwrap_or(&mut nobody);
    check(&mut crate::poison::guard(&TOLD), heard)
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

/// The account's sell orders in `body`, kept by `read` when `body` is a list
/// of orders at all: an error body kept as no orders would leave the price
/// check without listings.
fn read_listings(
    body: &serde_json::Value,
    unlocked: &wfm_trading::orders::listing::Unlocked,
    read: super::OrdersRead<'_>,
) -> Result<market_domain::orders::OwnSellBook, String> {
    let book = super::trades::own_sell_book(body, unlocked);
    if let Ok(book) = &book {
        read.keep(book.clone());
    }
    book
}

/// The last scan's copies as [`listing_problems`] reads them: unranked
/// copies with their leveled ones, and ranked copies by rank, `None` when the
/// scan predates them. A ranked copy in use still counts: the check gives no
/// rank its own verdict on that yet.
#[allow(
    clippy::type_complexity,
    reason = "the two counts listing_problems reads"
)]
fn scan_counts(
    market: &crate::services::market::sellables::MarketData,
    db: &Db,
) -> Option<(
    BTreeMap<String, (u32, u32)>,
    Option<BTreeMap<String, BTreeMap<u32, u32>>>,
)> {
    let unranked = market.owned_quantities(db).ok()?;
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
    Some((unranked, ranked))
}

/// The listing problems of `signed_in`'s account, or `None` when they cannot
/// be judged: before the first scan, or when the listings cannot be read. This
/// check never asks for anything.
fn listing_lines(app: &AppHandle, db: &Db, signed_in: &SignedIn) -> Option<Vec<String>> {
    let unlocked = &signed_in.unlocked;
    // The game's inventory says nothing about another account's listings.
    if crate::services::game_log::reactions::playing_as(unlocked) == Some(false) {
        return None;
    }
    let scan = db.latest_snapshot_id().ok()??;
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let (unranked, ranked) = scan_counts(&market, db)?;
    let names = super::trades::name_to_slug(unlocked);
    let tiers = super::trades::tiered_slugs(unlocked);
    let scan_settles = super::trades::auto_close_on(db)
        && app
            .try_state::<crate::services::inventory::auto_scan::AutoScanState>()
            .is_some_and(|scanner| scanner.settings().enabled);
    // Each line counts at the rank recorded with its trade, so the check
    // never contradicts what the sale notice said about its listing.
    let trades = db.trades_since_scan(scan).ok()?;
    let since = since_scan(
        trades.iter().flat_map(crate::persistence::TradeRow::lines),
        &names,
        scan_settles,
    );
    let read = signed_in.reads.start_read();
    let body = match wfm_trading::orders::listing::list_user_order_rows(unlocked) {
        Ok(body) => body,
        Err(e) => {
            eprintln!("tennoworth: the listing check could not read listings: {e}");
            return None;
        }
    };
    let orders = super::trades::orders_to_adjust(read_listings(&body, unlocked, read));
    let muted = market_domain::listing::muted_in_setting(
        db.get_setting(SETTING_LISTING_HEALTH)
            .ok()
            .flatten()
            .as_deref(),
    );
    Some(listing_problems(
        &orders,
        &unranked,
        ranked.as_ref(),
        &since,
        &tiers,
        market.scan_finds_none(),
        &muted,
        |slug| {
            unlocked
                .catalog
                .get(slug)
                .map(|item| item.display_name.clone())
                .unwrap_or_else(|| slug.to_string())
        },
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(slug: &str, rank: Option<u64>, quantity: u32) -> OwnSellOrder {
        OwnSellOrder {
            id: slug.into(),
            slug: slug.into(),
            rank,
            subtype: None,
            quantity,
            platinum: 50,
            per_trade: 1,
            visible: true,
            created_at: None,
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
            ("arcane_energize".to_string(), (3, 0)),
            ("burston_prime_blueprint".to_string(), (1, 0)),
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
        let none = SinceScan::default();
        assert_eq!(
            listing_problems(
                &orders,
                &unranked,
                Some(&ranked),
                &none,
                &tiers(),
                |_| true,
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
            listing_problems(
                &orders,
                &unranked,
                None,
                &none,
                &tiers(),
                |_| true,
                &[],
                display
            ),
            Vec::<String>::new()
        );
    }

    /// A recorded scan as the check reads it. A leveled weapon is not a copy
    /// a listing can sell; a rank 0 listing of a ranked mod is left alone,
    /// as My orders leaves it, since the rank 0 copies the game keeps with
    /// the ranked ones go uncounted; and a ranked copy in use still counts.
    #[test]
    fn a_recorded_scan_counts_what_can_be_traded() {
        let db = Db::open_in_memory().expect("db");
        let grakata = "/Lotus/Weapons/VoidTrader/PrismaGrakata";
        let flow = "/Lotus/Upgrades/Mods/Warframe/Expert/AvatarPowerMaxModExpert";
        let inventory = serde_json::json!({
            "LongGuns": [
                {"ItemType": grakata, "XP": 450_000},
                {"ItemType": grakata},
                {"ItemType": grakata}
            ],
            "RawUpgrades": [{"ItemType": flow, "ItemCount": 1}],
            "Upgrades": [{
                "ItemType": flow,
                "UpgradeFingerprint": "{\"lvl\":10}",
                "ItemId": {"$oid": "flow-10"}
            }],
            "Suits": [{
                "ItemType": "/Lotus/Powersuits/Excalibur/Excalibur",
                "Configs": [{"Upgrades": ["flow-10"]}]
            }]
        });
        crate::services::inventory::acquisition::record_snapshot(
            &db,
            "memory",
            None,
            inventory.to_string().as_bytes(),
        )
        .expect("scan");
        let market: crate::services::market::sellables::MarketData =
            serde_json::from_value(serde_json::json!({
                "items": {
                    "prisma_grakata": {"tags": ["primary", "weapon"]},
                    "primed_flow": {"tags": ["mod", "legendary"]}
                },
                "path_to_info": {
                    grakata: {"name": "Prisma Grakata", "slug": "prisma_grakata"},
                    flow: {"name": "Primed Flow", "slug": "primed_flow"}
                }
            }))
            .expect("market");
        let (unranked, ranked) = scan_counts(&market, &db).expect("counts");
        let tiers = BTreeMap::from([("primed_flow".to_string(), Tier::Ranked)]);
        let orders = [
            order("prisma_grakata", None, 3),
            order("primed_flow", Some(0), 3),
            order("primed_flow", Some(10), 1),
        ];
        assert_eq!(
            listing_problems(
                &orders,
                &unranked,
                ranked.as_ref(),
                &SinceScan::default(),
                &tiers,
                market.scan_finds_none(),
                &[],
                display
            ),
            vec!["prisma grakata is listed ×3, but your last scan found 2 tradeable"]
        );
    }

    /// The trade check names no listing My orders would not judge: an item
    /// the scan never reads, or one no inventory path names, is not "found
    /// none" for lacking a count.
    #[test]
    fn an_item_the_scan_cannot_read_or_name_is_not_called_missing() {
        let market: crate::services::market::sellables::MarketData =
            serde_json::from_value(serde_json::json!({
                "items": {
                    "ayatan_anasa_sculpture": {"tags": ["ayatan_sculpture"]},
                    "nikana_prime_blade": {"tags": ["prime", "component", "weapon"]},
                    "arbiters_of_hexis_augment_mod": {"tags": ["syndicate", "mod", "rare"]}
                },
                "path_to_info": {
                    "/Lotus/Types/Items/FusionTreasures/OroFusexF":
                        {"name": "Ayatan Anasa Sculpture", "slug": "ayatan_anasa_sculpture"},
                    "/Lotus/Types/Recipes/Weapons/WeaponParts/NikanaPrimeBlade":
                        {"name": "Nikana Prime Blade", "slug": "nikana_prime_blade"}
                }
            }))
            .expect("market");
        let orders = [
            order("ayatan_anasa_sculpture", None, 1),
            order("nikana_prime_blade", None, 1),
            order("arbiters_of_hexis_augment_mod", None, 1),
        ];
        assert_eq!(
            listing_problems(
                &orders,
                &BTreeMap::new(),
                None,
                &SinceScan::default(),
                &tiers(),
                market.scan_finds_none(),
                &[],
                display
            ),
            vec!["nikana prime blade is listed, but your last scan found none"]
        );
    }

    /// A copy received since the scan leaves its count out of date, as My
    /// orders treats it: the check says nothing of that item.
    #[test]
    fn an_item_received_since_the_scan_is_not_called_missing() {
        let bought = crate::contracts::trading::TradeItem {
            name: "Ash Prime Blueprint".into(),
            qty: 1,
            direction: "received".into(),
        };
        let sold = crate::contracts::trading::TradeItem {
            name: "Burston Prime Blueprint".into(),
            qty: 1,
            direction: "given".into(),
        };
        let names = BTreeMap::from([
            (
                "ash prime blueprint".to_string(),
                "ash_prime_blueprint".to_string(),
            ),
            (
                "burston prime blueprint".to_string(),
                "burston_prime_blueprint".to_string(),
            ),
        ]);
        let since = since_scan([(&bought, None), (&sold, None)], &names, false);
        let orders = [
            order("ash_prime_blueprint", None, 1),
            order("burston_prime_blueprint", None, 1),
        ];
        assert_eq!(
            listing_problems(
                &orders,
                &BTreeMap::new(),
                None,
                &since,
                &tiers(),
                |_| true,
                &[],
                display
            ),
            vec!["burston prime blueprint is listed, but trades since your last scan leave none"]
        );
    }

    #[test]
    fn a_sale_of_unknown_rank_is_worded_as_a_guess() {
        // Energize at rank 5 ×1, listed; one copy sold and the log did not
        // say which rank.
        let unranked = BTreeMap::from([("arcane_energize".to_string(), (3, 0))]);
        let ranked = BTreeMap::from([("arcane_energize".to_string(), BTreeMap::from([(5, 1)]))]);
        let sold = SoldSince::from([("arcane_energize".to_string(), BTreeMap::from([(None, 1)]))]);
        let orders = [
            order("arcane_energize", Some(5), 1),
            order("arcane_energize", Some(3), 1),
        ];
        assert_eq!(
            listing_problems(
                &orders,
                &unranked,
                Some(&ranked),
                &SinceScan::from(sold.clone()),
                &tiers(),
                |_| true,
                &[],
                display
            ),
            vec![
                "arcane energize · rank 5 is listed, but trades since your last scan may leave \
                 none: the game log does not say which rank sold",
                // The scan found none at rank 3 whichever rank sold: a fact.
                "arcane energize · rank 3 is listed, but your last scan found none",
            ]
        );
    }

    #[test]
    fn what_the_player_muted_in_listing_health_stays_quiet() {
        let unranked = BTreeMap::from([("burston_prime_blueprint".to_string(), (1, 0))]);
        let orders = [
            order("burston_prime_blueprint", None, 3),
            order("nikana_prime_blade", None, 1),
        ];
        let none = SinceScan::default();
        let problems = |muted: &[HealthKind]| {
            listing_problems(
                &orders,
                &unranked,
                None,
                &none,
                &tiers(),
                |_| true,
                muted,
                display,
            )
        };
        assert_eq!(
            problems(&[HealthKind::ExcessQty]),
            vec!["nikana prime blade is listed, but your last scan found none"]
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
        let unranked = BTreeMap::from([("burston_prime_blueprint".to_string(), (2, 0))]);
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
                &SinceScan::from(sold.clone()),
                &tiers(),
                |_| true,
                &[],
                display
            ),
            vec![
                "burston prime blueprint is listed ×2, but trades since your last scan leave 1",
                "arcane energize · rank 5 is listed, but trades since your last scan may leave \
                 none: the game log does not say which rank sold",
            ]
        );
        // A leveled copy is not one a trade took: the line counts tradeable
        // copies.
        let weapons = BTreeMap::from([("prisma_grakata".to_string(), (3, 1))]);
        let given = SoldSince::from([("prisma_grakata".to_string(), BTreeMap::from([(None, 1)]))]);
        assert_eq!(
            listing_problems(
                &[order("prisma_grakata", None, 2)],
                &weapons,
                None,
                &SinceScan::from(given),
                &tiers(),
                |_| true,
                &[],
                display
            ),
            vec!["prisma grakata is listed ×2, but trades since your last scan leave 1 tradeable"]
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
                &SinceScan::from(elsewhere.clone()),
                &tiers(),
                |_| true,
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
    fn copies_given_away_count_at_the_rank_recorded_with_them() {
        let names = BTreeMap::from([
            ("primed flow".to_string(), "primed_flow".to_string()),
            ("arcane energize".to_string(), "arcane_energize".to_string()),
            ("arcane grace".to_string(), "arcane_grace".to_string()),
            ("serration".to_string(), "serration".to_string()),
            (
                "burston prime blueprint".to_string(),
                "burston_prime_blueprint".to_string(),
            ),
        ]);
        let trades = [
            (
                item("Primed Flow (LEGENDARY RANK 10)", 1, "given"),
                Some(LineOutcome::NeedsReview { rank: Some(10) }),
            ),
            // The scans before the sale found Grace at rank 0 only.
            (
                item("Arcane Grace", 1, "given"),
                Some(LineOutcome::Adjusted { rank: Some(0) }),
            ),
            (
                item("Arcane Energize", 2, "given"),
                Some(LineOutcome::AwaitsScan),
            ),
            (item("Platinum", 30, "received"), None),
            (
                item("Burston Prime Blueprint", 1, "given"),
                Some(LineOutcome::NotAdjusted { rank: None }),
            ),
            (
                item("Unknown Thing", 1, "given"),
                Some(LineOutcome::NeedsReview { rank: None }),
            ),
            // Given away for no plat: no scan settles it.
            (
                item("Arcane Energize", 1, "given"),
                Some(LineOutcome::NotAdjusted { rank: None }),
            ),
            (item("Arcane Energize", 4, "received"), None),
            // A later Grace sale, read after copies arrived: rank unknown.
            (
                item("Arcane Grace", 1, "given"),
                Some(LineOutcome::NeedsReview { rank: None }),
            ),
            // Stored before ranks were recorded: the log's rank stands.
            (
                item("Serration (RARE RANK 3)", 1, "given"),
                Some(LineOutcome::Adjusted { rank: None }),
            ),
        ];
        let given = |scan_settles| {
            given_away(
                trades.iter().map(|(item, outcome)| (item, *outcome)),
                &names,
                scan_settles,
            )
        };
        let counted = |energize| {
            SoldSince::from([
                ("primed_flow".to_string(), BTreeMap::from([(Some(10), 1)])),
                (
                    "arcane_grace".to_string(),
                    BTreeMap::from([(Some(0), 1), (None, 1)]),
                ),
                (
                    "arcane_energize".to_string(),
                    BTreeMap::from([(None, energize)]),
                ),
                (
                    "burston_prime_blueprint".to_string(),
                    BTreeMap::from([(None, 1)]),
                ),
                ("serration".to_string(), BTreeMap::from([(Some(3), 1)])),
            ])
        };
        // Without a scan coming, the waiting Energize line counts at an
        // unknown rank.
        assert_eq!(given(false), counted(3));
        // With one coming, that line's listing is the scan's to settle; the
        // copy given outside a sale is not, so it still counts.
        assert_eq!(given(true), counted(1));
    }

    fn told() -> (Told, Vec<String>) {
        (Told { last: None }, Vec::new())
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
        let (mut told, mut heard) = told();
        let now = Instant::now();
        let problem = || vec!["x is listed, but your last scan found none".to_string()];
        let left = || vec!["You have 1 trade left today".to_string()];
        assert_eq!(
            told.before_trade(&mut heard, Vec::new(), Some(Vec::new()), now),
            None
        );
        assert_eq!(
            told.before_trade(&mut heard, Vec::new(), Some(problem()), now),
            Some(problem())
        );
        // The trade window seconds after the trading post.
        let later = now + Duration::from_secs(4);
        assert_eq!(
            told.before_trade(&mut heard, Vec::new(), Some(problem()), later),
            None
        );
        // Something changed mid-visit, such as a sale.
        let later = now + Duration::from_secs(30);
        let both = [left(), problem()].concat();
        assert_eq!(
            told.before_trade(&mut heard, left(), Some(problem()), later),
            Some(both.clone())
        );
        // The next visit.
        assert_eq!(
            told.before_trade(&mut heard, left(), Some(problem()), later + ONE_VISIT),
            Some(both)
        );
    }

    #[test]
    fn a_scan_warns_only_about_new_problems() {
        let (mut told, mut heard) = told();
        let now = Instant::now();
        let next_visit = |visits: u32| now + ONE_VISIT * visits;
        let one = || vec!["x is listed, but your last scan found none".to_string()];
        assert_eq!(
            told.after_scan(&mut heard, Some(Vec::new()), next_visit(0)),
            None
        );
        assert_eq!(
            told.after_scan(&mut heard, Some(one()), next_visit(1)),
            Some(one())
        );
        assert_eq!(
            told.after_scan(&mut heard, Some(one()), next_visit(2)),
            None
        );
        // Fixed, then broken again.
        assert_eq!(
            told.after_scan(&mut heard, Some(Vec::new()), next_visit(3)),
            None
        );
        assert_eq!(
            told.after_scan(&mut heard, Some(one()), next_visit(4)),
            Some(one())
        );
    }

    #[test]
    fn listings_that_could_not_be_judged_forget_nothing() {
        let now = Instant::now();
        let next_visit = |visits: u32| now + ONE_VISIT * visits;
        let one = || vec!["x is listed, but your last scan found none".to_string()];
        let (mut told, mut heard) = told();
        assert_eq!(
            told.after_scan(&mut heard, Some(one()), next_visit(0)),
            Some(one())
        );
        // The market login locked, or the listings unreadable.
        assert_eq!(told.after_scan(&mut heard, None, next_visit(1)), None);
        assert_eq!(
            told.before_trade(&mut heard, Vec::new(), None, next_visit(2)),
            None
        );
        // Still the problem already heard about.
        assert_eq!(
            told.after_scan(&mut heard, Some(one()), next_visit(3)),
            None
        );
    }

    #[test]
    fn the_scan_notice_and_the_trade_card_do_not_repeat_each_other() {
        let now = Instant::now();
        let one = || vec!["x is listed, but your last scan found none".to_string()];
        // Arriving at a hub: a scan, then the trading post half a minute on.
        let (mut told, mut heard) = told();
        assert_eq!(told.after_scan(&mut heard, Some(one()), now), Some(one()));
        let post = now + Duration::from_secs(25);
        assert_eq!(
            told.before_trade(&mut heard, Vec::new(), Some(one()), post),
            None
        );
        // Trades left is news the scan did not carry.
        let left = vec!["You have no trades left today".to_string()];
        assert!(told
            .before_trade(&mut heard, left, Some(one()), post)
            .is_some());

        // The other way round: a card, then a scan finding the same.
        let (mut told, mut heard) = self::told();
        assert_eq!(
            told.before_trade(&mut heard, Vec::new(), Some(one()), now),
            Some(one())
        );
        assert_eq!(
            told.after_scan(&mut heard, Some(one()), now + Duration::from_secs(30)),
            None
        );
        // Already heard about, so a later scan stays quiet as well.
        let (mut told, mut heard) = self::told();
        assert_eq!(
            told.before_trade(&mut heard, Vec::new(), Some(one()), now),
            Some(one())
        );
        assert_eq!(
            told.after_scan(&mut heard, Some(one()), now + ONE_VISIT * 3),
            None
        );
    }

    #[test]
    fn a_body_that_is_not_a_list_of_orders_is_not_kept_as_none() {
        let path =
            std::env::temp_dir().join(format!("trade-check-kept-{}.enc", std::process::id()));
        let session = WfmSession::for_test(path);
        session.debug_set_unlocked(wfm_trading::orders::listing::Unlocked {
            jwt: "jwt.header.body.sig".into(),
            username: "kept-orders".into(),
            ingame_name: None,
            platform: "pc".into(),
            catalog: std::sync::Arc::default(),
            id_to_item: std::sync::Arc::default(),
        });
        let signed_in = session.require_signed_in().unwrap();

        assert!(read_listings(
            &serde_json::json!({"error": "unavailable"}),
            &signed_in.unlocked,
            signed_in.reads.start_read(),
        )
        .is_err());
        assert_eq!(signed_in.reads.orders(ONE_VISIT), None);

        let none_listed = serde_json::json!({"data": []});
        assert!(read_listings(
            &none_listed,
            &signed_in.unlocked,
            signed_in.reads.start_read(),
        )
        .is_ok());
        assert_eq!(
            signed_in.reads.orders(ONE_VISIT).as_deref(),
            Some(&market_domain::orders::OwnSellBook::default())
        );
    }

    #[test]
    fn the_problems_heard_are_kept_with_the_sign_in() {
        let path =
            std::env::temp_dir().join(format!("trade-check-heard-{}.enc", std::process::id()));
        let session = WfmSession::for_test(path);
        let unlocked = |username: &str| wfm_trading::orders::listing::Unlocked {
            jwt: "jwt.header.body.sig".into(),
            username: username.into(),
            ingame_name: None,
            platform: "pc".into(),
            catalog: std::sync::Arc::default(),
            id_to_item: std::sync::Arc::default(),
        };
        let one = vec!["x is listed, but your last scan found none".to_string()];
        session.debug_set_unlocked(unlocked("heard-a"));
        let a = session.require_signed_in().unwrap();
        tell(Some(&a), |told, heard| {
            told.after_scan(heard, Some(one.clone()), Instant::now())
        });
        assert_eq!(*crate::poison::guard(&a.reads.heard), one);

        session.debug_set_unlocked(unlocked("heard-b"));
        let b = session.require_signed_in().unwrap();
        assert!(crate::poison::guard(&b.reads.heard).is_empty());
        tell(Some(&b), |told, heard| {
            told.after_scan(heard, Some(one.clone()), Instant::now())
        });
        // A check for A finishing after the sign-in as B, with A's listings fine.
        tell(Some(&a), |told, heard| {
            told.before_trade(heard, Vec::new(), Some(Vec::new()), Instant::now())
        });
        assert_eq!(*crate::poison::guard(&b.reads.heard), one);
        // Signed out, a check hears about no listings at all.
        tell(None, |told, heard| {
            told.before_trade(heard, Vec::new(), None, Instant::now())
        });
        assert_eq!(*crate::poison::guard(&b.reads.heard), one);
    }
}
