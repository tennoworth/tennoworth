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
    /// The account's sell orders as last read, and when. Each reader says how
    /// old a read it accepts.
    orders: Mutex<Option<(Instant, Arc<OwnSellBook>)>>,
    /// The listing problems the player last heard about; empty once the
    /// listings were fine again.
    heard: Mutex<Vec<String>>,
}

impl AccountReads {
    pub(crate) fn keep_orders(&self, book: OwnSellBook) {
        *guard(&self.orders) = Some((Instant::now(), Arc::new(book)));
    }

    /// The last read of the orders, unless it is older than `max_age`.
    pub(crate) fn orders(&self, max_age: Duration) -> Option<Arc<OwnSellBook>> {
        guard(&self.orders)
            .as_ref()
            .filter(|(at, _)| at.elapsed() <= max_age)
            .map(|(_, book)| Arc::clone(book))
    }
}
