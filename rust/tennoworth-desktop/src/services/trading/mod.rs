//! The user's trades and listings: the ledger, listing outcomes, order edits and the protection plan.

pub(crate) mod order_mutations;
pub(crate) mod outcomes;
pub(crate) mod protection;
pub(crate) mod trade_check;
pub(crate) mod trades;

/// Drop every read of the signed-in account's orders kept between requests:
/// after a sign-out or a sign-in they would answer for the wrong account.
pub(crate) fn forget_account_orders() {
    protection::forget_orders();
    trade_check::forget_account();
}
