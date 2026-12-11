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
//! Each listing is judged by its order verdict (`verdicts`), the one My orders
//! shows: a verdict the app can vouch for is named, the rest are counted in
//! one line that points to My orders. Nothing is changed; the player is told
//! only when something needs attention.
//!
//! When the trade dialog shows a sale, its price is held against what the
//! player's own listings ask for the items given, before they press OK.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use market_domain::holdings::{Evidence, OrderQuantity, QuantityKind};
use market_domain::listing::{check_lines, CheckLine, HealthKind};
use market_domain::orders::{OwnSellBook, OwnSellOrder};
use tauri::{AppHandle, Manager};

use super::verdicts::Judge;
use crate::persistence::Db;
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

/// Said on the card before a trade while the game says the inventory changed
/// since the last scan: the listings go unchecked until the next one.
const INVENTORY_CHANGED_LINE: &str =
    "Inventory changed since your last scan - scan to check listings";

/// The card's lines about the trades left, and why the listings go
/// unchecked when the inventory changed since the scan. The reason rides
/// only on a card that has something else to say, so a return from every
/// mission does not bring a card of its own.
fn with_scan_aside(mut left: Vec<String>, evidence: Evidence) -> Vec<String> {
    if !left.is_empty()
        && evidence == Evidence::None(market_domain::holdings::Gap::InventoryChanged)
    {
        left.push(INVENTORY_CHANGED_LINE.to_string());
    }
    left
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
        let judge = Judge::gather(app, &db);
        let left = with_scan_aside(left, judge.evidence);
        let signed_in = signed_in(app);
        let problems = signed_in
            .as_ref()
            .and_then(|signed_in| listing_lines(app, &db, signed_in, &judge));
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
    let judge = Judge::gather(app, &db);
    let signed_in = signed_in(app);
    let problems = signed_in
        .as_ref()
        .and_then(|signed_in| listing_lines(app, &db, signed_in, &judge));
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

/// The listing problems of `signed_in`'s account, or `None` when they cannot
/// be judged: no scan says what the player owns, or the listings cannot be
/// read. This check never asks for anything.
fn listing_lines(
    app: &AppHandle,
    db: &Db,
    signed_in: &SignedIn,
    judge: &Judge,
) -> Option<Vec<String>> {
    // The scan says nothing: none, another account's, or out of date.
    if matches!(judge.evidence, Evidence::None(_)) {
        return None;
    }
    let unlocked = &signed_in.unlocked;
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let read = signed_in.reads.start_read();
    let body = match wfm_trading::orders::listing::list_user_order_rows(unlocked) {
        Ok(body) => body,
        Err(e) => {
            eprintln!("tennoworth: the listing check could not read listings: {e}");
            return None;
        }
    };
    let book = match read_listings(&body, unlocked, read) {
        Ok(book) => book,
        Err(e) => {
            eprintln!("tennoworth: the listing check could not read listings: {e}");
            return None;
        }
    };
    let muted = market_domain::listing::muted_in_setting(
        db.get_setting(SETTING_LISTING_HEALTH)
            .ok()
            .flatten()
            .as_deref(),
    );
    judged_lines(db, &market, judge, &book, &muted, |slug| {
        unlocked
            .catalog
            .get(slug)
            .map(|item| item.display_name.clone())
            .unwrap_or_else(|| slug.to_string())
    })
}

/// The check's lines for `book` judged by `judge` against the latest scan,
/// or `None` when its listings could not all be judged: a book with a row
/// left out, or one holdings cannot place, is unchecked rather than fine.
pub(crate) fn judged_lines(
    db: &Db,
    market: &crate::services::market::sellables::MarketData,
    judge: &Judge,
    book: &OwnSellBook,
    muted: &[HealthKind],
    display: impl Fn(&str) -> String,
) -> Option<Vec<String>> {
    let listings = book.holdings().ok()?;
    if listings.is_empty() {
        return Some(Vec::new());
    }
    let verdicts = super::verdicts::holdings(db, market, judge, Ok(listings.clone()))
        .ok()?
        .orders;
    if verdicts.is_empty() {
        return None;
    }
    let by_id: BTreeMap<&str, &OwnSellOrder> = book
        .orders
        .iter()
        .map(|order| (order.id.as_str(), order))
        .collect();
    Some(
        check_lines(&listings, &verdicts, muted)
            .iter()
            .filter_map(|line| check_text(line, &by_id, &verdicts, &display))
            .collect(),
    )
}

/// How one trade-check line is put to the player.
fn check_text(
    line: &CheckLine,
    orders: &BTreeMap<&str, &OwnSellOrder>,
    verdicts: &BTreeMap<String, OrderQuantity>,
    display: impl Fn(&str) -> String,
) -> Option<String> {
    let (id, kind) = match line {
        CheckLine::MayBeOff { count: 1 } => {
            return Some("1 listing may be off - check My orders".into())
        }
        CheckLine::MayBeOff { count } => {
            return Some(format!("{count} listings may be off - check My orders"))
        }
        CheckLine::More { count } => return Some(format!("{count} more in My orders")),
        CheckLine::Item { id, kind } => (id, kind),
    };
    let order = orders.get(id.as_str())?;
    let verdict = verdicts.get(id)?;
    let mut name = display(&order.slug);
    if let Some(rank) = order.rank.filter(|rank| *rank > 0) {
        name = format!("{name} · rank {rank}");
    }
    if let Some(subtype) = &order.subtype {
        name = format!("{name} · {subtype}");
    }
    let listed = if verdict.listed == 1 {
        String::new()
    } else {
        format!(" ×{}", verdict.listed)
    };
    // A verdict the app vouches for rests on the scan alone: no trade since
    // moved the item, so the scan is what the line names.
    Some(match (kind, verdict.fits.unwrap_or(0)) {
        (QuantityKind::NotOwned, _) | (QuantityKind::Excess, 0) => {
            format!("{name} is listed{listed}, but your last scan found none")
        }
        (QuantityKind::Excess, fits) => {
            format!("{name} is listed{listed}, but your last scan found {fits}")
        }
        (QuantityKind::Kept, _) => format!("{name} is listed{listed}, which sells copies you keep"),
        (QuantityKind::OverListed, _) => {
            format!("{name} is listed{listed}, and your other listings share its copies")
        }
        (QuantityKind::RankShort, _) => return None,
    })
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

    #[test]
    fn each_trade_check_line_names_its_listing_or_points_to_my_orders() {
        let verdict = |kind, listed, fits| OrderQuantity {
            kind: Some(kind),
            listed,
            fits: Some(fits),
            scanned: Some(fits),
            given: 0,
            unsure: 0,
            certain: true,
        };
        let mut ranked = order("arcane_energize", Some(5), 3);
        ranked.id = "ranked".into();
        let mut fish = order("murkray", None, 2);
        fish.id = "fish".into();
        fish.subtype = Some("large".into());
        let orders = [
            order("forma", None, 1),
            order("barrel", None, 3),
            order("receiver", None, 2),
            order("set", None, 1),
            ranked,
            fish,
        ];
        let by_id = orders.iter().map(|o| (o.id.as_str(), o)).collect();
        let verdicts = BTreeMap::from([
            ("forma".to_owned(), verdict(QuantityKind::NotOwned, 1, 0)),
            ("barrel".to_owned(), verdict(QuantityKind::Excess, 3, 1)),
            ("receiver".to_owned(), verdict(QuantityKind::Kept, 2, 1)),
            ("set".to_owned(), verdict(QuantityKind::OverListed, 1, 0)),
            ("ranked".to_owned(), verdict(QuantityKind::Excess, 3, 2)),
            ("fish".to_owned(), verdict(QuantityKind::NotOwned, 2, 0)),
        ]);
        let text = |line: CheckLine| check_text(&line, &by_id, &verdicts, display);
        let item = |id: &str, kind| {
            text(CheckLine::Item {
                id: id.into(),
                kind,
            })
        };
        assert_eq!(
            item("forma", QuantityKind::NotOwned).as_deref(),
            Some("forma is listed, but your last scan found none")
        );
        assert_eq!(
            item("barrel", QuantityKind::Excess).as_deref(),
            Some("barrel is listed ×3, but your last scan found 1")
        );
        assert_eq!(
            item("receiver", QuantityKind::Kept).as_deref(),
            Some("receiver is listed ×2, which sells copies you keep")
        );
        assert_eq!(
            item("set", QuantityKind::OverListed).as_deref(),
            Some("set is listed, and your other listings share its copies")
        );
        assert_eq!(
            item("ranked", QuantityKind::Excess).as_deref(),
            Some("arcane energize · rank 5 is listed ×3, but your last scan found 2")
        );
        assert_eq!(
            item("fish", QuantityKind::NotOwned).as_deref(),
            Some("murkray · large is listed ×2, but your last scan found none")
        );
        assert_eq!(item("ranked", QuantityKind::RankShort), None);
        assert_eq!(item("gone", QuantityKind::NotOwned), None);
        assert_eq!(
            text(CheckLine::MayBeOff { count: 1 }).as_deref(),
            Some("1 listing may be off - check My orders")
        );
        assert_eq!(
            text(CheckLine::MayBeOff { count: 4 }).as_deref(),
            Some("4 listings may be off - check My orders")
        );
        assert_eq!(
            text(CheckLine::More { count: 2 }).as_deref(),
            Some("2 more in My orders")
        );
    }

    fn display(slug: &str) -> String {
        slug.replace('_', " ")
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
    fn the_card_says_why_listings_go_unchecked_only_when_it_says_something_else() {
        use market_domain::holdings::Gap;
        let changed = Evidence::None(Gap::InventoryChanged);
        assert_eq!(
            with_scan_aside(Vec::new(), changed),
            Vec::<String>::new(),
            "a return from a mission brings no card of its own"
        );
        let left = || vec!["You have 1 trade left today".to_string()];
        assert_eq!(
            with_scan_aside(left(), changed),
            [left()[0].clone(), INVENTORY_CHANGED_LINE.to_string()]
        );
        assert_eq!(with_scan_aside(left(), Evidence::Watched), left());
        assert_eq!(with_scan_aside(left(), Evidence::None(Gap::NoScan)), left());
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
