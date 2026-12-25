//! The homepage's sell board: the answer the desktop's Sell table would give
//! for every priced item, and the short lists the page opens on. The pipeline
//! publishes it because the answer needs the year of history, which the site
//! does not download, so the site keeps no rule of its own. It answers for the
//! unranked copy, and the history can be one sweep behind the desktop's.

use crate::advisor::{advise_slugs, AdvisorInput, Cause};
use crate::browse::delta_pct;
use crate::scoring::{price_timing, ScoringMarketEntry};
use crate::sell_filter::{row_advice, Act, Basis, RowAdvice};
use serde::Serialize;
use serde_json::Value;
use std::collections::BTreeMap;
use ts_rs::TS;

/// A listed row must trade this often in 48 hours: the board is for a player
/// who wants to sell today.
pub const BOARD_MIN_VOL: f64 = 100.0;
/// And be worth one of the day's trades.
pub const BOARD_MIN_PRICE: f64 = 20.0;
/// How far over its 90-day median a price-based Sell now must be to make the
/// list. Over the year to 2026-12, items trading this much were lower two to
/// four weeks later 49% of the time and higher 22% when they were near their
/// 90-day high and past this mark; for any item it was 36% and 28%.
pub const BOARD_MIN_RISE_PCT: f64 = 10.0;
pub const BOARD_ROWS: usize = 14;

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct BoardAnswer {
    /// Null when the row says why it gives no order: a reprint whose price is
    /// holding, or a price falling on heavy selling.
    pub act: Option<Act>,
    pub basis: Basis,
    /// The calendar's reason; absent when the price position decided.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub cause: Option<Cause>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
pub struct SellBoard {
    /// Every item the Sell table would say something about.
    pub answers: BTreeMap<String, BoardAnswer>,
    /// Slugs, the most platinum changing hands first.
    pub sell_now: Vec<String>,
    pub wait: Vec<String>,
}

impl SellBoard {
    pub fn is_empty(&self) -> bool {
        self.answers.is_empty()
    }
}

pub fn sell_board(market: &Value, history: Option<&Value>, now_ms: f64) -> SellBoard {
    let Some(items) = market.get("items").and_then(Value::as_object) else {
        return SellBoard::default();
    };
    let slugs: Vec<String> = items.keys().cloned().collect();
    let mut verdicts = advise_slugs(
        &slugs,
        AdvisorInput {
            market,
            history,
            now_ms,
        },
    );
    let mut board = SellBoard::default();
    let (mut sell, mut wait) = (Vec::new(), Vec::new());
    for (slug, raw) in items {
        let Ok(entry) = serde_json::from_value::<ScoringMarketEntry>(raw.clone()) else {
            continue;
        };
        let verdict = verdicts.remove(slug);
        let Some(RowAdvice { act, basis, .. }) = row_advice(
            verdict.as_ref().map(|v| &v.advice),
            verdict.as_ref().map(|v| &v.cause),
            &price_timing(&entry),
        ) else {
            continue;
        };
        let (vol, price) = (entry.vol.unwrap_or(0.0), entry.median_now.unwrap_or(0.0));
        if vol >= BOARD_MIN_VOL && price >= BOARD_MIN_PRICE {
            let risen = delta_pct(entry.median_now, entry.median_90d)
                .is_some_and(|d| d >= BOARD_MIN_RISE_PCT);
            let has_buyer = entry.top_buy.is_some_and(|b| b > 0.0);
            match act {
                Some(Act::SellNow) if has_buyer && (basis == Basis::Calendar || risen) => {
                    sell.push((vol * price, slug));
                }
                Some(Act::Wait) => wait.push((vol * price, slug)),
                _ => {}
            }
        }
        board.answers.insert(
            slug.clone(),
            BoardAnswer {
                act,
                basis,
                cause: verdict
                    .filter(|_| basis == Basis::Calendar)
                    .map(|v| v.cause),
            },
        );
    }
    let top = |mut rows: Vec<(f64, &String)>| {
        rows.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.cmp(b.1)));
        rows.into_iter()
            .take(BOARD_ROWS)
            .map(|(_, slug)| slug.clone())
            .collect()
    };
    board.sell_now = top(sell);
    board.wait = top(wait);
    board
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const NOW: f64 = 1_798_000_000_000.0; // 2026-12-23

    fn item(now: f64, usual: f64, low: f64, high: f64, vol: f64) -> Value {
        json!({ "avg": now, "median_now": now, "median_90d": usual, "median_7d": now,
                "donch_bot_90d": low, "donch_top_90d": high, "vol": vol, "vol_median_7d": vol,
                "low_sell": now, "top_buy": now - 5.0, "ratio": 1.0, "buys": 9, "sells": 9 })
    }
    fn board(items: Value) -> SellBoard {
        sell_board(&json!({ "items": items }), None, NOW)
    }

    #[test]
    fn a_price_peak_lists_only_past_the_rise_and_still_answers_under_it() {
        let b = board(json!({
            "risen": item(60.0, 50.0, 40.0, 60.0, 200.0),
            "level": item(54.0, 50.0, 40.0, 54.0, 200.0),
        }));
        assert_eq!(b.sell_now, ["risen"]);
        assert_eq!(b.answers["level"].act, Some(Act::SellNow));
        assert_eq!(b.answers["level"].basis, Basis::Price);
        assert!(b.answers["level"].cause.is_none());
    }

    #[test]
    fn thin_cheap_and_buyerless_items_answer_without_being_listed() {
        let mut unwanted = item(60.0, 50.0, 40.0, 60.0, 200.0);
        unwanted["top_buy"] = json!(0);
        let b = board(json!({
            "thin": item(60.0, 50.0, 40.0, 60.0, 99.0),
            "cheap": item(19.0, 15.0, 10.0, 19.0, 200.0),
            "unwanted": unwanted,
        }));
        assert!(b.sell_now.is_empty());
        assert_eq!(b.answers.len(), 3);
    }

    #[test]
    fn a_dip_waits_and_the_busiest_platinum_leads() {
        let b = board(json!({
            "small": item(40.0, 50.0, 40.0, 60.0, 150.0),
            "big": item(80.0, 100.0, 80.0, 120.0, 150.0),
            "even": item(50.0, 50.0, 40.0, 60.0, 500.0),
        }));
        assert_eq!(b.wait, ["big", "small"]);
        assert!(!b.answers.contains_key("even"));
    }

    #[test]
    fn a_new_prime_sells_below_its_usual_price_and_says_why() {
        let market = json!({
            "items": { "nova_prime_set": item(45.0, 68.0, 44.0, 90.0, 226.0) },
            "calendar": { "primes": { "nova_prime_set": {
                "name": "Nova Prime", "vaulted": false, "released": "2026-12-09" } } },
        });
        let b = sell_board(&market, None, NOW);
        assert_eq!(b.sell_now, ["nova_prime_set"]);
        let answer = &b.answers["nova_prime_set"];
        assert_eq!(answer.basis, Basis::Calendar);
        assert!(matches!(answer.cause, Some(Cause::Released { .. })));
    }

    #[test]
    fn an_empty_market_has_no_board() {
        assert!(board(json!({})).is_empty());
        assert!(sell_board(&json!({}), None, NOW).is_empty());
    }
}
