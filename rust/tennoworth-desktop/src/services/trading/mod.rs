//! The user's trades and listings: the ledger, listing outcomes, order edits and the protection plan.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use market_domain::orders::OwnSellBook;

use crate::poison::guard;

pub(crate) mod order_mutations;
pub(crate) mod outcomes;
pub(crate) mod protection;
pub(crate) mod trade_check;
pub(crate) mod trades;

/// What the app read of a signed-in account and keeps between requests. The
/// session holds one per sign-in, so a new session starts with nothing kept,
/// and a read that finishes after the session changed lands in one nobody
/// reads any more.
#[derive(Default)]
pub(crate) struct AccountReads {
    orders: Mutex<KeptOrders>,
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
    /// The last read with no row left out. A read with one left out must not
    /// take its place: a reader that needs every order would go without, and
    /// fall back to counting listed copies as free.
    whole: Option<Kept>,
    /// Advanced by every forget, so a read that started before one is not
    /// kept after it.
    generation: u64,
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
        let mut orders = guard(&self.reads.orders);
        if orders.generation != self.generation {
            return;
        }
        let kept = (Instant::now(), Arc::new(book));
        if kept.1.left_out.is_empty() {
            orders.whole = Some(kept.clone());
        }
        orders.latest = Some(kept);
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

    /// The app changed the account's orders, so no read made before stands
    /// for them any more.
    pub(crate) fn forget_orders(&self) {
        let mut orders = guard(&self.orders);
        *orders = KeptOrders {
            generation: orders.generation.wrapping_add(1),
            ..KeptOrders::default()
        };
    }
}
