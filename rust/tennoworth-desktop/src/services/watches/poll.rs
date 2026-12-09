//! Price watches - "tell me when X drops to ≤ N" / "when someone bids ≥ N".
//!
//! WFM has no native alerts; the gap is filled today by a Discord bot, a
//! browser extension and one Windows-only app. Ours runs in the desktop's
//! background: every [`CHECK_INTERVAL`] it asks WFM's public `top` endpoint
//! for the exact tier of each watch (≤[`MAX_WATCHES`], sharing the WFM budget),
//! or every [`STREAM_CHECK_INTERVAL`] while the live order stream has stayed
//! up since the last pass ([`pass_delay`]),
//! evaluates, records what it saw, and fires ONE desktop
//! notification per watch per [`REARM_AFTER`] - a watch that stays satisfied
//! re-arms rather than nags. Evaluation is pure ([`evaluate`]) and tested;
//! the loop is the thin shell around it.
//!
//! The user's own orders are excluded from the book (wfm-trading does that by
//! username when logged in), so a 'sell' watch can't be satisfied by your own
//! listing.

use crate::services::unix_now;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tauri::{AppHandle, Emitter, Manager};
use wfm_trading::market::live_top::{fetch_live_tops, LiveTop, LiveTopQuery};

use crate::persistence::{Db, Watch};
use crate::services::wfm::session::WfmSession;

/// How often the background pass runs while the live order stream is down,
/// or a watch has not been checked yet.
pub const CHECK_INTERVAL: Duration = Duration::from_millis(wfm_client::governor::WATCH_INTERVAL_MS);
/// How often it runs while the stream has stayed up since the last pass. The
/// stream reports new orders within seconds, so this pass only has to catch
/// what it cannot see: an existing order repriced or coming back online.
pub const STREAM_CHECK_INTERVAL: Duration = Duration::from_secs(60 * 60);
/// First pass after launch - long enough not to compete with startup work.
pub const FIRST_CHECK_DELAY: Duration = Duration::from_secs(45);
/// A satisfied watch notifies again only after this long (seconds).
pub const REARM_AFTER_SECS: i64 = 6 * 60 * 60;
/// Cap on watches - a whole-market sweep is the scraper's job. At most this
/// many `top` requests per pass, so a day costs at most 4,320 with the stream
/// down and 720 with it up.
pub const MAX_WATCHES: usize = 30;

pub const EVENT_WATCH_FIRED: &str = "watch-fired";

/// One evaluated watch.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
pub struct WatchOutcome {
    pub id: i64,
    pub slug: String,
    pub name: String,
    pub side: String,
    pub threshold: i64,
    /// The price the watch is judged against (lowest other ask for 'sell',
    /// highest other bid for 'buy'); `None` when the book was empty or the
    /// lookup failed.
    pub price: Option<i64>,
    /// Condition met right now.
    pub satisfied: bool,
    /// Condition met AND not notified within [`REARM_AFTER_SECS`] → notify.
    pub fire: bool,
}

/// Round in the conservative direction for whole-platinum watch thresholds.
/// Polling and streaming must report the same price for fractional unit quotes.
pub(crate) fn price_for_watch(side: &str, price: f64) -> Option<i64> {
    if !price.is_finite() || price <= 0.0 {
        return None;
    }
    match side {
        "sell" => Some(price.ceil() as i64),
        "buy" => Some(price.floor() as i64),
        _ => None,
    }
}

pub(crate) fn is_rearmed(last_fired_at: Option<i64>, now: i64) -> bool {
    match last_fired_at {
        Some(last) => now - last >= REARM_AFTER_SECS,
        None => true,
    }
}

/// Judge one watch against its live top-of-book. `now` (unix seconds) decides
/// re-arming.
pub fn evaluate(w: &Watch, top: Option<&LiveTop>, now: i64) -> WatchOutcome {
    let price = top
        .filter(|t| t.error.is_none())
        .and_then(|t| match w.side.as_str() {
            "sell" => t.low_sell,
            "buy" => t.top_buy,
            _ => None,
        })
        .and_then(|p| price_for_watch(&w.side, p));
    let satisfied = match (w.side.as_str(), price) {
        ("sell", Some(p)) => p <= w.threshold,
        ("buy", Some(p)) => p >= w.threshold,
        _ => false,
    };
    let armed = is_rearmed(w.last_fired_at, now);
    WatchOutcome {
        id: w.id,
        slug: w.slug.clone(),
        name: w.name.clone(),
        side: w.side.clone(),
        threshold: w.threshold,
        price,
        satisfied,
        fire: satisfied && armed,
    }
}

/// Human line for the notification / event.
pub fn describe(o: &WatchOutcome) -> String {
    match (o.side.as_str(), o.price) {
        ("sell", Some(p)) => format!(
            "{} is listed at {}p (you wanted ≤ {}p)",
            o.name, p, o.threshold
        ),
        ("buy", Some(p)) => format!(
            "Someone bids {}p for {} (you wanted ≥ {}p)",
            p, o.name, o.threshold
        ),
        _ => format!("{}: no live data", o.name),
    }
}

/// One full pass: fetch, evaluate, record, notify. Returns every outcome (the
/// "check now" command shows them all; the loop only acts on `fire`).
/// Blocking - call from `spawn_blocking` or the checker thread.
pub fn run_pass(app: &AppHandle) -> Vec<WatchOutcome> {
    static PASS: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let Ok(_pass) = PASS.try_lock() else {
        return vec![];
    };
    let db = app.state::<Db>();
    let session = app.state::<Arc<WfmSession>>();
    let mut watches = match db.list_watches() {
        Ok(w) => w,
        Err(e) => {
            eprintln!("tennoworth: watch pass: list failed: {e}");
            return vec![];
        }
    };
    if watches.is_empty() {
        return vec![];
    }
    if watches.len() > MAX_WATCHES {
        eprintln!(
            "tennoworth: watch pass: {} watches, checking the first {MAX_WATCHES}",
            watches.len()
        );
        watches.truncate(MAX_WATCHES);
    }
    let (platform, me) = session
        .require_unlocked()
        .map(|u| (u.platform.clone(), Some(u.username.clone())))
        .unwrap_or_else(|_| ("pc".to_string(), None));
    // Dedupe identical tiers so two watches on one item cost one request.
    let mut queries: Vec<LiveTopQuery> = Vec::new();
    for w in &watches {
        let q = LiveTopQuery {
            slug: w.slug.clone(),
            rank: w.rank.map(|r| r.max(0) as u32),
            subtype: w.subtype.clone(),
        };
        if !queries.contains(&q) {
            queries.push(q);
        }
    }
    let tops = match fetch_live_tops(&platform, me.as_deref(), &queries, |_, _| {}) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("tennoworth: watch pass: fetch failed: {e}");
            return vec![];
        }
    };
    let now = unix_now();
    let mut out = Vec::with_capacity(watches.len());
    for w in &watches {
        let top = tops.iter().find(|t| {
            t.slug == w.slug
                && t.rank == w.rank.map(|r| r.max(0) as u32)
                && t.subtype.as_deref().unwrap_or("") == w.subtype.as_deref().unwrap_or("")
        });
        let mut o = evaluate(w, top, now);
        if o.fire {
            let holder = top.and_then(|t| match w.side.as_str() {
                "sell" => t.low_sell_by.as_deref(),
                _ => t.top_buy_by.as_deref(),
            });
            let offer = o
                .price
                .zip(holder)
                .and_then(|(price, player)| super::offer::offer_for(w, price, player, now));
            o.fire = notify_watch(app, &o, offer, now);
        }
        let fired_at = if o.fire { Some(now) } else { None };
        if let Err(e) = db.record_watch_check(w.id, o.price, now, fired_at) {
            eprintln!("tennoworth: watch pass: record failed for #{}: {e}", w.id);
        }
        if o.fire {
            let _ = app.emit(EVENT_WATCH_FIRED, &o);
        }
        out.push(o);
    }
    out
}

/// `offer` names who to whisper when the order said; a fired watch with one
/// becomes the app's ready-to-copy offer.
pub fn notify_watch(
    app: &AppHandle,
    outcome: &WatchOutcome,
    offer: Option<super::offer::WatchOffer>,
    now: i64,
) -> bool {
    let mut candidate = crate::services::notifications::Candidate::once(
        format!("watch:{}", outcome.id),
        "watches",
        "TennoWorth price watch".into(),
        describe(outcome),
        "watches",
        now,
    );
    candidate.cooldown = REARM_AFTER_SECS;
    candidate.whisper = offer.as_ref().map(|o| o.whisper.clone());
    match crate::services::notifications::publish(app, candidate) {
        Ok(fired) => {
            if let Some(offer) = offer.filter(|_| fired) {
                super::offer::remember(app, offer);
            }
            fired
        }
        Err(e) => {
            eprintln!("tennoworth: watch notification failed: {e}");
            false
        }
    }
}

/// The wait after a pass that finished at `finished`. The long interval holds
/// only while the stream has been live since before that pass ended and every
/// watch has been checked once; `policy` (the signed watch interval) can only
/// lengthen it.
pub(crate) fn pass_delay(
    stream_live_since: Option<Instant>,
    finished: Instant,
    unchecked: bool,
    policy: Duration,
) -> Duration {
    let base = match stream_live_since {
        Some(since) if since <= finished && !unchecked => STREAM_CHECK_INTERVAL,
        _ => CHECK_INTERVAL,
    };
    base.max(policy)
}

/// Start the background checker. Detached thread: sleeps, runs a pass, sleeps.
/// Nothing here can take the app down - every failure is logged and the loop
/// simply tries again next interval.
pub fn start_checker(app: AppHandle) {
    std::thread::Builder::new()
        .name("watch-checker".into())
        .spawn(move || {
            std::thread::sleep(FIRST_CHECK_DELAY + wfm_client::governor::jitter(30_000));
            loop {
                let fired = wfm_client::governor::with_context(
                    wfm_client::governor::Context {
                        background: true,
                        ..Default::default()
                    },
                    || run_pass(&app),
                )
                .into_iter()
                .filter(|o| o.fire)
                .count();
                if fired > 0 {
                    eprintln!("tennoworth: watch pass fired {fired}");
                }
                let finished = Instant::now();
                let jitter = wfm_client::governor::jitter(60_000);
                loop {
                    let unchecked = app
                        .state::<Db>()
                        .list_watches()
                        .is_ok_and(|w| w.iter().any(|w| w.last_checked_at.is_none()));
                    let policy = Duration::from_millis(
                        wfm_client::governor::process()
                            .status()
                            .restrictions
                            .watch_interval_ms,
                    );
                    let delay = pass_delay(
                        crate::services::watches::stream::live_since(),
                        finished,
                        unchecked,
                        policy,
                    ) + jitter;
                    let remaining = delay.saturating_sub(finished.elapsed());
                    if remaining.is_zero() {
                        break;
                    }
                    std::thread::sleep(remaining.min(Duration::from_secs(30)));
                }
            }
        })
        .map(|_| ())
        .unwrap_or_else(|e| eprintln!("tennoworth: watch checker thread failed to start: {e}"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_that_stayed_up_stretches_the_pass_to_an_hour() {
        let finished = Instant::now();
        let earlier = finished.checked_sub(Duration::from_secs(5)).unwrap();
        let none = Duration::ZERO;
        assert_eq!(
            pass_delay(Some(earlier), finished, false, none),
            STREAM_CHECK_INTERVAL
        );
        assert_eq!(
            pass_delay(Some(finished), finished, false, none),
            STREAM_CHECK_INTERVAL
        );
    }

    #[test]
    fn a_down_reconnected_or_unchecked_stream_keeps_the_ten_minute_pass() {
        let finished = Instant::now();
        let none = Duration::ZERO;
        assert_eq!(pass_delay(None, finished, false, none), CHECK_INTERVAL);
        // Live again only after the pass: orders may have been missed while it was down.
        let later = finished + Duration::from_secs(1);
        assert_eq!(
            pass_delay(Some(later), finished, false, none),
            CHECK_INTERVAL
        );
        // A new watch gets its first look at existing orders on the short pass.
        let earlier = finished.checked_sub(Duration::from_secs(5)).unwrap();
        assert_eq!(
            pass_delay(Some(earlier), finished, true, none),
            CHECK_INTERVAL
        );
    }

    #[test]
    fn the_signed_policy_only_ever_lengthens_the_wait() {
        let finished = Instant::now();
        let day = Duration::from_secs(24 * 60 * 60);
        assert_eq!(pass_delay(None, finished, false, day), day);
        assert_eq!(pass_delay(Some(finished), finished, false, day), day);
        assert_eq!(
            pass_delay(None, finished, false, Duration::from_secs(1)),
            CHECK_INTERVAL
        );
    }

    fn watch(side: &str, threshold: i64, last_fired_at: Option<i64>) -> Watch {
        Watch {
            id: 1,
            slug: "primed_flow".into(),
            name: "Primed Flow".into(),
            subtype: None,
            rank: Some(0),
            side: side.into(),
            threshold,
            created_at: "2026-08-16T00:00:00Z".into(),
            last_price: None,
            last_checked_at: None,
            last_fired_at,
        }
    }
    fn top(low_sell: Option<u32>, top_buy: Option<u32>) -> LiveTop {
        let low_sell = low_sell.map(f64::from);
        let top_buy = top_buy.map(f64::from);
        LiveTop {
            slug: "primed_flow".into(),
            rank: Some(0),
            subtype: None,
            sells: low_sell.into_iter().collect(),
            buys: top_buy.into_iter().collect(),
            low_sell,
            top_buy,
            own_ask: None,
            own_bid: None,
            low_sell_by: None,
            top_buy_by: None,
            error: None,
            buyer_book: None,
        }
    }
    #[test]
    fn rearm_includes_the_boundary_and_rejects_recent_or_future_fires() {
        assert!(is_rearmed(None, NOON));
        assert!(!is_rearmed(Some(NOON), NOON));
        assert!(!is_rearmed(Some(NOON + 1), NOON));
        assert!(!is_rearmed(Some(NOON - REARM_AFTER_SECS + 1), NOON));
        assert!(is_rearmed(Some(NOON - REARM_AFTER_SECS), NOON));
        assert!(is_rearmed(Some(NOON - REARM_AFTER_SECS - 1), NOON));
    }

    const NOON: i64 = 1_786_881_600; // 2026-08-16T12:00:00Z

    #[test]
    fn sell_watch_fires_when_the_lowest_ask_is_at_or_below_threshold() {
        let now = NOON;
        let o = evaluate(&watch("sell", 15, None), Some(&top(Some(15), Some(9))), now);
        assert!(o.satisfied && o.fire);
        assert_eq!(o.price, Some(15));
        let o = evaluate(&watch("sell", 15, None), Some(&top(Some(16), Some(9))), now);
        assert!(!o.satisfied && !o.fire);
    }

    #[test]
    fn buy_watch_fires_when_the_highest_bid_is_at_or_above_threshold() {
        let now = NOON;
        let o = evaluate(&watch("buy", 20, None), Some(&top(Some(30), Some(21))), now);
        assert!(o.fire);
        assert_eq!(o.price, Some(21));
        assert!(!evaluate(&watch("buy", 20, None), Some(&top(Some(30), Some(19))), now).satisfied);
    }

    #[test]
    fn empty_book_or_failed_lookup_never_fires() {
        let now = NOON;
        assert!(!evaluate(&watch("sell", 15, None), Some(&top(None, None)), now).satisfied);
        assert!(!evaluate(&watch("sell", 15, None), None, now).satisfied);
        let mut t = top(Some(1), None);
        t.error = Some("HTTP 503".into());
        let o = evaluate(&watch("sell", 15, None), Some(&t), now);
        assert!(!o.satisfied);
        assert_eq!(o.price, None);
    }

    #[test]
    fn a_recently_fired_watch_stays_satisfied_but_does_not_fire_again_until_rearmed() {
        let now = NOON;
        let recent = evaluate(
            &watch("sell", 15, Some(NOON - 2 * 3600)),
            Some(&top(Some(12), None)),
            now,
        );
        assert!(recent.satisfied && !recent.fire);
        let old = evaluate(
            &watch("sell", 15, Some(NOON - REARM_AFTER_SECS - 60)),
            Some(&top(Some(12), None)),
            now,
        );
        assert!(old.satisfied && old.fire);
    }

    #[test]
    fn describe_reads_like_a_notification() {
        let o = WatchOutcome {
            id: 1,
            slug: "s".into(),
            name: "Primed Flow".into(),
            side: "sell".into(),
            threshold: 15,
            price: Some(12),
            satisfied: true,
            fire: true,
        };
        assert_eq!(
            describe(&o),
            "Primed Flow is listed at 12p (you wanted ≤ 15p)"
        );
        let o = WatchOutcome {
            side: "buy".into(),
            threshold: 20,
            price: Some(22),
            ..o
        };
        assert_eq!(
            describe(&o),
            "Someone bids 22p for Primed Flow (you wanted ≥ 20p)"
        );
    }
}
