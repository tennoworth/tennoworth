use crate::math::stat_median as median;
use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;

use crate::stamp::parse_rfc3339;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use ts_rs::TS;

#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct HistorySeries {
    pub median: Vec<Option<f64>>,
    #[serde(default)]
    pub volume: Vec<f64>,
    pub subtype: Option<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct YearStats {
    pub latest: f64,
    pub latest_idx: usize,
    pub baseline: f64,
    pub delta_pct: Option<f64>,
    pub high: f64,
    pub low: f64,
    pub traded_days: usize,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct HistoryRequest {
    pub series: HistorySeries,
    pub min_days: Option<usize>,
    pub buckets: Option<usize>,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct HistoryAnalysis {
    pub points: Vec<(usize, f64)>,
    pub stats: Option<YearStats>,
    pub weekly: Vec<f64>,
    pub slope30: Option<f64>,
}

pub fn points(series: &HistorySeries) -> Vec<(usize, f64)> {
    series
        .median
        .iter()
        .enumerate()
        .filter_map(|(i, m)| m.filter(|v| v.is_finite()).map(|v| (i, v)))
        .collect()
}
pub fn year_stats(series: &HistorySeries, min_days: usize) -> Option<YearStats> {
    let pts = points(series);
    if pts.len() < min_days {
        return None;
    }
    let &(latest_idx, latest) = pts.last()?;
    let vals: Vec<_> = pts.iter().map(|p| p.1).collect();
    let head: Vec<_> = vals
        .iter()
        .take(30.min((vals.len() / 3).max(1)))
        .copied()
        .collect();
    let baseline = median(&head);
    Some(YearStats {
        latest,
        latest_idx,
        baseline,
        delta_pct: if baseline > 0.0 && head.len() >= 5 {
            Some((latest - baseline) / baseline * 100.0)
        } else {
            None
        },
        high: vals.iter().copied().fold(f64::NEG_INFINITY, f64::max),
        low: vals.iter().copied().fold(f64::INFINITY, f64::min),
        traded_days: pts.len(),
    })
}
pub fn weekly(series: &HistorySeries, buckets: usize) -> Vec<f64> {
    let size = if buckets == 0 {
        series.median.len().max(1)
    } else {
        series.median.len().div_ceil(buckets).max(1)
    };
    series
        .median
        .chunks(size)
        .filter_map(|chunk| {
            let vals: Vec<_> = chunk
                .iter()
                .filter_map(|m| m.filter(|n| n.is_finite()))
                .collect();
            if vals.is_empty() {
                None
            } else {
                Some(median(&vals))
            }
        })
        .collect()
}
fn slice_median(values: &[Option<f64>], from: i64, to: i64) -> Option<f64> {
    let mut vals: Vec<_> = values
        .iter()
        .enumerate()
        .filter(|(i, _)| (*i as i64) >= from.max(0) && (*i as i64) < to)
        .filter_map(|(_, m)| m.filter(|n| n.is_finite() && *n > 0.0))
        .collect();
    if vals.len() < 5 {
        return None;
    }
    vals.sort_by(f64::total_cmp);
    vals.get(vals.len() / 2).copied()
}
pub fn slope30(values: &[Option<f64>]) -> Option<f64> {
    let n = values.len() as i64;
    Some(slice_median(values, n - 15, n)? / slice_median(values, n - 30, n - 15)? - 1.0)
}
fn date_ms(date: &str) -> Option<f64> {
    if date.len() == 10 {
        Date::strptime("%Y-%m-%d", date)
            .ok()?
            .to_zoned_datetime(TimeZone::UTC)
            .ok()
            .map(|d| d.timestamp().as_millisecond() as f64)
    } else {
        parse_rfc3339(date).map(|d| d.as_millisecond() as f64)
    }
}
pub fn pre_vault_median(start: &str, values: &[Option<f64>], vault: &str) -> Option<f64> {
    let index = ((date_ms(vault)? - date_ms(start)?) / 86_400_000.0).floor() as i64;
    if index <= 0 {
        None
    } else {
        slice_median(values, index - 30, index)
    }
}

/// The market browser's one-year columns for several series at once.
#[derive(Clone, Debug, Deserialize, TS)]
pub struct YearViewsRequest {
    /// Each series' daily medians, a non-number as `null`.
    pub medians: Vec<Vec<Option<f64>>>,
    /// Defaults to 20 traded days.
    #[serde(default)]
    #[ts(optional)]
    pub min_days: Option<usize>,
    /// Defaults to 52.
    #[serde(default)]
    #[ts(optional)]
    pub buckets: Option<usize>,
}

#[derive(Clone, Debug, Serialize, TS, PartialEq)]
pub struct YearView {
    pub stats: Option<YearStats>,
    pub weekly: Vec<f64>,
}

pub fn year_views(request: &YearViewsRequest) -> Vec<YearView> {
    let (min_days, buckets) = (
        request.min_days.unwrap_or(20),
        request.buckets.unwrap_or(52),
    );
    request
        .medians
        .iter()
        .map(|median| {
            let series = HistorySeries {
                median: median.clone(),
                volume: Vec::new(),
                subtype: None,
            };
            YearView {
                stats: year_stats(&series, min_days),
                weekly: weekly(&series, buckets),
            }
        })
        .collect()
}

pub fn analyze_history(request: HistoryRequest) -> HistoryAnalysis {
    HistoryAnalysis {
        points: points(&request.series),
        stats: year_stats(&request.series, request.min_days.unwrap_or(20)),
        weekly: weekly(&request.series, request.buckets.unwrap_or(52)),
        slope30: slope30(&request.series.median),
    }
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Advice {
    SellNow,
    Hold,
    Neutral,
}
/// What decided a verdict, with the numbers the Sell table's short reason
/// prints, so the page can word it in the player's language. `reasons` keeps
/// the full English detail for the tooltip.
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Cause {
    /// A new prime, `days` after release.
    Released { days: u32 },
    /// Returned to the drop tables for good on `date`.
    Unvaulted { date: String, days: u32 },
    /// The running Prime Resurgence sells it until `until`.
    Reprint { until: String },
    /// The running Prime Resurgence's relics drop it until `until`.
    RelicReprint { until: String },
    /// Vaulted `days` ago and still climbing toward its post-vault price.
    PostVault { days: u32 },
    /// At `pct`% of its 1-year high of `high` platinum.
    YearHigh { pct: u32, high: u32 },
    /// Expected to vault on `date`, `days` from now.
    VaultSoon { date: String, days: u32 },
    /// Nothing on the calendar moves it.
    Settled,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct Verdict {
    pub advice: Advice,
    pub cause: Cause,
    pub reasons: Vec<String>,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct AdvisorRequest {
    pub slugs: Vec<String>,
    #[ts(type = "unknown")]
    pub market: Value,
    #[ts(type = "unknown")]
    pub history: Option<Value>,
    pub now_ms: f64,
}
/// Whether the year of price history stood behind an [`AdviceAnswer`].
#[derive(Clone, Copy, Debug, Deserialize, Serialize, TS, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum HistoryState {
    Current,
    /// Its first download since the app started has not finished.
    Loading,
    /// None, or none recent enough: advice rests on the calendar and the
    /// snapshot's 90-day prices, and the player is told.
    Missing,
}
#[derive(Clone, Debug, Deserialize, Serialize, TS, PartialEq)]
pub struct AdviceAnswer {
    pub verdicts: BTreeMap<String, Verdict>,
    pub history: HistoryState,
}
/// What [`advise_slugs`] reads of an [`AdvisorRequest`], borrowed.
#[derive(Clone, Copy, Debug)]
pub struct AdvisorInput<'a> {
    pub market: &'a Value,
    pub history: Option<&'a Value>,
    pub now_ms: f64,
}
fn string<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str)
}
fn number(v: &Value, key: &str) -> Option<f64> {
    v.get(key)
        .and_then(Value::as_f64)
        .filter(|n| n.is_finite() && *n != 0.0)
}
/// An estimated vault within this many days turns the verdict to hold. It is
/// the pipeline's `vaulting-soon` horizon, so a hold always carries the chip and
/// the Vaulted filter finds it; `tests/fixtures/vault-soon.json` pins both.
const VAULT_SOON_DAYS: f64 = 60.0;
/// How long after a permanent unvault the verdict stays "sell now". Unlike a
/// Resurgence, the relics never stop dropping, so the supply only grows and a
/// copy is worth most before the new ones reach the market. The span is a
/// judgment, not a measurement: there is no earlier permanent unvault to
/// measure; revisit it against the Prime Legends' own series.
const UNVAULT_SELL_DAYS: f64 = 90.0;

const YEAR_HIGH_PCT_CAP: f64 = 999.0;

/// How many days back a price history may end and still decide advice; the
/// measurements behind it are in `tests/fixtures/advisor/history-age.json`.
pub const MAX_HISTORY_AGE_DAYS: i64 = 5;

/// The history, unless it ends more than [`MAX_HISTORY_AGE_DAYS`] ago: an old
/// one would report a fall that is over as the last 30 days.
pub fn current_history(history: Option<&Value>, now_ms: f64) -> Option<&Value> {
    let last_day_ms = |h: &Value| {
        string(h, "through").and_then(date_ms).or_else(|| {
            let entries = h.get("items")?.as_object()?.values();
            let days = entries
                .filter_map(|series| Some(series.get("median")?.as_array()?.len()))
                .max()?;
            Some(date_ms(string(h, "start")?)? + (days as f64 - 1.0) * 86_400_000.0)
        })
    };
    history.filter(|h| {
        last_day_ms(h).is_some_and(|last| {
            ((now_ms - last) / 86_400_000.0).floor() <= MAX_HISTORY_AGE_DAYS as f64
        })
    })
}

fn days_since(date: Option<&str>, now: f64) -> Option<f64> {
    Some(((now - date_ms(date?)?) / 86_400_000.0).floor())
}
fn rounded(n: f64) -> String {
    if n == f64::INFINITY {
        return "Infinity".into();
    }
    if n == f64::NEG_INFINITY {
        return "-Infinity".into();
    }
    if n.is_nan() {
        return "NaN".into();
    }
    let floor = n.floor();
    let rounded = if n - floor < 0.5 { floor } else { floor + 1.0 };
    if rounded.abs() >= 1e21 {
        format!("{rounded:e}").replace('e', "e+")
    } else {
        rounded.to_string()
    }
}
fn fixed_one(n: f64) -> String {
    if n.abs() >= 1e21 {
        return format!("{n:e}").replace('e', "e+");
    }
    // Decimal half ties that are exact in binary occur at quarters; JS toFixed
    // rounds their magnitudes upward, whereas Rust formatting uses ties-even.
    if (n * 4.0).fract() == 0.0 && (n.abs() * 10.0).fract() == 0.5 {
        format!("{:.1}", (n.abs() * 10.0).ceil() / 10.0 * n.signum())
    } else {
        format!("{n:.1}")
    }
}
/// A whole count for [`Cause`]: the reasons already print these rounded, and
/// a value out of range (never seen in a snapshot) saturates.
#[allow(
    clippy::cast_possible_truncation,
    clippy::cast_sign_loss,
    reason = "saturating by design; the inputs are day counts and percentages"
)]
fn whole(n: f64) -> u32 {
    n.round() as u32
}
fn pct(n: f64) -> String {
    format!("{}{}%", if n > 0.0 { "+" } else { "" }, rounded(n * 100.0))
}
fn slope_reason(reasons: &mut Vec<String>, slope: Option<f64>) {
    if let Some(s) = slope {
        reasons.push(format!("30 d move {}", pct(s)));
    }
}
/// What the running Resurgence puts back into circulation, from the pipeline's
/// record of Varzia's stock: the prime sets she sells (frames and their
/// weapons), and every item the relics she reissues can drop. Over the year to
/// 2026-10, Resurgence dips had not recovered four weeks later (-3%, against
/// +20% for dips with no calendar cause), so these items get the reprint
/// verdict rather than the generic near-low hold. Only this rotation's relics
/// count: an item that once shared some other relic with a featured frame is
/// not being reissued.
struct Reprint {
    sold: BTreeSet<String>,
    from_relics: BTreeSet<String>,
}
fn current_reprint(market: &Value, mapping: &BTreeMap<String, String>) -> Reprint {
    let current = market
        .get("calendar")
        .and_then(|c| c.get("resurgence_current"));
    let slugs = |key: &str| -> BTreeSet<String> {
        current
            .and_then(|rc| rc.get(key))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect()
    };
    let sold = slugs("sets");
    let mut from_relics = BTreeSet::new();
    for relic in slugs("relics") {
        for reward in market
            .get("relic_rewards")
            .and_then(|r| r.get(&relic))
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(slug) = string(reward, "reward_slug") {
                from_relics.insert(slug.to_string());
            }
        }
    }
    // A set comes back when any of its parts does; a part only by itself.
    let sets: Vec<String> = from_relics
        .iter()
        .filter_map(|c| mapping.get(c).cloned())
        .collect();
    from_relics.extend(sets);
    Reprint { sold, from_relics }
}
fn advise(slug: &str, set: &str, request: AdvisorInput<'_>, reprint: &Reprint) -> Option<Verdict> {
    let calendar = request.market.get("calendar")?;
    let cal = calendar.get("primes")?.get(set)?;
    if !cal.is_object() {
        return None;
    }
    let market = request
        .market
        .get("items")
        .and_then(|m| m.get(slug))
        .unwrap_or(&Value::Null);
    let now = number(market, "median_now").or_else(|| number(market, "median_90d"));
    let history = request.history;
    let series: Option<HistorySeries> = history
        .and_then(|h| h.get("items"))
        .and_then(|i| i.get(slug))
        .and_then(|v| v.get("median"))
        .and_then(Value::as_array)
        .map(|values| HistorySeries {
            median: values.iter().map(Value::as_f64).collect(),
            volume: Vec::new(),
            subtype: None,
        });
    let stats = series.as_ref().and_then(|s| year_stats(s, 20));
    let slope = series.as_ref().and_then(|s| slope30(&s.median));
    let since_release = days_since(string(cal, "released"), request.now_ms);
    if let Some(days) = since_release.filter(|d| *d >= 0.0 && *d < 45.0) {
        let mut reasons = vec![format!(
            "released {days} d ago - new-prime prices decay toward a floor over the first weeks"
        )];
        slope_reason(&mut reasons, slope);
        return Some(Verdict {
            advice: Advice::SellNow,
            cause: Cause::Released { days: whole(days) },
            reasons,
        });
    }
    // The pipeline records `unvaulted` (and clears `vaulted`) for a prime
    // returned to the drop tables for good, such as Update 45's Prime Legends.
    let unvaulted = string(cal, "unvaulted");
    if let Some(days) =
        days_since(unvaulted, request.now_ms).filter(|d| *d >= 0.0 && *d < UNVAULT_SELL_DAYS)
    {
        let mut reasons = vec![format!(
            "unvaulted for good {} ({days} d ago) - new permanent supply; prices settle lower",
            unvaulted.unwrap_or_default()
        )];
        slope_reason(&mut reasons, slope);
        return Some(Verdict {
            advice: Advice::SellNow,
            cause: Cause::Unvaulted {
                date: unvaulted.unwrap_or_default().to_string(),
                days: whole(days),
            },
            reasons,
        });
    }
    if let Some(rc) = calendar.get("resurgence_current") {
        let reprinted = rc
            .get("frames")
            .and_then(Value::as_array)
            .is_some_and(|frames| frames.iter().any(|f| f.as_str() == Some(set)))
            || reprint.sold.contains(set);
        // Relic drops add supply only to an item that was out of circulation.
        let companion = !reprinted
            && cal.get("vaulted").and_then(Value::as_bool).unwrap_or(false)
            && reprint.from_relics.contains(slug);
        let active = (reprinted || companion)
            && string(rc, "from")
                .and_then(date_ms)
                .is_some_and(|d| d <= request.now_ms)
            && string(rc, "to")
                .and_then(date_ms)
                .is_some_and(|d| request.now_ms <= d);
        if active {
            let end = string(rc, "to")
                .and_then(date_ms)
                .and_then(|ms| Timestamp::from_millisecond(ms as i64).ok())
                .map(|d| d.strftime("%Y-%m-%d").to_string())?;
            let mut reasons = vec![if reprinted {
                format!("Prime Resurgence is reprinting it until {end}")
            } else {
                format!("Prime Resurgence relics also drop it until {end}")
            }];
            let cause = if reprinted {
                Cause::Reprint { until: end }
            } else {
                Cause::RelicReprint { until: end }
            };
            let falling = slope.is_some_and(|s| s <= -0.05);
            reasons.push(match slope {
                Some(s) if falling => format!("price falling: {} over 30 d", pct(s)),
                Some(s) => format!("price holding so far ({} / 30 d)", pct(s)),
                None => "no price series yet".into(),
            });
            return Some(Verdict {
                advice: if falling {
                    Advice::SellNow
                } else {
                    Advice::Neutral
                },
                cause,
                reasons,
            });
        }
    }
    let vaulted = cal.get("vaulted").and_then(Value::as_bool).unwrap_or(false);
    let vault = string(cal, "vault_date");
    let since_vault = if vaulted {
        days_since(vault, request.now_ms)
    } else {
        None
    };
    if let Some(days) = since_vault.filter(|d| *d >= 0.0 && *d < 270.0) {
        let pre = series.as_ref().and_then(|s| {
            pre_vault_median(history.and_then(|h| string(h, "start"))?, &s.median, vault?)
        });
        let ramp = pre.zip(now).filter(|(p, _)| *p > 0.0).map(|(p, n)| n / p);
        let below = ramp.map(|r| r < 1.6).unwrap_or_else(|| {
            stats
                .as_ref()
                .zip(now)
                .map(|(s, n)| n < s.high * 0.8)
                .unwrap_or(true)
        });
        if below {
            let mut reasons = vec![format!(
                "vaulted {days} d ago - the post-vault ramp typically runs for months"
            )];
            if let Some(r) = ramp {
                reasons.push(format!("now ×{} its pre-vault price", fixed_one(r)));
            }
            slope_reason(&mut reasons, slope);
            return Some(Verdict {
                advice: Advice::Hold,
                cause: Cause::PostVault { days: whole(days) },
                reasons,
            });
        }
    }
    if let Some((stats, now)) = stats
        .as_ref()
        .zip(now)
        .filter(|(s, n)| s.high >= s.low * 1.3 && *n >= s.high * 0.9)
    {
        let mut reasons = vec![format!(
            "at {}% of its 1-year high ({}p)",
            rounded(now / stats.high * 100.0),
            rounded(stats.high)
        )];
        slope_reason(&mut reasons, slope);
        return Some(Verdict {
            advice: Advice::SellNow,
            cause: Cause::YearHigh {
                // A snapshot whose year high is 0 has no ratio; the cell caps
                // it rather than print a four-billion percent.
                pct: whole((now / stats.high * 100.0).min(YEAR_HIGH_PCT_CAP)),
                high: whole(stats.high),
            },
            reasons,
        });
    }
    let to_vault = if vaulted {
        None
    } else {
        days_since(string(cal, "est_vault_date"), request.now_ms)
    };
    if let Some(days) = to_vault.filter(|d| *d < 0.0 && -*d <= VAULT_SOON_DAYS) {
        return Some(Verdict {
            advice: Advice::Hold,
            cause: Cause::VaultSoon {
                date: string(cal, "est_vault_date")
                    .unwrap_or_default()
                    .to_string(),
                days: whole(-days),
            },
            reasons: vec![format!(
                "vault expected ~{} ({} d) - prices typically climb once relics stop dropping",
                string(cal, "est_vault_date").unwrap_or_default(),
                -days
            )],
        });
    }
    let mut reasons = vec![since_vault
        .map(|d| format!("vaulted {d} d ago"))
        .unwrap_or_else(|| "not vaulted".into())];
    if let Some((s, n)) = stats.as_ref().zip(now) {
        reasons.push(format!(
            "at {}% of its 1-year high",
            rounded(n / s.high * 100.0)
        ));
    }
    slope_reason(&mut reasons, slope);
    Some(Verdict {
        advice: Advice::Neutral,
        cause: Cause::Settled,
        reasons,
    })
}
fn part_to_set(market: &Value) -> BTreeMap<String, String> {
    let mut mapping = BTreeMap::new();
    if let Some(sets) = market.get("set_to_parts").and_then(Value::as_object) {
        for (set, entry) in sets {
            mapping.insert(set.clone(), set.clone());
            if let Some(parts) = entry.get("parts").and_then(Value::as_array) {
                for part in parts {
                    if let Some(slug) = string(part, "slug") {
                        mapping.insert(slug.to_string(), set.clone());
                    }
                }
            }
        }
    }
    // A dated set the parts map does not hold yet is still its own set: DE's
    // export, which the map is built from, lagged Update 45 by days, and an
    // owned Kullervo Prime Set had no verdict in its launch week. Its parts
    // are the listed items named after it (`kullervo_prime_*`), the rule the
    // pipeline's recipe join uses; loose parts are what most players hold in
    // launch week.
    if let Some(primes) = market
        .get("calendar")
        .and_then(|c| c.get("primes"))
        .and_then(Value::as_object)
    {
        let items = market.get("items").and_then(Value::as_object);
        for set in primes.keys() {
            if mapping.contains_key(set) {
                continue;
            }
            mapping.insert(set.clone(), set.clone());
            let Some(stem) = set.strip_suffix("set") else {
                continue;
            };
            for slug in items.into_iter().flat_map(|items| items.keys()) {
                if slug.starts_with(stem) && !slug.ends_with("_set") {
                    mapping.entry(slug.clone()).or_insert_with(|| set.clone());
                }
            }
        }
    }
    mapping
}
/// The slugs among `slugs` the prime calendar can give a verdict on: price
/// history is read for these alone, which is about a fifth of the items traded.
pub fn dated_slugs<'a>(
    market: &Value,
    slugs: impl IntoIterator<Item = &'a String>,
) -> BTreeSet<String> {
    let mapping = part_to_set(market);
    let primes = market.get("calendar").and_then(|c| c.get("primes"));
    slugs
        .into_iter()
        .filter(|slug| {
            mapping
                .get(*slug)
                .and_then(|set| primes?.get(set))
                .is_some_and(Value::is_object)
        })
        .cloned()
        .collect()
}
/// The part of a snapshot the advisor reads, for a caller that keeps it.
pub fn advice_market(market: &Value) -> Value {
    let items: serde_json::Map<String, Value> = market
        .get("items")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .map(|(slug, item)| {
            let price = |key: &str| item.get(key).cloned().unwrap_or_default();
            let prices = serde_json::json!({
                "median_now": price("median_now"), "median_90d": price("median_90d"),
            });
            (slug.clone(), prices)
        })
        .collect();
    let part = |key: &str| market.get(key).cloned().unwrap_or_default();
    serde_json::json!({
        "updated_at": part("updated_at"), "items": items, "calendar": part("calendar"),
        "set_to_parts": part("set_to_parts"), "relic_rewards": part("relic_rewards"),
    })
}
pub fn advise_owned(request: AdvisorRequest) -> AdviceAnswer {
    advice(
        &request.slugs,
        AdvisorInput {
            market: &request.market,
            history: request.history.as_ref(),
            now_ms: request.now_ms,
        },
    )
}
/// The verdicts, and whether the price history was recent enough to use.
pub fn advice(slugs: &[String], request: AdvisorInput<'_>) -> AdviceAnswer {
    AdviceAnswer {
        history: if current_history(request.history, request.now_ms).is_some() {
            HistoryState::Current
        } else {
            HistoryState::Missing
        },
        verdicts: advise_slugs(slugs, request),
    }
}
/// The verdicts over a borrowed snapshot, for a caller that holds the
/// market already and would otherwise copy all of it into a request.
pub fn advise_slugs(slugs: &[String], request: AdvisorInput<'_>) -> BTreeMap<String, Verdict> {
    let request = AdvisorInput {
        history: current_history(request.history, request.now_ms),
        ..request
    };
    let mapping = part_to_set(request.market);
    let reprint = current_reprint(request.market, &mapping);
    let mut out = BTreeMap::new();
    if !request.now_ms.is_finite() {
        return out;
    }
    for slug in slugs.iter().collect::<std::collections::BTreeSet<_>>() {
        if let Some(verdict) = mapping
            .get(slug)
            .and_then(|set| advise(slug, set, request, &reprint))
        {
            out.insert(slug.clone(), verdict);
        }
    }
    out
}

fn validate_series(series: &HistorySeries) -> Result<(), String> {
    if series.median.iter().flatten().any(|n| !n.is_finite()) {
        return Err("History medians must be finite numbers or null.".into());
    }
    if slope30(&series.median).is_some_and(|n| !(n * 100.0).is_finite()) {
        return Err("History price movement exceeds the supported numeric range.".into());
    }
    Ok(())
}
pub fn validate_history_request(request: &HistoryRequest) -> Result<(), String> {
    validate_series(&request.series)?;
    if year_stats(&request.series, request.min_days.unwrap_or(20))
        .and_then(|stats| stats.delta_pct)
        .is_some_and(|n| !n.is_finite())
    {
        return Err("History price change exceeds the supported numeric range.".into());
    }
    Ok(())
}
pub fn validate_advisor_request(request: &AdvisorRequest) -> Result<(), String> {
    let mapping = part_to_set(&request.market);
    for slug in request
        .slugs
        .iter()
        .collect::<std::collections::BTreeSet<_>>()
    {
        let item = request
            .market
            .get("items")
            .and_then(|items| items.get(slug));
        for key in ["median_now", "median_90d"] {
            if item
                .and_then(|item| item.get(key))
                .is_some_and(|n| !n.is_null() && !n.is_number())
            {
                return Err("Advisor market prices must be numbers or null.".into());
            }
        }
        let medians = request
            .history
            .as_ref()
            .and_then(|h| h.get("items"))
            .and_then(|items| items.get(slug))
            .and_then(|series| series.get("median"));
        let Some(medians) = medians else {
            continue;
        };
        let values = medians
            .as_array()
            .ok_or("History medians must be an array.")?;
        if values.iter().any(|n| !n.is_null() && !n.is_number()) {
            return Err("History medians must be finite numbers or null.".into());
        }
        let series = HistorySeries {
            median: values.iter().map(Value::as_f64).collect(),
            volume: Vec::new(),
            subtype: None,
        };
        validate_series(&series)?;
        let now = item.and_then(|m| number(m, "median_now").or_else(|| number(m, "median_90d")));
        if let Some(now) = now {
            // A literal zero baseline already has a defined legacy display
            // (Infinity%). Tiny nonzero baselines must not overflow silently.
            if let Some(stats) = year_stats(&series, 20) {
                if stats.high != 0.0 && !(now / stats.high * 100.0).is_finite() {
                    return Err(
                        "Advisor price comparison exceeds the supported numeric range.".into(),
                    );
                }
            }
            let set = mapping.get(slug);
            let vault = set
                .and_then(|set| {
                    request
                        .market
                        .get("calendar")
                        .and_then(|c| c.get("primes"))
                        .and_then(|p| p.get(set))
                })
                .and_then(|cal| string(cal, "vault_date"));
            let start = request.history.as_ref().and_then(|h| string(h, "start"));
            if let Some(pre) = start
                .zip(vault)
                .and_then(|(start, vault)| pre_vault_median(start, &series.median, vault))
            {
                if !(now / pre).is_finite() {
                    return Err(
                        "Advisor vault comparison exceeds the supported numeric range.".into(),
                    );
                }
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    /// A set its Resurgence is reprinting while its price falls: Sell now only
    /// with a history recent enough to say so.
    #[test]
    fn a_history_past_the_age_limit_decides_nothing() {
        let fixture: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/advisor/history-age.json"
        ))
        .unwrap();
        assert_eq!(fixture["max_days"], MAX_HISTORY_AGE_DAYS);
        let now_ms = date_ms(string(&fixture, "now").unwrap()).unwrap();
        let market = serde_json::json!({
            "items": {"ash_prime_set": {"median_now": 70}},
            "set_to_parts": {"ash_prime_set": {"parts": []}},
            "calendar": {"primes": {"ash_prime_set": {"vaulted": true}},
                "resurgence_current": {"sets": ["ash_prime_set"], "from": "2026-08-01", "to": "2026-09-30"}},
        });
        let median: Vec<u32> = [100; 15].into_iter().chain([70; 15]).collect();
        for case in fixture["cases"].as_array().unwrap() {
            let history = serde_json::json!({
                "start": case.get("start").cloned().unwrap_or("2026-07-21".into()),
                "through": case["through"],
                "items": {"ash_prime_set": {"median": median}},
            });
            let input = AdvisorInput {
                market: &market,
                history: Some(&history),
                now_ms,
            };
            let current = case["current"].as_bool().unwrap();
            let name = &case["name"];
            let verdict = &advise_slugs(&["ash_prime_set".into()], input)["ash_prime_set"];
            assert_eq!(verdict.advice == Advice::SellNow, current, "{name}");
            assert_eq!(
                current_history(input.history, now_ms).is_some(),
                current,
                "{name}"
            );
        }
    }

    /// The desktop keeps this share of the snapshot between questions.
    #[test]
    fn the_advice_share_of_a_snapshot_answers_as_the_whole() {
        let market: Value =
            serde_json::from_str(include_str!("../../../frontend/public/market.json")).unwrap();
        let slugs: Vec<String> = market["items"]
            .as_object()
            .unwrap()
            .keys()
            .cloned()
            .collect();
        let now_ms = date_ms(string(&market, "updated_at").unwrap()).unwrap();
        let ask = |market: &Value| {
            advise_slugs(
                &slugs,
                AdvisorInput {
                    market,
                    history: None,
                    now_ms,
                },
            )
        };
        let whole = ask(&market);
        assert!(whole.len() > 100);
        assert_eq!(ask(&advice_market(&market)), whole);
        let mut relics = market.clone();
        let (relic, table) = relics["relic_rewards"]
            .as_object()
            .unwrap()
            .iter()
            .next()
            .unwrap();
        let relic = relic.clone();
        assert_eq!(advice_market(&relics)["relic_rewards"][&relic], *table);
        relics["relic_rewards"] = Value::Null;
        assert!(advice_market(&relics)["relic_rewards"].is_null());
    }

    #[test]
    fn numeric_boundary_contract() {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/advisor/numeric-boundaries.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            let validation = match case["operation"].as_str().unwrap() {
                "advisor" => validate_advisor_request(
                    &serde_json::from_value(case["input"].clone()).unwrap(),
                ),
                "history" => validate_history_request(
                    &serde_json::from_value(case["input"].clone()).unwrap(),
                ),
                "trade_session" => crate::trade_session::validate_session_request(
                    &serde_json::from_value(case["input"].clone()).unwrap(),
                ),
                _ => panic!("unknown fixture operation"),
            };
            if let Some(error) = case["error"].as_str() {
                assert_eq!(validation, Err(error.into()), "{}", case["name"]);
            } else {
                validation.unwrap();
                let result = advise_owned(serde_json::from_value(case["input"].clone()).unwrap());
                assert_eq!(
                    serde_json::to_value(result.verdicts).unwrap(),
                    case["legacy"]["result"]
                );
            }
        }
    }
    #[test]
    fn history_shared_contract() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/advisor/history.json"))
                .unwrap();
        for case in cases.as_array().unwrap() {
            let request = serde_json::from_value(case["request"].clone()).unwrap();
            validate_history_request(&request).unwrap();
            let actual = analyze_history(request);
            let expected: HistoryAnalysis =
                serde_json::from_value(case["expected"].clone()).unwrap();
            assert_eq!(actual, expected, "{}", case["name"]);
        }
    }
    #[test]
    fn the_pre_vault_horizon_matches_the_shared_fixture() {
        let fixture: Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/vault-soon.json")).unwrap();
        assert_eq!(Some(VAULT_SOON_DAYS), fixture["days"].as_f64());
    }
    #[test]
    fn advice_shared_contract() {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/advisor/verdicts.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            let request = serde_json::from_value(case["request"].clone()).unwrap();
            validate_advisor_request(&request).unwrap();
            let actual = serde_json::to_value(advise_owned(request).verdicts).unwrap();
            assert_eq!(actual, case["expected"], "{}", case["name"]);
        }
    }
    // Every item the advisor answers for is dated, so leaving out the history of
    // the rest cannot change a verdict.
    #[test]
    fn the_dated_slugs_are_the_ones_with_a_verdict() {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/advisor/verdicts.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            let mut request: AdvisorRequest =
                serde_json::from_value(case["request"].clone()).unwrap();
            request.slugs.push("plain_mod".into());
            let dated = dated_slugs(&request.market, &request.slugs);
            let answered: BTreeSet<String> = advise_owned(request).verdicts.into_keys().collect();
            assert!(dated.is_superset(&answered), "{}", case["name"]);
            assert!(!dated.contains("plain_mod"), "{}", case["name"]);
        }
    }
    #[test]
    fn malformed_history_is_rejected_before_calculation() {
        let request = AdvisorRequest {
            slugs: vec!["x_set".into()],
            market: serde_json::json!({"calendar":{"primes":{"x_set":{"released":"bad"}}},"set_to_parts":{"x_set":{}}}),
            history: Some(serde_json::json!({"items":{"x_set":{"median":["bad"]}}})),
            now_ms: 0.0,
        };
        assert_eq!(
            validate_advisor_request(&request),
            Err("History medians must be finite numbers or null.".into())
        );
    }
}
