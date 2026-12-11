//! Each own order's verdict for the latest scan (`market_domain::holdings`'
//! `orders`), gathered once for every surface that shows one: My orders and
//! Gaming Orders, the trade check, the Keep status and the Trade Session
//! planner. What the database cannot say - whether the app watched every
//! trade since the scan, the order book read before its walk, whether the
//! next scan settles a sale's listing - the app says through a [`Judge`].

use std::collections::BTreeMap;

use market_domain::holdings::{
    Evidence, Holdings, HoldingsInput, Listing, ListingsChecked, OrderQuantity, QuantityKind, Scan,
    TradedCopies, SCAN_TRUSTED_MS,
};
use market_domain::orders::OwnSellBook;
use serde::Serialize;
use ts_rs::TS;

use crate::contracts::command_error::CmdError;
use crate::persistence::Db;
use crate::services::market::sellables::MarketData;

/// What the running app adds to the database about the latest scan. The
/// default judges nothing: no surface may offer to change a listing on it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Judge {
    pub evidence: Evidence,
    /// Each order's quantity in the order book read before the scan's walk.
    pub book_at_scan: Option<BTreeMap<String, u32>>,
    /// When the scan's walk began, epoch ms.
    pub started_at: Option<i64>,
    /// The next scan is coming and settles the listing of a sale waiting
    /// for it: automatic scanning and the sale follow-up are both on.
    pub scan_settles: bool,
}

impl Judge {
    /// What `app` knows now about the latest scan in `db`.
    pub(crate) fn gather<R: tauri::Runtime>(app: &tauri::AppHandle<R>, db: &Db) -> Self {
        use tauri::Manager;
        let watch = crate::services::inventory::evidence::Watch::of(app);
        let evidence = match crate::services::inventory::evidence::facts(db, &watch) {
            Ok(facts) => market_domain::holdings::evidence(&facts),
            Err(error) => {
                eprintln!("tennoworth: the scan's evidence could not be read: {error}");
                Evidence::default()
            }
        };
        let scan = db.latest_snapshot_id().ok().flatten();
        let started = scan.and_then(|id| db.scan_started_at(id).ok().flatten());
        let book_at_scan = started.and_then(|at| {
            app.try_state::<std::sync::Arc<crate::services::wfm::session::WfmSession>>()?
                .require_signed_in()
                .ok()?
                .reads
                .book_at_walk(at)
        });
        let scan_settles = crate::services::trading::trades::auto_close_on(db)
            && app
                .try_state::<crate::services::inventory::auto_scan::AutoScanState>()
                .is_some_and(|scanner| scanner.settings().enabled);
        Self {
            evidence,
            book_at_scan,
            started_at: scan
                .and_then(|id| db.scan_window_start(id).ok().flatten())
                .map(|at| at.saturating_mul(1000)),
            scan_settles,
        }
    }

    /// Set what `input` judges its orders with. A sale waiting for a scan
    /// that is not coming counts as given like any other.
    pub(crate) fn apply(&self, input: &mut HoldingsInput) {
        input.evidence = self.evidence;
        input.book_at_scan.clone_from(&self.book_at_scan);
        input.started_at = self.started_at;
        if !self.scan_settles {
            for (slug, settling) in std::mem::take(&mut input.window.settling) {
                let given = input.window.given.entry(slug).or_default();
                add(given, &settling);
            }
        }
    }
}

fn add(to: &mut TradedCopies, more: &TradedCopies) {
    to.copies = to.copies.saturating_add(more.copies);
    for (rank, copies) in &more.ranks {
        let slot = to.ranks.entry(*rank).or_default();
        *slot = slot.saturating_add(*copies);
    }
}

/// Holdings for the latest scan over `orders`, judged with `judge`.
pub(crate) fn holdings(
    db: &Db,
    market: &MarketData,
    judge: &Judge,
    orders: Result<Vec<Listing>, String>,
) -> Result<Holdings, String> {
    let plan = crate::services::trading::protection::ProtectionPlan::load(db)?;
    let scan = if db
        .latest_snapshot_id()
        .map_err(|e| e.to_string())?
        .is_some()
    {
        Scan::Latest
    } else {
        Scan::Missing
    };
    let mut input = crate::services::trading::protection::holdings_input(
        db,
        market,
        &plan,
        market.held_rows(db)?,
        orders,
        scan,
        &[],
    )?;
    judge.apply(&mut input);
    Ok(market_domain::holdings::holdings(&input))
}

/// Every own order's verdict, for My orders.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct OrderVerdicts {
    /// How far the app vouches for the scan the verdicts rest on.
    pub evidence: Evidence,
    /// By order id. Empty when nothing was judged - the orders unread, or a
    /// listing that could not be placed - which a reader shows as unchecked,
    /// never as nothing wrong.
    pub orders: BTreeMap<String, OrderQuantity>,
    /// Listings the scan measured, of those it could: My orders and the Keep
    /// status say the same "M of N".
    pub checked: ListingsChecked,
    /// While the scan is watched, when it grows too old for the app to vouch
    /// for, epoch ms: a reader asks again then, as nothing else announces it.
    pub watched_until: Option<i64>,
}

/// [`OrderVerdicts`] for `book`, the account's orders as last read; `None`
/// when they could not be read.
pub(crate) fn order_verdicts(
    db: &Db,
    market: &MarketData,
    judge: &Judge,
    book: Option<&OwnSellBook>,
) -> Result<OrderVerdicts, String> {
    let orders = book
        .ok_or_else(|| "Current orders are unavailable.".to_owned())
        .and_then(OwnSellBook::holdings);
    let (orders, checked) = match orders {
        Ok(orders) => {
            let held = holdings(db, market, judge, Ok(orders))?;
            (held.orders, held.listings_checked)
        }
        Err(_) => (BTreeMap::new(), ListingsChecked::default()),
    };
    let watched_until = match judge.evidence {
        Evidence::Watched => {
            db.latest_snapshot_stamp()
                .map_err(|e| e.to_string())?
                .map(|(_, taken_at)| {
                    taken_at
                        .saturating_mul(1000)
                        .saturating_add(SCAN_TRUSTED_MS)
                })
        }
        _ => None,
    };
    Ok(OrderVerdicts {
        evidence: judge.evidence,
        orders,
        checked,
        watched_until,
    })
}

/// What a one-click quantity fix does to a live order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuantityFix {
    Delete,
    SetQuantity(u32),
}

/// The fix for `order_id` the player chose (`kind`, to `suggested` copies),
/// judged again over `book`, a read made for it: refused with
/// `verdict_changed` unless the order still has that verdict, the app vouches
/// for it, and it still fits the same number of copies.
pub(crate) fn quantity_fix(
    db: &Db,
    market: &MarketData,
    judge: &Judge,
    book: &OwnSellBook,
    order_id: &str,
    kind: QuantityKind,
    suggested: u32,
) -> Result<QuantityFix, CmdError> {
    let refused = |message: &str| CmdError::of("verdict_changed", message);
    let changed = || {
        refused(
            "This listing or your inventory changed since it was checked. Look at My orders again.",
        )
    };
    let held = holdings(db, market, judge, book.holdings()).map_err(CmdError::internal)?;
    if held.goal_unresolved && kind == QuantityKind::Kept {
        return Err(refused(
            "Review the goal in Keep before lowering a listing to what it leaves.",
        ));
    }
    let verdict = held.orders.get(order_id).ok_or_else(changed)?;
    let fits = verdict.fits.ok_or_else(changed)?;
    if verdict.kind != Some(kind) || fits != suggested {
        return Err(changed());
    }
    if !verdict.certain {
        return Err(refused(
            "The app cannot vouch for what your last scan says about this listing. Scan again, or change it yourself.",
        ));
    }
    match kind {
        QuantityKind::NotOwned => Ok(QuantityFix::Delete),
        QuantityKind::Excess | QuantityKind::Kept if fits > 0 => Ok(QuantityFix::SetQuantity(fits)),
        _ => Err(refused(
            "This listing has no one-click fix; change it yourself in My orders.",
        )),
    }
}

#[cfg(test)]
mod tests;
