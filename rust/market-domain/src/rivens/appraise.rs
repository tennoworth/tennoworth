//! Riven appraisal, and the reroll decision.
//!
//! WHAT THIS DELIBERATELY DOES NOT DO: guess what a riven is worth from its
//! stats. That needs per-stat roll ranges and a model of which stats buyers
//! want, and we have neither - DE publishes dispositions, not roll ranges. It
//! is why no riven price checker is trusted.
//!
//! WHAT IT ALSO NO LONGER DOES: fit a normal distribution to DE's summary
//! statistics. The first version of this rule did, and it was wrong in the
//! way that matters. Riven prices are bounded below at zero and heavily
//! right-skewed - a weapon with 90 sales at 10p and 10 at 1,000p has a mean of
//! 109 and a standard deviation of 297 - and a normal fit to those two numbers
//! reported a 10p offer as the 37th percentile with a 63% chance that a reroll
//! beats it, and priced the losing outcomes at MINUS 194p. Every one of those
//! numbers is impossible or backwards. Five summary statistics do not identify
//! a distribution this skewed, and no parametric fit rescues that.
//!
//! So this reports only what those five numbers actually support: where an
//! offer sits against the landmarks DE gives us (min, median, average, max),
//! how skewed the market is, and what rerolling costs. The price still comes
//! from the USER - an offer they received, or their own estimate.
//!
//! DE's five numbers cover every roll of a weapon, so nothing here calls an
//! offer fair, low or good. Players' reported prices are not an input: anyone
//! can plant them (docs/price-reports.md), so the view only shows them.
//!
//! Parity with the TypeScript rules this replaced: tests/fixtures/rivens/appraise.json.

use super::roll_guide::RollVerdict;
use jiff::civil::{ISOWeekDate, Weekday};
use jiff::tz::TimeZone;
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

/// DE's `pop` is a relative popularity score on a 0-100 scale, not a count of
/// trades: each week exactly one row is 100, and rows like AX-52 rolled
/// (pop 5, max 3,800p, average 182p) could not exist if it counted sales. It
/// says a band is thin, not how thin. The old gate read it as a count and hid
/// any band under 12, which on the 2026-10-08 PC feed was 98% of them. At or
/// under this score (the floor, held by over half the rows) the band is shown
/// with a warning instead, because no count exists to gate on. The threshold is
/// a product judgement.
pub const LOW_POPULARITY: f64 = 1.0;

/// Kuva per reroll. Climbs with the reroll count and caps.
///
/// In-game values, and the reason "just reroll it" is not free advice: a riven
/// at cap costs 3,500 kuva a spin.
pub const REROLL_KUVA: [u32; 10] = [900, 1000, 1200, 1400, 1700, 2000, 2350, 2750, 3150, 3500];

/// Update 44.0: cycling with a manually locked trait costs double. A spliced
/// trait is also fixed in place but does not double the cost.
pub const LOCKED_REROLL_FACTOR: u32 = 2;

/// Ratio of mean to median at or above which the average is not a typical
/// price and the median is the number to quote. Riven markets are routinely
/// 3x or worse. A product judgement, not something DE's
/// statistics imply.
pub const SKEWED: f64 = 1.5;

/// ISO weeks after which players' reported prices are shown as not recent.
/// Riven prices move with dispositions and with what is played, so a
/// month-old median describes another market. A product judgement.
pub const MAX_PLAYERS_WEEKS: i64 = 4;

/// Under this many sellers the view calls the players' price a small sample.
/// The service publishes from five, where two unusual sales move the median.
/// A product judgement.
pub const FEW_SELLERS: u32 = 10;

const DAY_MS: f64 = 86_400_000.0;

/// One DE weekly band as the page reads it: each field as `Number(x) || 0`.
#[derive(Debug, Clone, Copy, Default, Deserialize, TS)]
pub struct RivenTier {
    pub avg: f64,
    pub median: f64,
    pub min: f64,
    pub max: f64,
    pub stddev: f64,
    pub pop: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
pub struct Distribution {
    pub median: f64,
    pub avg: f64,
    pub min: f64,
    pub max: f64,
    pub stddev: f64,
    /// DE's 0-100 relative popularity - see [`LOW_POPULARITY`].
    pub pop: f64,
}

/// Where an offer sits against the landmarks DE actually publishes. No model,
/// no interpolation - each of these is directly checkable against the feed.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum Placement {
    /// Under the cheapest sale DE saw.
    BelowObserved,
    /// Between the minimum and the median.
    Bottom,
    /// Between the median and the average.
    Middle,
    /// Above the average, still within the observed range.
    Upper,
    /// Over the dearest sale DE saw.
    AboveObserved,
}

/// What can be said about rerolling, which is less than you would like.
///
/// There is no probability here and no direction either. An earlier version
/// returned a "lean" - likely gains / likely loses / coin flip - and that was
/// still a probability claim wearing different clothes: a reroll draws from the
/// set of POSSIBLE rolls while DE publishes the SOLD ones, so no comparison
/// against the sold median establishes what a new roll will do. The band width
/// that separated the three cases was arbitrary on top of that.
///
/// So this reports two facts and stops: what the spin costs, and where the
/// offer sits relative to the weapon's median. The reader draws the inference.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RerollRead {
    /// Kuva this spin costs.
    pub kuva: u32,
    /// The weapon's median trade.
    pub median: f64,
    /// Whether the offer is above that median. A fact about two published
    /// numbers, not a forecast.
    pub above_median: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum Unavailable {
    NoData,
}

/// The limits of the model, worded by the view: `band` (a weapon band, not
/// this roll; popularity is a score, not a trade count), `desirability`,
/// `spliced` (the band mixes spliced and classic rivens since Update 44.1),
/// `rare` (few trades), `skewed` (average far above the median).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum AppraisalCaveat {
    NoData,
    Band,
    Desirability,
    Spliced,
    Rare,
    Skewed,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct Appraisal {
    pub dist: Option<Distribution>,
    /// Set when DE published no usable price for this tier.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unavailable: Option<Unavailable>,
    pub placement: Option<Placement>,
    pub reroll: Option<RerollRead>,
    /// True when the average is dragged well above the median - the average is
    /// then not a typical price and the UI must lead with the median.
    pub skewed: bool,
    /// Notes the UI must show alongside any number - the limits of the model.
    pub caveats: Vec<AppraisalCaveat>,
    /// The offer is at or above the weapon's median and buyers look for this
    /// roll. DE's median counts weak rolls too, so a sellable one may go for
    /// more than the range suggests.
    pub may_sell_higher: bool,
}

/// Kuva for the next spin. A fractional count reads as the spins completed,
/// and a negative one as a fresh riven.
pub fn reroll_cost(rerolls: f64, locked: bool) -> u32 {
    let last = REROLL_KUVA.len() - 1;
    let step = rerolls.floor().max(0.0).min(last as f64) as usize;
    let base = REROLL_KUVA
        .get(step)
        .or(REROLL_KUVA.last())
        .copied()
        .unwrap_or_default();
    if locked {
        base * LOCKED_REROLL_FACTOR
    } else {
        base
    }
}

/// A usable distribution, or None when DE published no price for the tier.
pub fn distribution_of(tier: Option<&RivenTier>) -> Option<Distribution> {
    let tier = tier?;
    if tier.median <= 0.0 {
        return None;
    }
    Some(Distribution {
        median: tier.median,
        avg: tier.avg,
        min: tier.min,
        max: tier.max,
        stddev: tier.stddev,
        pop: tier.pop,
    })
}

/// Ratio of mean to median - how far a few large sales drag the average.
pub fn skew_of(dist: &Distribution) -> Option<f64> {
    (dist.median > 0.0 && dist.avg > 0.0).then_some(dist.avg / dist.median)
}

pub fn placement_of(price: f64, dist: &Distribution) -> Placement {
    if dist.min > 0.0 && price < dist.min {
        return Placement::BelowObserved;
    }
    if dist.max > 0.0 && price > dist.max {
        return Placement::AboveObserved;
    }
    if price < dist.median {
        return Placement::Bottom;
    }
    // An offer AT the median is the typical price by definition. It has to be
    // tested before the skew branch: on a flat market where the average equals
    // the median, falling through would call the most ordinary price on the
    // weapon "above the average", which is both wrong and the opposite of
    // useful.
    if price == dist.median {
        return Placement::Middle;
    }
    // On a skewed market the average sits above the median, so "between them" is
    // a real band. On a flat or left-skewed one there is no such band and
    // anything past the median is the upper part of the range.
    if dist.avg > dist.median && price < dist.avg {
        return Placement::Middle;
    }
    Placement::Upper
}

pub fn reroll_read(price: f64, dist: &Distribution, rerolls: f64, locked: bool) -> RerollRead {
    RerollRead {
        kuva: reroll_cost(rerolls, locked),
        median: dist.median,
        above_median: price > dist.median,
    }
}

/// Whole ISO weeks from `week` to now; None when either cannot be read. A week
/// ahead of the player's clock counts as the current one.
fn weeks_since(week: &str, now_ms: Option<f64>) -> Option<i64> {
    let (year, number) = week.split_once("-W")?;
    let monday = |date: ISOWeekDate| ISOWeekDate::new(date.year(), date.week(), Weekday::Monday);
    let then = ISOWeekDate::new(year.parse().ok()?, number.parse().ok()?, Weekday::Monday).ok()?;
    let now = Timestamp::from_millisecond(now_ms.filter(|n| n.is_finite())? as i64).ok()?;
    let now = monday(now.to_zoned_datetime(TimeZone::UTC).date().iso_week_date()).ok()?;
    let days = then.date().until(now.date()).ok()?.get_days();
    Some(i64::from(days / 7).max(0))
}

/// What a week of players' reports is worth showing with: its age and size, and
/// never its prices.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct PlayersSampleRequest {
    /// ISO week, such as `2026-W47`.
    pub week: String,
    pub sellers: u32,
    #[serde(default)]
    pub now_ms: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
pub struct PlayersSample {
    /// Within [`MAX_PLAYERS_WEEKS`]; false when the age cannot be told.
    pub recent: bool,
    /// Under [`FEW_SELLERS`].
    pub few: bool,
}

pub fn players_sample(request: &PlayersSampleRequest) -> PlayersSample {
    PlayersSample {
        recent: weeks_since(&request.week, request.now_ms)
            .is_some_and(|weeks| weeks <= MAX_PLAYERS_WEEKS),
        few: request.sellers < FEW_SELLERS,
    }
}

/// Appraise an offer against a weapon's distribution.
///
/// `price` is supplied by the user. We do not invent it, and the caveats say so.
pub fn appraise(
    price: Option<f64>,
    tier: Option<&RivenTier>,
    rerolls: f64,
    locked: bool,
    roll: Option<RollVerdict>,
) -> Appraisal {
    let Some(dist) = distribution_of(tier) else {
        return Appraisal {
            dist: None,
            unavailable: Some(Unavailable::NoData),
            placement: None,
            reroll: None,
            skewed: false,
            caveats: vec![AppraisalCaveat::NoData],
            may_sell_higher: false,
        };
    };
    let skewed = skew_of(&dist).is_some_and(|skew| skew >= SKEWED);
    let mut caveats = vec![
        AppraisalCaveat::Band,
        AppraisalCaveat::Desirability,
        AppraisalCaveat::Spliced,
    ];
    if dist.pop <= LOW_POPULARITY {
        caveats.push(AppraisalCaveat::Rare);
    }
    if skewed {
        caveats.push(AppraisalCaveat::Skewed);
    }
    let offer = price.filter(|p| *p > 0.0);
    Appraisal {
        dist: Some(dist),
        unavailable: None,
        placement: offer.map(|p| placement_of(p, &dist)),
        reroll: offer.map(|p| reroll_read(p, &dist, rerolls, locked)),
        skewed,
        caveats,
        may_sell_higher: roll == Some(RollVerdict::Sellable)
            && offer.is_some_and(|p| p >= dist.median),
    }
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct AppraiseRequest {
    #[serde(default)]
    pub price: Option<f64>,
    #[serde(default)]
    pub tier: Option<RivenTier>,
    /// Null reads as a fresh riven.
    #[serde(default)]
    pub rerolls: Option<f64>,
    #[serde(default)]
    pub locked: bool,
    /// Null for a riven the roll guide does not rate.
    #[serde(default)]
    #[ts(optional)]
    pub roll: Option<RollVerdict>,
}

impl AppraiseRequest {
    pub fn run(&self) -> Appraisal {
        appraise(
            self.price,
            self.tier.as_ref(),
            self.rerolls.unwrap_or(0.0),
            self.locked,
            self.roll,
        )
    }
}

/// One auction of a comps sample. The page reads `created` with `Date.parse`, as
/// the listing-age column beside it does, and sends the instant; null when it
/// is missing or malformed.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct CompAsk {
    #[serde(default)]
    pub owner_status: Option<String>,
    #[serde(default)]
    pub created_ms: Option<f64>,
    /// The auction's stat slugs, for how many carry a spliced trait.
    #[serde(default)]
    #[ts(optional)]
    pub traits: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct DescribeCompsRequest {
    pub comps: Vec<CompAsk>,
    #[serde(default)]
    pub now_ms: Option<f64>,
}

/// Owner-status buckets. Anything unrecognized stays `unknown` rather than
/// being folded into `offline`, which would be a claim WFM did not make.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, TS)]
pub struct CompsStatusCounts {
    pub online: usize,
    pub ingame: usize,
    pub offline: usize,
    pub unknown: usize,
}

/// What the comps sample on screen actually is.
///
/// The sample is the cheapest eligible auctions for one weapon, not
/// attribute-matched comparables and not a record of completed sales. Listing
/// age is not time-to-sale, and an update is not evidence that a seller is
/// reachable - so this describes the sample and stops there: no verdict, no
/// liquidity score, no "how fast this sells".
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct CompsSampleRead {
    pub size: usize,
    pub dated: usize,
    pub oldest_ask_days: Option<f64>,
    pub newest_ask_days: Option<f64>,
    /// Asks carrying a spliced trait: since Update 44.1 the sample mixes
    /// spliced and classic rivens.
    pub spliced: usize,
    pub status: CompsStatusCounts,
}

pub fn describe_comps(comps: &[CompAsk], now_ms: Option<f64>) -> CompsSampleRead {
    let mut status = CompsStatusCounts::default();
    let mut ages: Vec<f64> = Vec::new();
    let now = now_ms.filter(|n| n.is_finite());
    for comp in comps {
        match comp.owner_status.as_deref() {
            Some("online") => status.online += 1,
            Some("ingame") => status.ingame += 1,
            Some("offline") => status.offline += 1,
            _ => status.unknown += 1,
        }
        let (Some(now), Some(created)) = (now, comp.created_ms.filter(|c| c.is_finite())) else {
            continue;
        };
        let days = ((now - created) / DAY_MS).floor();
        if days >= 0.0 {
            ages.push(days);
        }
    }
    CompsSampleRead {
        size: comps.len(),
        spliced: comps
            .iter()
            .filter(|comp| {
                comp.traits
                    .iter()
                    .flatten()
                    .any(|slug| super::is_spliced_stat(slug))
            })
            .count(),
        dated: ages.len(),
        oldest_ask_days: ages.iter().copied().reduce(f64::max),
        newest_ask_days: ages.iter().copied().reduce(f64::min),
        status,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rivens::tests::same;
    use serde_json::{json, Value};

    fn fixture() -> Value {
        serde_json::from_str(include_str!(
            "../../../../tests/fixtures/rivens/appraise.json"
        ))
        .unwrap()
    }

    /// The page sends each tier field as `Number(x) || 0`.
    fn tier_of(v: &Value) -> Option<RivenTier> {
        let o = v.as_object()?;
        let n = |k: &str| o.get(k).and_then(Value::as_f64).unwrap_or(0.0);
        Some(RivenTier {
            avg: n("avg"),
            median: n("median"),
            min: n("min"),
            max: n("max"),
            stddev: n("stddev"),
            pop: n("pop"),
        })
    }

    fn base(over: Value) -> RivenTier {
        let mut t =
            json!({ "avg": 210, "median": 195, "min": 7, "max": 980, "stddev": 120, "pop": 37 });
        for (k, v) in over.as_object().unwrap() {
            t[k] = v.clone();
        }
        tier_of(&t).unwrap()
    }

    #[test]
    fn appraisals_match_the_shared_fixture() {
        let cases = fixture()["appraise"].as_array().unwrap().clone();
        assert!(cases.len() > 300);
        for c in cases {
            let tier = tier_of(&c["tier"]);
            let got = appraise(
                c["price"].as_f64(),
                tier.as_ref(),
                c["rerolls"].as_f64().unwrap(),
                c["locked"].as_bool().unwrap(),
                serde_json::from_value(c["roll"].clone()).unwrap(),
            );
            same(
                &serde_json::to_value(&got).unwrap(),
                &c["expected"],
                c["name"].as_str().unwrap(),
            );
        }
    }

    #[test]
    fn players_samples_match_the_shared_fixture() {
        for c in fixture()["players_samples"].as_array().unwrap() {
            let request: PlayersSampleRequest =
                serde_json::from_value(c["request"].clone()).unwrap();
            same(
                &serde_json::to_value(players_sample(&request)).unwrap(),
                &c["expected"],
                c["name"].as_str().unwrap(),
            );
        }
    }

    #[test]
    fn a_players_price_ages_by_iso_week_across_the_year_end() {
        // Friday 2027-01-08 is in 2027-W01; 2026 has 53 ISO weeks.
        let now = Some(1_799_366_400_000.0);
        assert_eq!(weeks_since("2027-W01", now), Some(0));
        assert_eq!(weeks_since("2026-W53", now), Some(1));
        assert_eq!(weeks_since("2026-W49", now), Some(5));
        assert_eq!(weeks_since("2027-W03", now), Some(0), "a slow clock");
        for bad in ["", "2026", "2026-W", "2026-W54", "week 5"] {
            assert_eq!(weeks_since(bad, now), None, "{bad}");
        }
        assert_eq!(weeks_since("2026-W53", None), None);
        assert_eq!(weeks_since("2026-W53", Some(f64::NAN)), None);
    }

    #[test]
    fn comps_reads_match_the_shared_fixture() {
        for c in fixture()["describe_comps"].as_array().unwrap() {
            let comps: Vec<CompAsk> = serde_json::from_value(c["comps"].clone()).unwrap();
            let got = describe_comps(&comps, c["now_ms"].as_f64());
            same(
                &serde_json::to_value(&got).unwrap(),
                &c["expected"],
                c["name"].as_str().unwrap(),
            );
        }
    }

    #[test]
    fn pop_is_a_score_so_a_thin_band_still_places() {
        assert_eq!(
            distribution_of(Some(&base(json!({ "pop": 0 })))).map(|d| d.median),
            Some(195.0)
        );
        let rare = appraise(
            Some(200.0),
            Some(&base(json!({ "pop": LOW_POPULARITY }))),
            0.0,
            false,
            None,
        );
        assert!(rare.placement.is_some() && rare.caveats.contains(&AppraisalCaveat::Rare));
        let thin = appraise(
            Some(200.0),
            Some(&base(json!({ "pop": LOW_POPULARITY + 1.0 }))),
            0.0,
            false,
            None,
        );
        assert!(!thin.caveats.contains(&AppraisalCaveat::Rare));
    }

    #[test]
    fn the_skewed_market_never_yields_an_impossible_price() {
        // 90 sales at 10p and 10 at 1,000p: the distribution a normal fit got backwards.
        let skewed = base(
            json!({ "avg": 109, "median": 10, "min": 10, "max": 1000, "stddev": 297, "pop": 100 }),
        );
        let d = distribution_of(Some(&skewed)).unwrap();
        assert!((skew_of(&d).unwrap() - 10.9).abs() < 0.05);
        assert_eq!(placement_of(10.0, &d), Placement::Middle);
        assert_eq!(placement_of(9.0, &d), Placement::BelowObserved);
        let a = appraise(Some(10.0), Some(&skewed), 0.0, false, None);
        assert!(a.skewed && a.caveats.contains(&AppraisalCaveat::Skewed));
        let reroll = a.reroll.unwrap();
        for n in [
            d.median,
            d.avg,
            d.min,
            reroll.median,
            f64::from(reroll.kuva),
        ] {
            assert!(n >= 0.0);
        }
    }

    #[test]
    fn an_offer_at_the_median_is_typical_on_any_market() {
        let flat = distribution_of(Some(&base(
            json!({ "avg": 100, "median": 100, "min": 90, "max": 110 }),
        )))
        .unwrap();
        assert_eq!(placement_of(100.0, &flat), Placement::Middle);
        assert_eq!(placement_of(105.0, &flat), Placement::Upper);
        let left = distribution_of(Some(&base(
            json!({ "avg": 80, "median": 100, "min": 40, "max": 120 }),
        )))
        .unwrap();
        assert_eq!(placement_of(100.0, &left), Placement::Middle);
    }

    #[test]
    fn reroll_cost_climbs_caps_and_doubles_when_locked() {
        assert_eq!(
            [0.0, 4.0, 9.0, 50.0, -3.0, 2.7].map(|r| reroll_cost(r, false)),
            [900, 1700, 3500, 3500, 900, 1200]
        );
        assert_eq!(reroll_cost(0.0, true), 1800);
        assert_eq!(reroll_cost(50.0, true), 7000);
    }

    #[test]
    fn no_price_leaves_the_band_without_a_placement() {
        let a = appraise(None, Some(&base(json!({}))), 0.0, false, None);
        assert!(a.dist.is_some() && a.placement.is_none() && a.reroll.is_none());
        let nonsense = appraise(Some(0.0), Some(&base(json!({}))), 0.0, false, None);
        assert!(nonsense.placement.is_none());
        let none = appraise(
            Some(200.0),
            Some(&base(json!({ "median": 0 }))),
            0.0,
            false,
            None,
        );
        assert_eq!(none.unavailable, Some(Unavailable::NoData));
    }
}
