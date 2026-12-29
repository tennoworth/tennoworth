//! WFM listing/order commands - the desktop mirror of serve's listing routes:
//! same wfm-trading services (`orders::listing` for single-order CRUD,
//! `orders::plan` for the bulk-plan executor), gated on [`WfmSession`]'s unlock
//! state instead of serve's lazy-JWT-unlock.
#![allow(
    clippy::unreachable,
    reason = "tauri::command injects unreachable code into async wrappers"
)]

use market_domain::orders::{NormalizedOrder, OrderRow, OrderSide};
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

use market_domain::limits::{MAX_PLAN_ITEMS, MAX_PLATINUM, MIN_PLATINUM};
use wfm_trading::orders::listing::{
    bulk_set_visibility, delete_order as core_delete_order, list_user_orders,
    update_order as core_update_order, PerOrderResult, UpdateRequest, VisibilityRequest,
};
use wfm_trading::orders::pending::{
    clear_finished_pending, clear_pending, journal_state, load_pending, JournalState, PendingPlan,
    STATUS_PENDING, STATUS_UNCERTAIN,
};
use wfm_trading::orders::plan::{
    execute_plan as core_execute_plan, run_pending, ItemResult, PlanItem, PlanRequest,
    PlanResponse, PlanValidationError,
};

use crate::contracts::command_error::CmdError;
use crate::persistence::Db;
use crate::services::diagnostics::{record, ComponentState, Problem, ProblemCode};
use crate::services::wfm::session::WfmSession;

const PLAN_BUSY_MSG: &str = "A listing plan is already running - wait for it to finish.";

/// `orders` is the account's orders body the executor has just read fresh for
/// the item it is about to send; when absent, the send check reads its own.
/// A Trade Session batch is capped with the copies its planner counts, read
/// with those same orders.
fn validate_session_plan(
    app: &AppHandle,
    items: &[PlanItem],
    orders: Option<&serde_json::Value>,
) -> Result<(), PlanValidationError> {
    for item in items.iter().filter(|item| item.order_type == "sell") {
        crate::services::trading::protection::validate_snapshot(
            &app.state::<Db>(),
            item.inventory_snapshot_id,
        )?;
    }
    let session = app.state::<Arc<WfmSession>>();
    let fetched;
    let orders = match orders {
        None if items.iter().any(|i| i.session.is_some()) => {
            let unlocked = session.require_unlocked().map_err(|e| {
                if e.code == "needs_login" {
                    "Sign in to warframe.market before checking this batch."
                } else {
                    "Unlock warframe.market before checking this batch."
                }
            })?;
            fetched = list_user_orders(&unlocked).map_err(PlanValidationError::Market)?;
            Some(&fetched)
        }
        orders => orders,
    };
    validate_send_plan(app, items, orders)?;
    if items.iter().all(|i| i.session.is_none()) {
        return Ok(());
    }
    let context = items
        .first()
        .and_then(|i| i.session.as_ref())
        .ok_or("Mixed listing and Trade Session batch.")?;
    let db = app.state::<Db>();
    let allowance = db.session_allowance(
        context.snapshot_id,
        context.utc_day,
        crate::services::unix_now(),
    )?;
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let unlocked = session.require_unlocked().map_err(|e| {
        if e.code == "needs_login" {
            "Sign in to warframe.market before reviewing this batch."
        } else {
            "Unlock warframe.market before reviewing this batch."
        }
    })?;
    let book = orders
        .map(|body| crate::services::trading::trades::own_sell_book(body, &unlocked))
        .transpose()?
        .filter(|book| book.left_out.is_empty());
    let caps = market
        .session_caps(&db, book.as_ref(), &Default::default())?
        .into_iter()
        .map(|(slug, copies)| (slug, copies.cap))
        .collect();
    validate_session_contents(
        items,
        context,
        allowance.remaining,
        &caps,
        &unlocked.catalog,
        &market.session_recipes(),
    )
    .map_err(PlanValidationError::from)
}

fn validate_send_plan(
    app: &AppHandle,
    items: &[PlanItem],
    orders: Option<&serde_json::Value>,
) -> Result<(), PlanValidationError> {
    let market = crate::services::market::sellables::MarketData::load(
        &app.state::<crate::services::market::cache::MarketCache>(),
    );
    let session = app.state::<Arc<WfmSession>>();
    let unlocked = session.require_unlocked().map_err(|e| {
        if e.code == "needs_login" {
            "Sign in to warframe.market before checking this batch."
        } else {
            "Unlock warframe.market before checking this batch."
        }
    })?;
    check_sends(
        &app.state::<Db>(),
        &market,
        &unlocked.catalog,
        items,
        orders,
        || list_user_orders(&unlocked).map_err(PlanValidationError::Market),
    )
}

/// Every sell is checked against the latest scan and the account's orders,
/// with or without keep rules: the scan is the only record of which copies
/// and ranks the player holds, and the webview's quantities are not trusted.
/// `fetch` reads the orders when the executor has not handed them in.
fn check_sends(
    db: &Db,
    market: &crate::services::market::sellables::MarketData,
    catalog: &std::collections::BTreeMap<String, wfm_trading::market::catalog::WfmCatalogItem>,
    items: &[PlanItem],
    orders: Option<&serde_json::Value>,
    fetch: impl FnOnce() -> Result<serde_json::Value, PlanValidationError>,
) -> Result<(), PlanValidationError> {
    // Invalid rows cannot reach a mutation. Let the executor report its per-item
    // errors without requiring a live order book for an empty run.
    if items.iter().all(|item| {
        item.order_type != "sell"
            || item.platinum < MIN_PLATINUM
            || item.platinum > MAX_PLATINUM
            || item.quantity == 0
            || !catalog.contains_key(&item.slug)
    }) {
        return Ok(());
    }
    let fetched;
    let body = match orders {
        Some(body) => body,
        None => {
            fetched = fetch()?;
            &fetched
        }
    };
    validate_send_contents(db, market, body, items).map_err(PlanValidationError::from)
}

fn validate_send_contents(
    db: &Db,
    market: &crate::services::market::sellables::MarketData,
    body: &serde_json::Value,
    items: &[PlanItem],
) -> Result<(), String> {
    use crate::services::trading::protection;
    let data = body.get("data").unwrap_or(body);
    let rows = data
        .as_array()
        .or_else(|| data.get("sell").and_then(|v| v.as_array()))
        .ok_or("Current orders are unavailable.")?;
    if rows.iter().any(|row| {
        row.get("rank")
            .is_some_and(|v| !v.is_null() && v.as_u64().is_none())
    }) {
        return Err("An existing order has an unresolved rank identity.".into());
    }
    let sends: Vec<market_domain::holdings::Send> = items
        .iter()
        .filter(|item| item.order_type == "sell")
        .map(|item| market_domain::holdings::Send {
            slug: item.slug.clone(),
            subtype: item.subtype.clone(),
            rank: item.rank.filter(|rank| *rank > 0),
            quantity: item.quantity,
        })
        .collect();
    let plan = protection::ProtectionPlan::load(db)?;
    let scan = if db.list_snapshots(1).map_err(|e| e.to_string())?.is_empty() {
        market_domain::holdings::Scan::Missing
    } else {
        market_domain::holdings::Scan::Latest
    };
    let held = market.held_rows(db)?;
    let slugs: Vec<&str> = sends.iter().map(|send| send.slug.as_str()).collect();
    let input = protection::holdings_input(
        db,
        market,
        &plan,
        held,
        protection::own_sells(body),
        scan,
        &slugs,
    )?;
    market_domain::holdings::check_send(&input, &sends).map_err(|refusal| refusal.message())
}

fn validate_session_contents(
    items: &[PlanItem],
    context: &wfm_trading::orders::plan::SessionConstraint,
    remaining: Option<u32>,
    caps: &std::collections::BTreeMap<String, u32>,
    catalog: &std::collections::BTreeMap<String, wfm_trading::market::catalog::WfmCatalogItem>,
    recipes: &std::collections::BTreeMap<String, std::collections::BTreeMap<String, u32>>,
) -> Result<(), String> {
    if context.budget == 0
        || context.budget as usize > MAX_PLAN_ITEMS
        || items.iter().any(|i| i.session.as_ref() != Some(context))
    {
        return Err("Invalid or inconsistent Trade Session budget.".into());
    }
    let mut trades = 0u32;
    let mut seen = std::collections::BTreeSet::new();
    for item in items {
        let cat = catalog
            .get(&item.slug)
            .filter(|c| c.session_supported)
            .ok_or_else(|| {
                format!(
                    "{} has an unsupported trade identity. Use the dedicated item flow instead.",
                    item.slug
                )
            })?;
        let lot = item
            .per_trade
            .ok_or("Trade Session requires explicit units per trade.")?;
        wfm_trading::orders::plan::validate_lot(item.quantity, Some(lot), cat.bulk_tradable)?;
        if item.platinum.saturating_mul(lot) > MAX_PLATINUM {
            return Err(format!(
                "Lot total exceeds {MAX_PLATINUM}p; reduce price or units per trade."
            ));
        }
        if item.visible
            || item.order_type != "sell"
            || item.rank.unwrap_or(0) != 0
            || item.subtype.is_some()
            || (item.slug.ends_with("_set") && (!recipes.contains_key(&item.slug) || lot != 1))
            || item.reviewed_order.is_none()
            || !seen.insert(&item.slug)
        {
            return Err("Unsupported or ambiguous Trade Session item identity.".into());
        }
        if item.quantity > caps.get(&item.slug).copied().unwrap_or(0) {
            return Err(format!(
                "{} no longer has the reviewed sellable quantity. Scan and review again.",
                item.slug
            ));
        }
        // A send replaces the reviewed order's quantity, so the batch carries
        // the copies already listed plus the session's. Only the added copies
        // are new trades, and a send must never lower the live listing.
        let kept = match &item.reviewed_order {
            Some(wfm_trading::orders::plan::ReviewedOrder::Existing { quantity, .. }) => *quantity,
            _ => 0,
        };
        let added = market_domain::trade_session::session_added(
            f64::from(item.quantity),
            kept as f64,
            f64::from(lot),
        )
        .ok_or_else(|| {
            format!(
                "{} already has {kept} listed; a Trade Session send of {} would lower that listing. Discard this batch and review the item again.",
                item.slug, item.quantity
            )
        })?;
        // At most `quantity` trades, so the cast is exact.
        trades = trades
            .checked_add(added.trades as u32)
            .ok_or("Trade estimate is too large.")?;
    }
    if trades > context.budget || trades > remaining.unwrap_or(0) {
        return Err(
            "The batch exceeds the current trade allowance or selected budget. Review it again."
                .into(),
        );
    }
    Ok(())
}

/// Clear a finished plan's journal. A response whose result could not be saved
/// leaves the journal in place: it is the only record left for recovery.
fn finish_plan(path: &std::path::Path, response: &mut PlanResponse) {
    if response.durability_error.is_some() {
        return;
    }
    match load_pending(path) {
        Ok(Some(saved)) if saved.plan_id == response.plan_id => {
            if let Err(error) = clear_finished_pending(path, &saved) {
                response.durability_error = Some(format!("The finished batch could not be cleared from local storage: {error}. Check My Orders before starting another batch."));
            }
        }
        Ok(_) => {}
        Err(error) => {
            response.durability_error = Some(format!("The saved batch could not be checked for cleanup: {error}. Check My Orders before starting another batch."));
        }
    }
}

/// The last batch, and whether any of its sends ended unknown. Memory only.
static LAST_PLAN: std::sync::Mutex<Option<(String, bool)>> = std::sync::Mutex::new(None);

pub fn listing_state() -> ComponentState {
    match *crate::poison::guard(&LAST_PLAN) {
        None => ComponentState::Unknown,
        Some((_, false)) => ComponentState::Working,
        Some((_, true)) => Problem::new(ProblemCode::ListingUnknownOutcome).into(),
    }
}

/// Once per batch: resuming one reports the same unknown send again.
fn record_unknown_outcome(response: &PlanResponse) {
    let unknown = response
        .results
        .iter()
        .any(|result| result.status == STATUS_UNCERTAIN);
    let now = (response.plan_id.clone(), unknown);
    let before = crate::poison::guard(&LAST_PLAN).replace(now.clone());
    if unknown && before != Some(now) {
        record(Problem::new(ProblemCode::ListingUnknownOutcome));
    }
}

/// After the journal is settled, never before: this record must not be able to
/// hold a finished batch's journal open, which is what retired listing_log.
fn record_outcomes(app: &AppHandle, items: &[PlanItem], response: &PlanResponse) {
    record_unknown_outcome(response);
    let db = app.state::<Db>();
    crate::services::trading::outcomes::record(
        &db,
        &response.plan_id,
        items,
        &response.results,
        crate::services::unix_now(),
    );
}

fn finished_plan_response(pending: &PendingPlan) -> PlanResponse {
    PlanResponse {
        plan_id: pending.plan_id.clone(),
        results: pending
            .items
            .iter()
            .map(|item| ItemResult {
                slug: item.slug.clone(),
                status: item.status.clone(),
                message: item.message.clone(),
                order_id: item.order_id.clone(),
                action: item.action.clone(),
            })
            .collect(),
        durability_error: None,
    }
}

/// Execute a listing batch - the desktop POST /plan. Pacing, caps, pending-file
/// persistence, and per-item results come from wfm-trading's execute_plan.
#[tauri::command]
pub async fn submit_plan(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
    items: Vec<PlanItem>,
    request_id: String,
) -> Result<PlanResponse, CmdError> {
    let s = Arc::clone(&session);
    let reviewed = items.clone();
    let response = tauri::async_runtime::spawn_blocking(move || {
        let request = s.claim_plan_request(request_id)?;
        let mutations = crate::services::trading::order_mutations::OrderMutations::new(Arc::clone(&s));
        let (_guard, unlocked) = mutations.begin()?;
        match journal_state(s.pending_path()) {
            JournalState::Unfinished => {
                return Err(CmdError::of("busy", "An unfinished batch is saved. Resume or discard it before sending another."));
            }
            // Not the same as "nothing saved": the file is there, and replacing it
            // would destroy the only record of what was already sent.
            JournalState::Unreadable(detail) => {
                return Err(CmdError::internal(format!(
                    "The saved batch could not be read, so a new one cannot safely replace it. {detail}"
                )));
            }
            JournalState::Finished => {
                return Err(CmdError::of("busy", "A completed batch is still saved. Retry saving or discard its record before sending another."));
            }
            JournalState::Absent => {}
        }
        let mut response = wfm_client::governor::with_context(request.context(), || core_execute_plan(
            s.pending_path(),
            &unlocked,
            PlanRequest { items },
            |orders| validate_session_plan(&app, &reviewed, orders),
        ));
        finish_plan(s.pending_path(), &mut response);
        record_outcomes(&app, &reviewed, &response);
        Ok::<_, CmdError>(response)
    })
    .await
    .map_err(|e| CmdError::internal(format!("plan task failed to run: {e}")))??;

    Ok(response)
}

/// The last interrupted plan, or null. No auth - mirrors serve's JWT-free
/// GET /plan/pending, so the SPA can poll it before any unlock. A journal that
/// is there but unreadable rejects instead of reporting "nothing saved".
#[tauri::command]
pub fn get_pending_plan(
    session: State<'_, Arc<WfmSession>>,
) -> Result<Option<PendingPlan>, CmdError> {
    // An unreadable journal is not "nothing to resume": the SPA has to tell the
    // user their saved batch is damaged rather than hide it.
    load_pending(session.pending_path()).map_err(|error| CmdError::internal(error.to_string()))
}

#[tauri::command]
pub fn discard_pending_plan(session: State<'_, Arc<WfmSession>>) -> Result<(), CmdError> {
    let _guard = session
        .begin_plan()
        .ok_or_else(|| CmdError::of("busy", PLAN_BUSY_MSG))?;
    clear_pending(session.pending_path())
        .map_err(|error| CmdError::internal(format!("The saved batch was not discarded. {error}")))
}
#[tauri::command]
pub fn cancel_plan(
    session: State<'_, Arc<WfmSession>>,
    request_id: String,
) -> Result<(), CmdError> {
    session.cancel_plan(&request_id)
}

/// Re-run the pending plan, skipping items already in a terminal state. Items
/// whose send went unconfirmed are first checked against current orders.
#[tauri::command]
pub async fn resume_pending_plan(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
    request_id: String,
) -> Result<PlanResponse, CmdError> {
    let s = Arc::clone(&session);
    let response = tauri::async_runtime::spawn_blocking(move || {
        // Pending first: with nothing to resume the user must not be bounced into
        // a login dialog.
        let mut pending = match load_pending(s.pending_path()) {
            Ok(Some(plan)) => plan,
            Ok(None) => return Err(CmdError::of("no_pending", "No pending plan to resume.")),
            Err(error) => {
                return Err(CmdError::internal(format!(
                    "The saved batch could not be read, so it cannot be resumed. {error}"
                )))
            }
        };
        let request = s.claim_plan_request(request_id)?;
        let mutations =
            crate::services::trading::order_mutations::OrderMutations::new(Arc::clone(&s));
        let reviewed: Vec<PlanItem> = pending.items.iter().map(PlanItem::from).collect();
        let to_send = still_to_send(&pending);
        if pending.is_finished() {
            let _guard = mutations.begin_only()?;
            let mut response = finished_plan_response(&pending);
            finish_plan(s.pending_path(), &mut response);
            record_outcomes(&app, &reviewed, &response);
            return Ok::<_, CmdError>(response);
        }
        let (_guard, unlocked) = mutations.begin()?;
        let mut response = wfm_client::governor::with_context(request.context(), || {
            run_pending(s.pending_path(), &unlocked, &mut pending, |orders| {
                validate_session_plan(&app, &to_send, orders)
            })
        });
        finish_plan(s.pending_path(), &mut response);
        record_outcomes(&app, &reviewed, &response);
        Ok::<_, CmdError>(response)
    })
    .await
    .map_err(|e| CmdError::internal(format!("resume task failed to run: {e}")))??;

    Ok(response)
}

/// The items a resumed batch still sends, which are all its checks judge.
/// The confirmed ones are on the account's orders already, so they still count
/// as listed; judged again as sends, a copy traded since would refuse every
/// unrelated item left to send.
fn still_to_send(pending: &PendingPlan) -> Vec<PlanItem> {
    pending
        .items
        .iter()
        .filter(|item| item.status == STATUS_PENDING)
        .map(PlanItem::from)
        .collect()
}

/// A decoded account order with the catalogue metadata needed by the webview.
#[derive(serde::Serialize, ts_rs::TS)]
pub struct OwnOrder {
    pub id: String,
    pub item_id: String,
    pub slug: Option<String>,
    pub name: Option<String>,
    pub side: OrderSide,
    pub platinum: u64,
    pub quantity: u64,
    pub per_trade: Option<u64>,
    pub visible: Option<bool>,
    pub rank: Option<u64>,
    pub subtype: Option<String>,
    /// When the order was created, epoch ms.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(type = "number", optional)]
    pub created_at: Option<i64>,
}

fn display_order(
    order: NormalizedOrder,
    unlocked: &wfm_trading::orders::listing::Unlocked,
) -> OwnOrder {
    let meta = unlocked.id_to_item.get(&order.item_id);
    OwnOrder {
        id: order.id,
        item_id: order.item_id,
        slug: meta.map(|item| item.slug.clone()),
        name: meta.map(|item| item.name.clone()),
        side: order.side,
        platinum: order.platinum,
        quantity: order.quantity,
        per_trade: order.per_trade,
        visible: order.visible,
        rank: order.rank,
        subtype: order.subtype,
        created_at: order.created_at,
    }
}

/// An order warframe.market holds that this version cannot read. It is still
/// the player's listing, so a surface says it exists instead of leaving it out.
#[derive(Debug, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct UnreadOrder {
    pub id: Option<String>,
    pub slug: Option<String>,
    pub name: Option<String>,
}

/// The account's orders as one read of them has it.
#[derive(serde::Serialize, ts_rs::TS)]
pub struct OwnOrders {
    pub orders: Vec<OwnOrder>,
    pub unread: Vec<UnreadOrder>,
}

/// The account's orders as the holdings read saw them, for every surface that
/// shows a listing.
#[derive(serde::Serialize, ts_rs::TS)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum AccountOrders {
    Read(OwnOrders),
    /// Not read: the code says a locked or signed-out session from a request
    /// that failed.
    Failed {
        error: CmdError,
    },
}

/// Holdings, and the orders they were counted with.
#[derive(serde::Serialize)]
pub struct HoldingsRead {
    #[serde(flatten)]
    pub state: crate::services::trading::protection::ProtectionState,
    pub account: AccountOrders,
}

pub(crate) fn own_orders(
    body: &serde_json::Value,
    unlocked: &wfm_trading::orders::listing::Unlocked,
) -> Result<OwnOrders, CmdError> {
    let rows = wfm_trading::orders::listing::decode_user_order_rows(unlocked, body)
        .map_err(CmdError::wfm)?;
    let mut read = OwnOrders {
        orders: Vec::new(),
        unread: Vec::new(),
    };
    for row in rows {
        match row {
            OrderRow::Supported(order) => read.orders.push(display_order(order, unlocked)),
            OrderRow::Unsupported(row) | OrderRow::Ambiguous(row) => {
                let text = |key: &str| {
                    let value = row.evidence.get(key)?.as_str()?;
                    (!value.is_empty()).then(|| value.to_owned())
                };
                let meta = text("itemId").and_then(|id| unlocked.id_to_item.get(&id));
                read.unread.push(UnreadOrder {
                    id: text("id"),
                    slug: meta.map(|item| item.slug.clone()),
                    name: meta.map(|item| item.name.clone()),
                });
            }
        }
    }
    Ok(read)
}

/// The user's current WFM listings, decoded before crossing IPC (GET /orders).
#[tauri::command]
pub async fn fetch_orders(session: State<'_, Arc<WfmSession>>) -> Result<OwnOrders, CmdError> {
    let s = Arc::clone(&session);
    tauri::async_runtime::spawn_blocking(move || {
        let signed_in = s.require_signed_in()?;
        let unlocked = &signed_in.unlocked;
        let read = signed_in.reads.start_read();
        let body = wfm_trading::orders::listing::cached_user_order_rows(unlocked)
            .map_err(CmdError::wfm)?;
        // A Trade Session review reads the orders here and then the session's
        // copies, which go on this same read.
        if let Ok(book) = crate::services::trading::trades::own_sell_book(&body, unlocked) {
            read.keep(book);
        }
        own_orders(&body, unlocked)
    })
    .await
    .map_err(|e| CmdError::internal(format!("orders task failed to run: {e}")))?
}

/// Whether a patch could list copies the order does not already hold: a
/// higher quantity or another rank. Lowering a quantity at the same rank
/// only gives copies back, so it passes even while the listing exceeds what
/// the keep rules leave, which is the state that fix exists for.
fn lists_more_copies(row: &serde_json::Value, patch: &UpdateRequest) -> bool {
    let current = |key: &str| row.get(key).and_then(serde_json::Value::as_u64);
    patch
        .rank
        .is_some_and(|rank| u64::from(rank) != current("rank").unwrap_or(0))
        || patch.quantity.is_some_and(|quantity| {
            current("quantity").is_none_or(|held| u64::from(quantity) > held)
        })
}

/// The keep check for a quantity or rank edit, against the account's current
/// orders: a sell order's edit that could list more copies must leave the
/// keep rules whole, as a send must.
fn check_order_update(
    db: &Db,
    market: &crate::services::market::sellables::MarketData,
    body: &serde_json::Value,
    order_id: &str,
    patch: &UpdateRequest,
) -> Result<(), CmdError> {
    let data = body.get("data").unwrap_or(body);
    let rows = data
        .as_array()
        .or_else(|| data.get("sell").and_then(|v| v.as_array()))
        .ok_or_else(|| CmdError::internal("Current orders unavailable."))?;
    let row = rows
        .iter()
        .find(|row| row.get("id").and_then(|v| v.as_str()) == Some(order_id))
        .ok_or_else(|| CmdError::internal("The order changed; refresh orders."))?;
    if row.get("type").and_then(|v| v.as_str()) == Some("buy") || !lists_more_copies(row, patch) {
        return Ok(());
    }
    let item: PlanItem = serde_json::from_value(serde_json::json!({
        "slug":row.get("item").and_then(|i| i.get("slug")),
        "quantity":patch.quantity.map(serde_json::Value::from).or_else(|| row.get("quantity").cloned()),
        "rank":patch.rank.map(serde_json::Value::from).or_else(|| row.get("rank").cloned()),
        "subtype":row.get("subtype"), "platinum":patch.platinum.unwrap_or(MIN_PLATINUM), "visible":false, "order_type":"sell"
    }))
    .map_err(|e| CmdError::internal(e.to_string()))?;
    validate_send_contents(db, market, body, &[item]).map_err(CmdError::internal)
}

/// PATCH one order: price / quantity / visible / rank.
#[tauri::command]
pub async fn update_order(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
    order_id: String,
    patch: UpdateRequest,
) -> Result<PerOrderResult, CmdError> {
    // Refused before the unlock check, so an out-of-range edit is not turned
    // into a login prompt; wfm-trading applies the same rules again.
    wfm_trading::orders::listing::validate_update(&order_id, &patch).map_err(CmdError::wfm)?;
    let s = Arc::clone(&session);
    tauri::async_runtime::spawn_blocking(move || {
        let mutations =
            crate::services::trading::order_mutations::OrderMutations::new(Arc::clone(&s));
        let (_guard, unlocked) = mutations.begin()?;
        let db = app.state::<Db>();
        let protection = crate::services::trading::protection::ProtectionPlan::load(&db)
            .map_err(CmdError::internal)?;
        let checked = protection.active(&db).map_err(CmdError::internal)?
            && (patch.quantity.is_some() || patch.rank.is_some());
        if checked {
            let market = crate::services::market::sellables::MarketData::load(
                &app.state::<crate::services::market::cache::MarketCache>(),
            );
            let body = list_user_orders(&unlocked).map_err(CmdError::wfm)?;
            check_order_update(&db, &market, &body, &order_id, &patch)?;
        }
        core_update_order(&unlocked, &order_id, &patch).map_err(CmdError::wfm)
    })
    .await
    .map_err(|e| CmdError::internal(format!("order update task failed to run: {e}")))?
}

/// How old a read of the account's orders My orders' verdicts may go on: the
/// read My orders itself just made, so asking costs no request.
const VERDICT_ORDERS: std::time::Duration = std::time::Duration::from_secs(60);

/// Every own order's verdict for the latest scan, for My orders and Gaming
/// Orders. Read with the orders My orders last fetched, or a read of its own
/// when that is older; orders that cannot be read leave every listing unchecked.
#[tauri::command]
pub async fn order_verdicts(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
) -> Result<crate::services::trading::verdicts::OrderVerdicts, CmdError> {
    let s = Arc::clone(&session);
    tauri::async_runtime::spawn_blocking(move || {
        let signed_in = s.require_signed_in()?;
        let book = signed_in.reads.orders_or_read(VERDICT_ORDERS, || {
            wfm_trading::orders::listing::cached_user_orders(&signed_in.unlocked)
                .map_err(|e| e.to_string())
                .and_then(|body| {
                    crate::services::trading::trades::own_sell_book(&body, &signed_in.unlocked)
                })
        });
        let market = crate::services::market::sellables::MarketData::load(
            &app.state::<crate::services::market::cache::MarketCache>(),
        );
        let db = app.state::<Db>();
        let judge = crate::services::trading::verdicts::Judge::gather(&app, &db);
        crate::services::trading::verdicts::order_verdicts(&db, &market, &judge, book.as_deref())
            .map_err(CmdError::internal)
    })
    .await
    .map_err(|e| CmdError::internal(format!("order verdicts task failed to run: {e}")))?
}

/// The one-click fix for a listing's quantity verdict: delete a listing of
/// nothing owned, or lower one to the copies that fit. The verdict is judged
/// again on a fresh read of the orders and the scan's evidence as they are
/// now, and the fix is refused when it changed (`verdicts::quantity_fix`).
#[tauri::command]
pub async fn apply_quantity_fix(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
    order_id: String,
    kind: market_domain::holdings::QuantityKind,
    suggested: u32,
) -> Result<PerOrderResult, CmdError> {
    wfm_trading::orders::listing::validate_order_id(&order_id).map_err(CmdError::wfm)?;
    let s = Arc::clone(&session);
    tauri::async_runtime::spawn_blocking(move || {
        use crate::services::trading::verdicts::{quantity_fix, Judge, QuantityFix};
        let mutations =
            crate::services::trading::order_mutations::OrderMutations::new(Arc::clone(&s));
        let (_guard, unlocked) = mutations.begin()?;
        let body = list_user_orders(&unlocked).map_err(CmdError::wfm)?;
        let book = crate::services::trading::trades::own_sell_book(&body, &unlocked)
            .map_err(CmdError::internal)?;
        let market = crate::services::market::sellables::MarketData::load(
            &app.state::<crate::services::market::cache::MarketCache>(),
        );
        let db = app.state::<Db>();
        let judge = Judge::gather(&app, &db);
        match quantity_fix(&db, &market, &judge, &book, &order_id, kind, suggested)? {
            QuantityFix::Delete => {
                core_delete_order(&unlocked, &order_id).map_err(CmdError::wfm)?;
                Ok(PerOrderResult {
                    order_id,
                    status: "ok".into(),
                    message: None,
                })
            }
            QuantityFix::SetQuantity(quantity) => core_update_order(
                &unlocked,
                &order_id,
                &UpdateRequest {
                    platinum: None,
                    quantity: Some(quantity),
                    visible: None,
                    rank: None,
                },
            )
            .map_err(CmdError::wfm),
        }
    })
    .await
    .map_err(|e| CmdError::internal(format!("quantity fix task failed to run: {e}")))?
}

#[tauri::command]
pub async fn delete_order(
    session: State<'_, Arc<WfmSession>>,
    order_id: String,
) -> Result<(), CmdError> {
    wfm_trading::orders::listing::validate_order_id(&order_id).map_err(CmdError::wfm)?;
    let s = Arc::clone(&session);
    tauri::async_runtime::spawn_blocking(move || {
        let mutations =
            crate::services::trading::order_mutations::OrderMutations::new(Arc::clone(&s));
        let (_guard, unlocked) = mutations.begin()?;
        core_delete_order(&unlocked, &order_id).map_err(CmdError::wfm)
    })
    .await
    .map_err(|e| CmdError::internal(format!("order delete task failed to run: {e}")))?
}

/// Bulk-toggle listing visibility (POST /orders/visibility). Per-order results;
/// pacing lives in wfm-trading's bulk_set_visibility.
#[tauri::command]
pub async fn bulk_visibility(
    session: State<'_, Arc<WfmSession>>,
    order_ids: Vec<String>,
    visible: bool,
) -> Result<Vec<PerOrderResult>, CmdError> {
    let s = Arc::clone(&session);
    tauri::async_runtime::spawn_blocking(move || {
        let mutations =
            crate::services::trading::order_mutations::OrderMutations::new(Arc::clone(&s));
        let (_guard, unlocked) = mutations.begin()?;
        Ok(bulk_set_visibility(
            &unlocked,
            &VisibilityRequest { order_ids, visible },
        ))
    })
    .await
    .map_err(|e| CmdError::internal(format!("visibility task failed to run: {e}")))?
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// A scan the app watched since, so listing conflicts with it are sure.
    fn watched() -> crate::services::trading::verdicts::Judge {
        crate::services::trading::verdicts::Judge {
            evidence: market_domain::holdings::Evidence::Watched,
            ..Default::default()
        }
    }
    use wfm_trading::market::catalog::WfmCatalogItem;
    use wfm_trading::orders::pending::write_pending_atomic;
    use wfm_trading::orders::plan::SessionConstraint;

    /// Holdings and a send refuse an account they cannot read whole; showing
    /// it does not, so one odd order never hides the others.
    #[test]
    fn an_order_this_version_cannot_read_is_named_beside_the_ones_it_can() {
        let unlocked = wfm_trading::orders::listing::Unlocked {
            jwt: String::new(),
            username: "fixture".into(),
            ingame_name: None,
            platform: "pc".into(),
            catalog: Arc::default(),
            id_to_item: Arc::new(BTreeMap::from([(
                "item".to_string(),
                wfm_trading::market::catalog::ItemMeta {
                    name: "Part".into(),
                    slug: "part".into(),
                },
            )])),
        };
        let body = serde_json::json!({"data":{"sell":[
            {"id":"good","itemId":"item","platinum":10,"quantity":2},
            {"id":"odd","itemId":"item","quantity":2},
            {"itemId":"item","platinum":10,"quantity":2}
        ],"buy":[]}});
        let read = own_orders(&body, &unlocked).unwrap();
        assert_eq!(
            read.orders
                .iter()
                .map(|o| o.id.as_str())
                .collect::<Vec<_>>(),
            ["good"]
        );
        let odd = |id: Option<&str>| UnreadOrder {
            id: id.map(str::to_owned),
            slug: Some("part".into()),
            name: Some("Part".into()),
        };
        assert_eq!(read.unread, [odd(Some("odd")), odd(None)]);
        assert!(wfm_trading::orders::listing::whole_account(&unlocked, &body).is_err());
        assert!(own_orders(&serde_json::json!({"error":"x"}), &unlocked).is_err());
    }

    #[test]
    fn an_unknown_send_is_recorded_once_per_batch() {
        use crate::services::diagnostics::take_recorded;
        take_recorded();
        let response = |plan: &str, status: &str| PlanResponse {
            plan_id: plan.into(),
            results: vec![ItemResult {
                slug: "ash_prime_set".into(),
                status: status.into(),
                message: Some("SomePlayer".into()),
                order_id: None,
                action: None,
            }],
            durability_error: None,
        };
        record_unknown_outcome(&response("plan-a", "error"));
        assert_eq!(take_recorded(), []);
        let unknown = Problem::new(ProblemCode::ListingUnknownOutcome);
        record_unknown_outcome(&response("plan-a", STATUS_UNCERTAIN));
        assert_eq!(take_recorded(), [unknown]);
        record_unknown_outcome(&response("plan-a", STATUS_UNCERTAIN));
        assert_eq!(take_recorded(), [], "resuming reports the same send");
        record_unknown_outcome(&response("plan-b", STATUS_UNCERTAIN));
        assert_eq!(take_recorded(), [unknown]);
    }

    #[test]
    fn finished_plan_clears_its_journal() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pending_plan.json");
        let pending: PendingPlan = serde_json::from_value(serde_json::json!({
            "plan_id": "finished-plan",
            "started_at": "2026-09-24T00:00:00Z",
            "items": [{
                "slug": "finished_item", "platinum": 40, "quantity": 2,
                "order_type": "sell", "visible": false, "status": "ok",
                "order_id": "remote-order", "action": "created"
            }]
        }))
        .unwrap();
        write_pending_atomic(&path, &pending).unwrap();
        let mut response = finished_plan_response(&pending);
        finish_plan(&path, &mut response);
        assert!(response.durability_error.is_none());
        assert!(!path.exists());
    }

    #[test]
    fn unsaved_result_keeps_the_journal_for_recovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("pending_plan.json");
        let pending: PendingPlan = serde_json::from_value(serde_json::json!({
            "plan_id": "uncertain-on-disk",
            "started_at": "2026-09-24T00:00:00Z",
            "items": [{
                "slug": "listed_item", "platinum": 25, "quantity": 1,
                "order_type": "sell", "visible": false,
                "status": "uncertain_mutation"
            }]
        }))
        .unwrap();
        write_pending_atomic(&path, &pending).unwrap();
        let mut response = PlanResponse {
            plan_id: pending.plan_id.clone(),
            results: vec![ItemResult {
                slug: "listed_item".into(),
                status: "ok".into(),
                message: None,
                order_id: Some("known-remote-order".into()),
                action: Some("created".into()),
            }],
            durability_error: Some("Could not save the confirmed listing result".into()),
        };
        finish_plan(&path, &mut response);
        assert!(response.durability_error.is_some());
        assert_eq!(
            load_pending(&path).unwrap().unwrap().items[0].status,
            "uncertain_mutation"
        );
    }

    #[test]
    fn protection_checks_projected_orders_and_recipe_multiplicity() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market = serde_json::from_value(serde_json::json!({
            "items":{"barrel":{"vol":10,"low_sell":10},"test_set":{"vol":10,"low_sell":50}},
            "path_to_info":{"/Lotus/Barrel":{"name":"Barrel","slug":"barrel"}},
            "set_to_parts":{"test_set":{"parts":[{"slug":"barrel","quantity":2}]}}
        }))
        .unwrap();
        db.insert_snapshot(
            "memory",
            None,
            None,
            &[crate::persistence::SnapshotItem {
                slug: "/Lotus/Barrel".into(),
                count: 5,
                leveled: 0,
            }],
        )
        .unwrap();
        let plan = crate::services::trading::protection::ProtectionPlan {
            reserves: BTreeMap::new(),
            goal: Some("test_set".into()),
        };
        plan.save(&db, &market).unwrap();
        let orders = serde_json::json!({"data":{"sell":[{"id":"set-order","itemId":"set","platinum":10,"item":{"slug":"test_set"},"quantity":1}],"buy":[]}});
        let item: PlanItem = serde_json::from_value(serde_json::json!({"slug":"barrel","quantity":1,"platinum":10,"order_type":"sell","visible":false})).unwrap();
        assert!(validate_send_contents(&db, &market, &orders, std::slice::from_ref(&item)).is_ok());
        let mut too_many = item.clone();
        too_many.quantity = 2;
        assert!(validate_send_contents(&db, &market, &orders, &[too_many]).is_err());
        let same_order = serde_json::json!({"data":{"sell":[{"id":"part-order","itemId":"part","platinum":10,"item":{"slug":"barrel"},"quantity":3}],"buy":[]}});
        assert!(
            validate_send_contents(&db, &market, &same_order, std::slice::from_ref(&item)).is_ok(),
            "replacement quantities do not add to the old quantity"
        );
        db.insert_snapshot(
            "memory",
            None,
            None,
            &[crate::persistence::SnapshotItem {
                slug: "/Lotus/Barrel".into(),
                count: 2,
                leveled: 0,
            }],
        )
        .unwrap();
        assert!(
            validate_send_contents(&db, &market, &same_order, &[item]).is_err(),
            "a later scan cannot leak protected copies"
        );
    }

    /// The Keep editor may save other rules around a goal that stopped
    /// resolving, so the send itself has to hold: nothing goes out, an item
    /// the goal never named included, until the goal is reviewed.
    #[test]
    fn no_send_passes_while_the_saved_goal_does_not_resolve() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market = serde_json::from_value(serde_json::json!({
            "items":{"spare":{},"arcane":{"tags":["mod"]}},
            "path_to_info":{"/Lotus/Spare":{"name":"Spare","slug":"spare"},"/Lotus/Arcane":{"name":"Arcane","slug":"arcane"}},
            "set_to_parts":{"test_set":{"parts":[{"slug":"dropped_part","quantity":1}]}}
        }))
        .unwrap();
        let item = |slug: &str| crate::persistence::SnapshotItem {
            slug: slug.into(),
            count: 5,
            leveled: 0,
        };
        db.record_snapshot(
            "memory",
            None,
            &[item("/Lotus/Spare"), item("/Lotus/Arcane")],
            &[crate::persistence::SnapshotRank {
                slug: "/Lotus/Arcane".into(),
                rank: 5,
                count: 3,
                in_use: 0,
            }],
        )
        .unwrap();
        let orders = serde_json::json!({"data":{"sell":[],"buy":[]}});
        let send = |slug: &str, rank: Option<u32>| {
            let item: PlanItem = serde_json::from_value(serde_json::json!({"slug":slug,"rank":rank,"quantity":1,"platinum":10,"order_type":"sell","visible":false})).unwrap();
            validate_send_contents(&db, &market, &orders, &[item])
        };
        let goal = |goal: &str| {
            db.set_setting(
                "protected-selling-plan-v1",
                &serde_json::json!({"reserves":{"spare":1},"goal":goal}).to_string(),
            )
            .unwrap();
        };
        assert_eq!(send("spare", None), Ok(()));
        assert_eq!(send("arcane", Some(5)), Ok(()));
        goal("test_set");
        assert!(send("spare", None).is_err());
        assert!(send("arcane", Some(5)).is_err());
    }

    #[test]
    fn protection_counts_ranked_copies_apart_and_keeps_the_ones_in_use() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market = serde_json::from_value(serde_json::json!({
            "items":{"arcane_energize":{"vol":10,"low_sell":10,"tags":["mod"]}},
            "path_to_info":{"/Lotus/Arcane":{"name":"Arcane Energize","slug":"arcane_energize"}}
        }))
        .unwrap();
        db.set_setting("reserve-copies", "2").unwrap();
        db.record_snapshot(
            "memory",
            None,
            &[crate::persistence::SnapshotItem {
                slug: "/Lotus/Arcane".into(),
                count: 3,
                leveled: 0,
            }],
            &[crate::persistence::SnapshotRank {
                slug: "/Lotus/Arcane".into(),
                rank: 5,
                count: 3,
                in_use: 1,
            }],
        )
        .unwrap();
        let sell = |rank: u32, quantity: u32| -> PlanItem {
            serde_json::from_value(serde_json::json!({"slug":"arcane_energize","quantity":quantity,"platinum":120,"order_type":"sell","visible":false,"rank":rank})).unwrap()
        };
        let listed = serde_json::json!({"data":{"sell":[{"id":"r5","itemId":"arcane","platinum":130,"item":{"slug":"arcane_energize"},"quantity":5,"rank":5}],"buy":[]}});
        // A rank 5 listing does not use up the one unranked copy left after the keep of 2.
        assert!(validate_send_contents(&db, &market, &listed, &[sell(0, 1)]).is_ok());
        assert!(validate_send_contents(&db, &market, &listed, &[sell(0, 2)]).is_err());
        // Three rank 5 copies, one in use: two can be listed, replacing the old listing.
        assert!(validate_send_contents(&db, &market, &listed, &[sell(5, 2)]).is_ok());
        assert!(validate_send_contents(&db, &market, &listed, &[sell(5, 3)]).is_err());
        // A rank the scan found no copies of.
        assert!(validate_send_contents(&db, &market, &listed, &[sell(3, 1)]).is_err());
        // Another listing of rank 5 already holds one of the two.
        let both = serde_json::json!({"data":{"sell":[{"id":"r5","itemId":"arcane","platinum":130,"item":{"slug":"arcane_energize"},"quantity":1,"rank":5}],"buy":[]}});
        let state =
            crate::services::trading::protection::state(&db, &market, Ok(both), &watched(), vec![])
                .unwrap();
        let row = &state.ranked["arcane_energize"][&5];
        assert_eq!(
            (row.owned, row.protected, row.listed, row.available),
            (3, 1, Some(1), Some(1))
        );
        assert_eq!(state.items["arcane_energize"].listed, Some(0));
        assert_eq!(
            (
                state.rows["arcane_energize||5"].own_listed,
                state.rows["arcane_energize|"].own_listed
            ),
            (Some(1), Some(0))
        );
        assert!(!state.conflicts);
        // One in use and three listed are more rank 5 copies than the scan holds.
        let over = serde_json::json!({"data":{"sell":[{"id":"r5","itemId":"arcane","platinum":130,"item":{"slug":"arcane_energize"},"quantity":3,"rank":5}],"buy":[]}});
        // Listed at that quantity before the scan, so its verdict stands.
        let held_then = |id: &str| crate::services::trading::verdicts::Judge {
            book_at_scan: Some([(id.to_owned(), 3)].into()),
            ..watched()
        };
        let state = crate::services::trading::protection::state(
            &db,
            &market,
            Ok(over),
            &held_then("r5"),
            vec![],
        )
        .unwrap();
        assert!(
            !state.conflicts && state.may_conflict,
            "a ranked listing past the copies owned may conflict: the scan may miss ranked copies"
        );
        // A listing of unranked copies of a ranked item is judged by no
        // surface, since the scan misses those kept in Upgrades, so the Keep
        // status claims no conflict for it either.
        let unranked = serde_json::json!({"data":{"sell":[{"id":"r0","itemId":"arcane","platinum":130,"item":{"slug":"arcane_energize"},"quantity":3}],"buy":[]}});
        let state = crate::services::trading::protection::state(
            &db,
            &market,
            Ok(unranked),
            &held_then("r0"),
            vec![],
        )
        .unwrap();
        assert!(!state.conflicts && !state.may_conflict);
    }

    #[test]
    fn protection_lists_fish_sizes_against_their_item_and_refuses_refinements() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market = serde_json::from_value(serde_json::json!({
            "items":{
                "murkray":{"vol":10,"low_sell":10,"subtypes":["small","medium","large"]},
                "barrel":{"vol":10,"low_sell":10},
                "test_set":{"vol":10,"low_sell":50},
                "lith_a1_relic":{"vol":10,"low_sell":10}
            },
            "path_to_info":{
                "/Lotus/Types/Items/Fish/Solaris/FishAItem":{"name":"Murkray","slug":"murkray"},
                "/Lotus/Barrel":{"name":"Barrel","slug":"barrel"}
            },
            "set_to_parts":{"test_set":{"parts":[{"slug":"barrel","quantity":1}]}}
        }))
        .unwrap();
        let item = |slug: &str, count: i64| crate::persistence::SnapshotItem {
            slug: slug.into(),
            count,
            leveled: 0,
        };
        db.insert_snapshot(
            "memory",
            None,
            None,
            &[
                item("/Lotus/Types/Items/Fish/Solaris/FishAItem", 2),
                item("/Lotus/Types/Items/Fish/Solaris/FishAItemMedium", 1),
                item("/Lotus/Barrel", 2),
            ],
        )
        .unwrap();
        let sell = |slug: &str, subtype: Option<&str>, quantity: u32| -> PlanItem {
            serde_json::from_value(serde_json::json!({"slug":slug,"subtype":subtype,"quantity":quantity,"platinum":20,"order_type":"sell","visible":false})).unwrap()
        };
        let listed = |subtype: &str| serde_json::json!({"data":{"sell":[{"id":"fish","itemId":"murkray","platinum":20,"item":{"slug":"murkray"},"quantity":1,"subtype":subtype}],"buy":[]}});
        let small = listed("small");
        let check = |orders: &serde_json::Value, items: &[PlanItem]| {
            validate_send_contents(&db, &market, orders, items)
        };
        let relic = [sell("lith_a1_relic", Some("radiant"), 1)];

        // Keep 0.
        let fish_and_parts = [sell("murkray", Some("small"), 2), sell("barrel", None, 1)];
        assert_eq!(check(&small, &fish_and_parts), Ok(()));
        let fish_and_set = [
            sell("murkray", Some("medium"), 1),
            sell("test_set", None, 1),
        ];
        assert_eq!(check(&small, &fish_and_set), Ok(()));
        assert!(
            check(&small, &relic).is_err(),
            "a refinement is not a priced variant"
        );

        // Keep 1: three fish of any size leave two to list.
        db.set_setting("reserve-copies", "1").unwrap();
        assert_eq!(
            check(&small, &fish_and_parts),
            Ok(()),
            "the small listing is replaced"
        );
        assert_eq!(check(&small, &[sell("murkray", Some("medium"), 1)]), Ok(()));
        assert!(
            check(&small, &[sell("murkray", Some("medium"), 2)]).is_err(),
            "another size's listing holds copies of the same fish"
        );
        assert!(check(&listed("medium"), &[sell("murkray", Some("small"), 2)]).is_err());
        assert!(check(
            &small,
            &[
                sell("murkray", Some("small"), 2),
                sell("murkray", Some("medium"), 1)
            ]
        )
        .is_err());
        assert!(check(&small, &relic).is_err());

        // The review adds a size's own order back to that size only: a send
        // for it replaces that order and no other size's.
        let orders = serde_json::json!({"data":{"sell":[
            {"id":"s","itemId":"murkray","platinum":20,"item":{"slug":"murkray"},"quantity":1,"subtype":"small"},
            {"id":"m","itemId":"murkray","platinum":20,"item":{"slug":"murkray"},"quantity":2,"subtype":"medium"},
            {"id":"r","itemId":"relic","platinum":20,"item":{"slug":"lith_a1_relic"},"quantity":1,"subtype":"radiant"}
        ],"buy":[]}});
        let state = crate::services::trading::protection::state(
            &db,
            &market,
            Ok(orders),
            &watched(),
            vec![],
        )
        .unwrap();
        assert_eq!(
            (
                state.rows["murkray|small"].own_listed,
                state.rows["murkray|medium"].own_listed
            ),
            (Some(1), Some(2))
        );
        assert_eq!(state.items["murkray"].listed, Some(3));
    }

    /// A player with no keep rule: no keep-copies count and no Keep plan.
    struct NoKeepRule {
        db: Db,
        market: crate::services::market::sellables::MarketData,
        catalog: BTreeMap<String, WfmCatalogItem>,
    }

    impl NoKeepRule {
        fn new() -> Self {
            let db = Db::open(std::path::Path::new(":memory:")).unwrap();
            assert!(
                !crate::services::trading::protection::ProtectionPlan::load(&db)
                    .unwrap()
                    .active(&db)
                    .unwrap()
            );
            Self {
                db,
                market: serde_json::from_value(serde_json::json!({
                    "items":{"arcane_energize":{"vol":10,"low_sell":10}},
                    "path_to_info":{"/Lotus/Arcane":{"name":"Arcane Energize","slug":"arcane_energize"}}
                }))
                .unwrap(),
                catalog: BTreeMap::from([(
                    "arcane_energize".into(),
                    WfmCatalogItem {
                        item_id: "arcane".into(),
                        display_name: "Arcane Energize".into(),
                        bulk_tradable: true,
                        session_supported: true,
                        max_rank: Some(5),
                        subtypes: vec![],
                    },
                )]),
            }
        }

        /// A scan holding `unranked` copies, `leveled` of them being leveled,
        /// and `r5` copies at rank 5.
        fn scan(&self, unranked: i64, leveled: i64, r5: i64) {
            let path = "/Lotus/Arcane";
            let items: Vec<_> = (unranked > 0)
                .then(|| crate::persistence::SnapshotItem {
                    slug: path.into(),
                    count: unranked,
                    leveled,
                })
                .into_iter()
                .collect();
            let ranks: Vec<_> = (r5 > 0)
                .then(|| crate::persistence::SnapshotRank {
                    slug: path.into(),
                    rank: 5,
                    count: r5,
                    in_use: 0,
                })
                .into_iter()
                .collect();
            self.db
                .record_snapshot("memory", None, &items, &ranks)
                .unwrap();
        }

        /// Send `quantity` copies at `rank`, with no open orders.
        fn send(&self, rank: u32, quantity: u32) -> Result<(), String> {
            let none_listed = serde_json::json!({"data":{"sell":[],"buy":[]}});
            self.send_with(rank, quantity, Some(&none_listed))
        }

        fn send_with(
            &self,
            rank: u32,
            quantity: u32,
            orders: Option<&serde_json::Value>,
        ) -> Result<(), String> {
            let item: PlanItem = serde_json::from_value(serde_json::json!({"slug":"arcane_energize","quantity":quantity,"platinum":120,"order_type":"sell","visible":false,"rank":rank})).unwrap();
            check_sends(
                &self.db,
                &self.market,
                &self.catalog,
                &[item],
                orders,
                || Err("orders unavailable".into()),
            )
            .map_err(|error| match error {
                PlanValidationError::Invalid(message) => message,
                PlanValidationError::Market(error) => error.to_string(),
            })
        }
    }

    #[test]
    fn without_a_keep_rule_a_send_at_a_rank_the_scan_lacks_is_refused() {
        let player = NoKeepRule::new();
        player.scan(3, 0, 0);
        let refused = player.send(5, 3).unwrap_err();
        assert!(refused.contains("no confirmed ranked copies"), "{refused}");
    }

    #[test]
    fn without_a_keep_rule_an_unranked_send_of_ranked_copies_is_refused() {
        let player = NoKeepRule::new();
        player.scan(0, 0, 2);
        assert!(player.send(0, 2).is_err());
    }

    #[test]
    fn without_a_keep_rule_a_send_past_the_free_copies_is_refused() {
        let player = NoKeepRule::new();
        player.scan(3, 1, 2);
        assert!(player.send(0, 3).is_err(), "a copy being leveled");
        assert!(player.send(5, 3).is_err(), "two rank 5 copies");
    }

    // A confirmed item whose copies were sold since is no reason to refuse
    // the items still to send: the resume judges only those.
    #[test]
    fn a_resumed_batch_judges_only_the_items_still_to_send() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market = serde_json::from_value(serde_json::json!({
            "items":{"barrel":{"vol":10,"low_sell":10},"receiver":{"vol":10,"low_sell":10}},
            "path_to_info":{"/Lotus/Barrel":{"name":"Barrel","slug":"barrel"},"/Lotus/Receiver":{"name":"Receiver","slug":"receiver"}}
        }))
        .unwrap();
        // The barrel listing went out at 3; one barrel has sold since.
        db.insert_snapshot(
            "memory",
            None,
            None,
            &[
                crate::persistence::SnapshotItem {
                    slug: "/Lotus/Barrel".into(),
                    count: 2,
                    leveled: 0,
                },
                crate::persistence::SnapshotItem {
                    slug: "/Lotus/Receiver".into(),
                    count: 2,
                    leveled: 0,
                },
            ],
        )
        .unwrap();
        let item = |slug: &str, quantity: u32, status: &str| serde_json::json!({"slug":slug,"platinum":10,"quantity":quantity,"order_type":"sell","visible":false,"rank":null,"status":status});
        let pending: PendingPlan = serde_json::from_value(serde_json::json!({
            "plan_id":"p","started_at":"2026-12-01T00:00:00Z",
            "items":[item("barrel", 3, "ok"), item("receiver", 2, STATUS_PENDING)]
        }))
        .unwrap();
        let orders = serde_json::json!({"data":{"sell":[{"id":"b","itemId":"barrel","type":"sell","platinum":10,"item":{"slug":"barrel"},"quantity":3}],"buy":[]}});
        let every: Vec<PlanItem> = pending.items.iter().map(PlanItem::from).collect();
        assert!(validate_send_contents(&db, &market, &orders, &every).is_err());
        let to_send = still_to_send(&pending);
        assert_eq!(to_send.len(), 1);
        assert_eq!(
            validate_send_contents(&db, &market, &orders, &to_send),
            Ok(())
        );
    }

    // A batch with no sells needs no scan: nothing it sends takes a copy.
    #[test]
    fn a_batch_of_buys_needs_no_scan() {
        let player = NoKeepRule::new();
        let buy: PlanItem = serde_json::from_value(serde_json::json!({"slug":"arcane_energize","quantity":1,"platinum":10,"order_type":"buy","visible":false})).unwrap();
        assert!(check_sends(
            &player.db,
            &player.market,
            &player.catalog,
            &[buy],
            None,
            || Err(PlanValidationError::Invalid("orders unavailable".into())),
        )
        .is_ok());
    }

    #[test]
    fn without_a_keep_rule_a_send_needs_the_current_orders() {
        let player = NoKeepRule::new();
        player.scan(3, 0, 0);
        assert_eq!(
            player.send_with(0, 1, None),
            Err("orders unavailable".into())
        );
    }

    #[test]
    fn without_a_keep_rule_a_send_of_copies_the_scan_holds_passes() {
        let player = NoKeepRule::new();
        player.scan(3, 1, 2);
        assert_eq!(player.send(0, 2), Ok(()));
        assert_eq!(player.send(5, 2), Ok(()));
    }

    #[test]
    fn lowering_a_listing_quantity_needs_no_free_copies() {
        let db = Db::open(std::path::Path::new(":memory:")).unwrap();
        let market = serde_json::from_value(serde_json::json!({
            "items":{"barrel":{"vol":10,"low_sell":10},"lith_a1_relic":{"vol":10,"low_sell":10}},
            "path_to_info":{"/Lotus/Barrel":{"name":"Barrel","slug":"barrel"}}
        }))
        .unwrap();
        db.insert_snapshot(
            "memory",
            None,
            None,
            &[crate::persistence::SnapshotItem {
                slug: "/Lotus/Barrel".into(),
                count: 3,
                leveled: 0,
            }],
        )
        .unwrap();
        db.set_setting("reserve-copies", "1").unwrap();
        let order = serde_json::json!({"id":"over","itemId":"barrel","type":"sell","platinum":10,"item":{"slug":"barrel"},"quantity":5});
        let patch = |quantity: Option<u32>, rank: Option<u32>| UpdateRequest {
            platinum: None,
            quantity,
            visible: None,
            rank,
        };
        // Own 3, keep 1, listed 5: the fix that sets 3 still leaves the keep
        // short, which the send check refuses, yet it lists fewer copies.
        let lowered: PlanItem = serde_json::from_value(serde_json::json!({"slug":"barrel","quantity":3,"platinum":10,"order_type":"sell","visible":false})).unwrap();
        assert!(validate_send_contents(
            &db,
            &market,
            &serde_json::json!({"data":{"sell":[order.clone()],"buy":[]}}),
            &[lowered]
        )
        .is_err());
        assert!(!lists_more_copies(&order, &patch(Some(3), None)));
        assert!(!lists_more_copies(&order, &patch(Some(5), Some(0))));
        assert!(lists_more_copies(&order, &patch(Some(6), None)));
        assert!(lists_more_copies(&order, &patch(Some(3), Some(5))));
        assert!(lists_more_copies(&order, &patch(None, Some(5))));
        let quantityless = serde_json::json!({"id":"odd","type":"sell","item":{"slug":"barrel"}});
        assert!(lists_more_copies(&quantityless, &patch(Some(1), None)));
        // A refinement is refused for new sends, never for a reduction.
        let radiant = serde_json::json!({"id":"relic","itemId":"relic","type":"sell","platinum":10,"item":{"slug":"lith_a1_relic"},"quantity":4,"subtype":"radiant"});
        assert!(!lists_more_copies(&radiant, &patch(Some(2), None)));

        // The edit itself, against the account's orders: lowering the
        // over-listed order goes through, raising it or moving its rank does not.
        let orders = serde_json::json!({"data":{"sell":[order.clone(), radiant],"buy":[]}});
        let edit = |id: &str, quantity: Option<u32>, rank: Option<u32>| {
            check_order_update(&db, &market, &orders, id, &patch(quantity, rank))
        };
        assert!(edit("over", Some(3), None).is_ok());
        assert!(edit("over", Some(1), None).is_ok());
        assert!(edit("over", Some(6), None).is_err());
        assert!(edit("over", Some(3), Some(5)).is_err());
        assert!(edit("relic", Some(2), None).is_ok());
        assert!(edit("relic", Some(5), None).is_err());
        assert!(edit("gone", Some(1), None).is_err());
    }

    #[test]
    fn session_validation_rejects_unsafe_quantities_budgets_and_identities() {
        let context = SessionConstraint {
            snapshot_id: 1,
            utc_day: 20_000,
            budget: 8,
        };
        let item: PlanItem = serde_json::from_value(serde_json::json!({
            "slug":"arcane", "platinum":20, "quantity":12, "per_trade":3,
            "order_type":"sell", "visible":false, "session":context, "reviewed_order":{"state":"new"}
        })).unwrap();
        let mut catalog = BTreeMap::from([(
            "arcane".into(),
            WfmCatalogItem {
                item_id: "item".into(),
                display_name: "Arcane".into(),
                bulk_tradable: true,
                session_supported: true,
                max_rank: Some(5),
                subtypes: vec![],
            },
        )]);
        let mut quantities = BTreeMap::from([("arcane".into(), 12)]);
        let check = |items: &[PlanItem],
                     remaining,
                     qty: &BTreeMap<String, u32>,
                     cat: &BTreeMap<String, WfmCatalogItem>| {
            validate_session_contents(items, &context, remaining, qty, cat, &BTreeMap::new())
        };
        assert!(check(std::slice::from_ref(&item), Some(8), &quantities, &catalog).is_ok());
        for remaining in [None, Some(0), Some(3)] {
            assert!(check(
                std::slice::from_ref(&item),
                remaining,
                &quantities,
                &catalog
            )
            .is_err());
        }
        quantities.insert("arcane".into(), 11);
        assert!(check(std::slice::from_ref(&item), Some(8), &quantities, &catalog).is_err());
        quantities.insert("arcane".into(), 12);
        let mut changed = item.clone();
        changed.rank = Some(5);
        assert!(check(&[changed], Some(8), &quantities, &catalog).is_err());
        let mut changed = item.clone();
        changed.quantity = 11;
        assert!(check(&[changed], Some(8), &quantities, &catalog).is_err());
        let mut changed = item.clone();
        changed.reviewed_order = None;
        assert!(check(&[changed], Some(8), &quantities, &catalog).is_err());
        assert!(check(
            &[item.clone(), item.clone()],
            Some(8),
            &quantities,
            &catalog
        )
        .is_err());
        catalog.get_mut("arcane").unwrap().bulk_tradable = false;
        assert!(check(std::slice::from_ref(&item), Some(8), &quantities, &catalog).is_err());
        catalog.get_mut("arcane").unwrap().session_supported = false;
        assert!(check(&[item], Some(8), &quantities, &catalog).is_err());
    }

    /// The shared added-copies cases, which the review's plan also reads.
    #[test]
    fn session_validation_keeps_the_live_listing_and_budgets_only_added_copies() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/trade-session/added-copies.json"
        ))
        .unwrap();
        let context = SessionConstraint {
            snapshot_id: 1,
            utc_day: 20_000,
            budget: 8,
        };
        let catalog = BTreeMap::from([(
            "arcane".into(),
            WfmCatalogItem {
                item_id: "item".into(),
                display_name: "Arcane".into(),
                bulk_tradable: true,
                session_supported: true,
                max_rank: Some(5),
                subtypes: vec![],
            },
        )]);
        let quantities = BTreeMap::from([("arcane".into(), 12)]);
        for case in fixture["cases"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let listed = case["listed"].as_u64().unwrap();
            let reviewed = if listed > 0 {
                serde_json::json!({"state":"existing","id":"o1","platinum":60,"quantity":listed,"per_trade":case["per_trade"],"visible":true})
            } else {
                serde_json::json!({"state":"new"})
            };
            let item: PlanItem = serde_json::from_value(serde_json::json!({
                "slug":"arcane", "platinum":20, "quantity":case["quantity"], "per_trade":case["per_trade"],
                "order_type":"sell", "visible":false, "session":context, "reviewed_order":reviewed
            }))
            .unwrap();
            let check = |remaining: u64| {
                validate_session_contents(
                    std::slice::from_ref(&item),
                    &context,
                    Some(u32::try_from(remaining).unwrap()),
                    &quantities,
                    &catalog,
                    &BTreeMap::new(),
                )
            };
            match case["trades"].as_u64() {
                Some(trades) => {
                    assert!(check(trades).is_ok(), "{name}");
                    if trades > 0 {
                        assert!(check(trades - 1).is_err(), "{name}");
                    }
                }
                None => {
                    let shrink = check(8).unwrap_err();
                    assert!(
                        shrink.contains("would lower that listing. Discard this batch"),
                        "{name}: {shrink}"
                    );
                }
            }
        }
    }
    /// The whole-listing sends, which the review's plan also reads: a
    /// reprice at the listed quantity is no new trade, so it goes with none
    /// left today; an added copy does not.
    #[test]
    fn session_validation_lets_a_reprice_go_with_no_trades_left() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/trade-session/whole-listings.json"
        ))
        .unwrap();
        let context = SessionConstraint {
            snapshot_id: 1,
            utc_day: 20_000,
            budget: 8,
        };
        for case in fixture["sends"].as_array().unwrap() {
            let name = case["name"].as_str().unwrap();
            let row = &case["row"];
            let slug = row["slug"].as_str().unwrap().to_owned();
            let catalog = BTreeMap::from([(
                slug.clone(),
                WfmCatalogItem {
                    item_id: "item".into(),
                    display_name: "Item".into(),
                    bulk_tradable: row["bulk"].as_bool().unwrap(),
                    session_supported: true,
                    max_rank: None,
                    subtypes: vec![],
                },
            )]);
            let item: PlanItem = serde_json::from_value(serde_json::json!({
                "slug": slug, "platinum": row["platinum"], "quantity": row["quantity"],
                "per_trade": row["per_trade"], "order_type": "sell", "visible": false,
                "session": context, "reviewed_order": {"state": "existing", "id": "o1",
                    "platinum": 60, "quantity": row["listed"], "per_trade": row["per_trade"], "visible": true}
            }))
            .unwrap();
            let caps = BTreeMap::from([(slug, 12)]);
            let checked = validate_session_contents(
                std::slice::from_ref(&item),
                &SessionConstraint {
                    budget: u32::try_from(case["budget"].as_u64().unwrap()).unwrap(),
                    ..context.clone()
                },
                Some(u32::try_from(case["remaining"].as_u64().unwrap()).unwrap()),
                &caps,
                &catalog,
                &BTreeMap::new(),
            );
            assert_eq!(
                checked.is_ok(),
                case["sendable"].as_bool().unwrap(),
                "{name}: {checked:?}"
            );
        }
    }

    /// A Trade Session send is capped with the copies its planner counted:
    /// the estimate while the orders are unread, so a plan made then is not
    /// refused at Send, and the free copies and the listed ones once read.
    #[test]
    fn a_session_send_is_capped_as_its_plan_was_counted() {
        let db = Db::open_in_memory().unwrap();
        let market: crate::services::market::sellables::MarketData =
            serde_json::from_value(serde_json::json!({
                "items": {"test_part": {"vol": 100, "low_sell": 10, "avg": 10, "median_now": 10}},
                "path_to_info": {"/Lotus/TestPart": {"name": "Test Part", "slug": "test_part"}}
            }))
            .unwrap();
        db.insert_snapshot(
            "memory",
            Some("1970-01-01T00:01:40Z"),
            None,
            &[crate::persistence::SnapshotItem {
                slug: "/Lotus/TestPart".into(),
                count: 6,
                leveled: 0,
            }],
        )
        .unwrap();
        db.set_setting("reserve-copies", "1").unwrap();
        let unread = market.session_caps(&db, None, &Default::default()).unwrap();
        assert_eq!(unread["test_part"].cap, 5);
        let book = market_domain::orders::OwnSellBook {
            orders: vec![market_domain::orders::OwnSellOrder {
                id: "o1".into(),
                slug: "test_part".into(),
                rank: None,
                subtype: None,
                quantity: 2,
                platinum: 10,
                per_trade: 2,
                visible: true,
                created_at: None,
            }],
            left_out: vec![],
        };
        let read = market
            .session_caps(&db, Some(&book), &Default::default())
            .unwrap();
        let copies = &read["test_part"];
        assert_eq!(
            (copies.free, copies.listed, copies.listed_per_trade),
            (Some(3), Some(2), Some(2))
        );
        assert_eq!(copies.cap, 5);
    }

    /// The holdings fixture through the desktop's own gathering: each case's
    /// scan, keep rules, trades and orders go into a database, and the state
    /// and the send check read them back. A stub of the gathering would leave
    /// it ungated.
    #[test]
    fn holdings_fixture_through_the_database() {
        use crate::contracts::trading::{LogPosition, Observation, TradeEvent, TradeItem};
        use crate::persistence::{SnapshotItem, SnapshotRank};
        use market_domain::holdings::{HoldingsInput, Identity, Scan};
        #[derive(serde::Deserialize)]
        struct Case {
            name: String,
            input: HoldingsInput,
            expect: serde_json::Value,
        }
        const FISH: &str = "/Lotus/Types/Items/Fish/Test/";
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/fixtures/holdings");
        let mut files: Vec<_> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect();
        files.sort();
        for file in files {
            let case: Case =
                serde_json::from_str(&std::fs::read_to_string(&file).unwrap()).unwrap();
            let input = &case.input;
            let name = &case.name;
            let fish = |slug: &str| {
                input.items.get(slug).is_some_and(|item| {
                    item.subtypes
                        .iter()
                        .any(|s| market_domain::inventory::fish_size_index(s).is_some())
                })
            };
            let base = |slug: &str| {
                if fish(slug) {
                    format!("{FISH}{slug}Item")
                } else {
                    format!("/Lotus/Test/{slug}")
                }
            };
            // A part's blueprint and the built part have a path each.
            let part = |row: &market_domain::holdings::HeldRow| match row.subtype.as_deref()? {
                "blueprint" => Some(format!("/Lotus/Types/Recipes/Test/{}Blueprint", row.slug)),
                "crafted" => Some(format!("/Lotus/Types/Recipes/Test/{}", row.slug)),
                _ => None,
            };
            // The rows a game scan can hold: a market item, a size priced apart.
            let native = |row: &market_domain::holdings::HeldRow| {
                input.items.contains_key(&row.slug)
                    && row
                        .subtype
                        .as_ref()
                        .is_none_or(|s| input.items[&row.slug].subtypes.contains(s))
            };
            let mut items = serde_json::Map::new();
            for (slug, facts) in &input.items {
                // A tag the scan reads, for an item the case says it counts.
                let tags = if facts.scanned { vec!["prime"] } else { vec![] };
                let mut entry = serde_json::json!({"subtypes": facts.subtypes, "tags": tags});
                if let Some(rank) = facts.priced_rank {
                    entry["ranked"] = serde_json::json!({"rank": rank});
                }
                items.insert(slug.clone(), entry);
            }
            let paths: serde_json::Map<_, _> = input
                .items
                .keys()
                .map(|slug| (base(slug), slug))
                .chain(
                    input
                        .rows
                        .iter()
                        .filter_map(|row| Some((part(row)?, &row.slug))),
                )
                .map(|(path, slug)| (path, serde_json::json!({"name": slug, "slug": slug})))
                .collect();
            let sets: serde_json::Map<_, _> = input
                .recipes
                .iter()
                .map(|(set, recipe)| {
                    let mut parts: Vec<_> = recipe
                        .parts
                        .iter()
                        .map(|(slug, n)| serde_json::json!({"slug": slug, "quantity": n}))
                        .collect();
                    if recipe.error.is_some() {
                        parts.push(serde_json::json!({"slug": "dropped_part", "quantity": 1}));
                    }
                    (
                        set.clone(),
                        serde_json::json!({"name": set, "parts": parts}),
                    )
                })
                .collect();
            let market: crate::services::market::sellables::MarketData = serde_json::from_value(
                serde_json::json!({"items": items, "path_to_info": paths, "set_to_parts": sets}),
            )
            .unwrap();
            let db = Db::open(std::path::Path::new(":memory:")).unwrap();
            db.set_setting("reserve-copies", &input.keep.reserve_copies.to_string())
                .unwrap();
            if input.keep.ranked {
                db.set_setting("reserve-ranked-copies", "true").unwrap();
            }
            db.set_setting(
                "protected-selling-plan-v1",
                &serde_json::json!({"reserves": input.keep.reserves, "goal": input.keep.goal})
                    .to_string(),
            )
            .unwrap();
            let size = |subtype: &str| {
                ["", "Medium", "Large"][market_domain::inventory::fish_size_index(subtype).unwrap()]
            };
            let scanned: Vec<_> = input
                .rows
                .iter()
                .filter(|row| row.rank.is_none() && native(row))
                .map(|row| SnapshotItem {
                    slug: part(row).unwrap_or_else(|| {
                        base(&row.slug) + row.subtype.as_deref().map_or("", size)
                    }),
                    count: i64::from(row.count),
                    leveled: i64::from(row.leveled),
                })
                .collect();
            let ranks: Vec<_> = input
                .rows
                .iter()
                .filter_map(|row| {
                    Some(SnapshotRank {
                        slug: base(&row.slug),
                        rank: i64::from(row.rank?),
                        count: i64::from(row.count),
                        in_use: i64::from(row.in_use),
                    })
                })
                .collect();
            if input.scan == Scan::Latest {
                let id = db
                    .record_snapshot("memory", None, &scanned, &ranks)
                    .unwrap();
                if !input.window.given.is_empty() {
                    let at = |offset: u64| LogPosition {
                        session: "s".into(),
                        start: offset,
                        end: offset,
                        observed_after: 100,
                    };
                    db.save_allowance(Observation::scanned(
                        "account".into(),
                        id,
                        &serde_json::json!({"TradesRemaining": 8}),
                        Some(at(100)),
                        Some(at(100)),
                        100,
                        100,
                    ))
                    .unwrap();
                    let event = TradeEvent {
                        partner: "p".into(),
                        kind: "sale".into(),
                        plat: 10,
                        items: input
                            .window
                            .given
                            .keys()
                            .map(|slug| TradeItem {
                                name: slug.clone(),
                                qty: 1,
                                direction: "given".into(),
                            })
                            .collect(),
                        log_stamp: Some("200".into()),
                    };
                    db.insert_trade(
                        &event,
                        200,
                        &LogPosition {
                            session: "s".into(),
                            start: 200,
                            end: 201,
                            observed_after: 100,
                        },
                        &[],
                    )
                    .unwrap();
                }
            }
            let orders = |orders: &[market_domain::holdings::Listing]| {
                serde_json::json!({"data": {"sell": orders.iter().enumerate().map(|(i, o)| serde_json::json!({
                "id": if o.id.is_empty() { format!("o{i}") } else { o.id.clone() }, "itemId": o.slug, "platinum": 10, "item": {"slug": o.slug},
                "quantity": o.quantity, "rank": o.rank, "subtype": o.subtype,
            })).collect::<Vec<_>>(), "buy": []}})
            };
            // An order the decoder refuses stands for orders that cannot be read.
            let unreadable = serde_json::json!({"data": {"sell": [{"id": "odd", "itemId": "x", "platinum": 10}], "buy": []}});
            let body = input.orders.as_deref().map_or(unreadable.clone(), orders);
            // The fixture's order times are not sent through the WFM shape, so
            // an order its walk start says came before the scan is one the
            // book read then already held.
            let before_walk = input.started_at.map(|_| {
                input
                    .orders
                    .iter()
                    .flatten()
                    .filter(|o| o.created_at.is_some())
                    .map(|o| (o.id.clone(), o.quantity))
                    .collect()
            });
            let judge = crate::services::trading::verdicts::Judge {
                evidence: input.evidence,
                book_at_scan: input.book_at_scan.clone().or(before_walk),
                started_at: input.started_at,
                scan_settles: false,
            };
            let state = if input.scan == Scan::Unverified {
                crate::services::trading::protection::guidance_state(
                    &db,
                    &market,
                    Err("not read".into()),
                    crate::services::trading::protection::GuidanceInventory {
                        previous: vec![],
                        snapshot_id: None,
                        rows: input.rows.clone(),
                    },
                    &judge,
                )
                .unwrap()
            } else {
                crate::services::trading::protection::state(
                    &db,
                    &market,
                    input
                        .orders
                        .as_deref()
                        .map(orders)
                        .ok_or_else(|| "not read".to_string()),
                    &judge,
                    vec![],
                )
                .unwrap()
            };
            let actual = serde_json::json!({"items": state.items, "ranked": state.ranked, "rows": state.rows, "conflicts": state.conflicts, "may_conflict": state.may_conflict, "listings_unchecked": state.listings_unchecked, "listings_checked": state.listings_checked, "unchecked_why": state.unchecked_why, "goal_unresolved": state.goal_unresolved});
            for key in ["items", "ranked"] {
                for (slug, expected) in case.expect[key].as_object().into_iter().flatten() {
                    if input
                        .rows
                        .iter()
                        .any(|row| &row.slug == slug && !native(row))
                        && input.scan != Scan::Unverified
                    {
                        continue;
                    }
                    assert_eq!(&actual[key][slug], expected, "{name}: {key}.{slug}");
                }
            }
            for row in input
                .rows
                .iter()
                .filter(|row| native(row) || input.scan == Scan::Unverified)
            {
                let expected = &case.expect["rows"][&row.key];
                for field in ["identity", "free", "own_listed", "estimated"] {
                    if let Some(value) = expected.get(field) {
                        assert_eq!(
                            &actual["rows"][&row.key][field], value,
                            "{name}: {} {field}",
                            row.key
                        );
                    }
                }
            }
            if case.expect["rows"].as_object().is_some_and(|rows| {
                rows.values()
                    .all(|r| r["identity"] == serde_json::json!(Identity::Listable))
            }) {
                assert_eq!(
                    actual["conflicts"], case.expect["conflicts"],
                    "{name}: conflicts"
                );
                for key in [
                    "may_conflict",
                    "listings_unchecked",
                    "listings_checked",
                    "unchecked_why",
                ] {
                    if let Some(expected) = case.expect.get(key) {
                        assert_eq!(&actual[key], expected, "{name}: {key}");
                    }
                }
            }
            for check in case.expect["sends"].as_array().unwrap() {
                let items: Vec<PlanItem> = check["send"].as_array().unwrap().iter().map(|send| serde_json::from_value(serde_json::json!({
                    "slug": send["slug"], "subtype": send.get("subtype"), "rank": send.get("rank"), "quantity": send["quantity"],
                    "platinum": 10, "order_type": "sell", "visible": false,
                })).unwrap()).collect();
                let result = validate_send_contents(&db, &market, &body, &items);
                assert_eq!(
                    result.is_ok(),
                    check["ok"].as_bool().unwrap(),
                    "{name}: {} gave {result:?}",
                    check["send"]
                );
            }
        }
    }
}
