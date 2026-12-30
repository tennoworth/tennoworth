use super::*;

use crate::math::sell_priority::slow_to_sell;

/// Plat per trace a refinement must clear to be recommended. Traces are farmed
/// one relic at a time, so it has to be a real bar, not merely positive. The
/// refinement ladder quotes it from the generated web bindings.
pub const REFINE_WORTH_IT: f64 = 0.15;
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum Refinement {
    Intact,
    Exceptional,
    Flawless,
    Radiant,
}
impl Refinement {
    fn key(self) -> &'static str {
        match self {
            Self::Intact => "intact",
            Self::Exceptional => "exceptional",
            Self::Flawless => "flawless",
            Self::Radiant => "radiant",
        }
    }
    fn traces(self) -> f64 {
        match self {
            Self::Intact => 0.0,
            Self::Exceptional => 25.0,
            Self::Flawless => 50.0,
            Self::Radiant => 100.0,
        }
    }
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RelicEv {
    pub refinement: Refinement,
    pub ev: f64,
    pub traces: f64,
    pub gain_over_intact: f64,
    pub plat_per_trace: Option<f64>,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum RelicVerdict {
    Crack,
    Refine,
    SellIntact,
    Thin,
    Unknown,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
pub struct RelicDecision {
    pub ladder: Vec<RelicEv>,
    pub best: Option<RelicEv>,
    pub sell_now: f64,
    pub moving_count: usize,
    pub total_rewards: usize,
    pub verdict: RelicVerdict,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RelicPlanReward {
    pub slug: String,
    pub name: String,
    pub rarity: String,
    pub chance: f64,
    pub low_sell: f64,
    pub vol_48h: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct RelicPlanEntry {
    pub relic_slug: String,
    pub relic_name: String,
    pub owned: f64,
    pub epp: f64,
    pub epp_owned: f64,
    /// What following the decision brings for every owned copy: the sale where
    /// it says to sell, the refined crack less its traces where it says to
    /// refine, otherwise the plain crack.
    pub stack_value: f64,
    pub sell_now: f64,
    /// The relic's own sales in 48 hours, for the slow to sell label; absent
    /// when the snapshot does not say.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sell_vol: Option<f64>,
    pub moving_count: usize,
    pub total_rewards: usize,
    pub rewards: Vec<RelicPlanReward>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub decision: Option<RelicDecision>,
}
fn chance_at(reward: &Value, refinement: Refinement) -> Option<f64> {
    reward
        .get("chances")
        .and_then(|chances| chances.get(refinement.key()))
        .unwrap_or(&Value::Null)
        .as_f64()
        .filter(|c| c.is_finite())
        .or_else(|| {
            if refinement == Refinement::Intact {
                reward["chance"].as_f64().filter(|c| c.is_finite())
            } else {
                None
            }
        })
}
fn ev_at(rewards: &[Value], market: &Value, refinement: Refinement) -> Option<f64> {
    if rewards.is_empty() {
        return None;
    }
    let mut ev = 0.0;
    for r in rewards {
        let chance = chance_at(r, refinement)?;
        let count = if r["item_count"].is_null() {
            1.0
        } else {
            num(&r["item_count"])
        };
        ev += chance / 100.0 * price(market, &name(r, "reward_slug")).unwrap_or(0.0) * count;
    }
    (ev >= 0.0 && ev.is_finite()).then_some(ev)
}
pub fn decide_relic(rewards: &[Value], slug: &str, market: &Value) -> RelicDecision {
    let intact = ev_at(rewards, market, Refinement::Intact);
    let mut ladder = Vec::new();
    for refinement in [
        Refinement::Intact,
        Refinement::Exceptional,
        Refinement::Flawless,
        Refinement::Radiant,
    ] {
        if let Some(ev) = ev_at(rewards, market, refinement) {
            let traces = refinement.traces();
            let gain = intact.map_or(0.0, |n| ev - n);
            ladder.push(RelicEv {
                refinement,
                ev,
                traces,
                gain_over_intact: gain,
                plat_per_trace: if traces > 0.0 {
                    Some(gain / traces)
                } else {
                    None
                },
            });
        }
    }
    let mut best = ladder
        .iter()
        .find(|l| l.refinement == Refinement::Intact)
        .cloned();
    let mut refined: Option<RelicEv> = None;
    for rung in &ladder {
        if rung.plat_per_trace.is_some_and(|p| p >= REFINE_WORTH_IT)
            && refined.as_ref().is_none_or(|r| rung.ev > r.ev)
        {
            refined = Some(rung.clone());
        }
    }
    if refined.is_some() {
        best = refined;
    }
    let moving_count = rewards
        .iter()
        .filter(|r| field(entry(market, &name(r, "reward_slug")), "vol") >= 5.0)
        .count();
    let sell_now = price(market, slug).unwrap_or(0.0);
    let verdict = match &best {
        None => RelicVerdict::Unknown,
        Some(_) if moving_count == 0 => RelicVerdict::Thin,
        Some(b) if sell_now > 0.0 && sell_now >= after_traces(b) => RelicVerdict::SellIntact,
        Some(b) if b.refinement != Refinement::Intact => RelicVerdict::Refine,
        Some(_) => RelicVerdict::Crack,
    };
    RelicDecision {
        ladder,
        best,
        sell_now,
        moving_count,
        total_rewards: rewards.len(),
        verdict,
    }
}
/// What a rung brings once its traces are charged at the price it had to beat
/// to be recommended, so a recommended one never brings less than the plain
/// crack.
fn after_traces(rung: &RelicEv) -> f64 {
    rung.ev - rung.traces * REFINE_WORTH_IT
}
/// What one copy brings under its decision.
fn advised_value(epp: f64, decision: Option<&RelicDecision>) -> f64 {
    let Some(d) = decision else { return epp };
    match (&d.verdict, &d.best) {
        (RelicVerdict::SellIntact, _) => d.sell_now,
        (RelicVerdict::Refine, Some(rung)) => after_traces(rung),
        _ => epp,
    }
}
/// An owned relic as the whole-stack order counts it.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct RelicStack {
    pub stack_value: f64,
    pub epp_owned: f64,
    /// The player cracks it unrefined whatever the advice, so it counts as
    /// the plain crack.
    pub crack_anyway: bool,
}
impl RelicStack {
    fn worth(&self) -> f64 {
        if self.crack_anyway {
            self.epp_owned
        } else {
            self.stack_value
        }
    }
}
/// The stacks from most to least valuable, as positions in `stacks`.
pub fn rank_relic_stacks(stacks: &[RelicStack]) -> Vec<usize> {
    let mut order: Vec<(usize, f64)> = stacks.iter().map(RelicStack::worth).enumerate().collect();
    order.sort_by(|a, b| b.1.total_cmp(&a.1));
    order.into_iter().map(|(at, _)| at).collect()
}
/// An owned relic as the Expected total counts it.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct RelicSale {
    #[serde(flatten)]
    #[ts(flatten)]
    pub stack: RelicStack,
    /// The row says to sell it intact.
    pub sells: bool,
    /// Its own sales in 48 hours; `None` when the snapshot does not say.
    pub sell_vol: Option<f64>,
}
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct RelicTotals {
    /// What following every row brings, without the sales that may not happen.
    pub expected: f64,
    /// The relics to sell intact that hardly anybody buys, at what their rows
    /// count: plat the player gets only if a buyer turns up.
    pub if_sold: f64,
}
pub fn relic_totals(rows: &[RelicSale]) -> RelicTotals {
    let mut totals = RelicTotals {
        expected: 0.0,
        if_sold: 0.0,
    };
    for row in rows {
        let worth = row.stack.worth();
        if row.sells && !row.stack.crack_anyway && row.sell_vol.is_some_and(slow_to_sell) {
            totals.if_sold += worth;
        } else {
            totals.expected += worth;
        }
    }
    totals
}
pub fn relic_plan(r: &PlannerRequest) -> Vec<RelicPlanEntry> {
    let mut out = Vec::new();
    for rec in &r.owned {
        if rec.subtype.as_deref() != Some("intact") {
            continue;
        }
        let Some(table) = r
            .market
            .get("relic_rewards")
            .and_then(|rewards| rewards.get(&rec.slug))
            .unwrap_or(&Value::Null)
            .as_array()
            .filter(|r| !r.is_empty())
        else {
            continue;
        };
        let mut epp = 0.0;
        let mut rewards = Vec::new();
        let mut moving_count = 0;
        for reward in table {
            let Some(chance) = reward["chance"].as_f64() else {
                epp = f64::NAN;
                break;
            };
            let slug = name(reward, "reward_slug");
            let p = price(&r.market, &slug).unwrap_or(0.0);
            let vol = field(entry(&r.market, &slug), "vol");
            let item_count = if reward["item_count"].is_null() {
                1.0
            } else {
                num(&reward["item_count"])
            };
            epp += chance / 100.0 * p * item_count;
            if vol >= 5.0 {
                moving_count += 1;
            }
            rewards.push(RelicPlanReward {
                slug,
                name: name(reward, "reward_name"),
                rarity: name(reward, "rarity"),
                chance,
                low_sell: p,
                vol_48h: vol,
            });
        }
        if !epp.is_finite() || epp <= 0.0 {
            continue;
        }
        rewards.sort_by(|a, b| b.chance.total_cmp(&a.chance));
        let decision = decide_relic(table, &rec.slug, &r.market);
        let sell_now = decision.sell_now;
        let decision = (decision.ladder.len() > 1).then_some(decision);
        out.push(RelicPlanEntry {
            relic_slug: rec.slug.clone(),
            relic_name: rec.name.clone(),
            owned: rec.count,
            epp,
            epp_owned: epp * rec.count,
            stack_value: advised_value(epp, decision.as_ref()) * rec.count,
            sell_now,
            sell_vol: entry(&r.market, &rec.slug)["vol"]
                .as_f64()
                .filter(|vol| vol.is_finite()),
            moving_count,
            total_rewards: table.len(),
            rewards,
            decision,
        });
    }
    out.sort_by(|a, b| b.epp.total_cmp(&a.epp));
    cap(out, r.limit.unwrap_or(3))
}

pub fn validate_relic_request(r: &PlannerRequest) -> Result<(), String> {
    for rec in r
        .owned
        .iter()
        .filter(|rec| rec.subtype.as_deref() == Some("intact"))
    {
        let Some(table) = r
            .market
            .get("relic_rewards")
            .and_then(|rewards| rewards.get(&rec.slug))
            .and_then(Value::as_array)
        else {
            continue;
        };
        for reward in table {
            if !reward
                .get("chance")
                .and_then(Value::as_f64)
                .is_some_and(f64::is_finite)
                || ["reward_slug", "reward_name", "rarity"]
                    .iter()
                    .any(|key| !reward.get(key).is_some_and(Value::is_string))
                || reward.get("item_count").is_some_and(|value| {
                    !value.is_null() && !value.as_f64().is_some_and(f64::is_finite)
                })
            {
                return Err(
                    "The relic reward table contains invalid chance, identity, or item-count data."
                        .to_owned(),
                );
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_stack_is_ranked_by_the_action_its_row_recommends() {
        let reward = |slug: &str, intact: f64, radiant: f64| {
            json!([{ "reward_slug": slug, "reward_name": slug, "rarity": "rare", "chance": intact,
                "chances": { "intact": intact, "exceptional": intact, "flawless": intact, "radiant": radiant } }])
        };
        let owned = |slug: &str| json!({ "slug": slug, "name": slug, "count": 10, "type": "Relics", "subtype": "intact", "kept_lvl": null, "leveled": 0 });
        let plan = relic_plan(
            &serde_json::from_value(json!({
                "owned": [owned("sells"), owned("refines"), owned("cracks")],
                "market": {
                    "items": {
                        "part": { "low_sell": 100, "vol": 40 },
                        "sells": { "low_sell": 12, "vol": 40 },
                    },
                    "relic_rewards": {
                        "sells": reward("part", 5.0, 5.0),
                        "refines": reward("part", 10.0, 30.0),
                        "cracks": reward("part", 11.0, 11.0),
                    },
                },
                "limit": 10,
            }))
            .unwrap(),
        );
        let ranked = |overruled: &str| {
            let stacks: Vec<_> = plan
                .iter()
                .map(|p| RelicStack {
                    stack_value: p.stack_value,
                    epp_owned: p.epp_owned,
                    crack_anyway: p.relic_slug == overruled,
                })
                .collect();
            rank_relic_stacks(&stacks)
                .into_iter()
                .filter_map(|at| plan.get(at))
                .map(|p| (p.relic_slug.as_str(), p.stack_value.round()))
                .collect::<Vec<_>>()
        };
        // Ten radiant cracks at 30p, less 100 traces each at 0.15p, beat ten
        // sales at 12p and ten plain cracks at 11p.
        assert_eq!(
            ranked(""),
            [("refines", 150.0), ("sells", 120.0), ("cracks", 110.0)]
        );
        // Overruled, the refine is ten plain cracks at 10p.
        let order: Vec<_> = ranked("refines").iter().map(|row| row.0).collect();
        assert_eq!(order, ["sells", "cracks", "refines"]);
        // The order the plan comes in stays one solo, unrefined crack.
        let sent: Vec<_> = plan.iter().map(|p| p.relic_slug.as_str()).collect();
        assert_eq!(sent, ["cracks", "refines", "sells"]);
    }

    #[test]
    fn a_sale_that_may_not_happen_is_left_out_of_the_expected_total() {
        let row = |stack: f64, crack_anyway: bool, sells: bool, sell_vol: Option<f64>| RelicSale {
            stack: RelicStack {
                stack_value: stack,
                epp_owned: 9.0,
                crack_anyway,
            },
            sells,
            sell_vol,
        };
        let total = |rows: &[RelicSale]| {
            let t = relic_totals(rows);
            (t.expected, t.if_sold)
        };
        assert_eq!(total(&[row(200.0, false, true, Some(4.0))]), (0.0, 200.0));
        assert_eq!(total(&[row(200.0, false, true, Some(5.0))]), (200.0, 0.0));
        // Not known to be slow, cracked rather than sold, and cracked by choice.
        assert_eq!(total(&[row(200.0, false, true, None)]), (200.0, 0.0));
        assert_eq!(total(&[row(200.0, false, false, Some(0.0))]), (200.0, 0.0));
        assert_eq!(total(&[row(200.0, true, true, Some(0.0))]), (9.0, 0.0));
        assert_eq!(
            total(&[
                row(200.0, false, true, Some(0.0)),
                row(30.0, false, false, None)
            ]),
            (30.0, 200.0)
        );
    }

    #[test]
    fn a_relic_carries_its_own_sales_and_an_unstated_count_is_not_zero() {
        let owned =
            |slug: &str| json!({ "slug": slug, "name": slug, "count": 1, "subtype": "intact" });
        let table = json!([{ "reward_slug": "part", "reward_name": "part", "rarity": "rare", "chance": 10.0 }]);
        let plan = relic_plan(
            &serde_json::from_value(json!({
                "owned": [owned("still"), owned("sells"), owned("unstated"), owned("unpriced")],
                "market": {
                    "items": {
                        "part": { "low_sell": 100, "vol": 40 },
                        "still": { "low_sell": 300, "vol": 0 },
                        "sells": { "low_sell": 30, "vol": 12 },
                        "unstated": { "low_sell": 30 },
                    },
                    "relic_rewards": { "still": table, "sells": table, "unstated": table, "unpriced": table },
                },
                "limit": 10,
            }))
            .unwrap(),
        );
        let mut sales: Vec<_> = plan
            .iter()
            .map(|p| (p.relic_slug.as_str(), p.sell_vol))
            .collect();
        sales.sort_by_key(|(slug, _)| *slug);
        assert_eq!(
            sales,
            [
                ("sells", Some(12.0)),
                ("still", Some(0.0)),
                ("unpriced", None),
                ("unstated", None)
            ]
        );
    }

    #[test]
    fn a_sale_is_compared_with_the_refine_after_its_traces() {
        // One reward at 100p: its chance is the expected value.
        let decide = |intact: f64, radiant: f64, sale: f64| {
            let rewards = [
                json!({ "reward_slug": "part", "chance": intact, "chances": { "radiant": radiant } }),
            ];
            let market = json!({ "items": { "part": { "low_sell": 100, "vol": 40 }, "relic": { "low_sell": sale, "vol": 40 } } });
            let decision = decide_relic(&rewards, "relic", &market);
            let worth = advised_value(intact, Some(&decision));
            (format!("{:?}", decision.verdict), worth)
        };
        // Radiant shows 30p and brings 15p after 100 traces at 0.15p.
        assert_eq!(decide(10.0, 30.0, 14.0).0, "Refine");
        assert_eq!(decide(10.0, 30.0, 20.0).0, "SellIntact");
        assert_eq!(decide(20.0, 30.0, 21.0).0, "SellIntact");
        assert_eq!(decide(20.0, 30.0, 19.0).0, "Crack");
        // The verdict is never worth less than the sale or the plain crack.
        for intact in 1..40 {
            for radiant in intact..60 {
                for sale in 1..60 {
                    let (intact, sale) = (f64::from(intact), f64::from(sale));
                    let (_, worth) = decide(intact, f64::from(radiant), sale);
                    assert!(
                        worth >= intact.max(sale) - 1e-9,
                        "{intact}/{radiant}/{sale}"
                    );
                }
            }
        }
    }
}
