//! The user's trades and listings: the ledger, listing outcomes, order edits and the protection plan.

pub(crate) mod order_mutations;
pub(crate) mod outcomes;
pub(crate) mod protection;
pub(crate) mod trade_check;
pub(crate) mod trades;

/// Drop every read of the signed-in account's orders kept between requests:
/// after a sign-out or a sign-in they would answer for the wrong account.
pub(crate) fn forget_account_orders() {
    #[cfg(test)]
    let _held = crate::poison::guard(&KEEP_ORDERS);
    protection::forget_orders();
    trade_check::forget_account();
}

/// Held by a test across storing orders and reading them back, and by every
/// test that stores orders, so another test cannot empty or replace the caches
/// in between. Never hold it across a sign-in, unlock or logout: they take it.
#[cfg(test)]
pub(crate) static KEEP_ORDERS: std::sync::Mutex<()> = std::sync::Mutex::new(());
