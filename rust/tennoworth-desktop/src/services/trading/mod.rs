//! The user's trades and listings: the ledger, listing outcomes, order edits and the protection plan.

use std::collections::BTreeMap;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::time::{Duration, Instant};

use market_domain::orders::OwnSellBook;

use crate::poison::guard;

pub(crate) mod order_mutations;
pub(crate) mod outcomes;
pub(crate) mod protection;
pub(crate) mod trade_check;
pub(crate) mod trades;
pub(crate) mod verdicts;

/// What the app read of a signed-in account and keeps between requests. The
/// session holds one per sign-in, so a new session starts with nothing kept,
/// and a read that finishes after the session changed lands in one nobody
/// reads any more.
#[derive(Default)]
pub(crate) struct AccountReads {
    orders: Mutex<KeptOrders>,
    /// Signalled when a read [`AccountReads::orders_or_read`] started ends.
    settled: Condvar,
    /// The listing problems the player last heard about; empty once the
    /// listings were fine again.
    heard: Mutex<Vec<String>>,
}

type Kept = (Instant, Arc<OwnSellBook>);

/// The account's sell orders as read, and when. Each reader says how old a
/// read it accepts.
#[derive(Default)]
struct KeptOrders {
    latest: Option<Kept>,
    /// When `latest` was read, unix seconds: the clock a walk's start is on,
    /// and one that runs while the machine sleeps.
    latest_read_at: Option<i64>,
    /// The last read with no row left out. A read with one left out must not
    /// take its place: a reader that needs every order would go without, and
    /// fall back to counting listed copies as free.
    whole: Option<Kept>,
    /// Advanced by every forget, so a read that started before one is not
    /// kept after it.
    generation: u64,
    /// When the last read [`AccountReads::orders_or_read`] made failed.
    failed_at: Option<Instant>,
    /// Whether such a read is in flight; callers wait for it.
    reading: bool,
    /// When the latest scan's walk began, unix seconds, and each order's
    /// quantity in the last read kept before it, by order id.
    at_walk: Option<(i64, BTreeMap<String, u32>)>,
}

/// The oldest read, by the wall clock, that stands for the orders as a walk
/// began. An order
/// missing from the book is taken for one listed since the walk, so an old
/// read would hide every listing made after it: past this the verdicts go by
/// each order's creation time instead.
const BOOK_AT_WALK: Duration = Duration::from_secs(10 * 60);

/// How long a failed orders read stands: within it the orders are unread
/// and nothing asks warframe.market again, so a poll that runs every few
/// seconds costs one request in this time while the market is down or
/// limiting the app.
pub(crate) const FAILED_READ: Duration = Duration::from_secs(2 * 60);

/// Marks the read in flight until dropped, so a read that panics still
/// lets the waiting callers go.
struct Reading<'a>(&'a AccountReads);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        guard(&self.0.orders).reading = false;
        self.0.settled.notify_all();
    }
}

fn within(kept: Option<&Kept>, max_age: Duration) -> Option<Arc<OwnSellBook>> {
    kept.filter(|(at, _)| at.elapsed() <= max_age)
        .map(|(_, book)| Arc::clone(book))
}

/// A read of the account's orders, begun before its request is sent. An
/// order change the app makes while it is in flight can land before or after
/// the market answers it, so its result is kept only when no change ended in
/// between.
pub(crate) struct OrdersRead<'a> {
    reads: &'a AccountReads,
    generation: u64,
}

impl OrdersRead<'_> {
    pub(crate) fn keep(self, book: OwnSellBook) {
        self.keep_read_at(book, crate::services::unix_now());
    }

    fn keep_read_at(self, book: OwnSellBook, read_at: i64) {
        let mut orders = guard(&self.reads.orders);
        if orders.generation != self.generation {
            return;
        }
        orders.failed_at = None;
        let kept = (Instant::now(), Arc::new(book));
        if kept.1.left_out.is_empty() {
            orders.whole = Some(kept.clone());
        }
        orders.latest = Some(kept);
        orders.latest_read_at = Some(read_at);
    }
}

impl AccountReads {
    /// Call before sending the request whose result [`OrdersRead::keep`]
    /// keeps.
    pub(crate) fn start_read(&self) -> OrdersRead<'_> {
        OrdersRead {
            reads: self,
            generation: guard(&self.orders).generation,
        }
    }

    /// The last read of the orders, unless it is older than `max_age`.
    pub(crate) fn orders(&self, max_age: Duration) -> Option<Arc<OwnSellBook>> {
        within(guard(&self.orders).latest.as_ref(), max_age)
    }

    /// The last read with every order in it, unless it is older than `max_age`.
    pub(crate) fn whole_orders(&self, max_age: Duration) -> Option<Arc<OwnSellBook>> {
        within(guard(&self.orders).whole.as_ref(), max_age)
    }

    /// A scan's walk began at `started_at` (unix seconds): keep each order's
    /// quantity as the last read before it says, so a later verdict can tell
    /// an order the scan saw from one created or raised since. Nothing is
    /// kept when no read is, or only one made more than [`BOOK_AT_WALK`]
    /// before the walk began.
    pub(crate) fn note_walk(&self, started_at: i64) {
        let mut orders = guard(&self.orders);
        let recent = orders.latest_read_at.is_some_and(|read_at| {
            u64::try_from(started_at.saturating_sub(read_at))
                .map_or(true, |age| age <= BOOK_AT_WALK.as_secs())
        });
        orders.at_walk = orders.latest.as_ref().filter(|_| recent).map(|(_, book)| {
            let quantities = book
                .orders
                .iter()
                .map(|order| (order.id.clone(), order.quantity))
                .collect();
            (started_at, quantities)
        });
    }

    /// Each order's quantity in the last read before the walk that began at
    /// `started_at`, or `None` when no read was kept before that walk.
    pub(crate) fn book_at_walk(&self, started_at: i64) -> Option<BTreeMap<String, u32>> {
        guard(&self.orders)
            .at_walk
            .as_ref()
            .filter(|(at, _)| *at == started_at)
            .map(|(_, book)| book.clone())
    }

    /// The app changed the account's orders, so no read made before stands
    /// for them any more.
    pub(crate) fn forget_orders(&self) {
        let mut orders = guard(&self.orders);
        orders.latest = None;
        orders.latest_read_at = None;
        orders.whole = None;
        orders.generation = orders.generation.wrapping_add(1);
    }

    /// The last read of the orders while younger than `max_age`, or else
    /// one made with `read`. A read that fails stands for [`FAILED_READ`]:
    /// until then this answers `None` without reading. Callers that arrive
    /// while a read is in flight wait for it and share its result.
    pub(crate) fn orders_or_read(
        &self,
        max_age: Duration,
        read: impl FnOnce() -> Result<OwnSellBook, String>,
    ) -> Option<Arc<OwnSellBook>> {
        let mut orders = guard(&self.orders);
        loop {
            if let Some(book) = within(orders.latest.as_ref(), max_age) {
                return Some(book);
            }
            if orders
                .failed_at
                .is_some_and(|at| at.elapsed() < FAILED_READ)
            {
                return None;
            }
            if !orders.reading {
                break;
            }
            orders = self
                .settled
                .wait(orders)
                .unwrap_or_else(PoisonError::into_inner);
        }
        orders.reading = true;
        let generation = orders.generation;
        drop(orders);
        let _reading = Reading(self);
        let result = read();
        let mut orders = guard(&self.orders);
        match result {
            Ok(book) => {
                orders.failed_at = None;
                let book = Arc::new(book);
                if orders.generation == generation {
                    let kept = (Instant::now(), Arc::clone(&book));
                    if book.left_out.is_empty() {
                        orders.whole = Some(kept.clone());
                    }
                    orders.latest = Some(kept);
                    orders.latest_read_at = Some(crate::services::unix_now());
                }
                Some(book)
            }
            Err(error) => {
                eprintln!("tennoworth: the account's orders could not be read: {error}");
                orders.failed_at = Some(Instant::now());
                None
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};

    const ANY_AGE: Duration = Duration::from_secs(3600);

    #[test]
    fn a_walk_keeps_the_book_read_before_it_and_only_for_that_walk() {
        let reads = AccountReads::default();
        reads.note_walk(100);
        assert_eq!(reads.book_at_walk(100), None, "no read before the walk");
        let order = |id: &str, quantity| market_domain::orders::OwnSellOrder {
            id: id.into(),
            slug: id.into(),
            rank: None,
            subtype: None,
            quantity,
            platinum: 10,
            per_trade: 1,
            visible: true,
            created_at: None,
        };
        let book = |orders| OwnSellBook {
            orders,
            left_out: Vec::new(),
        };
        reads
            .start_read()
            .keep_read_at(book(vec![order("a", 2)]), 150);
        reads.note_walk(200);
        reads
            .start_read()
            .keep_read_at(book(vec![order("a", 5), order("b", 1)]), 250);
        assert_eq!(
            reads.book_at_walk(200),
            Some(BTreeMap::from([("a".to_owned(), 2)])),
            "a read kept after the walk began is not the book before it"
        );
        assert_eq!(reads.book_at_walk(100), None, "another walk's book");
        // On the wall clock, so a read before the machine slept is as old as
        // the time it slept.
        let at_walk = BOOK_AT_WALK.as_secs() as i64;
        reads
            .start_read()
            .keep_read_at(book(vec![order("a", 2)]), 1_000);
        reads.note_walk(1_000 + at_walk + 1);
        assert_eq!(
            reads.book_at_walk(1_000 + at_walk + 1),
            None,
            "a read long before the walk would hide orders listed since it"
        );
        reads.note_walk(1_000 + at_walk);
        assert!(reads.book_at_walk(1_000 + at_walk).is_some());
    }

    #[test]
    fn a_failed_read_stands_for_two_minutes_without_asking_again() {
        let reads = AccountReads::default();
        let asked = AtomicU32::new(0);
        let fail = || {
            asked.fetch_add(1, Ordering::SeqCst);
            Err("429".to_owned())
        };
        let read = || {
            asked.fetch_add(1, Ordering::SeqCst);
            Ok(OwnSellBook::default())
        };
        assert_eq!(reads.orders_or_read(ANY_AGE, fail), None);
        assert_eq!(reads.orders_or_read(ANY_AGE, read), None);
        assert_eq!(asked.load(Ordering::SeqCst), 1);
        guard(&reads.orders).failed_at = Instant::now().checked_sub(FAILED_READ);
        assert!(reads.orders_or_read(ANY_AGE, read).is_some());
        assert!(reads.orders_or_read(ANY_AGE, read).is_some());
        assert_eq!(asked.load(Ordering::SeqCst), 2);
        assert!(reads.orders(ANY_AGE).is_some());
    }

    #[test]
    fn a_read_kept_elsewhere_ends_a_failed_one() {
        let reads = AccountReads::default();
        assert_eq!(
            reads.orders_or_read(ANY_AGE, || Err("429".to_owned())),
            None
        );
        reads.start_read().keep(OwnSellBook::default());
        guard(&reads.orders).latest = None;
        assert!(reads
            .orders_or_read(ANY_AGE, || Ok(OwnSellBook::default()))
            .is_some());
    }

    #[test]
    fn callers_during_a_read_share_it() {
        let reads = Arc::new(AccountReads::default());
        let asked = Arc::new(AtomicU32::new(0));
        let (started, wait_started) = std::sync::mpsc::channel();
        let (finish, wait_finish) = std::sync::mpsc::channel::<()>();
        let first = {
            let (reads, asked) = (Arc::clone(&reads), Arc::clone(&asked));
            std::thread::spawn(move || {
                reads.orders_or_read(ANY_AGE, || {
                    asked.fetch_add(1, Ordering::SeqCst);
                    started.send(()).unwrap();
                    wait_finish.recv().unwrap();
                    Ok(OwnSellBook::default())
                })
            })
        };
        wait_started.recv().unwrap();
        let second = {
            let (reads, asked) = (Arc::clone(&reads), Arc::clone(&asked));
            std::thread::spawn(move || {
                reads.orders_or_read(ANY_AGE, || {
                    asked.fetch_add(1, Ordering::SeqCst);
                    Ok(OwnSellBook::default())
                })
            })
        };
        std::thread::sleep(Duration::from_millis(50));
        finish.send(()).unwrap();
        assert!(first.join().unwrap().is_some());
        assert!(second.join().unwrap().is_some());
        assert_eq!(asked.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_read_from_before_a_forget_is_used_once_but_not_kept() {
        let reads = AccountReads::default();
        let book = reads.orders_or_read(ANY_AGE, || {
            reads.forget_orders();
            Ok(OwnSellBook::default())
        });
        assert!(book.is_some());
        assert_eq!(reads.orders(ANY_AGE), None);
    }
}
