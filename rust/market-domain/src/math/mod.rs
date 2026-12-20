//! Pure market-data heuristics behind the published snapshot.
//!
//! RULES FOR THIS MODULE:
//! - No I/O, no HTTP, no clocks, nothing outside `std`. Pure functions only -
//!   that's what lets every function be pinned against the shared fixtures.
//! - Quirky semantics (ties-to-even rounding, upper-middle baseline,
//!   insertion-order tie-breaks) are part of the frozen fixtures' contract and
//!   are kept DELIBERATELY; each site says so. Changing one is a decision.
//!
//! The [`sell_priority`] submodule is the one sell score: the desktop table,
//! tray and notifications rank with it, and the pipeline scores the homepage's
//! hand-off sample with it.

pub mod sell_priority;

pub mod book_depth;
pub mod collate;

/// Wash-trade cap: WFM clamps prices at 99,999p; a daily median or max at
/// (near) the cap is manipulation, not trade.
pub const PLAT_CAP: f64 = 99_999.0;
/// A day > 50× the cleaned baseline is almost certainly faked…
pub const OUTLIER_FACTOR: f64 = 50.0;
/// …but only when the outlier is also expensive in absolute terms. A real
/// balance-patch repricing of a 1p junk item to 60p is >50× yet honest;
/// wash-trade pumps worth doing are large (Mawfish printed 300p on a 2p fish).
pub const OUTLIER_ABS_MIN: f64 = 200.0;

/// One day-row from WFM's closed-trade statistics.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StatsDay {
    pub median: f64,
    pub max_price: f64,
    pub volume: f64,
    pub avg_price: f64,
    pub subtype: Option<String>,
    /// The row's UTC day as days since 1970-01-01, `None` when the payload
    /// gave no readable date.
    pub day: Option<i64>,
    /// Tri-state, because absent and null mean different things:
    /// - `None`          - key absent: an untiered item (weapon/set/relic)
    /// - `Some(None)`    - key present but null: counts as rank-0 AND marks
    ///   the item as tiered
    /// - `Some(Some(n))` - a real rank tier
    pub mod_rank: Option<Option<i64>>,
}

/// One live order from WFM's v2 order book.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LiveOrder {
    pub platinum: f64,
    /// v2 sends the key with null on untiered items, so absent-vs-null
    /// collapse into `None` here - any `Some(rank)` marks the item tiered.
    pub rank: Option<i64>,
    pub subtype: Option<String>,
}

/// Anything that can be narrowed to one subtype tier (stats days and live
/// orders both carry a subtype, and one function narrows both).
pub trait HasSubtype {
    fn subtype(&self) -> Option<&str>;
}
impl HasSubtype for StatsDay {
    fn subtype(&self) -> Option<&str> {
        self.subtype.as_deref()
    }
}
impl HasSubtype for LiveOrder {
    fn subtype(&self) -> Option<&str> {
        self.subtype.as_deref()
    }
}

/// Keep the unranked tier of a closed-stats list.
///
/// WFM emits one row per (day, mod_rank) for mods - an unranked AND a
/// max-rank tier. Baro sells mods unranked and that's the tier players
/// resell, so stats must describe rank 0. Items without rank tiers lack the
/// key entirely, so ABSENCE OF METADATA is the only correct fallback
/// condition: an empty result here means every trade in the window was
/// max-rank, and the honest output is "no rank-0 activity" (vol 0), not
/// max-rank prices wearing a rank-0 label.
pub fn rank0_rows(rows: &[StatsDay]) -> Vec<StatsDay> {
    if rows.iter().all(|d| d.mod_rank.is_none()) {
        return rows.to_vec();
    }
    rows.iter()
        .filter(|d| matches!(d.mod_rank, Some(None) | Some(Some(0)) | None))
        .cloned()
        .collect()
}

/// Keep the unranked tier of a live order list - the order-book counterpart
/// of [`rank0_rows`], with the same honest empty fallback. (tempo_royale: a
/// rank-3 ask at 30p under a 35p rank-0 book read as "sell at 30";
/// arcane_velocity: a rank-5 buy at 160p sat next to a 7p rank-0 price.)
pub fn rank0_orders(orders: &[LiveOrder]) -> Vec<LiveOrder> {
    if orders.iter().all(|o| o.rank.is_none()) {
        return orders.to_vec();
    }
    orders
        .iter()
        .filter(|o| o.rank.unwrap_or(0) == 0)
        .cloned()
        .collect()
}

/// Exactly one ranked tier of a stats series - the max-rank counterpart of
/// [`rank0_rows`]. Players sell maxed mods and arcanes as a separate product,
/// so those rows are never blended with rank 0.
pub fn rank_rows(rows: &[StatsDay], rank: i64) -> Vec<StatsDay> {
    rows.iter()
        .filter(|d| d.mod_rank == Some(Some(rank)))
        .cloned()
        .collect()
}

/// Exactly one ranked tier of a live order list; see [`rank_rows`].
pub fn rank_orders(orders: &[LiveOrder], rank: i64) -> Vec<LiveOrder> {
    orders
        .iter()
        .filter(|o| o.rank == Some(rank))
        .cloned()
        .collect()
}

/// The single subtype tier this item's stats should describe, or `None`.
///
/// Relics have the same per-(day, subtype) duality mods have with rank: one
/// radiant day at 120p blending into 5-14p intact days fabricated a +991%
/// trend on meso_l1_relic. Prefer `intact`; for items whose subtypes don't
/// include intact (gems, fish), use the dominant-by-volume tier.
///
/// Ties resolve to the FIRST-INSERTED tier, so equal-volume tiers pick the one
/// seen first.
pub fn canonical_subtype<T: HasSubtype>(
    rows: &[T],
    volume_of: impl Fn(&T) -> f64,
) -> Option<String> {
    let mut vols: Vec<(String, f64)> = Vec::new();
    for r in rows {
        if let Some(s) = r.subtype() {
            match vols.iter_mut().find(|(k, _)| k == s) {
                Some((_, v)) => *v += volume_of(r),
                None => vols.push((s.to_string(), volume_of(r))),
            }
        }
    }
    if vols.is_empty() {
        return None;
    }
    if vols.iter().any(|(k, _)| k == "intact") {
        return Some("intact".to_string());
    }
    let mut best = vols.first()?;
    for kv in vols.iter().skip(1) {
        if kv.1 > best.1 {
            best = kv; // strictly greater → first-seen wins ties
        }
    }
    Some(best.0.clone())
}

/// Filter a list to one subtype tier (`None` pick = no-op). Rows without a
/// subtype are generic - keep them.
pub fn subtype_rows<T: HasSubtype + Clone>(rows: &[T], pick: Option<&str>) -> Vec<T> {
    match pick {
        None => rows.to_vec(),
        Some(p) => rows
            .iter()
            .filter(|r| r.subtype().unwrap_or(p) == p)
            .cloned()
            .collect(),
    }
}

/// Average of the n cheapest live asks - a depth-aware "current price".
///
/// `low_sell` alone is ONE number any account can set for free (a 1p troll
/// listing); the mean of the cheapest five is what the sell wall actually
/// looks like. 0.0 when there are no live asks. Rounded to 1 decimal with
/// ties-to-even ([`round_dp`]).
pub fn avg_lowest_asks(orders: &[LiveOrder], n: usize) -> f64 {
    let mut prices: Vec<f64> = orders
        .iter()
        .map(|o| o.platinum)
        .filter(|&p| p > 0.0)
        .collect();
    prices.sort_by(f64::total_cmp);
    prices.truncate(n);
    if prices.is_empty() {
        return 0.0;
    }
    let mean = prices.iter().sum::<f64>() / prices.len() as f64;
    (mean * 10.0).round_ties_even() / 10.0
}

/// Median: sort, odd length → middle, even length → mean of the two middles.
pub fn stat_median(values: &[f64]) -> f64 {
    let mut v = values.to_vec();
    v.sort_by(f64::total_cmp);
    let n = v.len();
    if n == 0 {
        return 0.0;
    }
    let hi = n / 2;
    if n % 2 == 1 {
        v.get(hi).copied().unwrap_or(0.0)
    } else {
        // Even n >= 2, so hi >= 1 and saturating_sub is exact here.
        let lo = hi.saturating_sub(1);
        (v.get(lo).copied().unwrap_or(0.0) + v.get(hi).copied().unwrap_or(0.0)) / 2.0
    }
}

/// Days a selling flood is measured against: the calendar days before the two
/// that `volume_48h` covers, so the flood does not raise its own baseline.
pub const BASELINE_VOLUME_DAYS: i64 = 28;

/// Mean daily volume over the [`BASELINE_VOLUME_DAYS`] calendar days before
/// yesterday and `today` (UTC day numbers, see [`StatsDay::day`]). WFM leaves
/// days without trades out of the series, so they count as zero here: a mean
/// over the rows alone read a relic trading 20 days in 90 as nine times busier
/// than it is. `0` (unknown) when the rows carry no dates, or when the series
/// starts too late to cover half the window (a new item has no normal yet).
pub fn baseline_daily_volume(nineties: &[StatsDay], today: i64) -> f64 {
    let end = today - 1;
    let start = end - BASELINE_VOLUME_DAYS;
    let dated = || {
        nineties
            .iter()
            .filter_map(|d| d.day.map(|day| (day, d.volume)))
    };
    let Some(first) = dated().map(|(day, _)| day).min() else {
        return 0.0;
    };
    if first > start + BASELINE_VOLUME_DAYS / 2 {
        return 0.0;
    }
    let sum: f64 = dated()
        .filter(|(day, _)| (start..end).contains(day))
        .map(|(_, volume)| volume)
        .sum();
    sum / BASELINE_VOLUME_DAYS as f64
}

/// Trading days a 90-day series needs before its medians count as a baseline.
/// The median of three daily medians outvotes one outlier day; the median of
/// two is their mean, and one day is only itself. A launch-day arcane closed
/// one 20,000p trade against 10p asks: with that day as its baseline, the
/// average kept 20000 and the clearing price read the real asks as troll
/// undercuts. WFM writes a row only for a day with a trade, so three days are
/// at least three trades.
pub const MIN_BASELINE_DAYS: usize = 3;

/// `(median_now, median_90d, medians_7d, donch_top, donch_bot)` from an
/// already tier-narrowed, poison-filtered 90-day series.
///
/// median_now = the latest day's median - "what it trades at today".
/// median_90d = the median OF the daily medians - the 90-day baseline.
/// The band is recomputed from the filtered daily medians, not WFM's
/// precomputed donch values - those still reflect a cap-pinned day even
/// after we drop it from the series.
///
/// A series with fewer than [`MIN_BASELINE_DAYS`] priced days has no
/// baseline: the medians and the band are 0, as for an empty series, so every
/// reader (the average's outlier filter, [`clamp_avg`], the clearing price's
/// troll-undercut test) takes its no-median path. `medians_7d` is kept.
pub fn series_stats(nineties: &[StatsDay]) -> (f64, f64, Vec<f64>, f64, f64) {
    let daily: Vec<f64> = nineties.iter().map(|d| d.median).collect();
    let medians_7d: Vec<f64> = daily.iter().rev().take(7).rev().copied().collect();
    if daily.iter().filter(|&&m| m > 0.0).count() < MIN_BASELINE_DAYS {
        return (0.0, 0.0, medians_7d, 0.0, 0.0);
    }
    let median_now = nineties.last().map(|d| d.median).unwrap_or(0.0);
    let nonzero: Vec<f64> = daily.iter().copied().filter(|&m| m > 0.0).collect();
    let median_90d = if nonzero.is_empty() {
        median_now
    } else {
        stat_median(&nonzero)
    };
    let band: &[f64] = if nonzero.is_empty() {
        &[median_now]
    } else {
        &nonzero
    };
    let top = band.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let bot = band.iter().copied().fold(f64::INFINITY, f64::min);
    (median_now, median_90d, medians_7d, top, bot)
}

/// The median of a series too short for a baseline: the median of its one or
/// two priced days' medians, and 0 for an empty series or one that has a
/// baseline ([`series_stats`]). It is evidence only against a higher ask -
/// [`sell_priority::clearing_price`] lets it cap an aspirational ask on a thin
/// book and never raise a price - because one of those days may be a
/// launch-day outlier.
pub fn thin_median(nineties: &[StatsDay]) -> f64 {
    let priced: Vec<f64> = nineties
        .iter()
        .map(|d| d.median)
        .filter(|&m| m > 0.0)
        .collect();
    if priced.is_empty() || priced.len() >= MIN_BASELINE_DAYS {
        return 0.0;
    }
    stat_median(&priced)
}

/// Strip wash-trade / cap-pinned daily rows from a closed-stats list.
///
/// When the cap filter removes EVERYTHING, the item's only activity is
/// manipulation - return the empty list so volume sums to 0 (an earlier
/// `or rows` fallback handed the fabricated 99,999p average back in exactly
/// that case). The baseline is `meds[len / 2]` - the UPPER middle of the sorted
/// positive medians, not [`stat_median`]; the fixtures pin it.
pub fn drop_poisoned_rows(rows: &[StatsDay]) -> Vec<StatsDay> {
    let clean: Vec<StatsDay> = rows
        .iter()
        .filter(|d| d.median < PLAT_CAP * 0.9 && d.max_price < PLAT_CAP * 0.9)
        .cloned()
        .collect();
    let mut meds: Vec<f64> = clean
        .iter()
        .map(|d| d.median)
        .filter(|&m| m > 0.0)
        .collect();
    meds.sort_by(f64::total_cmp);
    if let Some(&baseline) = meds.get(meds.len() / 2) {
        if baseline > 0.0 {
            return clean
                .into_iter()
                .filter(|d| d.median <= baseline * OUTLIER_FACTOR || d.median < OUTLIER_ABS_MIN)
                .collect();
        }
    }
    clean
}

/// 48h volume-weighted average with the outlier clamp. `vol` stays the
/// honest closed-trade count elsewhere, but a single fat-finger/scam sale on
/// a thin item otherwise sets `avg` arbitrarily (deimos_heart_scene: one
/// 500p sale against a 9p 90d median read avg=500). Weight only day-rows
/// whose avg_price sits within 3× of the 90d baseline median; if every trade
/// in the window was an outlier, fall back to that median.
///
/// A new item has no 90-day baseline yet (see [`MIN_BASELINE_DAYS`]), so a
/// window of at least [`MIN_SELF_BASELINE_TRADES`] trades is its own
/// baseline: the volume-weighted median of its day-rows, which one outlier
/// day cannot move while the other days outweigh it. A thinner window has no
/// majority to trust, so it is averaged unfiltered and [`clamp_avg`] bounds
/// it by the live book.
pub fn weighted_avg_48h(recent: &[StatsDay], median_90d: f64) -> f64 {
    let baseline = if median_90d > 0.0 {
        median_90d
    } else {
        let trades: f64 = recent
            .iter()
            .filter(|d| d.avg_price > 0.0)
            .map(|d| d.volume.max(0.0))
            .sum();
        if trades >= MIN_SELF_BASELINE_TRADES {
            weighted_median_price(recent)
        } else {
            0.0
        }
    };
    let sane: Vec<&StatsDay> = if baseline > 0.0 {
        recent
            .iter()
            .filter(|d| d.avg_price >= baseline / 3.0 && d.avg_price <= baseline * 3.0)
            .collect()
    } else {
        recent.iter().collect()
    };
    let sane_vol: f64 = sane.iter().map(|d| d.volume).sum();
    if sane_vol > 0.0 {
        sane.iter().map(|d| d.avg_price * d.volume).sum::<f64>() / sane_vol
    } else if baseline > 0.0 {
        baseline
    } else {
        0.0
    }
}

/// The 48-hour price a real move left behind, or 0 when there was none.
///
/// [`weighted_avg_48h`] drops every day priced outside 3x of the 90-day
/// median as a fat-finger or scam sale. A real crash or spike trips the same
/// filter: in December 2026 Caustic Scope traded about 1,400 times in 48
/// hours near 10p and was published at its 60p median. So when at least
/// [`MIN_MOVE_TRADES`] trades sit outside the band, the window is
/// priced against its own volume-weighted median, and a price that stays
/// outside the band is the move. Trades alone are cheap to fake, so the
/// price only stands once the live book agrees ([`book_confirms_move`]).
pub fn moved_price_48h(recent: &[StatsDay], median_90d: f64) -> f64 {
    if median_90d <= 0.0 {
        return 0.0;
    }
    let in_band = |price: f64| price >= median_90d / 3.0 && price <= median_90d * 3.0;
    let outside: f64 = recent
        .iter()
        .filter(|d| d.avg_price > 0.0 && !in_band(d.avg_price))
        .map(|d| d.volume.max(0.0))
        .sum();
    // A window split between two prices far apart has no majority to price it.
    if outside < MIN_MOVE_TRADES || weighted_median_price(recent) <= 0.0 {
        return 0.0;
    }
    let moved = weighted_avg_48h(recent, 0.0);
    if moved > 0.0 && !in_band(moved) {
        moved
    } else {
        0.0
    }
}

/// Trades outside the 90-day band a 48-hour window needs before it can be a
/// move rather than stray sales. Closed trades can be staged between two
/// accounts, so a handful proves little; the real moves seen live had
/// hundreds of trades.
pub const MIN_MOVE_TRADES: f64 = 10.0;

/// Live asks a book needs before it can confirm a move.
pub const MIN_CONFIRMING_ASKS: usize = 5;

/// Whether the live book backs a 48-hour price outside 3x of the 90-day
/// median: the median of the five cheapest asks (the third cheapest) has
/// left the band on the same side, and the price sits within 3x of it. One
/// ask is free to post, so a lone troll listing can neither fake a crash nor,
/// undercutting a real spike, veto one; a book that rose to 42p does not
/// back a 500p sale. `asks` are the tier's live sell prices, any order.
pub fn book_confirms_move(price: f64, median_90d: f64, asks: &[f64]) -> bool {
    if median_90d <= 0.0 || price <= 0.0 {
        return false;
    }
    let mut cheapest: Vec<f64> = asks.iter().copied().filter(|a| *a > 0.0).collect();
    if cheapest.len() < MIN_CONFIRMING_ASKS {
        return false;
    }
    cheapest.sort_by(f64::total_cmp);
    let Some(&typical) = cheapest.get(2) else {
        return false;
    };
    let (floor, ceiling) = (median_90d / 3.0, median_90d * 3.0);
    if price < typical / 3.0 || price > typical * 3.0 {
        return false;
    }
    (price < floor && typical < floor) || (price > ceiling && typical > ceiling)
}

/// Whether a published 48h `avg` is in fact the 90-day median: with no trade
/// in the window [`weighted_avg_48h`] has nothing to weight and returns the
/// median, so a price beside a 48h volume of zero is that median, and the
/// player is told so. A window whose every trade was an outlier also falls
/// back, but its volume is not zero, so it still reads as the 48h average.
pub fn avg_is_90d_median(avg: f64, volume_48h: f64) -> bool {
    avg > 0.0 && volume_48h == 0.0
}

/// Trades a 48-hour window needs before, without a 90-day baseline, it is
/// its own baseline. With two, the "median" is one of a pair and the filter
/// then deletes the other: a 300p sale beside a 1p transfer published 1p.
pub const MIN_SELF_BASELINE_TRADES: f64 = 3.0;

/// The volume-weighted median of the rows' prices; on an exact half split,
/// the midpoint of the two prices either side, so neither half wins by its
/// sort position. A split whose two sides are more than 3x apart has no
/// majority: 2 trades at 10p and 2 at 100p have a 55p midpoint, whose 3x
/// filter would keep the 100p half alone. 0 then, as when no row has both a
/// price and a volume, and the window is averaged unfiltered.
fn weighted_median_price(rows: &[StatsDay]) -> f64 {
    let mut priced: Vec<(f64, f64)> = rows
        .iter()
        .filter(|d| d.avg_price > 0.0 && d.volume > 0.0)
        .map(|d| (d.avg_price, d.volume))
        .collect();
    priced.sort_by(|a, b| a.0.total_cmp(&b.0));
    let half = priced.iter().map(|p| p.1).sum::<f64>() / 2.0;
    let mut seen = 0.0;
    let mut rows = priced.iter().peekable();
    while let Some(&(price, volume)) = rows.next() {
        seen += volume;
        if seen < half {
            continue;
        }
        if seen > half {
            return price;
        }
        return match rows.peek() {
            Some(&&(next, _)) if next > price * 3.0 => 0.0,
            Some(&&(next, _)) => (price + next) / 2.0,
            None => price,
        };
    }
    0.0
}

/// Rebuild-path weighted-avg clamp: when a stored 48h avg falls outside 3× of
/// the 90d baseline median, quote the median instead, unless the scan found
/// the live book confirming the move (`moved`, see [`book_confirms_move`]).
/// avg 0 (no recent trades) stays 0.
///
/// Without a 90-day baseline the lowest live ask is the only other evidence,
/// so the average is held within 3× of it either way: one 20,000p trade on a
/// launch-day arcane with a 10p ask otherwise published avg 20000, and a lone
/// 1p transfer would prefill a 1p listing under the "48-hour average" price
/// rule. The bound is continuous, so a small move in trades never makes the
/// shown average jump. With no ask either, the average stands as traded.
pub fn clamp_avg(avg: f64, median_90d: f64, low_sell: f64, moved: bool) -> f64 {
    if median_90d <= 0.0 {
        return if avg > 0.0 && low_sell > 0.0 {
            avg.clamp(low_sell / 3.0, low_sell * 3.0)
        } else {
            avg
        };
    }
    if avg > 0.0 && !(median_90d / 3.0 <= avg && avg <= median_90d * 3.0) && !moved {
        median_90d
    } else {
        avg
    }
}

/// The price the ask means are held near by [`clamp_low5`] and
/// [`clamp_low20`]: the 90-day median, unless the live book confirmed a
/// move. Then the median is the price the item left behind, and holding the
/// asks to it would undo the move: Arcane Deflection rose from 2p to about
/// 10p and its "five cheapest asks" read 2p with no ask under 4p.
pub fn ask_baseline(avg: f64, median_90d: f64, moved: bool) -> f64 {
    if moved {
        avg
    } else {
        median_90d
    }
}

/// Rebuild-path mirror of `_clamp_low5`: on a thin/steep book one cheap ask
/// sets low_sell while the next asks cliff upward, so the 5-ask mean
/// overstates. Clamp the HIGH side to the baseline ([`ask_baseline`]); the
/// cliff test (`low_sell <= baseline*3`) leaves an across-the-board rise past
/// the baseline untouched. The clamped value never drops below the cheapest
/// ask: no five asks can average less than it, and after a confirmed move
/// the cliff test always passes, so a cliff above 15p asks on a 10p move
/// would otherwise quote 10p and flag every live 15p listing as overpriced.
pub fn clamp_low5(low5: f64, baseline: f64, low_sell: f64) -> f64 {
    if low5 > 0.0 && baseline > 0.0 && low5 > baseline * 3.0 && low_sell <= baseline * 3.0 {
        baseline.max(low_sell)
    } else {
        low5
    }
}

/// The 20-ask mean gets the same cliff clamp. A deep book crosses the 3×
/// line far more often than a 5-ask one, and the clamp can then land on the
/// cheapest ask while the 5-ask mean sits above it. A mean of more asks can
/// never honestly be lower than the mean of fewer, so the clamped value is
/// floored at the (already clamped) 5-ask mean.
pub fn clamp_low20(low20: f64, low5: f64, baseline: f64, low_sell: f64) -> f64 {
    clamp_low5(low20, baseline, low_sell).max(low5)
}

/// Highest live buy price, or 0 when there are no buys.
pub fn top_buy(buys: &[LiveOrder]) -> f64 {
    buys.iter()
        .map(|o| o.platinum)
        .reduce(f64::max)
        .unwrap_or(0.0)
}

/// Lowest live sell price, or 0 when there are no sells.
pub fn low_sell(sells: &[LiveOrder]) -> f64 {
    sells
        .iter()
        .map(|o| o.platinum)
        .reduce(f64::min)
        .unwrap_or(0.0)
}

/// Bid/ask spread when both sides exist. A zero on either
/// side (no book) yields 0, not a negative "spread" against a phantom price.
pub fn spread(low_sell: f64, top_buy: f64) -> f64 {
    if low_sell != 0.0 && top_buy != 0.0 {
        low_sell - top_buy
    } else {
        0.0
    }
}

/// Live buy/sell pressure ratio. With sellers present it's `buys / sells`;
/// with buyers but no sellers it reports very high demand pressure
/// (`buys * 10`), an arbitrary boost for "no competition". No sellers AND no
/// buyers → 0.
pub fn demand_ratio(buys: usize, sells: usize) -> f64 {
    if sells > 0 {
        buys as f64 / sells as f64
    } else {
        buys as f64 * 10.0
    }
}

/// The composite "worth farming right now" score - the SCORE() at the bottom
/// of `analyze_item`: `volume_48h * avg_price_48h * (1 + ratio)`.
pub fn score(volume_48h: f64, avg_price_48h: f64, ratio: f64) -> f64 {
    volume_48h * avg_price_48h * (1.0 + ratio)
}

/// Round half to EVEN (banker's rounding) on the *true* value of the float. A naive `(x * 10^dp).round_ties_even()` would
/// diverge whenever the scaling multiply lands the value exactly on a tie the
/// unscaled value wasn't on (2.675 → 267.5 would round up to 2.68; the true
/// value 2.67499… keeps 2.67). Rust's `{:.dp}` formatter is correctly rounded
/// to the true value with ties-to-even, so a round trip through it is exact
/// across the pipeline's value range. Non-finite
/// passes through unchanged.
pub fn round_dp(x: f64, dp: usize) -> f64 {
    if !x.is_finite() {
        return x;
    }
    format!("{x:.dp$}").parse().unwrap_or(x)
}

#[cfg(test)]
mod tests {
    use super::*;
    use sell_priority::PricedEntry;

    // Fixture helpers: minimal StatsDay rows for the heuristic tests below.
    #[test]
    fn statistical_median_handles_empty_odd_even_and_unsorted_input() {
        assert_eq!(stat_median(&[]), 0.0);
        assert_eq!(stat_median(&[9.0]), 9.0);
        assert_eq!(stat_median(&[9.0, -4.0, 3.0]), 3.0);
        assert_eq!(stat_median(&[8.0, -4.0, 2.0, 2.0]), 2.0);
        assert_eq!(stat_median(&[2.0, 8.0]), 5.0);
    }

    fn day(median: f64) -> StatsDay {
        StatsDay {
            median,
            ..Default::default()
        }
    }
    fn day_rank(median: f64, rank: Option<Option<i64>>) -> StatsDay {
        StatsDay {
            median,
            mod_rank: rank,
            ..Default::default()
        }
    }
    fn day_sub(median: f64, volume: f64, subtype: &str) -> StatsDay {
        StatsDay {
            median,
            volume,
            subtype: Some(subtype.into()),
            ..Default::default()
        }
    }
    fn ask(platinum: f64) -> LiveOrder {
        LiveOrder {
            platinum,
            ..Default::default()
        }
    }
    fn ask_rank(platinum: f64, rank: Option<i64>) -> LiveOrder {
        LiveOrder {
            platinum,
            rank,
            ..Default::default()
        }
    }

    // ---- drop_poisoned_rows -------------------------------------------
    #[test]
    fn poison_drops_cap_pinned_median() {
        let rows = [day(1.0), day(PLAT_CAP)];
        assert_eq!(drop_poisoned_rows(&rows), vec![rows[0].clone()]);
    }

    #[test]
    fn poison_drops_cap_pinned_max_price_even_with_sane_median() {
        let bad = StatsDay {
            median: 12.0,
            max_price: PLAT_CAP,
            ..Default::default()
        };
        let rows = [day(10.0), bad];
        assert_eq!(drop_poisoned_rows(&rows), vec![rows[0].clone()]);
    }

    #[test]
    fn poison_drops_extreme_outlier_vs_baseline() {
        let rows = [day(1.0), day(1.0), day(1.0), day(300.0)];
        assert_eq!(drop_poisoned_rows(&rows), rows[..3].to_vec());
    }

    #[test]
    fn poison_keeps_cheap_outliers_below_absolute_floor() {
        // A real balance-patch repricing (1p junk → 60p) is >50x but honest.
        let rows = [day(1.0), day(1.0), day(1.0), day(60.0)];
        assert_eq!(drop_poisoned_rows(&rows), rows.to_vec());
    }

    #[test]
    fn poison_keeps_legit_spike_below_factor() {
        let rows = [day(10.0), day(12.0), day(400.0)];
        assert_eq!(drop_poisoned_rows(&rows), rows.to_vec()); // 400 < 50x baseline(12)
    }

    #[test]
    fn poison_returns_empty_when_everything_is_manipulated() {
        // The Goopolla regression: pure wash-trade series must yield vol 0.
        let rows = [day(PLAT_CAP), day(PLAT_CAP)];
        assert_eq!(drop_poisoned_rows(&rows), vec![]);
    }

    #[test]
    fn poison_empty_input_is_empty() {
        assert_eq!(drop_poisoned_rows(&[]), vec![]);
    }

    // ---- rank0_rows ----------------------------------------------------
    #[test]
    fn rank0_passthrough_when_no_rank_metadata() {
        let rows = [day(10.0), day(12.0)];
        assert_eq!(rank0_rows(&rows), rows.to_vec());
    }

    #[test]
    fn rank0_filters_max_rank_tier() {
        let rows = [
            day_rank(60.0, Some(Some(0))),
            day_rank(160.0, Some(Some(10))),
        ];
        assert_eq!(rank0_rows(&rows), vec![rows[0].clone()]);
    }

    #[test]
    fn rank0_all_max_rank_returns_empty_not_inflated() {
        // The Primed-mod regression: only-max-rank window = "no rank-0
        // activity", not max-rank prices wearing a rank-0 label.
        let rows = [
            day_rank(160.0, Some(Some(10))),
            day_rank(179.0, Some(Some(10))),
        ];
        assert_eq!(rank0_rows(&rows), vec![]);
    }

    #[test]
    fn rank0_treats_null_rank_as_unranked() {
        let rows = [day_rank(60.0, Some(None)), day_rank(160.0, Some(Some(10)))];
        assert_eq!(rank0_rows(&rows), vec![rows[0].clone()]);
    }

    // ---- rank0_orders --------------------------------------------------
    #[test]
    fn rank_tiers_keep_only_the_named_rank() {
        let book = [
            ask_rank(30.0, Some(3)),
            ask_rank(35.0, Some(0)),
            ask_rank(120.0, Some(5)),
            ask(9.0),
        ];
        assert_eq!(rank_orders(&book, 5), vec![ask_rank(120.0, Some(5))]);
        let days = [
            day_rank(40.0, Some(Some(5))),
            day_rank(8.0, Some(None)),
            day_rank(8.0, None),
            day_rank(20.0, Some(Some(3))),
        ];
        assert_eq!(rank_rows(&days, 5), vec![day_rank(40.0, Some(Some(5)))]);
    }

    #[test]
    fn rank0_orders_drops_ranked_tiers() {
        let book = [
            ask_rank(30.0, Some(3)),
            ask_rank(35.0, Some(0)),
            ask_rank(40.0, Some(0)),
        ];
        let kept: Vec<f64> = rank0_orders(&book).iter().map(|o| o.platinum).collect();
        assert_eq!(kept, vec![35.0, 40.0]);
    }

    #[test]
    fn rank0_orders_keeps_untiered_items_whole() {
        let book = [ask(10.0), ask(12.0), ask(15.0)];
        assert_eq!(rank0_orders(&book), book.to_vec());
    }

    #[test]
    fn rank0_orders_all_maxed_means_empty_not_maxed_prices() {
        let book = [ask_rank(120.0, Some(5)), ask_rank(140.0, Some(5))];
        assert_eq!(rank0_orders(&book), vec![]);
    }

    // ---- canonical_subtype / subtype_rows -------------------------------
    #[test]
    fn subtype_none_for_untiered_items() {
        let rows = [day(10.0), day(12.0)];
        assert_eq!(canonical_subtype(&rows, |d| d.volume), None);
        assert_eq!(subtype_rows(&rows, None), rows.to_vec());
    }

    #[test]
    fn subtype_prefers_intact_for_relics() {
        // meso_l1_relic regression: one radiant day at 120p must not blend
        // into the intact baseline.
        let rows = [
            day_sub(5.0, 2.0, "intact"),
            day_sub(14.0, 18.0, "intact"),
            day_sub(120.0, 12.0, "radiant"),
        ];
        let pick = canonical_subtype(&rows, |d| d.volume);
        assert_eq!(pick.as_deref(), Some("intact"));
        assert_eq!(subtype_rows(&rows, pick.as_deref()), rows[..2].to_vec());
    }

    #[test]
    fn subtype_falls_back_to_dominant_volume_without_intact() {
        let rows = [day_sub(3.0, 40.0, "raw"), day_sub(9.0, 2.0, "cut")];
        assert_eq!(
            canonical_subtype(&rows, |d| d.volume).as_deref(),
            Some("raw")
        );
    }

    #[test]
    fn subtype_tie_resolves_to_first_seen() {
        let rows = [day_sub(3.0, 10.0, "raw"), day_sub(9.0, 10.0, "cut")];
        assert_eq!(
            canonical_subtype(&rows, |d| d.volume).as_deref(),
            Some("raw")
        );
    }

    #[test]
    fn subtype_keeps_generic_rows_under_a_pick() {
        let rows = [day_sub(5.0, 0.0, "intact"), day(6.0)];
        assert_eq!(subtype_rows(&rows, Some("intact")), rows.to_vec());
    }

    // ---- avg_lowest_asks -------------------------------------------------
    #[test]
    fn avg_lowest_asks_takes_cheapest_n() {
        let orders: Vec<LiveOrder> = [30.0, 12.0, 50.0, 14.0, 11.0, 200.0, 13.0]
            .iter()
            .map(|&p| ask(p))
            .collect();
        assert_eq!(avg_lowest_asks(&orders, 5), 16.0); // 11,12,13,14,30
    }

    #[test]
    fn avg_lowest_asks_dilutes_a_single_troll_listing() {
        let mut orders = vec![ask(1.0)];
        orders.extend(std::iter::repeat_with(|| ask(38.0)).take(6));
        assert_eq!(avg_lowest_asks(&orders, 5), 30.6); // (1 + 38*4) / 5
    }

    #[test]
    fn avg_lowest_asks_handles_thin_and_empty_books() {
        assert_eq!(avg_lowest_asks(&[ask(20.0), ask(24.0)], 5), 22.0);
        assert_eq!(avg_lowest_asks(&[], 5), 0.0);
        assert_eq!(avg_lowest_asks(&[ask(0.0)], 5), 0.0);
    }

    #[test]
    fn avg_lowest_asks_rounds_ties_to_even() {
        // mean 2.25 (exactly representable) → 2.2 under ties-to-even.
        assert_eq!(avg_lowest_asks(&[ask(2.0), ask(2.5)], 5), 2.2);
    }

    // ---- series_stats ------------------------------------------------------
    #[test]
    fn series_stats_empty() {
        assert_eq!(series_stats(&[]), (0.0, 0.0, vec![], 0.0, 0.0));
    }

    #[test]
    fn series_stats_splits_now_from_baseline_and_recomputes_band() {
        let rows: Vec<StatsDay> = [10.0, 12.0, 8.0, 14.0, 11.0]
            .iter()
            .map(|&m| day(m))
            .collect();
        let (now, base, sevens, top, bot) = series_stats(&rows);
        assert_eq!(now, 11.0); // latest day, not the baseline
        assert_eq!(base, 11.0); // median of [8,10,11,12,14]
        assert_eq!(sevens, vec![10.0, 12.0, 8.0, 14.0, 11.0]);
        assert_eq!((top, bot), (14.0, 8.0)); // from the series, not WFM's donch
    }

    #[test]
    fn series_stats_ignores_zero_median_days_in_baseline() {
        let rows = [day(0.0), day(10.0), day(20.0), day(30.0), day(40.0)];
        let (now, base, _, top, bot) = series_stats(&rows);
        assert_eq!(now, 40.0);
        assert_eq!(base, 25.0); // even-length median: mean of the two middles
        assert_eq!((top, bot), (40.0, 10.0));
    }

    #[test]
    fn series_stats_needs_three_priced_days_for_a_baseline() {
        // arcane_transposition: its launch day closed one 20,000p trade.
        let one = [day(20_000.0)];
        assert_eq!(series_stats(&one), (0.0, 0.0, vec![20_000.0], 0.0, 0.0));
        // Two days are still their mean; a zero-median day does not count.
        let two = [day(0.0), day(20_000.0), day(10.0)];
        assert_eq!(
            series_stats(&two),
            (0.0, 0.0, vec![0.0, 20_000.0, 10.0], 0.0, 0.0)
        );
        let three = [day(20_000.0), day(10.0), day(12.0)];
        let (now, base, _, top, bot) = series_stats(&three);
        assert_eq!((now, base, top, bot), (12.0, 12.0, 20_000.0, 10.0));
    }

    // ---- weighted_avg_48h ------------------------------------------------
    #[test]
    fn weighted_avg_ignores_outlier_days() {
        // deimos_heart_scene: one 500p sale against a 9p baseline.
        let recent = [
            StatsDay {
                avg_price: 500.0,
                volume: 1.0,
                ..Default::default()
            },
            StatsDay {
                avg_price: 10.0,
                volume: 4.0,
                ..Default::default()
            },
        ];
        assert_eq!(weighted_avg_48h(&recent, 9.0), 10.0);
    }

    #[test]
    fn a_window_mostly_outside_the_band_is_a_move_once_the_book_follows() {
        let day = |avg_price: f64, volume: f64| StatsDay {
            avg_price,
            volume,
            ..Default::default()
        };
        // A crash from a 60p median to ~10p over most of the window.
        let crash = [day(10.0, 800.0), day(11.0, 740.0), day(60.0, 20.0)];
        assert_eq!(weighted_avg_48h(&crash, 60.0), 60.0);
        let moved = moved_price_48h(&crash, 60.0);
        assert!((moved - 10.48).abs() < 0.01, "{moved}");
        // A few stray sales are not a move, however far off.
        assert_eq!(moved_price_48h(&[day(1000.0, 9.0)], 60.0), 0.0);
        // Nor is a window split between two prices with no majority.
        assert_eq!(
            moved_price_48h(&[day(60.0, 10.0), day(1000.0, 10.0)], 60.0),
            0.0
        );
        // Nor is a minority of the window, nor any window without a baseline.
        assert_eq!(
            moved_price_48h(&[day(10.0, 5.0), day(60.0, 5.0)], 60.0),
            0.0
        );
        assert_eq!(moved_price_48h(&crash, 0.0), 0.0);

        assert!(book_confirms_move(10.0, 60.0, &[7.0, 8.0, 9.0, 10.0, 12.0]));
        assert!(book_confirms_move(
            200.0,
            60.0,
            &[190.0, 200.0, 205.0, 210.0, 220.0]
        ));
        // One troll ask neither fakes a crash nor vetoes a real spike.
        assert!(!book_confirms_move(
            10.0,
            60.0,
            &[1.0, 55.0, 58.0, 60.0, 62.0]
        ));
        assert!(book_confirms_move(
            9.5,
            2.0,
            &[4.0, 9.0, 10.0, 10.0, 11.0, 12.0]
        ));
        // A book on the other side, too thin a book, or none.
        assert!(!book_confirms_move(
            200.0,
            60.0,
            &[7.0, 8.0, 9.0, 10.0, 12.0]
        ));
        assert!(!book_confirms_move(8.0, 60.0, &[8.0]));
        assert!(!book_confirms_move(8.0, 60.0, &[8.0, 8.0, 8.0, 8.0]));
        assert!(!book_confirms_move(10.0, 60.0, &[]));
        // The book rose, but nowhere near the price.
        assert!(!book_confirms_move(
            500.0,
            9.0,
            &[40.0, 42.0, 42.0, 43.0, 45.0]
        ));
        assert_eq!(clamp_avg(10.0, 60.0, 7.0, true), 10.0);
        assert_eq!(clamp_avg(10.0, 60.0, 55.0, false), 60.0);
    }

    #[test]
    fn an_avg_with_no_trade_in_the_window_is_the_90_day_median() {
        let avg = weighted_avg_48h(&[], 9.0);
        assert_eq!(avg, 9.0);
        assert!(avg_is_90d_median(avg, 0.0));
        assert!(!avg_is_90d_median(10.0, 4.0));
        // No median either: nothing is priced, so nothing is marked.
        assert!(!avg_is_90d_median(weighted_avg_48h(&[], 0.0), 0.0));
    }

    #[test]
    fn weighted_avg_falls_back_to_median_when_all_outliers() {
        let recent = [StatsDay {
            avg_price: 500.0,
            volume: 1.0,
            ..Default::default()
        }];
        assert_eq!(weighted_avg_48h(&recent, 9.0), 9.0);
    }

    #[test]
    fn weighted_avg_without_a_baseline_splits_an_even_pair_at_the_midpoint() {
        // 100p and 350p with equal volume: the lower price as the median
        // would have filtered the 350p trades out and published 100.
        let recent = [
            StatsDay {
                avg_price: 350.0,
                volume: 2.0,
                ..Default::default()
            },
            StatsDay {
                avg_price: 100.0,
                volume: 2.0,
                ..Default::default()
            },
        ];
        assert_eq!(weighted_avg_48h(&recent, 0.0), 225.0);
    }

    #[test]
    fn weighted_avg_without_a_baseline_keeps_both_halves_of_a_wide_split() {
        // 2 trades at 10p and 2 at 100p: a 55p midpoint would filter out the
        // 10p half and publish 100 for an item asked at 12.
        let recent = [
            StatsDay {
                avg_price: 100.0,
                volume: 2.0,
                ..Default::default()
            },
            StatsDay {
                avg_price: 10.0,
                volume: 2.0,
                ..Default::default()
            },
        ];
        assert_eq!(weighted_avg_48h(&recent, 0.0), 55.0);
    }

    #[test]
    fn weighted_avg_without_a_baseline_does_not_filter_a_thin_window() {
        // One 300p sale and one 1p transfer: two trades are no majority, so
        // both stand and clamp_avg bounds the result by the live ask.
        let recent = [
            StatsDay {
                avg_price: 300.0,
                volume: 1.0,
                ..Default::default()
            },
            StatsDay {
                avg_price: 1.0,
                volume: 1.0,
                ..Default::default()
            },
        ];
        let avg = weighted_avg_48h(&recent, 0.0);
        assert_eq!(avg, 150.5);
        assert_eq!(clamp_avg(avg, 0.0, 250.0, false), 150.5);
        assert_eq!(clamp_avg(1.0, 0.0, 250.0, false), 250.0 / 3.0);
    }

    #[test]
    fn weighted_avg_no_baseline_keeps_rows_near_their_median() {
        let recent = [
            StatsDay {
                avg_price: 10.0,
                volume: 1.0,
                ..Default::default()
            },
            StatsDay {
                avg_price: 20.0,
                volume: 3.0,
                ..Default::default()
            },
        ];
        assert_eq!(weighted_avg_48h(&recent, 0.0), 17.5);
    }

    // ---- clamp_avg / clamp_low5 -------------------------------------------
    #[test]
    fn clamp_avg_pulls_high_outlier_to_median() {
        assert_eq!(clamp_avg(500.0, 9.0, 0.0, false), 9.0);
    }

    #[test]
    fn clamp_avg_pulls_low_outlier_up_to_median() {
        assert_eq!(clamp_avg(26.0, 80.0, 0.0, false), 80.0);
    }

    #[test]
    fn clamp_avg_leaves_in_range_value_untouched() {
        assert_eq!(clamp_avg(12.0, 9.0, 0.0, false), 12.0);
        assert_eq!(clamp_avg(27.0, 9.0, 0.0, false), 27.0); // exactly 3x
    }

    #[test]
    fn clamp_avg_keeps_zero_and_handles_missing_median() {
        assert_eq!(clamp_avg(0.0, 9.0, 0.0, false), 0.0);
        assert_eq!(clamp_avg(500.0, 0.0, 0.0, false), 500.0);
    }

    #[test]
    fn clamp_avg_without_a_baseline_checks_the_live_ask() {
        // arcane_transposition at launch: one 20,000p trade, a 10p ask.
        assert_eq!(clamp_avg(20_000.0, 0.0, 10.0, false), 30.0);
        // Continuous at the line: no jump from 30 to the ask.
        assert_eq!(clamp_avg(30.0, 0.0, 10.0, false), 30.0);
        assert_eq!(clamp_avg(31.0, 0.0, 10.0, false), 30.0);
        assert_eq!(clamp_avg(4.0, 0.0, 10.0, false), 4.0);
        assert_eq!(clamp_avg(2.0, 0.0, 9.0, false), 3.0);
        // No trades stays unknown; no ask leaves nothing to check against.
        assert_eq!(clamp_avg(0.0, 0.0, 10.0, false), 0.0);
        assert_eq!(clamp_avg(20_000.0, 0.0, 0.0, false), 20_000.0);
        // The baseline still decides when there is one.
        assert_eq!(clamp_avg(20_000.0, 9.0, 10.0, false), 9.0);
    }

    fn priced(vol: f64, low_sell: f64, avg: f64, nineties: &[StatsDay]) -> PricedEntry {
        let (median_now, median_90d, _, _, _) = series_stats(nineties);
        PricedEntry {
            vol,
            low_sell,
            avg: clamp_avg(avg, median_90d, low_sell, false),
            median_now,
            median_90d,
            thin_median: thin_median(nineties),
        }
    }

    #[test]
    fn a_thin_series_still_caps_an_aspirational_ask() {
        // Day 2 of a new item: launch day traded at 15p, two trades in the
        // window, and the only ask is an aspirational 200p.
        let nineties = [StatsDay {
            median: 15.0,
            avg_price: 15.0,
            max_price: 15.0,
            volume: 2.0,
            ..Default::default()
        }];
        let recent = [StatsDay {
            avg_price: 15.0,
            volume: 2.0,
            ..Default::default()
        }];
        let (_, median_90d, _, _, _) = series_stats(&nineties);
        let avg = weighted_avg_48h(&recent, median_90d);
        let entry = priced(2.0, 200.0, avg, &nineties);
        assert_eq!((entry.median_now, entry.median_90d), (0.0, 0.0));
        assert_eq!(entry.thin_median, 15.0);
        assert_eq!(sell_priority::clearing_price(&entry), 22.5);
    }

    #[test]
    fn thin_median_is_only_for_a_series_without_a_baseline() {
        assert_eq!(thin_median(&[]), 0.0);
        assert_eq!(thin_median(&[day(0.0), day(20_000.0)]), 20_000.0);
        assert_eq!(thin_median(&[day(20.0), day(0.0), day(10.0)]), 15.0);
        assert_eq!(thin_median(&[day(20.0), day(10.0), day(12.0)]), 0.0);
    }

    #[test]
    fn a_launch_day_outlier_in_a_thin_series_is_not_a_baseline() {
        // arcane_transposition the sweep after launch: the 20,000p day has
        // closed into the 90-day series, the live asks are 10p.
        let nineties = [StatsDay {
            median: 20_000.0,
            avg_price: 20_000.0,
            max_price: 20_000.0,
            volume: 1.0,
            ..Default::default()
        }];
        let trade = |avg_price, volume| StatsDay {
            avg_price,
            volume,
            ..Default::default()
        };
        let (_, median_90d, _, _, _) = series_stats(&nineties);

        // The 48h window still holds the outlier beside the real trades.
        let recent = [trade(20_000.0, 1.0), trade(10.0, 4.0)];
        let avg = weighted_avg_48h(&recent, median_90d);
        assert_eq!(avg, 10.0);
        let entry = priced(5.0, 10.0, avg, &nineties);
        assert_eq!(
            (
                entry.avg,
                entry.median_now,
                entry.median_90d,
                entry.thin_median
            ),
            (10.0, 0.0, 0.0, 20_000.0)
        );
        assert_eq!(sell_priority::clearing_price(&entry), 10.0);

        // Only the outlier left in the window: bounded by the ask.
        let recent = [trade(20_000.0, 1.0)];
        let avg = weighted_avg_48h(&recent, median_90d);
        let entry = priced(1.0, 10.0, avg, &nineties);
        assert_eq!(entry.avg, 30.0);
        assert_eq!(sell_priority::clearing_price(&entry), 10.0);
    }

    #[test]
    fn an_established_series_keeps_its_baseline() {
        // 30 days around 38p with one 500p day: the baseline is unchanged,
        // a 1p ask is still a troll undercut and a 500p trade still clamps.
        let mut nineties: Vec<StatsDay> = (0..29)
            .map(|i| StatsDay {
                median: 36.0 + f64::from(i % 5),
                avg_price: 36.0 + f64::from(i % 5),
                volume: 6.0,
                ..Default::default()
            })
            .collect();
        nineties.insert(
            10,
            StatsDay {
                median: 500.0,
                avg_price: 500.0,
                volume: 1.0,
                ..Default::default()
            },
        );
        let (now, base, sevens, top, bot) = series_stats(&nineties);
        assert_eq!((now, base, top, bot), (39.0, 38.0, 500.0, 36.0));
        assert_eq!(sevens, vec![38.0, 39.0, 40.0, 36.0, 37.0, 38.0, 39.0]);

        let recent = [
            StatsDay {
                avg_price: 500.0,
                volume: 1.0,
                ..Default::default()
            },
            StatsDay {
                avg_price: 40.0,
                volume: 6.0,
                ..Default::default()
            },
        ];
        let avg = weighted_avg_48h(&recent, base);
        assert_eq!(avg, 40.0);
        assert_eq!(clamp_avg(500.0, base, 1.0, false), 38.0);
        let entry = priced(7.0, 1.0, avg, &nineties);
        assert_eq!(sell_priority::clearing_price(&entry), 39.0);
    }

    #[test]
    fn weighted_avg_without_a_baseline_drops_an_outlier_day() {
        let recent = [
            StatsDay {
                avg_price: 20_000.0,
                volume: 1.0,
                ..Default::default()
            },
            StatsDay {
                avg_price: 10.0,
                volume: 4.0,
                ..Default::default()
            },
        ];
        assert_eq!(weighted_avg_48h(&recent, 0.0), 10.0);
    }

    #[test]
    fn clamp_low5_pulls_down_a_cliff_book() {
        assert_eq!(clamp_low5(35.2, 5.0, 5.0), 5.0);
    }

    #[test]
    fn clamp_low5_never_quotes_below_the_cheapest_ask() {
        // A move to 10p confirmed, asks 15, 16, 18, 60, 200: mean 61.8.
        assert_eq!(clamp_low5(61.8, 10.0, 15.0), 15.0);
        // A crash to 10p with a cliff above it, asks 8, 9, 10, 11, 200.
        assert_eq!(clamp_low5(47.6, 10.0, 8.0), 10.0);
    }

    #[test]
    fn clamp_low5_preserves_a_real_across_the_board_high() {
        assert_eq!(clamp_low5(72.0, 17.0, 59.0), 72.0);
    }

    #[test]
    fn clamp_low20_never_drops_below_the_five_ask_mean() {
        // Paris Prime Grip in the first live sweep: low 4, low5 5.4, median 3,
        // 20-ask mean well past 3× the median.
        assert_eq!(clamp_low20(11.2, 5.4, 3.0, 4.0), 5.4);
        // A cliff that also pulled low5 down keeps both at the median.
        assert_eq!(clamp_low20(61.0, 5.0, 5.0, 5.0), 5.0);
    }

    #[test]
    fn clamp_low20_leaves_an_ordinary_deep_book_alone() {
        assert_eq!(clamp_low20(14.0, 12.0, 9.0, 11.0), 14.0);
        assert_eq!(clamp_low20(0.0, 0.0, 5.0, 0.0), 0.0);
    }

    const TODAY: i64 = 20_774; // 2026-11-17

    fn on(day: i64, volume: f64) -> StatsDay {
        StatsDay {
            day: Some(day),
            volume,
            ..StatsDay::default()
        }
    }

    #[test]
    fn baseline_volume_excludes_the_two_days_being_judged() {
        let mut rows: Vec<StatsDay> = (TODAY - 60..TODAY - 1).map(|d| on(d, 10.0)).collect();
        rows.extend([on(TODAY - 1, 500.0), on(TODAY, 500.0)]);
        assert_eq!(baseline_daily_volume(&rows, TODAY), 10.0);
    }

    #[test]
    fn baseline_volume_counts_days_without_trades_as_zero() {
        // A relic trading on 7 of the 28 days: 7 x 8 trades over 28 days, not 8 a day.
        let mut rows = vec![on(TODAY - 80, 1.0)];
        rows.extend((0..7).map(|i| on(TODAY - 29 + i * 4, 8.0)));
        assert_eq!(baseline_daily_volume(&rows, TODAY), 2.0);
    }

    #[test]
    fn baseline_volume_ignores_days_outside_the_window() {
        let rows = [
            on(TODAY - 30, 1000.0),
            on(TODAY - 29, 28.0),
            on(TODAY - 2, 28.0),
            on(TODAY - 1, 1000.0),
        ];
        assert_eq!(baseline_daily_volume(&rows, TODAY), 2.0);
    }

    #[test]
    fn baseline_volume_is_unknown_for_a_new_item() {
        // The window is TODAY-29 ..= TODAY-2; a series starting after its midpoint has no normal.
        assert_eq!(baseline_daily_volume(&[on(TODAY - 14, 5.0)], TODAY), 0.0);
        assert_eq!(baseline_daily_volume(&[on(TODAY - 15, 28.0)], TODAY), 1.0);
    }

    #[test]
    fn baseline_volume_is_unknown_without_dates() {
        let undated = StatsDay {
            volume: 9.0,
            ..StatsDay::default()
        };
        assert_eq!(baseline_daily_volume(&[undated], TODAY), 0.0);
        assert_eq!(baseline_daily_volume(&[], TODAY), 0.0);
    }

    #[test]
    fn clamp_low5_leaves_in_range_and_zero_untouched() {
        assert_eq!(clamp_low5(12.0, 9.0, 8.0), 12.0);
        assert_eq!(clamp_low5(0.0, 5.0, 5.0), 0.0);
        assert_eq!(clamp_low5(35.0, 0.0, 5.0), 35.0);
    }

    // ---- top_buy / low_sell / spread --------------------------------------
    #[test]
    fn top_buy_is_the_dearest_bid_or_zero() {
        let book = [ask(10.0), ask(35.0), ask(22.0)];
        assert_eq!(top_buy(&book), 35.0);
        assert_eq!(top_buy(&[]), 0.0);
    }

    #[test]
    fn low_sell_is_the_cheapest_ask_or_zero() {
        let book = [ask(42.0), ask(40.0), ask(55.0)];
        assert_eq!(low_sell(&book), 40.0);
        assert_eq!(low_sell(&[]), 0.0);
    }

    #[test]
    fn spread_zeroes_when_either_side_is_missing() {
        assert_eq!(spread(40.0, 35.0), 5.0);
        assert_eq!(spread(40.0, 0.0), 0.0); // no bid → no spread
        assert_eq!(spread(0.0, 35.0), 0.0); // no ask → no spread
    }

    // ---- demand_ratio -----------------------------------------------------
    #[test]
    fn demand_ratio_is_buys_over_sells_when_sellers_exist() {
        assert_eq!(demand_ratio(12, 18), 12.0 / 18.0);
        assert_eq!(demand_ratio(0, 5), 0.0);
    }

    #[test]
    fn demand_ratio_boosts_when_no_sellers() {
        assert_eq!(demand_ratio(3, 0), 30.0); // buyers, no competition
        assert_eq!(demand_ratio(0, 0), 0.0); // dead book
    }

    // ---- score ------------------------------------------------------------
    #[test]
    fn score_is_volume_times_avg_times_one_plus_ratio() {
        assert_eq!(score(384.0, 43.2, 0.67), 384.0 * 43.2 * 1.67);
        assert_eq!(score(0.0, 43.2, 2.0), 0.0);
    }

    // ---- round_dp (ties-to-even) -------------------------------------------
    #[test]
    fn round_dp_uses_banker_rounding() {
        assert_eq!(round_dp(0.6666666, 2), 0.67);
        assert_eq!(round_dp(2.25, 1), 2.2); // ties to even (down)
        assert_eq!(round_dp(2.35, 1), 2.4); // ties to even (up)
        assert_eq!(round_dp(2.675, 2), 2.67); // float repr is 2.67499… → down
        assert_eq!(round_dp(11.0, 1), 11.0);
    }

    #[test]
    fn round_dp_passes_non_finite_through() {
        assert!(round_dp(f64::NAN, 1).is_nan());
        assert_eq!(round_dp(f64::INFINITY, 1), f64::INFINITY);
    }
}
