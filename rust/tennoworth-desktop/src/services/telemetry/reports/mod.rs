//! Opt-in price reports: sale prices from the trade ledger, riven sales by
//! weapon and roll verdict, and ratings of the roll guide, sent anonymously to
//! tennoworth.app. docs/price-reports.md owns the contract and its privacy
//! terms; tests/fixtures/reports.json pins the wire format and the
//! id derivation on both sides.
//!
//! The ledger is the queue. Opting in records the newest trade id, and only
//! trades recorded after it are ever read; the mark advances as batches are
//! accepted, so nothing is copied into a second store.
#![allow(
    clippy::unreachable,
    reason = "tauri::command injects unreachable code into async wrappers"
)]

use super::{hex, key_from_hex, usage, while_unchanged, Signal, Switch};
use crate::persistence::{Db, TradeRow};
use crate::services::market::sellables::MarketData;
use hmac::{Hmac, KeyInit, Mac};
use jiff::civil::Date;
use jiff::Timestamp;
use market_domain::rivens::sold::{sold_riven, HeldRiven, SaleVerdict};
use market_domain::stamp::{days, utc_date};
use rand::{rngs::SysRng, TryRng};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tauri::{Manager, State};

pub mod community;

const CONSENT: &str = "reports.sales-consent-v1";
/// Riven sales joined price sharing after its first terms, which promised
/// riven trades were never sent. An install that consented under those terms
/// sends no riven sale until it includes them; turning sharing on now covers
/// them from the start.
const RIVEN_CONSENT: &str = "reports.riven-sales-consent-v1";
const KEY: &str = "reports.key-v1";
/// The id of the last trade already handled (sent, refused or not reportable).
const MARK: &str = "reports.sales-mark-v1";
/// When sharing was turned on or reports were last deleted, in unix seconds:
/// no sale from before it is ever sent. The mark alone cannot promise that,
/// because a trade read from the game log at startup is recorded after newer
/// ones, with the time the log gives it.
const SINCE: &str = "reports.sales-since-v1";
/// When an install on the first terms included riven sales.
const RIVEN_SINCE: &str = "reports.riven-sales-since-v1";
/// The last minute this run was seen sharing sales.
const RUNNING: &str = "reports.running-v1";
const UNKNOWN: &str = "reports.unknown-spans-v1";
const SENT: &str = "reports.sent-v1";
/// The rivens of the last two scans, by weapon and verdict, so a riven sold
/// between scans can still be matched. Kept only while sharing is on.
const HELD: &str = "reports.held-rivens-v1";
/// This week's ratings of the roll guide, so the Rivens view can show them.
const VOTES: &str = "reports.roll-votes-v1";
const BASE: &str = "https://tennoworth.app/api/reports";

const CONTRACT_VERSION: u32 = 1;
const MAX_SALES_PER_BATCH: usize = 50;
const MAX_QTY: i64 = 999;
const MAX_PLAT: i64 = 100_000;
/// The service refuses sales older than this; reading further back is waste.
const MAX_SALE_AGE_DAYS: u64 = 7;
/// Trades read per pass. A long offline stretch drains over several passes.
const TRADES_PER_PASS: i64 = 500;
const PASS_INTERVAL: Duration = Duration::from_secs(60);
const MAX_BACKOFF: Duration = Duration::from_secs(30 * 60);

pub struct PriceReports {
    switch: Switch,
    delivery: tokio::sync::Mutex<()>,
    /// Held while the queue boundary is read and written back.
    queue: std::sync::Mutex<()>,
    /// Spans between two runs in which sharing may have been stopped.
    unknown: std::sync::Mutex<Vec<Span>>,
    /// This run's sign of sharing is stored. Without one a later run could not
    /// tell that sharing was stopped, so nothing is sent.
    noted: AtomicBool,
    available: bool,
}

impl PriceReports {
    pub(super) fn new(available: bool, on: bool) -> Self {
        Self {
            switch: Switch::new(on),
            delivery: tokio::sync::Mutex::new(()),
            queue: std::sync::Mutex::new(()),
            unknown: std::sync::Mutex::default(),
            noted: AtomicBool::new(true),
            available,
        }
    }

    pub(super) fn available(&self) -> bool {
        self.available
    }

    pub(super) fn is_on(&self) -> bool {
        self.switch.now().on
    }

    /// Takes effect at once: a request in flight is cancelled.
    pub(super) fn switch(&self, on: bool) {
        self.switch.set(on);
    }

    pub(super) fn hold_queue(&self) -> std::sync::MutexGuard<'_, ()> {
        crate::poison::guard(&self.queue)
    }

    /// Everything up to `through` is handled. False when it could not be
    /// stored, or when sharing has started over since and has a later boundary.
    fn advance(&self, db: &Db, made_under: Signal, through: i64) -> bool {
        let _queue = self.hold_queue();
        self.switch.now() == made_under && db.set_setting(MARK, &through.to_string()).is_ok()
    }
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct SentCount {
    week: String,
    count: u32,
}

pub(crate) fn iso_week(day: Date) -> String {
    let w = day.iso_week_date();
    format!("{}-W{:02}", w.year(), w.week())
}

/// The install's identity for one purpose. Each label yields an unrelated value,
/// and none of them reveals the key.
fn derive(key: &[u8; 32], label: &str) -> String {
    #[allow(
        clippy::expect_used,
        reason = "HMAC-SHA256 accepts a key of any length"
    )]
    let mut mac = Hmac::<Sha256>::new_from_slice(key).expect("any key length");
    mac.update(label.as_bytes());
    hex(&mac.finalize().into_bytes())
}

struct WeekIds {
    contributor: String,
    erase_secret: String,
    erase: String,
}

fn week_ids(key: &[u8; 32], week: &str) -> WeekIds {
    let erase_secret = derive(key, &format!("del|{week}"));
    WeekIds {
        contributor: derive(key, &format!("id|{week}")),
        erase: hex(&Sha256::digest(erase_secret.as_bytes())),
        erase_secret,
    }
}

fn sale_ref(key: &[u8; 32], trade_id: i64) -> String {
    derive(key, &format!("sale|{trade_id}"))
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Sale {
    trade_id: i64,
    day: Date,
    side: &'static str,
    /// The item's slug, or for a riven the weapon's.
    slug: String,
    tiered: bool,
    qty: i64,
    plat: i64,
    /// Set for a riven: its verdict, which is all a riven report says of it.
    riven: Option<SaleVerdict>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Resolved {
    /// A catalog item's slug and whether it has ranks or subtypes.
    Item(String, bool),
    /// A riven the last scans held: its weapon and verdict.
    Riven(String, SaleVerdict),
}

/// A trade becomes a report only when it is plat for one kind of item: any
/// other shape has no unit price. The partner, the log stamp and the time of
/// day are not carried over.
fn sale_of(trade: &TradeRow, resolve: &dyn Fn(&str) -> Option<Resolved>) -> Option<Sale> {
    let (side, direction) = match trade.kind.as_str() {
        "sale" => ("sale", "given"),
        "purchase" => ("purchase", "received"),
        _ => return None,
    };
    let first = trade.items.first()?;
    let name = first.name.trim().to_lowercase();
    if trade
        .items
        .iter()
        .any(|i| i.direction != direction || i.name.trim().to_lowercase() != name)
    {
        return None;
    }
    let qty: i64 = trade.items.iter().map(|i| i.qty).sum();
    if !(1..=MAX_QTY).contains(&qty) || !(1..=MAX_PLAT).contains(&trade.plat) {
        return None;
    }
    let (slug, tiered, riven) = match resolve(&name)? {
        Resolved::Item(slug, tiered) => (slug, tiered, None),
        // A bought riven was never scanned, and each riven is one of a kind.
        Resolved::Riven(weapon, verdict) if side == "sale" && qty == 1 => {
            (weapon, false, Some(verdict))
        }
        Resolved::Riven(..) => return None,
    };
    Some(Sale {
        trade_id: trade.id,
        day: utc_date(Timestamp::from_second(trade.at).ok()?),
        side,
        slug,
        tiered,
        qty,
        plat: trade.plat,
        riven,
    })
}

#[derive(Debug)]
struct Batch {
    week: String,
    /// Riven sales go to their own endpoint, so a batch holds one kind.
    rivens: bool,
    sales: Vec<Sale>,
    /// The mark to store once this batch is settled: every trade up to here
    /// has been handled, including unreportable ones before the next batch.
    through: i64,
}

/// The earliest sale each consent covers.
#[derive(Clone, Copy)]
struct Since {
    sales: i64,
    rivens: i64,
}

/// Group the trades after the mark into batches the service accepts: one ISO
/// week each, at most fifty sales.
fn plan(
    trades: &[TradeRow],
    today: Date,
    since: Since,
    resolve: &dyn Fn(&str) -> Option<Resolved>,
) -> Vec<Batch> {
    let oldest = today.checked_sub(days(MAX_SALE_AGE_DAYS as i64)).ok();
    let mut batches: Vec<Batch> = Vec::new();
    for trade in trades {
        if trade.at < since.sales {
            continue;
        }
        let Some(sale) = sale_of(trade, resolve) else {
            continue;
        };
        if oldest.is_none_or(|oldest| sale.day < oldest) {
            continue;
        }
        let week = iso_week(sale.day);
        let rivens = sale.riven.is_some();
        if rivens && trade.at < since.rivens {
            continue;
        }
        match batches.last_mut() {
            Some(last)
                if last.week == week
                    && last.rivens == rivens
                    && last.sales.len() < MAX_SALES_PER_BATCH =>
            {
                last.sales.push(sale);
            }
            _ => batches.push(Batch {
                week,
                rivens,
                sales: vec![sale],
                through: 0,
            }),
        }
    }
    let last_read = trades.last().map(|t| t.id);
    let starts: Vec<i64> = batches
        .iter()
        .skip(1)
        .filter_map(|b| b.sales.first().map(|s| s.trade_id - 1))
        .collect();
    for (batch, through) in batches.iter_mut().zip(
        starts
            .into_iter()
            .map(Some)
            .chain(std::iter::once(last_read)),
    ) {
        batch.through = through.unwrap_or_default();
    }
    batches
}

fn body(key: &[u8; 32], batch: &Batch) -> serde_json::Value {
    let ids = week_ids(key, &batch.week);
    if batch.rivens {
        return serde_json::json!({
            "v": CONTRACT_VERSION,
            "contributor": ids.contributor,
            "erase": ids.erase,
            "sales": batch.sales.iter().map(|s| serde_json::json!({
                "ref": sale_ref(key, s.trade_id),
                "day": s.day.to_string(),
                "weapon": s.slug,
                "verdict": s.riven,
                "plat": s.plat,
            })).collect::<Vec<_>>(),
        });
    }
    serde_json::json!({
        "v": CONTRACT_VERSION,
        "contributor": ids.contributor,
        "erase": ids.erase,
        "sales": batch.sales.iter().map(|s| serde_json::json!({
            "ref": sale_ref(key, s.trade_id),
            "day": s.day.to_string(),
            "side": s.side,
            "slug": s.slug,
            "tiered": s.tiered,
            "qty": s.qty,
            "plat": s.plat,
        })).collect::<Vec<_>>(),
    })
}

pub(super) fn opted_in(db: &Db) -> bool {
    db.get_setting(CONSENT).ok().flatten().as_deref() == Some("true")
}

pub(super) fn rivens_opted_in(db: &Db) -> bool {
    opted_in(db) && db.get_setting(RIVEN_CONSENT).ok().flatten().as_deref() == Some("true")
}

/// The install key, made on first opt-in. A key that cannot be read back whole
/// fails closed rather than minting a new identity mid-week.
fn load_key(db: &Db) -> Result<Option<[u8; 32]>, ()> {
    match db.get_setting(KEY).map_err(|_| ())? {
        Some(raw) => key_from_hex(&raw).map(Some).ok_or(()),
        None => Ok(None),
    }
}

/// When sharing began covering sales ([`SINCE`]). Missing means unknown, and
/// nothing is sent until it is set.
fn since(db: &Db) -> Result<i64, ()> {
    match db.get_setting(SINCE).map_err(|_| ())? {
        Some(raw) => raw.parse().map_err(|_| ()),
        None => Err(()),
    }
}

/// Start the consent boundary at `now`: what was recorded before it, and any
/// sale made before it, stays out.
fn boundary_rows(db: &Db, now: i64) -> Result<Vec<super::Row>, ()> {
    let newest = db.last_trade_id().map_err(|_| ())?;
    Ok(vec![(SINCE, now.to_string()), (MARK, newest.to_string())])
}

/// When a player on the first terms agreed to riven sales; none before it is
/// sent. Missing for everyone who agreed to both at once.
fn rivens_since(db: &Db) -> Result<i64, ()> {
    match db.get_setting(RIVEN_SINCE).map_err(|_| ())? {
        Some(raw) => raw.parse().map_err(|_| ()),
        None => Ok(0),
    }
}

/// Whether everything a sale is sent with can be read. If not, none is sent.
pub(super) fn sendable(db: &Db, reports: &PriceReports) -> bool {
    reports.noted.load(Ordering::Acquire) && readable(db)
}

fn readable(db: &Db) -> bool {
    matches!(load_key(db), Ok(Some(_)))
        && mark(db).is_ok()
        && since(db).is_ok()
        && rivens_since(db).is_ok()
}

/// A run that did not end properly may have had sharing stopped with nowhere
/// left to record it, so a sale made between its last sign of sharing and the
/// next start is never sent. In unix seconds.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
struct Span {
    after: i64,
    before: i64,
}

/// The run's last sign of sharing, or 0 once it ended properly.
fn running(db: &Db) -> Result<i64, ()> {
    match db.get_setting(RUNNING).map_err(|_| ())? {
        Some(raw) => raw.parse().map_err(|_| ()),
        None => Ok(0),
    }
}

/// A new run with prices on.
pub(super) fn begin_run(db: &Db, reports: &PriceReports, now: i64) {
    let mut spans: Vec<Span> = match db.get_setting(UNKNOWN) {
        Ok(Some(raw)) => serde_json::from_str(&raw).unwrap_or(vec![Span {
            after: 0,
            before: now,
        }]),
        Ok(None) => Vec::new(),
        Err(_) => vec![Span {
            after: 0,
            before: now,
        }],
    };
    match running(db) {
        Ok(0) => {}
        Ok(after) => spans.push(Span { after, before: now }),
        Err(()) => spans.push(Span {
            after: 0,
            before: now,
        }),
    }
    let oldest = now - (MAX_SALE_AGE_DAYS as i64 + 1) * 24 * 60 * 60;
    spans.retain(|span| span.before >= oldest);
    let noted = serde_json::to_string(&spans).is_ok_and(|json| {
        db.set_settings(&[(UNKNOWN, json), (RUNNING, now.to_string())])
            .is_ok()
    });
    reports.noted.store(noted, Ordering::Release);
    *crate::poison::guard(&reports.unknown) = spans;
}

/// Refused, the last sign stays older and the next run leaves out more.
pub(super) fn still_running(db: &Db, reports: &PriceReports, now: i64) {
    if db.set_setting(RUNNING, &now.to_string()).is_ok() {
        reports.noted.store(true, Ordering::Release);
    }
}

pub(super) fn end_run(db: &Db, reports: &PriceReports) {
    reports.noted.store(false, Ordering::Release);
    let _ = db.set_setting(RUNNING, "0");
}

/// What to store when this kind of sharing changes. Consent covers trades from
/// now on, never the ledger already recorded nor a sale made before it and read
/// from the log later. Consent already given stays as it is: sales waiting to be
/// sent keep their place, and an install on the first terms still shares no
/// riven sales until it includes them. If what it is sent with cannot be read,
/// choosing the level again starts over from now, with the same coverage.
pub(super) fn consent_rows(
    db: &Db,
    reports: &PriceReports,
    on: bool,
    now: Timestamp,
) -> Result<Vec<super::Row>, ()> {
    if !on {
        return Ok(vec![
            (HELD, String::new()),
            (RIVEN_CONSENT, "false".into()),
            (CONSENT, "false".into()),
        ]);
    }
    let already = reports.is_on() && opted_in(db);
    if already && readable(db) {
        return Ok(Vec::new());
    }
    let mut rows = vec![(RUNNING, now.as_second().to_string())];
    // A key that cannot be read back can neither send nor delete anything more.
    if !matches!(load_key(db), Ok(Some(_))) {
        let mut key = [0u8; 32];
        SysRng.try_fill_bytes(&mut key).map_err(|_| ())?;
        rows.push((KEY, hex(&key)));
    }
    rows.extend(boundary_rows(db, now.as_second())?);
    rows.push((RIVEN_SINCE, now.as_second().to_string()));
    if !already {
        rows.push((RIVEN_CONSENT, "true".into()));
    }
    rows.push((CONSENT, "true".into()));
    Ok(rows)
}

fn mark(db: &Db) -> Result<i64, ()> {
    match db.get_setting(MARK).map_err(|_| ())? {
        Some(raw) => raw.parse().map_err(|_| ()),
        None => Err(()),
    }
}

fn sent_this_week(db: &Db, week: &str) -> u32 {
    db.get_setting(SENT)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<SentCount>(&raw).ok())
        .filter(|s| s.week == week)
        .map_or(0, |s| s.count)
}

fn add_sent(db: &Db, week: &str, count: usize) {
    let total = sent_this_week(db, week).saturating_add(u32::try_from(count).unwrap_or(u32::MAX));
    if let Ok(json) = serde_json::to_string(&SentCount {
        week: week.into(),
        count: total,
    }) {
        let _ = db.set_setting(SENT, &json);
    }
}

pub(super) fn sent_now(db: &Db) -> u32 {
    sent_this_week(db, &iso_week(utc_date(Timestamp::now())))
}

/// Only sales from `now` on: an earlier one can still be waiting in the queue.
pub(super) fn include_rivens(
    db: &Db,
    reports: &PriceReports,
    now: Timestamp,
) -> Result<(), String> {
    if !reports.available || !reports.is_on() || !opted_in(db) {
        return Err("Share sale prices first.".into());
    }
    db.set_settings(&[
        (RIVEN_SINCE, now.as_second().to_string()),
        (RIVEN_CONSENT, "true".into()),
    ])
    .map_err(|_| "Could not save this preference. Nothing has been shared.".to_string())
}

/// Ask the service to delete this install's reports for the two weeks it still
/// holds raw. Older weeks were already folded into anonymous aggregates.
#[tauri::command]
pub async fn erase_price_reports(
    db: State<'_, Db>,
    reports: State<'_, PriceReports>,
) -> Result<(), String> {
    let client = usage::client()
        .map_err(|_| "Could not reach the price-report service. Try again later.".to_string())?;
    erase_recent(&db, &reports, &client, BASE).await
}

async fn erase_recent(
    db: &Db,
    reports: &PriceReports,
    client: &reqwest::Client,
    base: &str,
) -> Result<(), String> {
    if !reports.available {
        return Err("Price sharing is disabled in this build or launch.".into());
    }
    // Finish the sender's pass before erasing; otherwise its acknowledgement can
    // overwrite our queue boundary, or its upload can restore deleted reports.
    let _delivery = reports.delivery.lock().await;
    let unavailable = || "Could not delete recent reports. Try again later.".to_string();
    let Some(key) = load_key(db).map_err(|_| unavailable())? else {
        return Ok(());
    };
    // Persist this before contacting the service, including when deletion fails:
    // retries must never upload the trades the user has asked us to remove.
    let boundary = boundary_rows(db, Timestamp::now().as_second()).map_err(|_| unavailable())?;
    db.set_settings(&boundary).map_err(|_| unavailable())?;
    let today = utc_date(Timestamp::now());
    for week in open_weeks(today) {
        let request = serde_json::json!({
            "v": CONTRACT_VERSION,
            "week": week,
            "secret": week_ids(&key, &week).erase_secret,
        });
        let accepted = post(client, &format!("{base}/erase"), &request).await;
        if accepted != Ok(reqwest::StatusCode::NO_CONTENT) {
            return Err(unavailable());
        }
    }
    db.set_setting(SENT, "").map_err(|_| unavailable())?;
    db.set_setting(VOTES, "").map_err(|_| unavailable())?;
    Ok(())
}

/// The weeks the service still keeps raw: this one and the previous one.
fn open_weeks(today: Date) -> Vec<String> {
    let mut weeks = Vec::new();
    if let Ok(previous) = today.checked_sub(days(7)) {
        weeks.push(iso_week(previous));
    }
    weeks.push(iso_week(today));
    weeks
}

/// The one place this module sends: a JSON body with the usage client's
/// settings (no cookies, no redirects, no WFM headers).
async fn post(
    client: &reqwest::Client,
    url: &str,
    body: &serde_json::Value,
) -> Result<reqwest::StatusCode, ()> {
    client
        .post(url)
        .json(body)
        .send()
        .await
        .map(|r| r.status())
        .map_err(|_| ())
}

enum Delivery {
    /// Accepted, or refused for good (malformed): either way the batch is
    /// settled and must not be offered again.
    Settled { accepted: bool },
    /// Network failure, timeout, server trouble or withdrawn consent: retry later.
    Retry,
}

async fn deliver(
    client: &reqwest::Client,
    endpoint: &str,
    body: &serde_json::Value,
    switch: &Switch,
    made_under: Signal,
) -> Delivery {
    let Some(response) = while_unchanged(switch, made_under, post(client, endpoint, body)).await
    else {
        return Delivery::Retry;
    };
    match response {
        Ok(reqwest::StatusCode::NO_CONTENT) => Delivery::Settled { accepted: true },
        Ok(status)
            if status.is_client_error()
                && status != reqwest::StatusCode::REQUEST_TIMEOUT
                && status != reqwest::StatusCode::TOO_MANY_REQUESTS =>
        {
            Delivery::Settled { accepted: false }
        }
        _ => Delivery::Retry,
    }
}

/// One pass over the ledger. Returns false when a batch must be retried.
async fn pass(
    db: &Db,
    market: &(dyn Fn() -> std::sync::Arc<MarketData> + Sync),
    client: &reqwest::Client,
    base: &str,
    reports: &PriceReports,
) -> bool {
    let _delivery = reports.delivery.lock().await;
    // Before anything is read, so a sale read under one consent is never sent
    // under a later one.
    let made_under = reports.switch.now();
    if !made_under.on || !reports.noted.load(Ordering::Acquire) {
        return true;
    }
    let (Ok(Some(key)), Ok(from), Ok(since), Ok(rivens_since)) =
        (load_key(db), mark(db), since(db), rivens_since(db))
    else {
        return true;
    };
    let Ok(mut trades) = db.trades_after(from, TRADES_PER_PASS) else {
        return false;
    };
    let Some(last_read) = trades.last().map(|trade| trade.id) else {
        return true;
    };
    let unknown = crate::poison::guard(&reports.unknown).clone();
    trades.retain(|trade| {
        !unknown
            .iter()
            .any(|span| (span.after..span.before).contains(&trade.at))
    });
    let today = utc_date(Timestamp::now());
    let mut batches = {
        let market = market();
        let held = if rivens_opted_in(db) {
            held_rivens(db)
        } else {
            Vec::new()
        };
        plan(
            &trades,
            today,
            Since {
                sales: since,
                rivens: rivens_since,
            },
            &|name: &str| {
                market
                    .report_item(name)
                    .map(|(slug, tiered)| Resolved::Item(slug, tiered))
                    .or_else(|| {
                        sold_riven(name, &held)
                            .map(|(weapon, verdict)| Resolved::Riven(weapon, verdict))
                    })
            },
        )
    };
    if let Some(batch) = batches.last_mut() {
        batch.through = last_read;
    }
    for batch in &batches {
        let endpoint = if batch.rivens {
            format!("{base}/riven-sales")
        } else {
            format!("{base}/sales")
        };
        match deliver(
            client,
            &endpoint,
            &body(&key, batch),
            &reports.switch,
            made_under,
        )
        .await
        {
            Delivery::Settled { accepted } => {
                if accepted {
                    add_sent(db, &iso_week(today), batch.sales.len());
                }
                if !reports.advance(db, made_under, batch.through) {
                    return false;
                }
            }
            Delivery::Retry => return false,
        }
    }
    !batches.is_empty() || reports.advance(db, made_under, last_read)
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct HeldScans {
    current: Vec<HeldRiven>,
    previous: Vec<HeldRiven>,
}

fn held_scans(db: &Db) -> HeldScans {
    db.get_setting(HELD)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .unwrap_or_default()
}

/// Every riven the last two scans held. A riven sold after one scan and gone
/// by the next is still found; one weapon's rivens under different verdicts
/// leave its sale unattributed.
fn held_rivens(db: &Db) -> Vec<HeldRiven> {
    let scans = held_scans(db);
    scans.current.into_iter().chain(scans.previous).collect()
}

/// Remember the rivens a scan found, by weapon and verdict only, so a riven
/// sale can carry its verdict. Nothing is kept while sharing is off.
pub(crate) fn remember_scan(db: &Db, market: &MarketData, inventory: &[u8]) {
    if !rivens_opted_in(db) {
        return;
    }
    let Ok(inventory) = serde_json::from_slice::<serde_json::Value>(inventory) else {
        return;
    };
    let scans = HeldScans {
        current: market.held_rivens(&inventory),
        previous: held_scans(db).current,
    };
    if let Ok(json) = serde_json::to_string(&scans) {
        let _ = db.set_setting(HELD, &json);
    }
}

/// A rating of the roll guide's verdict for one weapon, as the Rivens view
/// sends it. `stat` is a WFM stat slug; `good` means a wanted positive or a
/// harmless negative on this weapon.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RollVote {
    pub weapon: String,
    pub verdict: SaleVerdict,
    pub agree: bool,
    #[serde(default)]
    pub suggest: Option<RollSuggestion>,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RollSuggestion {
    pub stat: String,
    pub positive: bool,
    pub good: bool,
}

#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct WeekVotes {
    week: String,
    votes: Vec<RollVote>,
}

fn week_votes(db: &Db, week: &str) -> Vec<RollVote> {
    db.get_setting(VOTES)
        .ok()
        .flatten()
        .and_then(|raw| serde_json::from_str::<WeekVotes>(&raw).ok())
        .filter(|v| v.week == week)
        .map(|v| v.votes)
        .unwrap_or_default()
}

/// This week's ratings from this install: the service keeps one per weapon a
/// week, so the view shows it instead of asking again.
#[tauri::command]
pub fn get_roll_votes(db: State<'_, Db>) -> Vec<RollVote> {
    week_votes(&db, &iso_week(utc_date(Timestamp::now())))
}

#[tauri::command]
pub async fn send_roll_vote(
    db: State<'_, Db>,
    reports: State<'_, PriceReports>,
    vote: RollVote,
) -> Result<Vec<RollVote>, String> {
    let client = usage::client()
        .map_err(|_| "Could not reach the rating service. Try again later.".to_string())?;
    rate(&db, &reports, &client, BASE, vote).await
}

async fn rate(
    db: &Db,
    reports: &PriceReports,
    client: &reqwest::Client,
    base: &str,
    vote: RollVote,
) -> Result<Vec<RollVote>, String> {
    let made_under = reports.switch.now();
    if !reports.available || !made_under.on || !opted_in(db) {
        return Err("Share sale prices in Settings to rate verdicts.".into());
    }
    let Ok(Some(key)) = load_key(db) else {
        return Err("Share sale prices in Settings to rate verdicts.".into());
    };
    let week = iso_week(utc_date(Timestamp::now()));
    let ids = week_ids(&key, &week);
    let body = serde_json::json!({
        "v": CONTRACT_VERSION,
        "contributor": ids.contributor,
        "erase": ids.erase,
        "weapon": vote.weapon,
        "verdict": vote.verdict,
        "agree": vote.agree,
        "suggest": vote.suggest,
    });
    let endpoint = format!("{base}/roll-vote");
    let request = post(client, &endpoint, &body);
    let Some(answer) = while_unchanged(&reports.switch, made_under, request).await else {
        return Err("Sharing changed before the rating was sent.".into());
    };
    match answer {
        Ok(reqwest::StatusCode::NO_CONTENT) => {}
        Ok(status)
            if status.is_client_error() && status != reqwest::StatusCode::TOO_MANY_REQUESTS =>
        {
            return Err("The rating service refused this rating.".into());
        }
        _ => return Err("Could not reach the rating service. Try again later.".into()),
    }
    let mut votes = week_votes(db, &week);
    votes.retain(|v| v.weapon != vote.weapon);
    votes.push(vote);
    let stored = serde_json::to_string(&WeekVotes {
        week,
        votes: votes.clone(),
    })
    .map_err(|_| "The rating was sent but could not be saved here.".to_string())?;
    db.set_setting(VOTES, &stored)
        .map_err(|_| "The rating was sent but could not be saved here.".to_string())?;
    Ok(votes)
}

pub(super) fn start(app: tauri::AppHandle, on: bool) {
    let available = usage::allowed();
    let enabled = available && on;
    // Consent given before the boundary had a time: start it now, before the
    // game log is read, so a sale it replays from before now stays out.
    let db = app.state::<Db>();
    if opted_in(&db) && matches!(db.get_setting(SINCE), Ok(None)) {
        let _ = db.set_setting(SINCE, &Timestamp::now().as_second().to_string());
    }
    let reports = PriceReports::new(available, enabled);
    if enabled {
        begin_run(&db, &reports, Timestamp::now().as_second());
    }
    let mut receiver = reports.switch.subscribe();
    app.manage(reports);
    if !available {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let Ok(client) = usage::client() else { return };
        let mut wait = PASS_INTERVAL;
        loop {
            // Setup registers the market cache after this task starts.
            let cache = app.try_state::<crate::services::market::cache::MarketCache>();
            if let (Some(cache), true) = (
                cache,
                receiver.borrow_and_update().on && opted_in(&app.state::<Db>()),
            ) {
                let market = || MarketData::load(&cache);
                let delivered = pass(
                    &app.state::<Db>(),
                    &market,
                    &client,
                    BASE,
                    &app.state::<PriceReports>(),
                )
                .await;
                wait = if delivered {
                    PASS_INTERVAL
                } else {
                    (wait * 2).min(MAX_BACKOFF)
                };
            }
            tokio::select! {
                _ = receiver.changed() => {},
                _ = tokio::time::sleep(wait) => {},
            }
        }
    });
}

#[cfg(test)]
mod tests;
