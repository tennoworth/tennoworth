use super::*;
use crate::sell_filter::Act;
use std::collections::BTreeMap;
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum SetRecoKind {
    NearComplete,
    CompleteWithExtras,
    Extras,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct SetRecoPart {
    pub slug: String,
    pub name: String,
    pub count: f64,
    pub required: f64,
    pub low_sell: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct MissingSetPart {
    pub slug: String,
    pub name: String,
    pub quantity: f64,
    pub low_sell: f64,
}
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct SetReco {
    pub kind: SetRecoKind,
    pub set_slug: String,
    pub set_name: String,
    /// What one set would sell for: its clearing price, as Sell values it.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub set_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub set_top_buy: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub set_vol: Option<f64>,
    pub parts: Vec<SetRecoPart>,
    /// What the owned parts would sell for on their own, at their clearing
    /// prices.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub parts_price: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub missing: Option<Vec<MissingSetPart>>,
    /// What buying the missing parts costs: their lowest asks.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub missing_cost: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub instant_uplift: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub extras: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub extras_plat: Option<f64>,
    /// Whole sets the owned parts make, on a row whose parts make one.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sets: Option<f64>,
    /// The set-or-parts answer ([`sells_as_set`]) on a row whose parts make
    /// a whole set: true sells those sets, false sells every part. Absent
    /// when a price is unknown, and then the parts are sold as parts.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub set_wins: Option<bool>,
    /// The part copies the row lists as parts: the spares past the sets it
    /// sells, or every copy when the parts sell better.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub spares: Option<Vec<SpareCopies>>,
    /// What the row is worth at clearing prices: the uplift over the owned
    /// parts for a set to complete, otherwise what its sets and spares sell
    /// for.
    pub net_plat: f64,
}
/// What a Set picks row tells the player to do.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SetPickAction {
    CompleteSet,
    SellSets,
    ListParts,
    ListSpares,
    /// Sell says to wait on everything the row would list.
    Wait,
}

/// A part a Set picks row lists: the copies Sell offers of it, and Sell's
/// answer on it.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct SetPickPart {
    pub slug: String,
    pub count: f64,
    pub act: Option<Act>,
}

/// A Set picks row and the answers Sell gives what it would list.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct SetPickRequest {
    pub reco: SetReco,
    /// Sell's answer on the set, for a row that sells or completes sets.
    pub set_act: Option<Act>,
    pub parts: Vec<SetPickPart>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct SetPickAnswer {
    pub set_slug: String,
    pub action: SetPickAction,
    /// Sell says to wait on all the row lists, or on the set it completes.
    pub waits: bool,
    /// What the row says to list is worth; everything it holds when it says
    /// to wait; the gain of completing a set.
    pub plat: f64,
    /// The parts' share of `plat`.
    pub parts_plat: f64,
    /// Sales in 48h of the slowest part the row lists; absent on a row that
    /// sells or completes sets, which shows the set's.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub sell_vol: Option<f64>,
    /// That part, when the row lists more than one: the others sell at least
    /// as fast.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub slowest_part: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct SetPicks {
    /// Most valuable first, the rows that wait after the rest.
    pub rows: Vec<SetPickAnswer>,
    /// What the rows say to list now, together: no set to complete, nothing
    /// that waits.
    pub to_list: f64,
}

fn waits(act: &Option<Act>) -> bool {
    *act == Some(Act::Wait)
}

/// The row's instruction. Sell and Set picks must not send the player two
/// ways about one item, so a row names only what Sell would not hold: a set
/// to wait on leaves its spares to list, and a row with nothing else waits.
fn set_pick_action(r: &SetPickRequest) -> SetPickAction {
    if matches!(r.reco.kind, SetRecoKind::NearComplete) {
        return SetPickAction::CompleteSet;
    }
    let parts_wait = r.parts.iter().all(|part| waits(&part.act));
    if sells_sets(&r.reco) && !waits(&r.set_act) {
        SetPickAction::SellSets
    } else if parts_wait && (sells_sets(&r.reco) || !r.parts.is_empty()) {
        SetPickAction::Wait
    } else if sells_sets(&r.reco) || matches!(r.reco.kind, SetRecoKind::Extras) {
        SetPickAction::ListSpares
    } else {
        SetPickAction::ListParts
    }
}

fn sells_sets(reco: &SetReco) -> bool {
    matches!(reco.kind, SetRecoKind::CompleteWithExtras) && reco.set_wins == Some(true)
}

fn set_pick(r: &SetPickRequest) -> SetPickAnswer {
    let action = set_pick_action(r);
    let counts = |act: &Option<Act>| action == SetPickAction::Wait || !waits(act);
    let price = |slug: &str| {
        let spares = r.reco.spares.iter().flatten();
        spares
            .filter(|spare| spare.slug == slug)
            .map(|spare| spare.price)
            .sum::<f64>()
    };
    let parts_plat = r
        .parts
        .iter()
        .filter(|part| counts(&part.act))
        .map(|part| part.count * price(&part.slug))
        .sum();
    let sets_plat = if sells_sets(&r.reco) && counts(&r.set_act) {
        r.reco.sets.unwrap_or(0.0) * r.reco.set_price.unwrap_or(0.0)
    } else {
        0.0
    };
    let shows_set = sells_sets(&r.reco) || action == SetPickAction::CompleteSet;
    let held = |slug: &str| (r.parts.iter()).any(|part| part.slug == slug && !counts(&part.act));
    let listed: Vec<&SpareCopies> = (r.reco.spares.iter().flatten())
        .filter(|spare| !shows_set && !held(&spare.slug))
        .collect();
    let slowest = listed.iter().min_by(|a, b| a.vol.total_cmp(&b.vol));
    SetPickAnswer {
        set_slug: r.reco.set_slug.clone(),
        action,
        waits: action == SetPickAction::Wait
            || (action == SetPickAction::CompleteSet && waits(&r.set_act)),
        plat: if action == SetPickAction::CompleteSet {
            r.reco.net_plat
        } else {
            sets_plat + parts_plat
        },
        parts_plat,
        sell_vol: slowest.map(|spare| spare.vol),
        slowest_part: slowest
            .filter(|_| listed.len() > 1)
            .map(|spare| spare.name.clone()),
    }
}

pub fn set_picks(requests: &[SetPickRequest]) -> SetPicks {
    let mut rows: Vec<SetPickAnswer> = requests.iter().map(set_pick).collect();
    rows.sort_by(|a, b| a.waits.cmp(&b.waits).then(b.plat.total_cmp(&a.plat)));
    let to_list = rows
        .iter()
        .filter(|row| !matches!(row.action, SetPickAction::CompleteSet | SetPickAction::Wait))
        .map(|row| row.plat)
        .sum();
    SetPicks { rows, to_list }
}
/// Copies of one part a Set picks row lists as parts.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct SpareCopies {
    pub slug: String,
    pub name: String,
    pub count: f64,
    /// What one copy would sell for: its clearing price.
    pub price: f64,
    /// Its sales in 48h.
    pub vol: f64,
}
/// A set is the better sale only when it beats its parts by at least this
/// much plat and this share of the parts' total, whichever is more: a few plat
/// over the parts does not pay for the set's thinner market.
const SET_EDGE_PLAT: f64 = 5.0;
const SET_EDGE_SHARE: f64 = 0.10;
/// Under this many sales in 48h Set picks labels a set slow to sell, and the
/// parts win whatever the price says.
const SET_LIQUID_VOL: f64 = 5.0;

/// The set rule's answer with the numbers behind it, so a page can say which
/// condition decided it.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct SetVerdict {
    pub wins: bool,
    /// How far the set is ahead of its parts (negative when behind), to the
    /// hundredth of a plat.
    pub lead: f64,
    /// The lead the rule asks for, to the hundredth: the greater of
    /// `edge_flat` and `edge_share` of the parts.
    pub edge_needed: f64,
    pub edge_flat: f64,
    pub edge_share: f64,
    pub lead_ok: bool,
    /// The set volume the rule asks for, in sales per 48h.
    pub volume_needed: f64,
    pub volume_ok: bool,
}

/// Whether a set is the better sale than its parts: ahead of their total by
/// the margin above, and selling often enough. The desktop's set picks and
/// the hosted site's set pages both answer with this.
///
/// The lead and the margin are compared in hundredths of a plat: prices come
/// in tenths, and a lead of 16.4 - 11.4 is 4.999... in floating point, which
/// would lose an exact tie at the margin.
pub fn set_verdict(set_price: f64, parts_total: f64, set_volume: f64) -> SetVerdict {
    let cents = |v: f64| (v * 100.0).round() / 100.0;
    let lead = cents(set_price - parts_total);
    let edge_needed = cents(SET_EDGE_PLAT.max(SET_EDGE_SHARE * parts_total));
    let lead_ok = lead >= edge_needed;
    let volume_ok = set_volume >= SET_LIQUID_VOL;
    SetVerdict {
        wins: lead_ok && volume_ok,
        lead,
        edge_needed,
        edge_flat: SET_EDGE_PLAT,
        edge_share: SET_EDGE_SHARE,
        lead_ok,
        volume_needed: SET_LIQUID_VOL,
        volume_ok,
    }
}

pub fn set_beats_parts(set_price: f64, parts_total: f64, set_volume: f64) -> bool {
    set_verdict(set_price, parts_total, set_volume).wins
}

/// Whether a complete set is sold as the set rather than as its parts: the
/// set rule on what the set would sell for and its 48h volume against what
/// one set's worth of parts would. Sell, Set picks and Trade Session all
/// answer with this, so the three never disagree about one set, and they
/// judge the prices their rows are worth: one 9p ask on a 45p set does not
/// send its 33p of parts out one by one. `None` when the set or a part has no
/// price; nothing is then sold as a set.
pub fn sells_as_set(
    set_price: f64,
    set_volume: f64,
    parts: impl IntoIterator<Item = (f64, Option<f64>)>,
) -> Option<bool> {
    let parts = parts_total(parts)?;
    (set_price.is_finite() && set_price > 0.0)
        .then(|| set_beats_parts(set_price, parts, set_volume))
}

/// One set's price against its parts' total, per set; volume is the set's
/// sales in 48h.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct SetVsPartsRequest {
    pub set_price: f64,
    pub parts_total: f64,
    pub set_volume: f64,
}

/// A set the owned parts complete, and which sells better: the set or its
/// parts. Prices are per set; `parts_low_sell` is what one set's worth of
/// parts asks for together.
#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CompleteSet {
    pub set_slug: String,
    pub set_name: String,
    /// Whole sets the owned parts make.
    pub copies: f64,
    pub parts: Vec<SetRecoPart>,
    /// What the set would sell for: its clearing price.
    pub set_price: f64,
    pub set_vol: f64,
    /// What one set's worth of the parts would sell for together.
    pub parts_price: f64,
    pub set_wins: bool,
}

/// Every set the owned parts complete, with its set-or-parts verdict. Parts
/// win unless the set is ahead by the margin and sells often enough. A set
/// whose price, or one of whose parts' prices, is unknown gets no verdict.
pub fn complete_sets(r: &PlannerRequest) -> Vec<CompleteSet> {
    let Some(sets) = r.market.get("set_to_parts").and_then(Value::as_object) else {
        return vec![];
    };
    let mut out = Vec::new();
    for (slug, info) in sets {
        let Some(parts) = info["parts"].as_array().filter(|p| !p.is_empty()) else {
            continue;
        };
        let mut rows = Vec::new();
        for p in parts {
            let part_slug = name(p, "slug");
            let count: f64 = r
                .owned
                .iter()
                .filter(|rec| {
                    rec.subtype.as_deref().is_none_or(str::is_empty) && rec.slug == part_slug
                })
                .map(|rec| rec.count)
                .sum();
            rows.push(SetRecoPart {
                name: name(p, "component_name"),
                low_sell: field(entry(&r.market, &part_slug), "low_sell"),
                required: field(p, "quantity").floor().max(1.0),
                slug: part_slug,
                count,
            });
        }
        let copies = rows
            .iter()
            .map(|p| (p.count / p.required).floor())
            .fold(f64::INFINITY, f64::min);
        let set_entry = entry(&r.market, slug);
        let set_price = price(&r.market, slug).unwrap_or(0.0);
        let set_vol = field(set_entry, "vol");
        let prices = || rows.iter().map(|p| (p.required, price(&r.market, &p.slug)));
        let (Some(parts_price), Some(set_wins)) = (
            parts_total(prices()),
            sells_as_set(set_price, set_vol, prices()),
        ) else {
            continue;
        };
        if !(copies >= 1.0 && copies.is_finite()) {
            continue;
        }
        out.push(CompleteSet {
            set_slug: slug.clone(),
            set_name: name(info, "name"),
            copies,
            parts: rows,
            set_price,
            set_vol,
            parts_price,
            set_wins,
        });
    }
    out
}

/// What one set's worth of parts would sell for together: each part's price
/// times the copies a set needs. Unknown when any part has none.
fn parts_total(parts: impl IntoIterator<Item = (f64, Option<f64>)>) -> Option<f64> {
    parts.into_iter().try_fold(0.0, |total, (required, price)| {
        price
            .filter(|price| price.is_finite() && *price > 0.0)
            .map(|price| total + price * required)
    })
}

/// One set as [`allocate_sets`] reads it.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct SetToAllocate {
    pub slug: String,
    /// Part slug to the copies one set needs.
    pub parts: BTreeMap<String, f64>,
    /// Whether the set may take copies from its parts. Sell gives them only
    /// to a set that sells better than its parts.
    pub takes_copies: bool,
    /// The set's market figures, for its set-or-parts answer
    /// ([`AllocatedSet::set_wins`]).
    #[serde(default)]
    #[ts(optional, type = "unknown")]
    pub market: Option<ScoringMarketEntry>,
}

/// One part's copies as [`allocate_sets`] reads them.
#[derive(Debug, Clone, Deserialize, TS)]
pub struct PartStock {
    pub slug: String,
    pub owned: f64,
    /// Copies that may be sold.
    pub available: f64,
    /// The part's market figures, for what a set's parts sell for together.
    #[serde(default)]
    #[ts(optional, type = "unknown")]
    pub market: Option<ScoringMarketEntry>,
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct AllocateSetsRequest {
    pub sets: Vec<SetToAllocate>,
    /// Unranked copies with no subtype, one entry per part. A part listed
    /// twice is ambiguous, and no set uses it.
    pub parts: Vec<PartStock>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct AllocatedSet {
    pub slug: String,
    /// Whole sets the owned parts make.
    pub owned: f64,
    /// Sets offered for sale, made from the parts' available copies.
    pub copies: f64,
    /// What one set's worth of parts would sell for together; null when a
    /// part has no price.
    pub parts_price: Option<f64>,
    /// [`sells_as_set`] on the set and its parts, when the request gave the
    /// set's market figures.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub set_wins: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct SetAllocation {
    /// Every set whose parts are all held, in slug order (see [`allocate_sets`]).
    pub sets: Vec<AllocatedSet>,
    /// Each part's available copies once the sets took theirs.
    pub available: BTreeMap<String, f64>,
    /// The copies of each part the sets took.
    pub in_sets: BTreeMap<String, f64>,
}

/// The copies of each set the parts make. Sell and Trade Session both count
/// sets with this, from the same listable part copies: Sell gives copies only
/// to a set that beats its parts, and Trade Session offers only a set whose
/// `set_wins` says so. A set that does not take copies is still counted, with
/// none to offer.
///
/// No set in the snapshot shares a part with another today. If one ever
/// does, slug order is only a tie-break that keeps two sets from counting
/// the same copy; it does not pick the set that pays more.
pub fn allocate_sets(request: &AllocateSetsRequest) -> SetAllocation {
    let whole = |n: f64| {
        if n.is_finite() && n > 0.0 {
            n.floor()
        } else {
            0.0
        }
    };
    let mut seen = BTreeMap::<&str, usize>::new();
    for part in &request.parts {
        *seen.entry(part.slug.as_str()).or_default() += 1;
    }
    let stock: BTreeMap<&str, &PartStock> = request
        .parts
        .iter()
        .filter(|part| seen.get(part.slug.as_str()) == Some(&1))
        .map(|part| (part.slug.as_str(), part))
        .collect();
    let mut available: BTreeMap<String, f64> = stock
        .iter()
        .map(|(slug, part)| ((*slug).to_owned(), whole(part.available)))
        .collect();
    let mut in_sets = BTreeMap::new();
    let mut recipes: Vec<&SetToAllocate> = request.sets.iter().collect();
    recipes.sort_by(|a, b| a.slug.cmp(&b.slug));
    recipes.dedup_by(|a, b| a.slug == b.slug);
    let mut sets = Vec::new();
    for recipe in recipes {
        let parts: Option<Vec<(&str, f64, &PartStock)>> = recipe
            .parts
            .iter()
            .map(|(slug, required)| {
                let required = (required.is_finite() && *required >= 1.0).then(|| required.floor());
                Some((slug.as_str(), required?, *stock.get(slug.as_str())?))
            })
            .collect();
        let Some(parts) = parts.filter(|parts| !parts.is_empty()) else {
            continue;
        };
        let owned = parts
            .iter()
            .map(|(_, required, part)| (whole(part.owned) / required).floor())
            .fold(f64::INFINITY, f64::min);
        let copies = if recipe.takes_copies {
            parts
                .iter()
                .map(|(slug, required, _)| {
                    (available.get(*slug).copied().unwrap_or(0.0) / required).floor()
                })
                .fold(owned, f64::min)
        } else {
            0.0
        };
        if copies > 0.0 {
            for (slug, required, _) in &parts {
                *available.entry((*slug).to_owned()).or_default() -= copies * required;
                *in_sets.entry((*slug).to_owned()).or_default() += copies * required;
            }
        }
        let value = |market: &Option<ScoringMarketEntry>| {
            market
                .as_ref()
                .and_then(|entry| sale_value(&entry.priced()))
        };
        let prices = || {
            parts
                .iter()
                .map(|(_, required, part)| (*required, value(&part.market)))
        };
        sets.push(AllocatedSet {
            slug: recipe.slug.clone(),
            owned,
            copies,
            parts_price: parts_total(prices()),
            set_wins: recipe.market.as_ref().and_then(|entry| {
                let price = value(&recipe.market)?;
                sells_as_set(price, entry.vol.unwrap_or(0.0), prices())
            }),
        });
    }
    SetAllocation {
        sets,
        available,
        in_sets,
    }
}

pub fn set_recos(r: &PlannerRequest) -> Vec<SetReco> {
    let Some(sets) = r.market.get("set_to_parts").and_then(Value::as_object) else {
        return vec![];
    };
    let mut out = Vec::new();
    for (slug, info) in sets {
        let Some(parts) = info["parts"].as_array().filter(|p| !p.is_empty()) else {
            continue;
        };
        let (mut owned_units, mut required_units, mut extra_copies, mut extras_plat, mut parts_sum) =
            (0.0, 0.0, 0.0, 0.0, 0.0);
        let mut missing = Vec::new();
        let mut rows = Vec::new();
        let mut books = Vec::new();
        for p in parts {
            let part_slug = name(p, "slug");
            let part_name = name(p, "component_name");
            let cnt: f64 = r
                .owned
                .iter()
                .filter(|rec| {
                    rec.subtype.as_deref().is_none_or(str::is_empty) && rec.slug == part_slug
                })
                .map(|rec| rec.count)
                .sum();
            let required = field(p, "quantity").floor().max(1.0);
            let part_entry = entry(&r.market, &part_slug);
            let low_sell = field(part_entry, "low_sell");
            let value = price(&r.market, &part_slug).unwrap_or(0.0);
            books.push((field(part_entry, "vol"), value));
            let owned_for_set = cnt.min(required);
            let shortfall = (required - cnt).max(0.0);
            required_units += required;
            owned_units += owned_for_set;
            parts_sum += owned_for_set * value;
            rows.push(SetRecoPart {
                slug: part_slug.clone(),
                name: part_name.clone(),
                count: cnt,
                required,
                low_sell,
            });
            if cnt > required {
                extra_copies += cnt - required;
                extras_plat += (cnt - required) * value;
            }
            if shortfall > 0.0 {
                missing.push(MissingSetPart {
                    slug: part_slug,
                    name: part_name,
                    quantity: shortfall,
                    low_sell,
                });
            }
        }
        if owned_units == 0.0 {
            continue;
        }
        let set_entry = entry(&r.market, slug);
        let set_ask = field(set_entry, "low_sell");
        let set_price = price(&r.market, slug).unwrap_or(0.0);
        let set_buy = field(set_entry, "top_buy");
        let vol = field(set_entry, "vol");
        let mut reco = SetReco {
            kind: SetRecoKind::Extras,
            set_slug: slug.clone(),
            set_name: name(info, "name"),
            set_price: None,
            set_top_buy: None,
            set_vol: None,
            parts: rows,
            parts_price: None,
            missing: None,
            missing_cost: None,
            instant_uplift: None,
            extras: None,
            extras_plat: None,
            sets: None,
            set_wins: None,
            spares: None,
            net_plat: 0.0,
        };
        // What a row lists as parts: each part's copies past `keep` of it.
        let listed = |reco: &SetReco, keep: &dyn Fn(&SetRecoPart) -> f64| {
            let spares: Vec<SpareCopies> = reco
                .parts
                .iter()
                .zip(&books)
                .filter(|(p, _)| p.count > keep(p))
                .map(|(p, (vol, value))| SpareCopies {
                    slug: p.slug.clone(),
                    name: p.name.clone(),
                    count: p.count - keep(p),
                    price: *value,
                    vol: *vol,
                })
                .collect();
            let copies: f64 = spares.iter().map(|s| s.count).sum();
            let plat: f64 = spares.iter().map(|s| s.count * s.price).sum();
            (spares, copies, plat)
        };
        if owned_units == required_units {
            // Parts for at least one whole set. The row is shown when there
            // is more than one set's worth, as before; what it says to do is
            // the set-or-parts answer Sell and Trade Session give too.
            if extra_copies <= 0.0 {
                continue;
            }
            let whole = reco
                .parts
                .iter()
                .map(|p| (p.count / p.required).floor())
                .fold(f64::INFINITY, f64::min);
            let wins = sells_as_set(
                set_price,
                vol,
                reco.parts
                    .iter()
                    .zip(&books)
                    .map(|(p, (_, value))| (p.required, Some(*value))),
            );
            let keep = |p: &SetRecoPart| match wins {
                Some(true) => whole * p.required,
                _ => 0.0,
            };
            let (spares, copies, plat) = listed(&reco, &keep);
            reco.kind = SetRecoKind::CompleteWithExtras;
            reco.set_price = Some(set_price);
            reco.set_vol = Some(vol);
            reco.sets = Some(whole);
            reco.set_wins = wins;
            reco.extras = Some(copies);
            reco.extras_plat = Some(plat);
            if wins == Some(true) {
                reco.net_plat = whole * set_price + plat;
            } else {
                reco.net_plat = plat;
            }
            reco.spares = Some(spares);
        } else if required_units - owned_units <= 2.0
            && set_ask > 0.0
            && missing.iter().all(|p| p.low_sell > 0.0)
        {
            let cost: f64 = missing.iter().map(|p| p.quantity * p.low_sell).sum();
            let uplift = set_price - cost - parts_sum;
            if uplift <= 0.0 {
                continue;
            }
            reco.kind = SetRecoKind::NearComplete;
            reco.set_price = Some(set_price);
            reco.set_top_buy = (set_buy != 0.0).then_some(set_buy);
            reco.set_vol = Some(vol);
            reco.parts_price = Some(parts_sum);
            reco.missing = Some(missing);
            reco.missing_cost = Some(cost);
            reco.instant_uplift = (set_buy > 0.0).then_some(set_buy - cost - parts_sum);
            reco.net_plat = uplift;
        } else if extra_copies > 0.0 {
            let (spares, _, _) = listed(&reco, &|p| p.required);
            reco.extras = Some(extra_copies);
            reco.extras_plat = Some(extras_plat);
            reco.spares = Some(spares);
            reco.net_plat = extras_plat;
        } else {
            continue;
        }
        out.push(reco);
    }
    out.sort_by(|a, b| b.net_plat.total_cmp(&a.net_plat));
    cap(out, r.limit.unwrap_or(24))
}

#[cfg(test)]
mod complete_set_tests {
    use super::*;
    use serde_json::json;

    fn request(
        owned: &[(&str, f64)],
        set: (f64, f64),
        parts: &[(&str, f64, f64)],
    ) -> PlannerRequest {
        let mut items = serde_json::Map::new();
        items.insert("x_set".into(), json!({"low_sell": set.0, "vol": set.1}));
        for (slug, _, low) in parts {
            items.insert((*slug).into(), json!({"low_sell": low, "vol": 50}));
        }
        serde_json::from_value(json!({
            "owned": owned.iter().map(|(slug, count)| json!({"slug": slug, "name": slug, "count": count, "subtype": null})).collect::<Vec<_>>(),
            "market": {"items": items, "set_to_parts": {"x_set": {"name": "X Prime", "parts":
                parts.iter().map(|(slug, q, _)| json!({"slug": slug, "component_name": slug, "quantity": q})).collect::<Vec<_>>()}}},
        }))
        .unwrap()
    }
    const PARTS: [(&str, f64, f64); 2] = [("a", 2.0, 10.0), ("b", 1.0, 20.0)];

    #[test]
    fn counts_whole_sets_and_prices_one_set_of_parts() {
        let sets = complete_sets(&request(&[("a", 5.0), ("b", 3.0)], (60.0, 40.0), &PARTS));
        assert_eq!(sets.len(), 1);
        let set = &sets[0];
        assert_eq!(
            (set.copies, set.parts_price, set.set_wins),
            (2.0, 40.0, true)
        );
        assert_eq!(set.set_name, "X Prime");
    }

    #[test]
    fn parts_win_unless_the_set_clears_the_margin_and_sells() {
        let verdict = |set: (f64, f64)| {
            complete_sets(&request(&[("a", 2.0), ("b", 1.0)], set, &PARTS))[0].set_wins
        };
        assert!(verdict((45.0, 40.0)), "5p over 40p parts is the 5p floor");
        assert!(!verdict((44.0, 40.0)), "4p over is under the floor");
        assert!(
            !verdict((45.0, 4.0)),
            "a set under 5 sales in 48h is too thin"
        );
        let big = [("a", 2.0, 100.0), ("b", 1.0, 200.0)];
        let wins = |set| complete_sets(&request(&[("a", 2.0), ("b", 1.0)], set, &big))[0].set_wins;
        assert!(wins((440.0, 40.0)), "10% of 400p parts is 40p");
        assert!(!wins((439.0, 40.0)));
    }

    #[test]
    fn no_verdict_without_a_whole_set_or_a_price() {
        assert!(
            complete_sets(&request(&[("a", 1.0), ("b", 9.0)], (60.0, 40.0), &PARTS)).is_empty()
        );
        assert!(complete_sets(&request(&[("a", 2.0), ("b", 1.0)], (0.0, 40.0), &PARTS)).is_empty());
        let unpriced = [("a", 2.0, 10.0), ("b", 1.0, 0.0)];
        assert!(
            complete_sets(&request(&[("a", 2.0), ("b", 1.0)], (60.0, 40.0), &unpriced)).is_empty()
        );
    }

    #[test]
    fn sets_take_their_parts_copies_as_the_fixture_says() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/planners/set-allocation.json"
        ))
        .unwrap();
        for case in fixture["cases"].as_array().unwrap() {
            let request: AllocateSetsRequest =
                serde_json::from_value(case["request"].clone()).unwrap();
            crate::rivens::tests::same(
                &serde_json::to_value(allocate_sets(&request)).unwrap(),
                &case["result"],
                case["name"].as_str().unwrap(),
            );
        }
    }

    /// Sell's set rows, Trade Session's set offer and Set picks read one
    /// verdict: a set that loses to its parts is sold as parts everywhere.
    #[test]
    fn every_reader_takes_the_same_set_or_parts_verdict() {
        for (set, wins) in [((60.0, 40.0), true), ((44.0, 40.0), false)] {
            // 5 a + 3 b make 2 sets, with an a spare past them.
            let owned = [("a", 5.0), ("b", 3.0)];
            let sell = complete_sets(&request(&owned, set, &PARTS))[0].set_wins;
            let session = allocate_sets(&AllocateSetsRequest {
                sets: vec![SetToAllocate {
                    slug: "x_set".into(),
                    parts: [("a".into(), 2.0), ("b".into(), 1.0)].into(),
                    takes_copies: true,
                    market: Some(ScoringMarketEntry {
                        low_sell: Some(set.0),
                        vol: Some(set.1),
                        ..Default::default()
                    }),
                }],
                parts: PARTS
                    .iter()
                    .zip(owned)
                    .map(|((slug, _, low), (_, count))| PartStock {
                        slug: (*slug).into(),
                        owned: count,
                        available: count,
                        market: Some(ScoringMarketEntry {
                            low_sell: Some(*low),
                            ..Default::default()
                        }),
                    })
                    .collect(),
            })
            .sets[0]
                .set_wins;
            let picks = set_recos(&request(&owned, set, &PARTS));
            let pick = picks
                .iter()
                .find(|r| !matches!(r.kind, SetRecoKind::NearComplete))
                .unwrap();
            assert_eq!(
                (sell, session, pick.set_wins),
                (wins, Some(wins), Some(wins))
            );
            let spares: Vec<_> = pick
                .spares
                .as_ref()
                .unwrap()
                .iter()
                .map(|s| (s.slug.as_str(), s.count))
                .collect();
            if wins {
                assert_eq!(pick.sets, Some(2.0));
                assert_eq!(
                    spares,
                    [("a", 1.0), ("b", 1.0)],
                    "only copies past the sets are spare"
                );
                assert_eq!(pick.net_plat, 2.0 * 60.0 + 10.0 + 20.0);
            } else {
                assert_eq!(
                    spares,
                    [("a", 5.0), ("b", 3.0)],
                    "every copy sells as a part"
                );
                assert_eq!(pick.net_plat, 5.0 * 10.0 + 3.0 * 20.0);
            }
        }
    }

    /// What a row is worth is the clearing price Sell values the same copies
    /// at. What buying the missing part costs stays its lowest ask.
    #[test]
    fn a_row_is_worth_what_its_copies_would_clear_at() {
        let market = |items: Value| {
            json!({"items": items, "set_to_parts": {"x_set": {"name": "X Prime", "parts": [
                {"slug": "a", "component_name": "A", "quantity": 1},
                {"slug": "b", "component_name": "B", "quantity": 1},
            ]}}})
        };
        let row = |owned: Value, items: Value| {
            let request: PlannerRequest =
                serde_json::from_value(json!({"owned": owned, "market": market(items)})).unwrap();
            set_recos(&request).remove(0)
        };
        let held = |a: f64, b: f64| json!([{"slug": "a", "name": "A", "count": a}, {"slug": "b", "name": "B", "count": b}]);
        // The 1p ask on A is a lone undercut of a 30p part, and B has no ask.
        let undercut = json!({
            "a": {"low_sell": 1, "median_now": 30, "vol": 50},
            "b": {"low_sell": 0, "median_now": 0, "median_90d": 12, "avg": 12, "vol": 0},
            "x_set": {"low_sell": 80, "vol": 50},
        });
        let parts = row(held(3.0, 2.0), undercut);
        assert_eq!(parts.set_wins, Some(true), "80p over 30p + 12p of parts");
        assert_eq!(parts.net_plat, 2.0 * 80.0 + 30.0);
        let near = json!({
            "a": {"low_sell": 1, "median_now": 30, "vol": 50},
            "b": {"low_sell": 10, "median_now": 40, "vol": 50},
            "x_set": {"low_sell": 300, "median_now": 100, "vol": 2, "top_buy": 90},
        });
        let complete = row(held(1.0, 0.0), near);
        assert_eq!(complete.missing_cost, Some(10.0), "bought at the ask");
        assert_eq!(complete.net_plat, 150.0 - 10.0 - 30.0);
        assert_eq!(complete.instant_uplift, Some(90.0 - 10.0 - 30.0));
    }

    /// 24 December's Acceltra Prime: one 9p ask on a set that sells for 45p,
    /// over 33p of parts. The ask alone said to list the parts.
    #[test]
    fn a_lone_cheap_ask_does_not_turn_a_set_into_parts() {
        let request: PlannerRequest = serde_json::from_value(json!({
            "owned": [{"slug": "a", "name": "a", "count": 3, "subtype": null}],
            "market": {
                "items": {
                    "x_set": {"low_sell": 9, "avg": 45, "median_now": 45, "median_90d": 45, "vol": 20},
                    "a": {"low_sell": 33, "avg": 33, "median_now": 33, "median_90d": 33, "vol": 50},
                },
                "set_to_parts": {"x_set": {"name": "X Prime", "parts": [
                    {"slug": "a", "component_name": "a", "quantity": 1},
                ]}},
            },
        }))
        .unwrap();
        assert!(complete_sets(&request)[0].set_wins);
        let row = &set_recos(&request)[0];
        assert_eq!((row.set_wins, row.net_plat), (Some(true), 135.0));
    }

    #[test]
    fn a_row_never_says_to_list_what_sell_says_to_wait_on() {
        use SetPickAction::*;
        let wait = Some(Act::Wait);
        let sell = Some(Act::SellNow);
        let action = |kind: SetRecoKind,
                      set_wins: Option<bool>,
                      set_act,
                      part_acts: &[Option<Act>]| {
            let reco = json!({ "kind": kind, "set_slug": "x_set", "set_name": "X", "parts": [], "set_wins": set_wins, "net_plat": 1.0 });
            set_pick_action(&SetPickRequest {
                reco: serde_json::from_value(reco).unwrap(),
                set_act,
                parts: part_acts
                    .iter()
                    .map(|act| SetPickPart {
                        slug: "a".into(),
                        count: 1.0,
                        act: *act,
                    })
                    .collect(),
            })
        };
        let extras = |acts: &[Option<Act>]| action(SetRecoKind::Extras, None, None, acts);
        assert_eq!(extras(&[None]), ListSpares);
        assert_eq!(extras(&[wait]), Wait);
        assert_eq!(extras(&[wait, sell]), ListSpares);
        let whole = |wins, set, acts: &[Option<Act>]| {
            action(SetRecoKind::CompleteWithExtras, wins, set, acts)
        };
        assert_eq!(whole(Some(true), None, &[]), SellSets);
        assert_eq!(whole(Some(true), sell, &[wait]), SellSets);
        assert_eq!(whole(Some(true), wait, &[]), Wait);
        assert_eq!(whole(Some(true), wait, &[wait]), Wait);
        assert_eq!(whole(Some(true), wait, &[None, wait]), ListSpares);
        // The parts sell better, so the set's own answer is not asked.
        assert_eq!(whole(Some(false), wait, &[None]), ListParts);
        assert_eq!(whole(None, None, &[wait, wait]), Wait);
        assert_eq!(
            action(SetRecoKind::NearComplete, None, wait, &[]),
            CompleteSet
        );
    }

    // Systems sell 40 and Chassis 4, but Sell waits on Chassis: the row says
    // to list Systems, so its sales are the ones to show.
    #[test]
    fn the_slowest_part_is_one_the_row_lists() {
        let read = |kind: &str, set_wins: Option<bool>, acts: [Option<Act>; 3]| {
            let part = |slug: &str, name: &str, vol: f64| json!({ "slug": slug, "name": name, "count": 1.0, "price": 10.0, "vol": vol });
            let reco = json!({ "kind": kind, "set_slug": "x_set", "set_name": "X", "parts": [], "set_wins": set_wins, "net_plat": 30.0,
                "set_vol": 80.0, "spares": [part("c", "Chassis", 4.0), part("s", "Systems", 40.0), part("n", "Neuroptics", 12.0)] });
            let parts = ["c", "s", "n"]
                .iter()
                .zip(acts)
                .map(|(slug, act)| SetPickPart {
                    slug: (*slug).into(),
                    count: 1.0,
                    act,
                });
            let picks = set_picks(&[SetPickRequest {
                reco: serde_json::from_value(reco).unwrap(),
                set_act: None,
                parts: parts.collect(),
            }]);
            let row = picks.rows[0].clone();
            (row.sell_vol, row.slowest_part)
        };
        let wait = Some(Act::Wait);
        let named = |vol, name: &str| (Some(vol), Some(name.to_owned()));
        assert_eq!(
            read("extras", None, [None, None, None]),
            named(4.0, "Chassis")
        );
        assert_eq!(
            read("extras", None, [wait, None, None]),
            named(12.0, "Neuroptics")
        );
        // One part left to list: the row is that part, so nothing to name.
        assert_eq!(read("extras", None, [wait, None, wait]), (Some(40.0), None));
        // Waiting on all of them, the row lists them all.
        assert_eq!(
            read("extras", None, [wait, wait, wait]),
            named(4.0, "Chassis")
        );
        assert_eq!(
            read("complete-with-extras", Some(false), [wait, None, None]),
            named(12.0, "Neuroptics")
        );
        // Rows about the set show the set's sales.
        assert_eq!(
            read("complete-with-extras", Some(true), [None, None, None]),
            (None, None)
        );
        assert_eq!(
            read("near-complete", None, [None, None, None]),
            (None, None)
        );
    }

    #[test]
    fn a_row_is_worth_what_it_says_to_list() {
        use SetPickAction::*;
        // Two sets at 60p and one spare of each part, at 10p and 20p.
        let whole = |set_act, a, b| {
            let reco = json!({ "kind": "complete-with-extras", "set_slug": "x_set", "set_name": "X", "parts": [], "set_wins": true,
                "sets": 2.0, "set_price": 60.0, "net_plat": 150.0, "spares": [
                    { "slug": "a", "name": "A", "count": 1.0, "price": 10.0, "vol": 9.0 }, { "slug": "b", "name": "B", "count": 1.0, "price": 20.0, "vol": 9.0 }] });
            let part = |slug: &str, act| SetPickPart {
                slug: slug.into(),
                count: 1.0,
                act,
            };
            SetPickRequest {
                reco: serde_json::from_value(reco).unwrap(),
                set_act,
                parts: vec![part("a", a), part("b", b)],
            }
        };
        let wait = Some(Act::Wait);
        let read = |r: SetPickRequest| {
            let picks = set_picks(&[r]);
            let row = &picks.rows[0];
            (row.action, row.plat, row.parts_plat, picks.to_list)
        };
        assert_eq!(
            read(whole(None, None, None)),
            (SellSets, 150.0, 30.0, 150.0)
        );
        assert_eq!(
            read(whole(wait, None, None)),
            (ListSpares, 30.0, 30.0, 30.0)
        );
        assert_eq!(
            read(whole(wait, None, wait)),
            (ListSpares, 10.0, 10.0, 10.0)
        );
        assert_eq!(read(whole(None, wait, wait)), (SellSets, 120.0, 0.0, 120.0));
        // Waiting on everything shows its worth and adds nothing to list.
        assert_eq!(read(whole(wait, wait, wait)), (Wait, 150.0, 30.0, 0.0));
        // However much it is worth, it stands after what there is to list now.
        let picks = set_picks(&[whole(wait, wait, wait), whole(wait, wait, None)]);
        let order: Vec<_> = picks
            .rows
            .iter()
            .map(|row| (row.action, row.plat))
            .collect();
        assert_eq!(order, [(ListSpares, 20.0), (Wait, 150.0)]);
        // So does a set to complete that Sell says to wait on.
        let complete = |act| {
            let reco = json!({ "kind": "near-complete", "set_slug": "y_set", "set_name": "Y", "parts": [], "net_plat": 80.0 });
            SetPickRequest {
                reco: serde_json::from_value(reco).unwrap(),
                set_act: act,
                parts: Vec::new(),
            }
        };
        let order = |act| {
            let picks = set_picks(&[complete(act), whole(wait, wait, None)]);
            let rows: Vec<_> = picks
                .rows
                .iter()
                .map(|row| (row.action, row.waits))
                .collect();
            rows
        };
        assert_eq!(order(None), [(CompleteSet, false), (ListSpares, false)]);
        assert_eq!(order(wait), [(ListSpares, false), (CompleteSet, true)]);
    }

    #[test]
    fn a_set_has_no_verdict_without_its_own_price() {
        // (copies one set needs, the part's price)
        let prices = [(2.0, Some(10.0)), (1.0, Some(20.0))];
        assert_eq!(sells_as_set(0.0, 40.0, prices), None);
        assert_eq!(
            sells_as_set(60.0, 40.0, [(2.0, Some(10.0)), (1.0, None)]),
            None
        );
        assert_eq!(sells_as_set(60.0, 40.0, prices), Some(true));
    }

    #[test]
    fn a_set_wins_only_by_the_margin_and_with_volume() {
        // Small parts: the 5p floor is the margin.
        assert!(set_beats_parts(25.0, 20.0, 5.0));
        // Tenth-plat medians whose float difference falls just short.
        assert!(set_beats_parts(16.4, 11.4, 5.0));
        assert!(set_beats_parts(58.3, 53.0, 5.0));
        assert!(!set_beats_parts(24.9, 20.0, 5.0));
        // Large parts: 10% of them is the margin.
        assert!(set_beats_parts(110.0, 100.0, 5.0));
        assert!(!set_beats_parts(109.0, 100.0, 5.0));
        // Far ahead on price, but too thin a market.
        assert!(!set_beats_parts(500.0, 100.0, 4.9));
        // Parts dearer, or equal.
        assert!(!set_beats_parts(90.0, 100.0, 50.0));
        assert!(!set_beats_parts(100.0, 100.0, 50.0));
    }
}
