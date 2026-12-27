//! Sell-priority scoring - the "what to sell right now" ranking.
//!
//! The only implementation of the score: the desktop table, tray and planners
//! read it, and the host pipeline scores the homepage's hand-off sample with it.
//! The views call the clearing price, quantities and pick rule synchronously
//! through `market-domain-web`; `frontend/src/domain/sell-priority.ts` keeps
//! only the call shape and the thresholds it prints, pinned to the values here
//! by shared fixtures.
//!
//! No I/O and no clock, like everything here. Snapshot fields arrive as the
//! page read them (`Number(x) || 0`), so `0`, `NaN` and a missing key all
//! mean "no figure" and fall through to the next fallback; [`truthy`] keeps
//! that reading for callers that pass raw numbers.

/// Below this many closed trades / 48 h the book is too thin to trust its
/// latest prices - the ask clamp, the trend badges and the slow to sell
/// label share it. The views read it from the generated web bindings;
/// `tests/fixtures/sell-priority/liquidity-boundary.json` pins the clamp's
/// side of the line.
pub const LIQUID_VOL: f64 = 5.0;
/// Whether an item is "slow to sell", the one liquidity label every view
/// shows: a listing waits for a buyer, and so few sales make the price less
/// certain. It only informs; Top picks have their own, lower bar.
pub fn slow_to_sell(vol: f64) -> bool {
    vol < LIQUID_VOL
}
/// An ask this many times under the median is a troll or stale undercut, not
/// a price: the clearing price falls back to [`reference_median`], and the live-ask read
/// of the listing rules (`crate::listing`) skips to the next ask.
pub const TROLL_UNDERCUT_RATIO: f64 = 3.0;
/// The priority a row needs to be a Top pick; the evening digest uses the same
/// bar so both name the same items. The picks tooltip reads it from the
/// generated web bindings.
pub const MIN_PICK_SCORE: f64 = 20.0;
/// How many Top picks, and digest lines, at most.
pub const MAX_PICKS: usize = 5;

/// Whether a row is a Top pick: copies to sell, a book that moves, not a dip
/// to wait out (`hold`; a flooded drop still counts), and the bar cleared.
/// The Sell view's `selectPicks` applies the same rule, pinned by
/// `tests/fixtures/sell-priority/pick-floor.json`.
/// One row as Top picks and the evening digest read it.
#[derive(Debug, Clone, Copy)]
pub struct PickCandidate {
    pub sellable: f64,
    pub patience: bool,
    pub hold: bool,
    pub score: f64,
    /// The calendar advisor says to hold: a pick carries a List button, and
    /// the Advice column beside it would contradict it.
    pub advised_hold: bool,
    /// The calendar advisor says to sell now.
    pub sell_now: bool,
}

/// Indices of the best `cap` rows that are picks: the advisor's sell-now rows
/// first, then by score, best first (ties keep the given order). A row the
/// advisor says to hold is no pick. Picks rank themselves: the Sell table
/// hands its rows over in whatever column the player sorted by, and "what to
/// sell right now" must not change with that.
pub fn select_picks(rows: &[PickCandidate], cap: usize) -> Vec<usize> {
    let mut picks: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, r)| !r.advised_hold && is_pick(r.sellable, r.patience, r.hold, r.score))
        .map(|(i, _)| i)
        .collect();
    let rank = |i: &usize| {
        rows.get(*i)
            .map_or((false, f64::NEG_INFINITY), |r| (r.sell_now, r.score))
    };
    picks.sort_by(|a, b| {
        let (a, b) = (rank(a), rank(b));
        b.0.cmp(&a.0).then(b.1.total_cmp(&a.1))
    });
    picks.truncate(cap);
    picks
}

/// Indices of the best `cap` scores, in the given order. List on WFM stages
/// these: the table's filters choose the candidates and the score chooses the
/// batch, so a sort the player clicks to read the table never changes which
/// rows go out. A score that is not a number ranks last.
pub fn best_by_score(scores: &[f64], cap: usize) -> Vec<usize> {
    let score = |i: &usize| {
        scores
            .get(*i)
            .copied()
            .filter(|s| !s.is_nan())
            .unwrap_or(f64::NEG_INFINITY)
    };
    let mut best: Vec<usize> = (0..scores.len()).collect();
    best.sort_by(|a, b| score(b).total_cmp(&score(a)));
    best.truncate(cap);
    best.sort_unstable();
    best
}

pub fn is_pick(sellable: f64, patience: bool, hold: bool, score: f64) -> bool {
    sellable > 0.0 && !patience && !hold && score >= MIN_PICK_SCORE
}
/// Under this many sales in 48 h a listing barely moves: it is flagged
/// `patience` and is no Top pick. The views print it from the generated web
/// bindings.
pub const MIN_PICK_VOL: f64 = 3.0;
pub const DEAD_SHARE: f64 = 0.15;
pub const POPULAR_SHARE: f64 = 1.0;

/// How much an item's share of a year's play moves its Priority. `part_year`
/// marks an item that was out for only part of that year: its share can only
/// understate how many play it, so it may raise the item but never lower it.
pub fn liquidity_weight(usage_share: Option<f64>, part_year: bool) -> f64 {
    let Some(share) = usage_share.filter(|share| share.is_finite() && *share >= 0.0) else {
        return 1.0;
    };
    let weight = if share < DEAD_SHARE {
        0.75
    } else if share >= POPULAR_SHARE {
        1.25
    } else {
        0.75 + ((share - DEAD_SHARE) / (POPULAR_SHARE - DEAD_SHARE)) * 0.5
    };
    if part_year {
        weight.max(1.0)
    } else {
        weight
    }
}

/// The market fields the score reads - the Rust counterpart of TS's
/// `Pick<MarketItemEntry, 'vol' | 'low_sell' | 'avg' | 'median_now' |
/// 'median_90d' | 'thin_median'>`. A missing field in JS reads as `0`, so
/// `Default` (all zeroes) is the "no data" entry.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct PricedEntry {
    pub vol: f64,
    pub low_sell: f64,
    pub avg: f64,
    pub median_now: f64,
    pub median_90d: f64,
    /// The median of a series too short for a baseline
    /// ([`super::thin_median`]); 0 when the medians above are set.
    pub thin_median: f64,
}

/// Output of [`score_row`]: the sell prioritization score plus the `patience`
/// flag for barely-moving books.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SellScore {
    pub sell_score: f64,
    pub patience: bool,
}

/// Mirror JS `Number(x) || 0`: `0`, `-0`, and non-finite (`NaN`/`Inf`, the
/// stand-ins for a missing/garbage field) all collapse to `0.0`; a normal
/// value passes through. Prices/volumes are never negative in the snapshot, so
/// negatives (truthy in JS) don't arise and aren't special-cased.
fn truthy(x: f64) -> f64 {
    if x.is_finite() && x != 0.0 {
        x
    } else {
        0.0
    }
}

/// How many copies are actually listable: owned minus whichever holds back
/// more, the player's Copies of every item or the leveled copies. Warframe
/// trades only unranked gear, so a leveled (XP > 0) copy already satisfies the
/// "don't sell my only copy" intent the reserve exists for: they don't stack.
/// Clamped at 0, so a stale or edited reserve can never go negative.
pub fn sellable_qty(count: i64, reserve: i64, leveled: i64) -> i64 {
    (count - reserve.max(leveled)).max(0)
}

/// [`sellable_qty`] over the snapshot's JSON numbers.
pub fn sellable(count: f64, reserve: f64, leveled: f64) -> f64 {
    (count - reserve.max(leveled)).max(0.0)
}

/// The Spares preset's notion of sellable: copies you would otherwise dissolve
/// for endo. Owning a ranked copy (`kept_lvl` > 0, the one you use) makes every
/// tradeable copy a spare; otherwise one is kept to rank later. Leveled copies
/// never count. `None` is "no individual copy recorded".
pub fn spare_qty(count: f64, kept_lvl: Option<f64>, leveled: f64) -> f64 {
    let tradeable = (count - leveled).max(0.0);
    if kept_lvl.is_some_and(|level| level > 0.0) {
        tradeable
    } else {
        (tradeable - 1.0).max(0.0)
    }
}

/// How far over what buyers have paid an ask may sit before the clearing price
/// stops following it.
const ASPIRATIONAL_RATIO: f64 = 1.5;

/// What the item has recently sold for: the median an ask is judged against,
/// here and by the live-ask read of the listing rules
/// (`crate::tiers::snapshot_evidence`). `None` without a baseline.
///
/// `median_now` is the item's last traded day, however long ago, and may be a
/// single sale. An item with no trade in 48 h is therefore read by its 90-day
/// median (Counterweight: one 1,000p sale over a 22.5p quarter), a thin one by
/// the lower of the two, and only a book of [`LIQUID_VOL`] sales by its day.
pub fn reference_median(m: &PricedEntry) -> Option<f64> {
    let known = |x: f64| Some(truthy(x)).filter(|x| *x > 0.0);
    let (now, quarter) = (known(m.median_now), known(m.median_90d));
    let vol = truthy(m.vol);
    if vol >= LIQUID_VOL {
        now.or(quarter)
    } else if vol > 0.0 {
        now.zip(quarter).map(|(a, b)| a.min(b)).or(now).or(quarter)
    } else {
        quarter.or(now)
    }
}

/// What a listing would realistically clear at - the sanity-clamped ask. The
/// lowest live ask is usually the honest answer, but any account can set it
/// for free, so it is checked against [`reference_median`]:
///  - no live ask → the reference, else avg, floor 1;
///  - a troll undercut (ask < reference/3) → the reference. One 1p ask under a
///    stable 38p median once cratered akbolto receiver's score, killed its
///    peak pill and fired a Baro deal badge; a lone listing absorbs one sale;
///  - an aspirational ask (> 1.5× what buyers paid) → 1.5× that. One 50p ask
///    over 30 sales near 3p made Lith A6 a Top pick. On a thin book what
///    buyers paid is the reference; on a liquid one the 48 h average counts
///    too when it is higher, so a real rise is followed before the medians
///    show it;
///  - with no baseline, the cap applies to a thin book alone, against
///    `thin_median`: a day-old item that traded at 15p with one 200p ask
///    clears at 22.5, not 200. That median is one or two days, so it may lower
///    an ask but never raise one: a launch-day 20,000p trade must not turn
///    real 10p asks into troll undercuts;
///  - otherwise the live ask.
///
/// The measured cases are `tests/fixtures/sell-priority/clearing.json`.
pub fn clearing_price(m: &PricedEntry) -> f64 {
    let low_sell = truthy(m.low_sell);
    let avg = truthy(m.avg);
    let vol = truthy(m.vol);
    let Some(reference) = reference_median(m) else {
        let thin = truthy(m.thin_median);
        return if low_sell <= 0.0 {
            avg.max(1.0)
        } else if thin > 0.0 && vol < LIQUID_VOL {
            low_sell.min(thin * ASPIRATIONAL_RATIO)
        } else {
            low_sell
        };
    };
    if low_sell <= 0.0 || low_sell * TROLL_UNDERCUT_RATIO < reference {
        return reference;
    }
    let paid = if vol < LIQUID_VOL {
        reference
    } else {
        reference.max(avg)
    };
    low_sell.min(paid * ASPIRATIONAL_RATIO)
}

/// What one copy of an item is worth to the player: the price it would clear
/// at ([`clearing_price`]), or `None` when the snapshot has no figure for it at
/// all. Every page, the tray and the digest value an item with this. An
/// average, a live ask or the player's own price rule is a different figure
/// and is named where it shows.
pub fn sale_value(m: &PricedEntry) -> Option<f64> {
    [m.low_sell, m.median_now, m.median_90d, m.avg]
        .into_iter()
        .any(|figure| truthy(figure) > 0.0)
        .then(|| clearing_price(m))
}

/// The neutral sell score for one owned row. `score_row_weighted` applies the
/// bounded usage multiplier used by product ranking
/// (`crate::scoring::UsageRead::weight`). `owned` is the sellable
/// quantity (post-reserve). A row with no market entry is the caller's to
/// skip.
pub fn score_row(owned: f64, m: &PricedEntry) -> SellScore {
    score_row_weighted(owned, m, 1.0)
}

pub fn score_row_weighted(owned: f64, m: &PricedEntry, usage_weight: f64) -> SellScore {
    let vol = truthy(m.vol);
    let price = clearing_price(m);
    let daily_sales = (vol / 2.0).max(0.05);
    let units_today = owned.min(daily_sales);
    SellScore {
        sell_score: units_today * price * usage_weight,
        patience: vol < MIN_PICK_VOL,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pick_floor_matches_the_typescript_side() {
        let floor: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/sell-priority/pick-floor.json"
        ))
        .unwrap();
        assert_eq!(floor["max_picks"].as_u64(), Some(MAX_PICKS as u64));
        let candidate = |case: &serde_json::Value| PickCandidate {
            sellable: case["sellable"].as_f64().unwrap(),
            patience: case["patience"].as_bool().unwrap(),
            hold: case["timing"] == "hold",
            score: case["score"].as_f64().unwrap(),
            advised_hold: case["advice"] == "hold",
            sell_now: case["advice"] == "sell_now",
        };
        for case in floor["cases"].as_array().unwrap() {
            assert_eq!(
                select_picks(&[candidate(case)], MAX_PICKS).len() == 1,
                case["pick"].as_bool().unwrap(),
                "{}",
                case["name"]
            );
        }
        let on_sells_table = |row: &&serde_json::Value| {
            row["price"]
                .as_f64()
                .is_none_or(|price| price >= f64::from(crate::sell_filter::DEFAULT_MIN_PRICE))
        };
        for list in floor["lists"].as_array().unwrap() {
            let rows: Vec<_> = list["rows"]
                .as_array()
                .unwrap()
                .iter()
                .filter(on_sells_table)
                .collect();
            let candidates: Vec<_> = rows.iter().map(|row| candidate(row)).collect();
            let picked: Vec<_> = select_picks(&candidates, MAX_PICKS)
                .into_iter()
                .map(|i| rows[i]["name"].as_str().unwrap())
                .collect();
            let expected: Vec<_> = list["picks"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n.as_str().unwrap())
                .collect();
            assert_eq!(picked, expected, "{}", list["name"]);
        }
    }

    fn m(vol: f64, low_sell: f64, avg: f64, median_now: f64, median_90d: f64) -> PricedEntry {
        PricedEntry {
            vol,
            low_sell,
            avg,
            median_now,
            median_90d,
            thin_median: 0.0,
        }
    }

    fn thin(vol: f64, low_sell: f64, thin_median: f64) -> PricedEntry {
        PricedEntry {
            vol,
            low_sell,
            thin_median,
            ..PricedEntry::default()
        }
    }

    #[test]
    fn an_item_with_no_figure_has_no_value_rather_than_the_1p_floor() {
        assert_eq!(sale_value(&PricedEntry::default()), None);
        assert_eq!(sale_value(&m(0.0, 0.0, f64::NAN, 0.0, 0.0)), None);
        assert_eq!(sale_value(&m(0.0, 0.0, 12.0, 0.0, 12.0)), Some(12.0));
        assert_eq!(sale_value(&m(50.0, 1.0, 60.0, 38.0, 40.0)), Some(38.0));
    }

    #[test]
    fn invalid_usage_is_neutral() {
        for share in [Some(-1.0), Some(f64::NAN), Some(f64::INFINITY), None] {
            assert_eq!(liquidity_weight(share, false), 1.0);
            assert_eq!(liquidity_weight(share, true), 1.0);
        }
    }

    // ---- score_row --------------------------------------------------------
    #[test]
    fn score_uses_low_sell_when_available() {
        let r = score_row(10.0, &m(20.0, 30.0, 45.0, 0.0, 0.0));
        assert_eq!(r.sell_score, 300.0); // min(10, 10) × 30
        assert!(!r.patience);
    }

    #[test]
    fn score_falls_back_to_avg_when_low_sell_missing() {
        let r = score_row(1.0, &m(10.0, 0.0, 50.0, 0.0, 0.0));
        assert_eq!(r.sell_score, 50.0); // min(1, 5) × 50
    }

    #[test]
    fn score_caps_units_at_market_absorption() {
        let r = score_row(100.0, &m(4.0, 100.0, 110.0, 0.0, 0.0));
        assert_eq!(r.sell_score, 200.0); // dailySales 2 × 100p
    }

    #[test]
    fn score_caps_at_what_you_own() {
        let r = score_row(1.0, &m(100.0, 20.0, 25.0, 0.0, 0.0));
        assert_eq!(r.sell_score, 20.0); // min(1, 50) × 20
    }

    #[test]
    fn slow_to_sell_starts_under_five_sales_and_leaves_the_pick_bar_alone() {
        assert!([0.0, 2.0, 3.0, 4.0].into_iter().all(slow_to_sell));
        assert!(!slow_to_sell(5.0));
        let three = score_row(5.0, &m(3.0, 200.0, 220.0, 0.0, 0.0));
        assert!(is_pick(5.0, three.patience, false, three.sell_score));
    }

    #[test]
    fn score_patience_flag_boundary() {
        assert!(score_row(5.0, &m(1.0, 200.0, 220.0, 0.0, 0.0)).patience);
        assert!(score_row(5.0, &m(0.0, 200.0, 220.0, 0.0, 0.0)).patience);
        assert!(score_row(5.0, &m(2.0, 200.0, 220.0, 0.0, 0.0)).patience);
        assert!(!score_row(5.0, &m(3.0, 200.0, 220.0, 0.0, 0.0)).patience);
    }

    #[test]
    fn score_dead_item_still_ranks_low() {
        let r = score_row(1.0, &m(0.0, 100.0, 100.0, 0.0, 0.0));
        assert!((r.sell_score - 5.0).abs() < 1e-9); // 0.05 floor × 100
        assert!(r.patience);
    }

    #[test]
    fn score_missing_fields_default_to_zero() {
        // owned 0 on an empty entry: no score, and a barely-moving book
        let r = score_row(0.0, &PricedEntry::default());
        assert_eq!(r.sell_score, 0.0);
        assert!(r.patience);
    }

    #[test]
    fn score_fantasy_ask_does_not_top_the_sort() {
        // corpus_void_key: vol 1, 2999p ask, ~200p real trades.
        let r = score_row(3.0, &m(1.0, 2999.0, 204.0, 0.0, 200.0));
        assert!((r.sell_score - 150.0).abs() < 1e-9); // 0.5 × (200 × 1.5)
    }

    #[test]
    fn score_vol2_ask_does_not_dodge_the_clamp() {
        let r = score_row(1.0, &m(2.0, 100.0, 10.0, 10.0, 0.0));
        assert!((r.sell_score - 15.0).abs() < 1e-9); // min(1,1) × (10 × 1.5)
        assert!(r.patience);
    }

    // ---- clearing_price ---------------------------------------------------
    #[test]
    fn clearing_uses_live_ask_when_it_agrees() {
        assert_eq!(clearing_price(&m(20.0, 60.0, 62.0, 65.0, 0.0)), 60.0);
    }

    #[test]
    fn clearing_clamps_troll_undercut_up_to_median() {
        assert_eq!(clearing_price(&m(54.0, 1.0, 30.0, 38.0, 0.0)), 38.0);
    }

    #[test]
    fn clearing_clamps_thin_aspirational_ask_to_1_5x() {
        assert_eq!(clearing_price(&m(1.0, 2999.0, 204.0, 204.0, 0.0)), 306.0);
        assert_eq!(clearing_price(&m(2.0, 100.0, 10.0, 10.0, 0.0)), 15.0);
        assert_eq!(clearing_price(&m(4.0, 100.0, 10.0, 10.0, 0.0)), 15.0);
    }

    #[test]
    fn clearing_keeps_thin_ask_within_1_5x() {
        assert_eq!(clearing_price(&m(2.0, 14.0, 11.0, 10.0, 0.0)), 14.0);
    }

    #[test]
    fn clearing_matches_the_measured_cases() {
        let cases: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/sell-priority/clearing.json"
        ))
        .unwrap();
        for c in cases["cases"].as_array().unwrap() {
            let f = |k: &str| c[k].as_f64().unwrap();
            let entry = m(
                f("vol"),
                f("low_sell"),
                f("avg"),
                f("median_now"),
                f("median_90d"),
            );
            assert_eq!(clearing_price(&entry), f("clearing"), "{}", c["name"]);
        }
    }

    #[test]
    fn clearing_caps_a_lone_high_ask_on_a_liquid_book() {
        assert_eq!(clearing_price(&m(30.0, 700.0, 250.0, 200.0, 0.0)), 375.0);
        assert_eq!(clearing_price(&m(5.0, 100.0, 10.0, 10.0, 0.0)), 15.0);
    }

    #[test]
    fn clearing_falls_back_median_avg_one() {
        assert_eq!(clearing_price(&m(5.0, 0.0, 50.0, 42.0, 0.0)), 42.0);
        assert_eq!(clearing_price(&m(5.0, 0.0, 50.0, 0.0, 0.0)), 50.0);
        assert_eq!(clearing_price(&m(5.0, 0.0, 0.0, 0.0, 0.0)), 1.0);
    }

    #[test]
    fn a_thin_series_caps_an_aspirational_ask() {
        assert_eq!(clearing_price(&thin(2.0, 200.0, 15.0)), 22.5);
        assert_eq!(clearing_price(&thin(2.0, 20.0, 15.0)), 20.0);
        // A liquid book's ask is information, as with a baseline.
        assert_eq!(clearing_price(&thin(5.0, 200.0, 15.0)), 200.0);
    }

    #[test]
    fn a_thin_series_never_raises_an_ask() {
        // arcane_transposition: a launch-day 20,000p median, 10p asks.
        assert_eq!(clearing_price(&thin(2.0, 10.0, 20_000.0)), 10.0);
        assert_eq!(clearing_price(&thin(2.0, 1.0, 40.0)), 1.0);
        // A baseline outranks it.
        let both = PricedEntry {
            thin_median: 1.0,
            ..m(2.0, 14.0, 11.0, 10.0, 0.0)
        };
        assert_eq!(clearing_price(&both), 14.0);
    }

    #[test]
    fn clearing_uses_median_90d_when_now_absent() {
        assert_eq!(clearing_price(&m(54.0, 1.0, 30.0, 0.0, 38.0)), 38.0);
    }

    // ---- sellable_qty -----------------------------------------------------
    #[test]
    fn sellable_passthrough_with_zero_reserve() {
        assert_eq!(sellable_qty(5, 0, 0), 5);
        assert_eq!(sellable_qty(0, 0, 0), 0);
    }

    #[test]
    fn sellable_subtracts_reserve() {
        assert_eq!(sellable_qty(5, 1, 0), 4);
        assert_eq!(sellable_qty(5, 5, 0), 0);
    }

    #[test]
    fn sellable_clamps_at_zero() {
        assert_eq!(sellable_qty(2, 5, 0), 0);
        assert_eq!(sellable_qty(0, 3, 0), 0);
        assert_eq!(sellable_qty(3, 0, 5), 0);
    }

    #[test]
    fn sellable_leveled_and_reserve_do_not_stack() {
        assert_eq!(sellable_qty(5, 1, 2), 3); // leveled wins
        assert_eq!(sellable_qty(5, 3, 1), 2); // reserve wins
        assert_eq!(sellable_qty(4, 0, 4), 0); // all leveled
    }

    #[test]
    fn sellable_over_json_numbers_matches_the_integer_rule() {
        for (count, reserve, leveled) in [(5, 1, 2), (5, 3, 1), (4, 0, 4), (2, 5, 0), (3, 0, 5)] {
            assert_eq!(
                sellable(f64::from(count), f64::from(reserve), f64::from(leveled)),
                sellable_qty(count.into(), reserve.into(), leveled.into()) as f64
            );
        }
    }

    #[test]
    fn spares_are_every_copy_beside_a_ranked_one_else_all_but_one() {
        assert_eq!(spare_qty(4.0, Some(5.0), 0.0), 4.0);
        assert_eq!(spare_qty(4.0, Some(1.0), 0.0), 4.0);
        assert_eq!(spare_qty(4.0, None, 0.0), 3.0);
        assert_eq!(spare_qty(4.0, Some(0.0), 0.0), 3.0);
        assert_eq!(spare_qty(1.0, None, 0.0), 0.0);
        assert_eq!(spare_qty(0.0, None, 0.0), 0.0);
        assert_eq!(spare_qty(3.0, Some(5.0), 3.0), 0.0);
        assert_eq!(spare_qty(3.0, Some(5.0), 1.0), 2.0);
        assert_eq!(spare_qty(3.0, None, 1.0), 1.0);
    }

    #[test]
    fn picks_filter_rank_by_score_and_truncate() {
        let row = |score: f64| PickCandidate {
            sellable: 5.0,
            patience: false,
            hold: false,
            score,
            advised_hold: false,
            sell_now: false,
        };
        let rows = [
            row(30.0),
            row(90.0),
            PickCandidate {
                hold: true,
                ..row(500.0)
            },
            PickCandidate {
                patience: true,
                ..row(500.0)
            },
            PickCandidate {
                sellable: 0.0,
                ..row(500.0)
            },
            row(MIN_PICK_SCORE - 0.01),
            row(MIN_PICK_SCORE),
        ];
        assert_eq!(select_picks(&rows, MAX_PICKS), vec![1, 0, 6]);
        assert_eq!(select_picks(&rows, 1), vec![1]);
        assert!(select_picks(&[], MAX_PICKS).is_empty());
        // The advisor's holds are no picks, and its sell-now rows lead.
        let advised = [
            PickCandidate {
                advised_hold: true,
                ..row(500.0)
            },
            row(90.0),
            PickCandidate {
                sell_now: true,
                ..row(30.0)
            },
        ];
        assert_eq!(select_picks(&advised, MAX_PICKS), vec![2, 1]);
    }

    #[test]
    fn the_best_scores_keep_their_order() {
        assert_eq!(best_by_score(&[1.0, 9.0, 5.0, 7.0], 2), vec![1, 3]);
        assert_eq!(best_by_score(&[f64::NAN, 1.0, 2.0], 2), vec![1, 2]);
        // Ties keep the earlier row.
        assert_eq!(best_by_score(&[3.0, 3.0, 3.0], 2), vec![0, 1]);
        assert_eq!(best_by_score(&[3.0], 5), vec![0]);
        assert!(best_by_score(&[], 5).is_empty());
    }
}
