//! The view rules of `market_domain`, as a wasm32 module the site and the desktop
//! webview instantiate once before they render, so every call is synchronous. No
//! bindgen: the boundary is plain numbers, plus JSON in wasm memory for rules
//! over snapshot objects - the page copies a request's UTF-8 into a buffer from
//! [`web_alloc`], calls [`web_call`], reads [`web_result_len`] bytes of JSON at
//! the returned pointer and frees both. `frontend/src/domain/native.ts` is that
//! page side.

use market_domain::calendar;
use market_domain::listing;
use market_domain::rivens;
use market_domain::trade_session;
use market_domain::web::WebRequest;
use std::sync::atomic::{AtomicUsize, Ordering};

use market_domain::browse::{self, BargainKind};

/// Answer one [`WebRequest`]: `{"ok": <response>}` or `{"error": "<message>"}`.
pub fn call_json(request: &str) -> String {
    let outcome = serde_json::from_str::<WebRequest>(request)
        .map_err(|e| format!("Invalid view request: {e}"))
        .and_then(WebRequest::execute)
        .and_then(|response| serde_json::to_string(&response).map_err(|e| e.to_string()));
    match outcome {
        Ok(result) => format!(r#"{{"ok":{result}}}"#),
        Err(error) => error_json(&error),
    }
}

fn error_json(message: &str) -> String {
    let quoted = serde_json::to_string(message).unwrap_or_else(|_| String::from(r#""""#));
    format!(r#"{{"error":{quoted}}}"#)
}

/// The lowest ask to match in a crowded book (`listing::crowd_ask`); `NaN` when
/// the price needs no such line. The page passes the book as `Number(x) || 0`
/// would read it.
#[no_mangle]
pub extern "C" fn web_crowd_ask(
    price: f64,
    lot: f64,
    ask: f64,
    low5: f64,
    low20: f64,
    sells: f64,
) -> f64 {
    listing::crowd_ask(price, lot, ask, low5, low20, sells).unwrap_or(f64::NAN)
}

/// Whether an item sells too rarely to expect a quick buyer
/// (`sell_priority::slow_to_sell`).
#[no_mangle]
pub extern "C" fn web_slow_to_sell(volume_48h: f64) -> bool {
    market_domain::math::sell_priority::slow_to_sell(volume_48h)
}

/// What one copy would likely sell for (`sell_priority::sale_value`), `NaN` when
/// the snapshot has no figure for it.
#[no_mangle]
pub extern "C" fn web_sale_value(
    low_sell: f64,
    avg: f64,
    volume_48h: f64,
    median_now: f64,
    median_90d: f64,
    thin_median: f64,
) -> f64 {
    use market_domain::math::sell_priority::{sale_value, PricedEntry};
    sale_value(&PricedEntry {
        vol: volume_48h,
        low_sell,
        avg,
        median_now,
        median_90d,
        thin_median,
    })
    .unwrap_or(f64::NAN)
}

/// Move vs the 90-day baseline in percent; `NaN` in either is "not a number" and
/// `NaN` out is "no move to show".
#[no_mangle]
pub extern "C" fn web_delta_pct(median_now: f64, median_90d: f64) -> f64 {
    let read = |v: f64| (!v.is_nan()).then_some(v);
    browse::delta_pct(read(median_now), read(median_90d)).unwrap_or(f64::NAN)
}

/// Whether a row's Avg is its 90-day median (`math::avg_is_90d_median`).
#[no_mangle]
pub extern "C" fn web_avg_is_median(avg: f64, volume_48h: f64) -> bool {
    market_domain::math::avg_is_90d_median(avg, volume_48h)
}

/// `stamp::freshness` on the market (0) or inventory (1) clock, epoch ms: 0 fresh,
/// 1 aging, 2 stale.
#[no_mangle]
pub extern "C" fn web_freshness(clock: u32, stamp_ms: f64, now_ms: f64) -> u32 {
    use market_domain::stamp::{freshness, Clock, Freshness};
    let clock = if clock == 1 {
        Clock::Inventory
    } else {
        Clock::Market
    };
    match freshness(clock, stamp_ms, now_ms) {
        Freshness::Fresh => 0,
        Freshness::Aging => 1,
        Freshness::Stale => 2,
    }
}

/// Whether a bargain still holds on the live book; a `NaN` bid is no bid.
#[no_mangle]
pub extern "C" fn web_bargain_holds(flip: bool, seen_ask: f64, ask: f64, bid: f64) -> bool {
    let kind = if flip {
        BargainKind::Flip
    } else {
        BargainKind::Cheap
    };
    browse::bargain_holds(kind, seen_ask, ask, (!bid.is_nan()).then_some(bid))
}

/// The per-unit price of a listing whose `platinum` buys one lot; `NaN` for
/// none. The page passes an absent lot as `1` and a non-number as `NaN`.
#[no_mangle]
pub extern "C" fn web_order_unit_price(platinum: f64, lot: f64) -> f64 {
    listing::unit_price(platinum, lot).unwrap_or(f64::NAN)
}

/// The whole-platinum lot total for a per-unit price; `NaN` for none.
#[no_mangle]
pub extern "C" fn web_order_lot_price(unit: f64, lot: f64) -> f64 {
    listing::lot_price(unit, lot).unwrap_or(f64::NAN)
}

static RESULT_LEN: AtomicUsize = AtomicUsize::new(0);

/// A zeroed buffer of exactly `len` bytes, owned by the caller until [`web_free`].
#[no_mangle]
pub extern "C" fn web_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0_u8; len].into_boxed_slice()).cast()
}

/// Release a buffer from [`web_alloc`] or [`web_call`].
///
/// # Safety
/// `ptr` and `len` must describe one buffer from [`web_alloc`] or [`web_call`],
/// not yet freed.
#[no_mangle]
pub unsafe extern "C" fn web_free(ptr: *mut u8, len: usize) {
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)));
}

/// Answer the UTF-8 request at `ptr..ptr+len`; its length is [`web_result_len`].
///
/// # Safety
/// `ptr` and `len` must describe readable memory, such as a buffer from
/// [`web_alloc`].
#[no_mangle]
pub unsafe extern "C" fn web_call(ptr: *const u8, len: usize) -> *mut u8 {
    let input = std::slice::from_raw_parts(ptr, len);
    let answer = match std::str::from_utf8(input) {
        Ok(request) => call_json(request),
        Err(_) => error_json("The view request is not UTF-8."),
    };
    let bytes = answer.into_bytes().into_boxed_slice();
    RESULT_LEN.store(bytes.len(), Ordering::SeqCst);
    Box::into_raw(bytes).cast()
}

/// Length of the answer the last [`web_call`] returned.
#[no_mangle]
pub extern "C" fn web_result_len() -> usize {
    RESULT_LEN.load(Ordering::SeqCst)
}

/// 0 for no nudge, 1 to list before the weekend, 2 during it; `weekday` is
/// `Date.prototype.getDay` in the reader's zone (`calendar::weekend_nudge`).
#[no_mangle]
pub extern "C" fn web_weekend_nudge(weekday: f64) -> u32 {
    match calendar::weekend_nudge(weekday) {
        None => 0,
        Some(calendar::WeekendNudge::Before) => 1,
        Some(calendar::WeekendNudge::During) => 2,
    }
}

/// Most copies one trade moves (`limits::max_lot`); `bulk` is 1 or 0.
#[no_mangle]
pub extern "C" fn web_max_lot(bulk: i32) -> u32 {
    market_domain::limits::max_lot(bulk != 0)
}

/// The trades one listing of `quantity` copies at `unit_price` each takes; `bulk`
/// is 1 or 0.
#[no_mangle]
pub extern "C" fn web_listing_trades(quantity: f64, bulk: i32, unit_price: f64) -> f64 {
    trade_session::listing_trades(quantity, bulk != 0, unit_price)
}
/// Whether a Trade Session budget can be planned (`trade_session::budget_fits`):
/// 1 or 0.
#[no_mangle]
pub extern "C" fn web_session_budget_fits(budget: f64, cap: f64) -> u32 {
    u32::from(trade_session::budget_fits(budget, cap))
}

/// A typed Trade Session budget as the field keeps it (`trade_session::clamp_budget`).
#[no_mangle]
pub extern "C" fn web_clamp_session_budget(budget: f64, cap: f64) -> f64 {
    trade_session::clamp_budget(budget, cap)
}

/// The DE band a riven reads (`rivens::band_tier`): 0 none, 1 unrolled, 2 rolled,
/// plus 4 when that is the closest tier rather than the riven's own. The flags
/// are whether DE published each tier; integers rather than `bool`, which the
/// page could hand over as any number.
#[no_mangle]
pub extern "C" fn web_riven_band(rerolls: f64, has_unrolled: u32, has_rolled: u32) -> u32 {
    rivens::band_tier(rerolls, has_unrolled != 0, has_rolled != 0).map_or(0, |band| {
        let tier = match band.tier {
            rivens::BandTier::Unrolled => 1,
            rivens::BandTier::Rolled => 2,
        };
        tier | if band.closest { 4 } else { 0 }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    #[test]
    fn answers_and_rejects_as_an_envelope() {
        let ok: Value = serde_json::from_str(&call_json(
            r#"{"op":"select_picks","input":{"rows":[{"sellable":1,"patience":false,"hold":false,"score":20}]}}"#,
        ))
        .unwrap();
        assert_eq!(ok, json!({ "ok": { "op": "select_picks", "result": [0] } }));
        let error: Value =
            serde_json::from_str(&call_json(r#"{"op":"place_order","input":{}}"#)).unwrap();
        assert!(error["error"]
            .as_str()
            .unwrap()
            .starts_with("Invalid view request"));
    }

    #[test]
    fn the_scalar_exports_are_the_domain_rules() {
        // One sale at 1,950p over an item that usually goes for 110p.
        assert_eq!(
            web_sale_value(300.0, 1950.0, 1.0, 1950.0, 110.0, 0.0),
            165.0
        );
        assert!(web_sale_value(0.0, 0.0, 0.0, 0.0, 0.0, 0.0).is_nan());
        assert_eq!(web_crowd_ask(62.0, 1.0, 59.0, 59.8, 62.2, 72.0), 59.0);
        assert!(web_crowd_ask(59.0, 1.0, 59.0, 59.8, 62.2, 72.0).is_nan());
        assert_eq!(web_delta_pct(60.0, 50.0), 20.0);
        assert!(web_delta_pct(f64::NAN, 50.0).is_nan());
        assert!(web_delta_pct(25.0, 0.0).is_nan());
        assert!(web_avg_is_median(40.0, 0.0));
        assert!(!web_avg_is_median(40.0, 3.0));
        assert!(!web_avg_is_median(0.0, 0.0));
        assert!(web_bargain_holds(true, 30.0, 31.0, 38.0));
        assert!(!web_bargain_holds(true, 30.0, 31.0, f64::NAN));
        assert!(web_bargain_holds(false, 14.0, 14.0, f64::NAN));
        assert_eq!(web_order_unit_price(36.0, 5.0), 7.2);
        assert!(web_order_unit_price(12.0, 7.0).is_nan());
        assert_eq!(web_order_lot_price(7.2, 5.0), 36.0);
        assert!(web_order_lot_price(0.0, 1.0).is_nan());
        assert_eq!(
            [
                web_weekend_nudge(0.0),
                web_weekend_nudge(1.0),
                web_weekend_nudge(4.0),
                web_weekend_nudge(6.0)
            ],
            [2, 0, 1, 2]
        );
        assert_eq!([web_max_lot(1), web_max_lot(0)], [6, 1]);
        assert_eq!(web_listing_trades(9.0, 1, 20.0), 3.0);
        assert_eq!(web_listing_trades(6.0, 1, 600.0), 2.0);
        assert_eq!(web_listing_trades(9.0, 0, 20.0), 9.0);
    }

    #[test]
    fn the_budget_exports_are_the_domain_rules() {
        assert_eq!(web_session_budget_fits(3.0, 8.0), 1);
        assert_eq!(web_session_budget_fits(9.0, 8.0), 0);
        assert_eq!(web_clamp_session_budget(9.4, 8.0), 8.0);
    }

    #[test]
    fn the_riven_exports_are_the_domain_rules() {
        assert_eq!(web_riven_band(3.0, 1, 1), 2);
        assert_eq!(web_riven_band(3.0, 1, 0), 1 | 4);
        assert_eq!(web_riven_band(0.0, 0, 7), 2 | 4);
        assert_eq!(web_riven_band(0.0, 1, 7), 1);
        assert_eq!(web_riven_band(0.0, 0, 0), 0);
    }

    #[test]
    fn requests_read_the_pages_floats_exactly() {
        // A ratio as JSON.stringify prints it: the default parser reads this one
        // a unit in the last place off.
        let answer: Value = serde_json::from_str(&call_json(
            r#"{"op":"appraise_riven","input":{"price":null,"tier":{"avg":0.9090909090909091,"median":1.0000000000000002,"min":0,"max":0,"stddev":0,"pop":0},"rerolls":0,"locked":false}}"#,
        ))
        .unwrap();
        let dist = &answer["ok"]["result"]["dist"];
        assert_eq!(dist["avg"].as_f64(), Some(0.909_090_909_090_909_1));
        assert_eq!(dist["median"].as_f64(), Some(1.0000000000000002));
    }
}
