//! Every dated thing the month and lane calendar shows. Confirmed dates come
//! from DE's worldState (through the snapshot) and from the curated feed.
//! Estimates (Baro's later visits, Prime vaulting) are projections and say so:
//! they carry `estimate` and never advice, because presenting a guess as a
//! date is how a calendar loses trust.
//!
//! Rows come in source order; the page orders them, since its tie-break
//! compares ids with `localeCompare`.

use super::date::{js_trim, parse_ms};
use super::{
    at, contains_words, entries, field, filled, has_evidence, ms, positive, printed, reward_rows,
    rows, set_parts, text, truthy_number, words, CalendarHolding, BARO_PERIOD, BARO_PROJECTIONS,
    DAY, PAST, STALE_DAYS, VAULT_HORIZON,
};
use serde::Serialize;
use serde_json::Value;
use ts_rs::TS;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum DatedKind {
    Official,
    Event,
    Baro,
    Resurgence,
    Vault,
    Notice,
    Deal,
    Nightwave,
}

/// Who published the date.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum DatedSource {
    Worldstate,
    Estimate,
    Notice,
    Official,
}

/// What a game-wide booster raises; DE's codes the calendar does not know are `Other`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum Boost {
    ResourceAmount,
    ResourceChance,
    Affinity,
    Credits,
    Other,
}

fn boost(upgrade: &str) -> Boost {
    match upgrade {
        "GAMEPLAY_PICKUP_AMOUNT" => Boost::ResourceAmount,
        "GAMEPLAY_PICKUP_RATE" => Boost::ResourceChance,
        "GAMEPLAY_KILL_XP_AMOUNT" => Boost::Affinity,
        "GAMEPLAY_MONEY_PICKUP_AMOUNT" | "GAMEPLAY_MONEY_REWARD_AMOUNT" => Boost::Credits,
        _ => Boost::Other,
    }
}

/// What an event touches in the inventory, so that "nothing you hold" is said
/// only when it is known.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum EventReach {
    /// No inventory yet: a scan would tell.
    Scan,
    None,
    Hits,
    /// Hits in a reward list that is not complete.
    PartialHits,
    Unknown,
}

/// How much of an event's fixed rewards the snapshot could read.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum RewardCoverage {
    Complete,
    Partial,
    Unknown,
}

/// Reward data at or past the age the pipeline warns at.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct StaleRewards {
    /// Whole days since DE's list was read; none when that is unknown.
    pub days: Option<f64>,
}

/// The facts behind an event's title and description. Rows DE or the feed
/// name themselves carry that text as published (`Given`); the view words
/// the rest. Resurgence and vault rows carry set slugs, which the view names.
#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct AlertReward {
    pub item: String,
    pub count: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "kind", rename_all = "kebab-case")]
pub enum DatedText {
    /// `stock` is how many items he brings; 0 until DE publishes the list.
    Baro {
        r#where: Option<String>,
        stock: usize,
    },
    BaroEstimate,
    /// `sets` are the rotation's Warframes and `others` how many more sets it is
    /// known to sell. `packs` is none when DE's own rotation list does not carry it.
    Resurgence {
        sets: Vec<String>,
        others: usize,
        packs: Option<usize>,
    },
    Vault {
        sets: Vec<String>,
    },
    Deal {
        item: String,
        discount: Option<f64>,
        price: Option<f64>,
    },
    Event {
        /// None for one DE left unnamed, listed only when it rewards something held.
        title: Option<String>,
        /// Each reward's name once; `count` counts every reward.
        rewards: Vec<String>,
        count: usize,
        credits: f64,
        coverage: RewardCoverage,
    },
    Alert {
        rewards: Vec<AlertReward>,
        credits: Option<f64>,
    },
    /// `factor` is the multiplier, or none when DE's operation is not a plain multiply.
    Booster {
        boost: Boost,
        factor: Option<f64>,
    },
    Nightwave {
        intermission: bool,
    },
    Official {
        title: String,
        note: Option<String>,
        r#type: String,
    },
    Given {
        title: String,
        detail: String,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
pub struct DatedEvent {
    /// Stable across refreshes of the same snapshot, so a selection survives.
    pub id: String,
    pub kind: DatedKind,
    /// Epoch ms.
    pub from: i64,
    /// Epoch ms; none for a single moment such as a deadline.
    pub to: Option<i64>,
    pub text: DatedText,
    pub estimate: bool,
    pub source: DatedSource,
    #[serde(rename = "sourceUrl", skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub source_url: Option<String>,
    /// Held slugs this event touches; absent when that cannot be known.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub affects: Option<Vec<String>>,
    /// Absent for kinds that never touch a player's items.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub reach: Option<EventReach>,
    /// How many relics on sale match no market item, when they are all that
    /// `reach` leaves out.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub unidentified_relics: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub stale: Option<StaleRewards>,
}

impl DatedEvent {
    fn confirmed(id: String, kind: DatedKind, from: i64, to: Option<i64>, text: DatedText) -> Self {
        DatedEvent {
            id,
            kind,
            from,
            to,
            text,
            estimate: false,
            source: DatedSource::Worldstate,
            source_url: None,
            affects: None,
            reach: None,
            unidentified_relics: None,
            stale: None,
        }
    }

    /// Marks the held slugs it touches; `None` when no inventory is loaded.
    fn touching(mut self, hits: Option<Vec<String>>) -> Self {
        self.reach = Some(match &hits {
            None => EventReach::Scan,
            Some(hits) if hits.is_empty() => EventReach::None,
            Some(_) => EventReach::Hits,
        });
        self.affects = hits;
        self
    }

    /// What it touches was read from a list known to be incomplete, so finding
    /// nothing held means unknown and a hit means at least that much.
    fn within_partial_list(mut self) -> Self {
        match self.reach {
            Some(EventReach::None) => {
                self.affects = None;
                self.reach = Some(EventReach::Unknown);
            }
            Some(EventReach::Hits) => self.reach = Some(EventReach::PartialHits),
            _ => {}
        }
        self
    }

    /// Unmatched gear leaves the whole answer open. When only relics are
    /// unmatched the answer stands, and says how many it leaves out.
    fn leaving_out(mut self, unmatched: &Unmatched) -> Self {
        if unmatched.gear {
            return self.within_partial_list();
        }
        self.unidentified_relics = (unmatched.relics > 0).then_some(unmatched.relics);
        self
    }
}

/// Held slugs with a copy left; a short list, so a scan is cheaper in the module than a set.
type Held<'a> = Option<Vec<&'a str>>;

/// A window still worth showing: both ends readable and not long finished.
fn window(value: &Value, from: &str, to: &str, now: f64) -> Option<(i64, i64)> {
    let (from, to) = (at(value, from)?, at(value, to)?);
    (ms(to) >= now - PAST).then_some((from, to))
}

/// The held slugs among `slugs`, each once.
fn held_among<'a>(slugs: impl Iterator<Item = &'a str>, held: &Held) -> Option<Vec<String>> {
    let held = held.as_ref()?;
    let mut hits: Vec<String> = Vec::new();
    for slug in slugs {
        if held.contains(&slug) && !hits.iter().any(|h| h == slug) {
            hits.push(slug.to_owned());
        }
    }
    Some(hits)
}

/// The held sets and parts among `sets`, each once.
fn held_parts(market: &Value, sets: &[&str], held: &Held) -> Option<Vec<String>> {
    held_among(
        sets.iter().flat_map(|set| {
            std::iter::once(*set).chain(
                set_parts(market, set)
                    .iter()
                    .filter_map(|part| text(part, "slug")),
            )
        }),
        held,
    )
}

/// The prime sets a Prime Vault rotation sells.
///
/// Rotation manifests are bundle SKUs with no market slug, so the only signal
/// is the name embedded in the path. A set matches when its name is a run of
/// whole words in a SKU - never a raw substring, which would flag a held
/// Bronco Prime on an Akbronco Prime pack - and no fuzzy scoring: telling
/// somebody their Nidus Prime is about to be unvaulted when it isn't is worse
/// than saying nothing.
fn vault_sets<'a>(rotation: &Value, market: &'a Value) -> Vec<&'a str> {
    sets_named_in(
        rows(Some(rotation), "items")
            .iter()
            .filter_map(Value::as_str),
        market,
    )
}

/// The rotation's Warframes: DE sells them in Prime packs (`MPV…Pack`), while
/// weapons and companions are listed on their own.
fn pack_sets<'a>(rotation: &Value, market: &'a Value) -> Vec<&'a str> {
    sets_named_in(
        rows(Some(rotation), "items")
            .iter()
            .filter_map(Value::as_str)
            .filter(|sku| is_frame_pack(sku)),
        market,
    )
}

/// What a DE store path sells, of the kinds a player can hold for trade. A
/// cosmetic, a decoration or an accessory pack is none of them.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Ware {
    Gear,
    Relic,
}

fn ware(path: &str) -> Option<Ware> {
    // DE files a ware under a StoreItems segment, whose place differs.
    let item = path
        .split_once("/StoreItems/")
        .map_or_else(|| path.trim_start_matches("/Lotus/"), |(_, item)| item);
    if item.contains("/VoidProjection") || item.starts_with("Types/Game/Projections/") {
        return Some(Ware::Relic);
    }
    // DE keeps some weapon skins beside the weapon (TnShinaiSwordSkin).
    if item.ends_with("Skin") {
        return None;
    }
    [
        "Weapons/",
        "Powersuits/",
        "Types/Sentinels/",
        "Types/Recipes/",
        "Upgrades/Mods/",
        "Upgrades/CosmeticEnhancers/",
    ]
    .iter()
    .any(|gear| item.starts_with(gear))
    .then_some(Ware::Gear)
}

fn is_frame_pack(sku: &str) -> bool {
    let name = sku.rsplit('/').next().unwrap_or_default();
    name.starts_with("MPV") && name.ends_with("Pack")
}

/// What is on sale that no market item was found for. A relic is worth naming
/// as a gap of its own; a piece of gear could be anything the player holds.
struct Unmatched {
    gear: bool,
    relics: usize,
}

/// What DE's list of a rotation sells that is not known by its item. DE's name
/// often is not the item's (Spira Prime is PrimeLiDagger) and never is for a
/// relic; the current offer matched both by path but says neither which it
/// matched, so the gap is how many it is short of. A snapshot whose offer names
/// the paths it left out (`unmatched`) shows a gap the numbers hide, such as a
/// weapon missed while a set DE files elsewhere makes up the count.
fn unmatched(manifest: &Value, offer: Option<&Value>, market: &Value) -> Unmatched {
    let skus: Vec<&str> = rows(Some(manifest), "items")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let known = |sku: &str| !sets_named_in(std::iter::once(sku), market).is_empty();
    let count = |kind| skus.iter().filter(|sku| ware(sku) == Some(kind)).count();
    let left_out: Vec<&str> = rows(offer, "unmatched")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let gear_known = |paths: &[&str]| {
        paths
            .iter()
            .all(|path| ware(path) != Some(Ware::Gear) || known(path))
    };
    let relics_left_out = left_out
        .iter()
        .filter(|path| ware(path) == Some(Ware::Relic))
        .count();
    Unmatched {
        gear: !gear_known(&left_out)
            || (count(Ware::Gear) > rows(offer, "sets").len() && !gear_known(&skus))
            || skus.iter().any(|sku| is_frame_pack(sku) && !known(sku)),
        relics: count(Ware::Relic)
            .saturating_sub(rows(offer, "relics").len())
            .max(relics_left_out),
    }
}

fn sets_named_in<'a, 'b>(skus: impl Iterator<Item = &'b str>, market: &'a Value) -> Vec<&'a str> {
    let skus: Vec<_> = skus.map(words).collect();
    entries(field(market, "calendar"), "primes")
        .filter(|(_, prime)| {
            filled(prime, "name").is_some_and(|name| {
                let needle = words(name);
                skus.iter().any(|sku| contains_words(sku, &needle))
            })
        })
        .map(|(set, _)| set.as_str())
        .collect()
}

fn baro(market: &Value, now: f64, held: &Held, out: &mut Vec<DatedEvent>) {
    let Some(visit) = field(market, "baro") else {
        return;
    };
    let Some((from, to)) = window(visit, "activation", "expiry", now) else {
        return;
    };
    // His stock is the stock whose price his arrival moves. Between visits the
    // snapshot still carries the last one's list, which says nothing of this.
    let stock = match at(visit, "inventory_for") {
        Some(listed) if listed == from => rows(Some(visit), "inventory"),
        _ => &[],
    };
    let mut event = DatedEvent::confirmed(
        format!("baro-{from}"),
        DatedKind::Baro,
        from,
        Some(to),
        DatedText::Baro {
            r#where: filled(visit, "location").map(str::to_owned),
            stock: stock.len(),
        },
    )
    .touching(held_among(
        stock.iter().filter_map(|line| filled(line, "slug")),
        held,
    ));
    if stock.is_empty() {
        event.affects = None;
        event.reach = Some(EventReach::Unknown);
    } else {
        let count = |kind| {
            stock
                .iter()
                .filter(|line| filled(line, "slug").is_none())
                .filter(|line| text(line, "unique").and_then(ware) == Some(kind))
                .count()
        };
        event = event.leaving_out(&Unmatched {
            gear: count(Ware::Gear) > 0,
            relics: count(Ware::Relic),
        });
    }
    out.push(event);
    for n in 1..=BARO_PROJECTIONS {
        let start = from + n * BARO_PERIOD;
        if ms(start + (to - from)) < now {
            continue;
        }
        out.push(DatedEvent {
            id: format!("baro-est-{start}"),
            kind: DatedKind::Baro,
            from: start,
            to: Some(start + (to - from)),
            text: DatedText::BaroEstimate,
            estimate: true,
            source: DatedSource::Estimate,
            source_url: None,
            affects: None,
            reach: None,
            unidentified_relics: None,
            stale: None,
        });
    }
}

/// How many different sets of `listed` are not among `named`.
fn beyond(named: &[&str], listed: &[&str]) -> usize {
    let mut others: Vec<&str> = Vec::new();
    for set in listed {
        if !named.contains(set) && !others.contains(set) {
            others.push(set);
        }
    }
    others.len()
}

fn resurgence(market: &Value, now: f64, held: &Held, out: &mut Vec<DatedEvent>) {
    let calendar = field(market, "calendar");
    let current = calendar.and_then(|c| field(c, "resurgence_current"));
    // DE's own list of what Varzia sells, weapons included. The history names
    // only the Warframes, so on its own it would tell a player holding a
    // weapon she reissues that nothing they hold is affected.
    let packs = rows(field(market, "de"), "vault_rotation");
    let same = |a: i64, b: i64| (a - b).abs() < DAY;
    let mut seen: Vec<i64> = Vec::new();
    for rotation in rows(calendar, "resurgence").iter().chain(current) {
        let frames: Vec<&str> = rows(Some(rotation), "frames")
            .iter()
            .map(|f| f.as_str().unwrap_or_default())
            .collect();
        let Some((from, to)) = window(rotation, "from", "to", now) else {
            continue;
        };
        if frames.is_empty() || seen.contains(&from) {
            continue;
        }
        seen.push(from);
        let manifest = packs
            .iter()
            .find(|p| at(p, "activation").is_some_and(|start| same(start, from)));
        let offer = current.filter(|c| at(c, "from") == Some(from));
        let offered = |key| rows(offer, key).iter().filter_map(Value::as_str);
        let mut listed: Vec<&str> = offered("sets").collect();
        listed.extend(manifest.iter().flat_map(|m| vault_sets(m, market)));
        let sold: Vec<&str> = frames.iter().chain(&listed).copied().collect();
        let mut event = DatedEvent::confirmed(
            format!("resurgence-{from}"),
            DatedKind::Resurgence,
            from,
            Some(to),
            DatedText::Resurgence {
                sets: frames.iter().map(|f| (*f).to_owned()).collect(),
                others: beyond(&frames, &listed),
                packs: manifest.map(|m| rows(Some(m), "items").len()),
            },
        )
        .touching(held_parts(market, &sold, held).map(|mut hits| {
            // Her relics are the same item as a held copy, so their fresh
            // supply lowers its price as it does the parts'.
            hits.extend(held_among(offered("relics"), held).unwrap_or_default());
            hits
        }));
        event = match manifest {
            Some(m) if !listed.is_empty() => event.leaving_out(&unmatched(m, offer, market)),
            _ => event.within_partial_list(),
        };
        out.push(event);
    }
    for manifest in packs {
        let Some(from) = at(manifest, "activation") else {
            continue;
        };
        let to = at(manifest, "expiry");
        if ms(to.unwrap_or(from)) < now - PAST || seen.iter().any(|start| same(*start, from)) {
            continue;
        }
        seen.push(from);
        let sets = vault_sets(manifest, market);
        let frames = pack_sets(manifest, market);
        let mut event = DatedEvent::confirmed(
            format!("resurgence-{from}"),
            DatedKind::Resurgence,
            from,
            to,
            DatedText::Resurgence {
                sets: frames.iter().map(|s| (*s).to_owned()).collect(),
                others: beyond(&frames, &sets),
                packs: Some(rows(Some(manifest), "items").len()),
            },
        )
        .touching(held_parts(market, &sets, held));
        event = if sets.is_empty() {
            event.within_partial_list()
        } else {
            event.leaving_out(&unmatched(manifest, None, market))
        };
        out.push(event);
    }
}

fn vaulting(market: &Value, now: f64, held: &Held, out: &mut Vec<DatedEvent>) {
    let mut by_date: Vec<(i64, Vec<&str>)> = Vec::new();
    for (slug, prime) in entries(field(market, "calendar"), "primes") {
        if prime.is_null()
            || prime.get("vaulted") == Some(&Value::Bool(true))
            || filled(prime, "vault_date").is_some()
        {
            continue;
        }
        let Some(when) = at(prime, "est_vault_date") else {
            continue;
        };
        if ms(when) <= now || ms(when) > now + VAULT_HORIZON {
            continue;
        }
        match by_date.iter_mut().find(|(date, _)| *date == when) {
            Some((_, sets)) => sets.push(slug),
            None => by_date.push((when, vec![slug])),
        }
    }
    out.extend(by_date.into_iter().map(|(when, sets)| {
        let text = DatedText::Vault {
            sets: sets.iter().map(|s| (*s).to_owned()).collect(),
        };
        let mut event = DatedEvent::confirmed(
            format!("vault-est-{when}"),
            DatedKind::Vault,
            when,
            None,
            text,
        )
        .touching(held_parts(market, &sets, held));
        event.estimate = true;
        event.source = DatedSource::Estimate;
        event
    }));
}

fn deals(market: &Value, now: f64, out: &mut Vec<DatedEvent>) {
    for deal in rows(field(market, "de"), "deals") {
        let Some(to) = at(deal, "expiry").filter(|to| ms(*to) >= now) else {
            continue;
        };
        let (discount, price) = (
            truthy_number(deal, "discount"),
            truthy_number(deal, "sale_price"),
        );
        let priced = discount.is_some() && price.is_some();
        out.push(DatedEvent::confirmed(
            format!("deal-{to}-{}", printed(deal, "item")),
            DatedKind::Deal,
            to - DAY,
            Some(to),
            DatedText::Deal {
                item: text(deal, "item").unwrap_or_default().to_owned(),
                discount: discount.filter(|_| priced),
                price: price.filter(|_| priced),
            },
        ));
    }
}

fn game_events(market: &Value, now: f64, held: &Held, out: &mut Vec<DatedEvent>) {
    for entry in reward_rows(market) {
        let title = text(entry, "title").filter(|t| !js_trim(t).is_empty());
        let Some((from, to)) = window(entry, "starts_at", "ends_at", now) else {
            continue;
        };
        let groups = rows(Some(entry), "groups");
        let listed = || groups.iter().flat_map(|g| rows(Some(g), "rewards"));
        let mut rewards: Vec<String> = Vec::new();
        for name in listed().filter_map(|r| text(r, "name")) {
            if !rewards.iter().any(|r| r == name) {
                rewards.push(name.to_owned());
            }
        }
        let coverage = match text(entry, "completeness") {
            Some("complete") => RewardCoverage::Complete,
            Some("unknown") => RewardCoverage::Unknown,
            _ => RewardCoverage::Partial,
        };
        let mut event = DatedEvent::confirmed(
            format!("event-{}", printed(entry, "id")),
            DatedKind::Event,
            from,
            Some(to),
            DatedText::Event {
                title: title.map(str::to_owned),
                rewards,
                count: listed().count(),
                credits: groups
                    .iter()
                    .filter_map(|g| positive(g, "credits"))
                    .fold(0.0, |sum, credits| sum + credits),
                coverage,
            },
        )
        .touching(held_among(listed().filter_map(|r| filled(r, "slug")), held));
        match coverage {
            RewardCoverage::Complete => {}
            RewardCoverage::Partial => event = event.within_partial_list(),
            RewardCoverage::Unknown => {
                event.affects = None;
                event.reach = Some(EventReach::Unknown);
            }
        }
        // DE publishes some goals with no name; such a row says something only
        // when it rewards an item the player holds.
        if title.is_none()
            && !matches!(
                event.reach,
                Some(EventReach::Hits | EventReach::PartialHits)
            )
        {
            continue;
        }
        event.stale = stale_rewards(market, entry, now);
        out.push(event);
    }
}

/// Goals and events are read apart, so each is judged by its own read. A
/// failed read records the attempt as the data timestamp, which would pass
/// for fresh: its true age is unknown.
fn stale_rewards(market: &Value, entry: &Value, now: f64) -> Option<StaleRewards> {
    let observed = field(market, "surface_provenance")
        .and_then(|p| p.get(format!("world.{}s", printed(entry, "source"))))
        .filter(|p| has_evidence(p.get("disposition")))
        .and_then(|p| at(p, "data_fetched_at"));
    let days = observed.map(|observed| ((now - ms(observed)) / ms(DAY)).floor().max(0.0) + 0.0);
    days.is_none_or(|days| days >= STALE_DAYS)
        .then_some(StaleRewards { days })
}

// Alerts and boosters are short in-game happenings, filed with the in-game
// events rather than given a filter each.
fn alerts(market: &Value, now: f64, out: &mut Vec<DatedEvent>) {
    for alert in rows(field(market, "de"), "alerts") {
        let credits = positive(alert, "credits");
        let rewards: Vec<AlertReward> = rows(Some(alert), "rewards")
            .iter()
            .map(|r| AlertReward {
                item: text(r, "item").unwrap_or_default().to_owned(),
                count: r.get("count").and_then(Value::as_f64).unwrap_or_default(),
            })
            .collect();
        let Some((from, to)) = window(alert, "activation", "expiry", now) else {
            continue;
        };
        if rewards.is_empty() && credits.is_none() {
            continue;
        }
        out.push(DatedEvent::confirmed(
            format!("alert-{}", printed(alert, "id")),
            DatedKind::Event,
            from,
            Some(to),
            DatedText::Alert { rewards, credits },
        ));
    }
}

fn boosters(market: &Value, now: f64, out: &mut Vec<DatedEvent>) {
    for booster in rows(field(market, "de"), "boosters") {
        let Some((from, to)) = window(booster, "activation", "expiry", now) else {
            continue;
        };
        let multiplies =
            field(booster, "operation").map_or(Some("MULTIPLY"), Value::as_str) == Some("MULTIPLY");
        let upgrade = text(booster, "upgrade").unwrap_or_default();
        out.push(DatedEvent::confirmed(
            format!("booster-{from}-{}", printed(booster, "upgrade")),
            DatedKind::Event,
            from,
            Some(to),
            DatedText::Booster {
                boost: boost(upgrade),
                factor: booster
                    .get("value")
                    .and_then(Value::as_f64)
                    .filter(|v| multiplies && *v > 1.0),
            },
        ));
    }
}

fn nightwave(market: &Value, now: f64, out: &mut Vec<DatedEvent>) {
    for season in rows(field(market, "de"), "nightwave") {
        let Some((from, to)) = window(season, "activation", "expiry", now) else {
            continue;
        };
        out.push(DatedEvent::confirmed(
            format!("nightwave-{from}"),
            DatedKind::Nightwave,
            from,
            Some(to),
            DatedText::Nightwave {
                intermission: season.get("intermission") == Some(&Value::Bool(true)),
            },
        ));
    }
}

fn notices(feed: &Value, now: f64, out: &mut Vec<DatedEvent>) {
    for message in rows(Some(feed), "messages") {
        let Some((from, to)) = window(message, "starts_at", "ends_at", now) else {
            continue;
        };
        out.push(DatedEvent {
            id: format!("notice-{}", printed(message, "id")),
            kind: DatedKind::Notice,
            from,
            to: Some(to),
            text: DatedText::Given {
                title: text(message, "title").unwrap_or_default().to_owned(),
                detail: text(message, "body").unwrap_or_default().to_owned(),
            },
            estimate: false,
            source: DatedSource::Notice,
            source_url: text(message, "source_url").map(str::to_owned),
            affects: None,
            reach: None,
            unidentified_relics: None,
            stale: None,
        });
    }
}

fn official(feed: &Value, now: f64, out: &mut Vec<DatedEvent>) {
    for event in rows(Some(feed), "events") {
        let Some(from) = at(event, "starts_at") else {
            continue;
        };
        // A date with no end is a single moment, such as a stream start.
        let to = match filled(event, "ends_at") {
            Some(end) => match parse_ms(end) {
                Some(to) => Some(to),
                None => continue,
            },
            None => None,
        };
        if ms(to.unwrap_or(from)) < now - PAST {
            continue;
        }
        out.push(DatedEvent {
            id: format!("official-{}", printed(event, "id")),
            kind: DatedKind::Official,
            from,
            to,
            text: DatedText::Official {
                title: text(event, "title").unwrap_or_default().to_owned(),
                note: text(event, "note")
                    .map(js_trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_owned),
                r#type: text(event, "kind").unwrap_or_default().to_owned(),
            },
            estimate: false,
            source: DatedSource::Official,
            source_url: text(event, "source_url").map(str::to_owned),
            affects: None,
            reach: None,
            unidentified_relics: None,
            stale: None,
        });
    }
}

/// The calendar's rows from the snapshot and the curated feed, in source order.
pub fn build(
    market: &Value,
    feed: &Value,
    owned: Option<&[CalendarHolding]>,
    now: f64,
) -> Vec<DatedEvent> {
    let held: Held = owned.map(|owned| {
        owned
            .iter()
            .filter(|h| h.count.is_some_and(|c| c > 0.0))
            .map(|h| h.slug.as_str())
            .collect()
    });
    let mut out = Vec::new();
    if !market.is_null() {
        game_events(market, now, &held, &mut out);
        alerts(market, now, &mut out);
        boosters(market, now, &mut out);
        nightwave(market, now, &mut out);
        baro(market, now, &held, &mut out);
        resurgence(market, now, &held, &mut out);
        vaulting(market, now, &held, &mut out);
        deals(market, now, &mut out);
    }
    notices(feed, now, &mut out);
    official(feed, now, &mut out);
    out
}

#[cfg(test)]
mod tests {
    use super::super::CalendarRequest;
    use super::*;
    use serde_json::{json, Value};

    const NOW: f64 = 1_791_882_000_000.0; // 2026-10-13T09:00:00Z

    fn events(
        market: Option<Value>,
        feed: Option<Value>,
        owned: Option<&[&str]>,
    ) -> Vec<DatedEvent> {
        let owned: Option<Vec<_>> =
            owned.map(|o| o.iter().map(|s| json!({ "slug": s, "count": 1 })).collect());
        let request: CalendarRequest = serde_json::from_value(
            json!({ "market": market, "feed": feed, "owned": owned, "now": NOW }),
        )
        .unwrap();
        build(
            &request.market,
            &request.feed,
            request.owned.as_deref(),
            request.now,
        )
    }

    fn rotation() -> Value {
        json!({ "from": "2026-10-01T18:00:00.000Z", "to": "2026-10-29T18:00:00.000Z", "frames": ["protea_prime_set", "ivara_prime_set"] })
    }

    #[test]
    fn projects_baro_as_estimates_beside_the_confirmed_visit() {
        let rows = events(
            Some(
                json!({ "baro": { "activation": "2026-10-16T13:00:00Z", "expiry": "2026-10-18T13:00:00Z", "location": "Pluto Relay" } }),
            ),
            None,
            None,
        );
        let summary: Vec<_> = rows.iter().map(|e| (&e.text, e.estimate, e.from)).collect();
        assert_eq!(
            summary,
            [
                (
                    &DatedText::Baro {
                        r#where: Some("Pluto Relay".into()),
                        stock: 0,
                    },
                    false,
                    1_792_155_600_000
                ),
                (&DatedText::BaroEstimate, true, 1_793_365_200_000),
                (&DatedText::BaroEstimate, true, 1_794_574_800_000),
            ]
        );
    }

    #[test]
    fn lists_a_rotation_once_and_knows_the_held_parts_it_touches() {
        let rows = events(
            Some(
                json!({ "calendar": { "resurgence": [rotation()], "resurgence_current": rotation() } }),
            ),
            None,
            None,
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].text,
            DatedText::Resurgence {
                sets: vec!["protea_prime_set".into(), "ivara_prime_set".into()],
                others: 0,
                packs: None,
            }
        );
        let data = json!({
            "calendar": { "resurgence_current": rotation() },
            "set_to_parts": { "ivara_prime_set": { "name": "Ivara Prime Set", "parts": [{ "slug": "ivara_prime_chassis_blueprint", "component_name": "Chassis" }] } },
        });
        let held = events(
            Some(data.clone()),
            None,
            Some(&["ivara_prime_chassis_blueprint", "lavos_prime_set"]),
        );
        assert_eq!(
            held[0].affects,
            Some(vec!["ivara_prime_chassis_blueprint".into()])
        );
        assert_eq!(events(Some(data), None, None)[0].affects, None);
    }

    #[test]
    fn groups_estimated_vaulting_by_date() {
        let rows = events(
            Some(json!({ "calendar": { "primes": {
            "lavos_prime_set": { "name": "Lavos Prime", "vaulted": false, "est_vault_date": "2026-11-12" },
            "cedo_prime_set": { "name": "Cedo Prime", "vaulted": false, "est_vault_date": "2026-11-12" },
            "braton_prime_set": { "name": "Braton Prime", "vaulted": false, "est_vault_date": "2015-04-13" },
            "yareli_prime_set": { "name": "Yareli Prime", "vaulted": false, "est_vault_date": "2027-02-21" },
            "acceltra_prime_set": { "name": "Acceltra Prime", "vaulted": true, "est_vault_date": "2026-11-01", "vault_date": "2026-11-01" },
        } } })),
            None,
            None,
        );
        let summary: Vec<_> = rows.iter().map(|e| (&e.text, e.estimate, e.to)).collect();
        assert_eq!(
            summary,
            [(
                &DatedText::Vault {
                    sets: vec!["lavos_prime_set".into(), "cedo_prime_set".into()]
                },
                true,
                None
            )]
        );
    }

    #[test]
    fn keeps_curated_notices_and_official_dates_with_their_source() {
        let feed = json!({ "version": 1, "updated_at": "2026-10-11T19:00:00Z", "messages": [
            { "id": "bronco", "title": "Bronco Prime Barrel", "body": "Exchange spare barrels.", "source_url": "https://forums.warframe.com/", "starts_at": "2026-10-11T00:00:00Z", "ends_at": "2026-10-15T15:00:00Z" },
            { "id": "old", "title": "Old", "body": "Old.", "source_url": "https://forums.warframe.com/", "starts_at": "2026-07-01T00:00:00Z", "ends_at": "2026-07-02T00:00:00Z" },
        ], "events": [
            { "id": "devstream-200", "kind": "devstream", "title": "Devstream 200", "starts_at": "2026-10-23T19:00:00Z", "source_url": "https://forums.warframe.com/topic/devstream-200/" },
            { "id": "update-41", "kind": "update", "title": "Update 41", "starts_at": "2026-11-18T15:00:00Z", "ends_at": "2026-11-18T18:00:00Z", "source_url": "https://www.warframe.com/news/update-41", "note": " Patch notes follow at release.\u{feff}" },
            { "id": "old", "kind": "other", "title": "Old", "starts_at": "2026-07-01T00:00:00Z", "source_url": "https://www.warframe.com/news" },
        ] });
        let rows = events(None, Some(feed), None);
        let summary: Vec<_> = rows
            .iter()
            .map(|e| {
                (
                    e.id.as_str(),
                    e.kind,
                    e.to.is_none(),
                    e.source_url.as_deref(),
                )
            })
            .collect();
        assert_eq!(
            summary,
            [
                (
                    "notice-bronco",
                    DatedKind::Notice,
                    false,
                    Some("https://forums.warframe.com/")
                ),
                (
                    "official-devstream-200",
                    DatedKind::Official,
                    true,
                    Some("https://forums.warframe.com/topic/devstream-200/")
                ),
                (
                    "official-update-41",
                    DatedKind::Official,
                    false,
                    Some("https://www.warframe.com/news/update-41")
                ),
            ]
        );
        assert_eq!(
            rows[1].text,
            DatedText::Official {
                title: "Devstream 200".into(),
                note: None,
                r#type: "devstream".into()
            }
        );
        assert_eq!(
            rows[2].text,
            DatedText::Official {
                title: "Update 41".into(),
                note: Some("Patch notes follow at release.".into()),
                r#type: "update".into()
            }
        );
    }

    #[test]
    fn survives_missing_and_malformed_surfaces() {
        assert!(build(&Value::Null, &Value::Null, None, NOW).is_empty());
        let mut empty = rotation();
        empty["frames"] = json!([]);
        let rows = events(
            Some(json!({
                "baro": { "activation": "soon", "expiry": "", "location": "" },
                "calendar": { "resurgence_current": empty },
                "de": { "deals": [{ "item": "X", "expiry": "never" }] },
            })),
            None,
            None,
        );
        assert!(rows.is_empty());
    }

    #[test]
    fn lists_named_events_with_their_rewards_once() {
        let goal = |id: &str, title: &str, rewards: &[&str]| {
            json!({
                "id": id, "source": "goal", "title": title, "starts_at": "2026-10-07T16:00:00Z", "ends_at": "2026-10-21T16:00:00Z", "completeness": "complete",
                "groups": [{ "kind": "final", "rewards": rewards.iter().map(|n| json!({ "unique": format!("/Lotus/{n}"), "name": n, "quantity": 1 })).collect::<Vec<_>>() }],
            })
        };
        let rows = events(
            Some(json!({ "event_rewards": { "goals": {
            "a": goal("a", "Heat Fissure", &["Kuva", "Ayatan Sculpture", "Kuva", "Forma"]),
            "b": goal("b", " \u{3000}", &["Kuva"]),
        } } })),
            None,
            None,
        );
        assert_eq!(
            rows.iter().map(|e| &e.text).collect::<Vec<_>>(),
            [&DatedText::Event {
                title: Some("Heat Fissure".into()),
                rewards: vec!["Kuva".into(), "Ayatan Sculpture".into(), "Forma".into()],
                count: 4,
                credits: 0.0,
                coverage: RewardCoverage::Complete,
            }]
        );
    }

    #[test]
    fn files_alerts_and_boosters_with_events_and_nightwave_apart() {
        let rows = events(
            Some(json!({ "de": {
            "alerts": [
                { "id": "a1", "activation": "2026-10-12T19:00:00Z", "expiry": "2026-10-15T19:00:00Z", "credits": 10000, "rewards": [{ "item": "Kuva", "count": 200000 }] },
                { "id": "a2", "activation": "2026-10-12T19:00:00Z", "expiry": "2026-10-15T19:00:00Z", "rewards": [] },
            ],
            "boosters": [
                { "activation": "2026-10-12T19:00:00Z", "expiry": "2026-10-14T19:00:00Z", "upgrade": "GAMEPLAY_PICKUP_AMOUNT", "operation": "MULTIPLY", "value": 2 },
                { "activation": "2026-10-12T19:00:00Z", "expiry": "2026-10-14T19:00:00Z", "upgrade": "GAMEPLAY_SOMETHING_NEW", "operation": "ADD", "value": 5 },
            ],
            "nightwave": [{ "activation": "2026-08-12T15:30:00Z", "expiry": "2027-03-08T00:00:00Z", "intermission": true }],
        } })),
            None,
            None,
        );
        let summary: Vec<_> = rows
            .iter()
            .map(|e| (e.id.as_str(), e.kind, &e.text))
            .collect();
        assert_eq!(
            summary,
            [
                (
                    "alert-a1",
                    DatedKind::Event,
                    &DatedText::Alert {
                        rewards: vec![AlertReward {
                            item: "Kuva".into(),
                            count: 200_000.0
                        }],
                        credits: Some(10_000.0)
                    }
                ),
                (
                    "booster-1791831600000-GAMEPLAY_PICKUP_AMOUNT",
                    DatedKind::Event,
                    &DatedText::Booster {
                        boost: Boost::ResourceAmount,
                        factor: Some(2.0)
                    }
                ),
                (
                    "booster-1791831600000-GAMEPLAY_SOMETHING_NEW",
                    DatedKind::Event,
                    &DatedText::Booster {
                        boost: Boost::Other,
                        factor: None
                    }
                ),
                (
                    "nightwave-1786548600000",
                    DatedKind::Nightwave,
                    &DatedText::Nightwave { intermission: true }
                ),
            ]
        );
    }

    #[test]
    fn turns_a_live_darvo_deal_into_a_one_day_event() {
        let rows = events(
            Some(
                json!({ "de": { "deals": [{ "item": "Tenno Sword Shield", "expiry": "2026-10-13T15:00:00Z", "discount": 90, "sale_price": 15 }] } }),
            ),
            None,
            None,
        );
        assert_eq!(
            rows[0].text,
            DatedText::Deal {
                item: "Tenno Sword Shield".into(),
                discount: Some(90.0),
                price: Some(15.0)
            }
        );
        assert_eq!(rows[0].to.map(|to| to - rows[0].from), Some(86_400_000));
        assert_eq!(rows[0].id, "deal-1791903600000-Tenno Sword Shield");
    }

    #[test]
    fn held_parts_count_only_copies_still_held() {
        let request: CalendarRequest = serde_json::from_value(json!({
            "market": { "calendar": { "resurgence_current": rotation() } },
            "feed": null,
            "owned": [{ "slug": "protea_prime_set", "count": 0 }, { "slug": "ivara_prime_set", "count": 2 }],
            "now": NOW,
        })).unwrap();
        let rows = build(&request.market, &Value::Null, request.owned.as_deref(), NOW);
        assert_eq!(rows[0].affects, Some(vec!["ivara_prime_set".into()]));
    }

    fn pack(name: &str) -> String {
        format!("/Lotus/Types/StoreItems/Packages/MegaPrimeVault/MPV{name}SinglePack")
    }

    #[test]
    fn a_rotation_touches_the_weapons_varzia_sells_too() {
        let mut current = rotation();
        current["sets"] = json!(["protea_prime_set", "velox_prime_set"]);
        let market = json!({
            "calendar": { "resurgence_current": current, "primes": { "okina_prime_set": { "name": "Okina Prime" } } },
            "de": { "vault_rotation": [{ "activation": "2026-10-01T18:00:00Z", "expiry": "2026-10-29T18:00:00Z", "items": [pack("OkinaPrime"), pack("Bits")] }] },
        });
        let rows = events(
            Some(market),
            None,
            Some(&["velox_prime_set", "okina_prime_set"]),
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].affects,
            Some(vec!["velox_prime_set".into(), "okina_prime_set".into()])
        );
        assert!(matches!(
            rows[0].text,
            DatedText::Resurgence {
                others: 2,
                packs: Some(2),
                ..
            }
        ));
    }

    #[test]
    fn a_rotation_known_only_by_its_warframes_never_says_nothing_is_held() {
        let reach = |calendar: Value, owned| {
            let row = events(Some(json!({ "calendar": calendar })), None, owned).remove(0);
            (row.reach, row.affects)
        };
        let mut unlisted = rotation();
        unlisted["sets"] = json!([]);
        for calendar in [
            json!({ "resurgence": [rotation()] }),
            json!({ "resurgence_current": unlisted }),
        ] {
            assert_eq!(
                reach(calendar.clone(), Some(&["velox_prime_set"])),
                (Some(EventReach::Unknown), None)
            );
            assert_eq!(
                reach(calendar.clone(), Some(&["ivara_prime_set"])),
                (
                    Some(EventReach::PartialHits),
                    Some(vec!["ivara_prime_set".into()])
                )
            );
            assert_eq!(reach(calendar, None), (Some(EventReach::Scan), None));
        }
        // The offer leaves out what it could not match, and only DE's own list
        // can show that it did not.
        let mut listed = rotation();
        listed["sets"] = json!(["protea_prime_set", "velox_prime_set"]);
        let listed = json!({ "resurgence_current": listed });
        assert_eq!(
            reach(listed.clone(), Some(&["other"])).0,
            Some(EventReach::Unknown)
        );
        assert_eq!(
            reach(listed, Some(&["velox_prime_set"])).0,
            Some(EventReach::PartialHits)
        );
    }

    #[test]
    fn a_rotation_names_the_relics_nobody_could_match_and_other_gear_makes_it_partial() {
        const HALO: &str = "Upgrades/Skins/Crowns/PrimeSevagothHaloCrown";
        const PROTEA: &str = "Powersuits/Protea/ProteaPrime";
        const SPIRA: &str = "Weapons/Tenno/ThrowingWeapons/PrimeLiDagger/PrimeLiDagger";
        const RELIC: &str = "Types/Game/Projections/T3VoidProjectionProteaIvaraVaultABronze";
        const OTHER_RELIC: &str = "Types/Game/Projections/T4VoidProjectionProteaIvaraVaultABronze";
        let reach = |offer: Option<(&[&str], &[&str])>, paths: &[&str], held: &str| {
            let current = offer.map(|(sets, relics)| {
                let mut current = rotation();
                current["sets"] = json!(sets);
                current["relics"] = json!(relics);
                current
            });
            let items: Vec<_> = paths
                .iter()
                .map(|path| format!("/Lotus/StoreItems/{path}"))
                .chain([pack("ProteaPrime")])
                .collect();
            let event = events(
                Some(json!({
                    "calendar": { "resurgence_current": current, "primes": { "protea_prime_set": { "name": "Protea Prime" } } },
                    "de": { "vault_rotation": [{ "activation": "2026-10-01T18:00:00Z", "expiry": "2026-10-29T18:00:00Z", "items": items }] },
                })),
                None,
                Some(&[held]),
            )
            .remove(0);
            (event.reach.unwrap(), event.unidentified_relics)
        };
        let sets: &[&str] = &["protea_prime_set"];
        for offer in [None, Some((sets, &[][..]))] {
            for (paths, none, hits, relics) in [
                (
                    &[PROTEA, HALO][..],
                    EventReach::None,
                    EventReach::Hits,
                    None,
                ),
                (
                    &[PROTEA, RELIC],
                    EventReach::None,
                    EventReach::Hits,
                    Some(1),
                ),
                (
                    &[PROTEA, RELIC, OTHER_RELIC],
                    EventReach::None,
                    EventReach::Hits,
                    Some(2),
                ),
                (
                    &[PROTEA, SPIRA],
                    EventReach::Unknown,
                    EventReach::PartialHits,
                    None,
                ),
                (
                    &[PROTEA, SPIRA, RELIC],
                    EventReach::Unknown,
                    EventReach::PartialHits,
                    None,
                ),
            ] {
                assert_eq!(reach(offer, paths, "other"), (none, relics), "{paths:?}");
                assert_eq!(
                    reach(offer, paths, "protea_prime_set"),
                    (hits, relics),
                    "{paths:?}"
                );
            }
        }
        // The offer matches by path, so as many matches as DE lists is all of them.
        let sets: &[&str] = &["protea_prime_set", "spira_prime_set"];
        let relics: &[&str] = &["neo_h5_relic"];
        let offer = Some((sets, relics));
        let paths = [PROTEA, SPIRA, RELIC];
        assert_eq!(reach(offer, &paths, "other"), (EventReach::None, None));
        assert_eq!(
            reach(offer, &paths, "spira_prime_set"),
            (EventReach::Hits, None)
        );
        // A held copy of a relic she sells is in the same fresh supply.
        assert_eq!(
            reach(offer, &paths, "neo_h5_relic"),
            (EventReach::Hits, None)
        );
        let paths = [PROTEA, SPIRA, RELIC, OTHER_RELIC];
        assert_eq!(reach(offer, &paths, "other"), (EventReach::None, Some(1)));
        assert_eq!(
            reach(offer, &paths, "neo_h5_relic"),
            (EventReach::Hits, Some(1))
        );
    }

    #[test]
    fn a_rotation_whose_offer_names_what_it_left_out_is_read_from_those_paths() {
        let item = |path: &str| format!("/Lotus/StoreItems/{path}");
        let protea = item("Powersuits/Protea/ProteaPrime");
        let spira = item("Weapons/Tenno/ThrowingWeapons/PrimeLiDagger/PrimeLiDagger");
        let halo = item("Upgrades/Skins/Crowns/PrimeSevagothHaloCrown");
        let relic = item("Types/Game/Projections/T3VoidProjectionProteaIvaraVaultABronze");
        // As many sets and relics as DE lists of each, so the numbers show no gap.
        let read = |unmatched: Option<Value>| {
            let mut offer = rotation();
            offer["sets"] = json!(["protea_prime_set", "kavasa_prime_collar_set"]);
            offer["relics"] = json!(["neo_h5_relic"]);
            if let Some(unmatched) = unmatched {
                offer["unmatched"] = unmatched;
            }
            let event = events(
                Some(json!({
                    "calendar": { "resurgence_current": offer, "primes": { "protea_prime_set": { "name": "Protea Prime" } } },
                    "de": { "vault_rotation": [{ "activation": "2026-10-01T18:00:00Z", "expiry": "2026-10-29T18:00:00Z", "items": [protea, spira, halo, relic] }] },
                })),
                None,
                Some(&["other"]),
            )
            .remove(0);
            (event.reach.unwrap(), event.unidentified_relics)
        };
        let whole = (EventReach::None, None);
        assert_eq!(read(None), whole);
        for nothing_held_for_trade in [json!([]), json!([halo]), json!([protea]), json!("bad")] {
            assert_eq!(read(Some(nothing_held_for_trade)), whole);
        }
        assert_eq!(
            read(Some(json!([halo, spira]))),
            (EventReach::Unknown, None)
        );
        assert_eq!(read(Some(json!([relic]))), (EventReach::None, Some(1)));
    }

    #[test]
    fn a_rotation_only_de_lists_names_its_warframes_and_counts_the_rest() {
        let item = |path: &str| format!("/Lotus/StoreItems/{path}");
        let rows = events(
            Some(json!({
                "calendar": { "primes": {
                    "epitaph_prime_set": { "name": "Epitaph Prime" }, "hydroid_prime_set": { "name": "Hydroid Prime" },
                    "nautilus_prime_set": { "name": "Nautilus Prime" }, "sevagoth_prime_set": { "name": "Sevagoth Prime" },
                } },
                "de": { "vault_rotation": [{ "activation": "2026-10-01T18:00:00Z", "expiry": "2026-10-29T18:00:00Z", "items": [
                    pack("SevagothPrime"), pack("HydroidPrime"),
                    "/Lotus/Types/StoreItems/Packages/MegaPrimeVault/MPVNautilusPrimeSentAccessories",
                    item("Powersuits/Wraith/SevagothPrime"), item("Weapons/Tenno/Pistols/PrimeEpitaph/EpitaphPrimeSidearm"),
                    item("Types/Sentinels/SentinelPowersuits/NautilusPrimeSentinelPowerSuit"),
                ] }] },
            })),
            None,
            Some(&["epitaph_prime_set"]),
        );
        assert_eq!(
            rows[0].text,
            DatedText::Resurgence {
                sets: vec!["hydroid_prime_set".into(), "sevagoth_prime_set".into()],
                others: 2,
                packs: Some(6)
            }
        );
        assert_eq!(rows[0].affects, Some(vec!["epitaph_prime_set".into()]));
    }

    #[test]
    fn an_unnamed_goal_shows_only_when_it_rewards_something_held() {
        let rows = |completeness: &str, owned| {
            let mut market = goal(
                completeness,
                json!("published_fresh"),
                "2026-10-13T00:00:00Z",
            );
            market["event_rewards"]["goals"]["g"]["title"] = json!(" ");
            events(Some(market), None, owned)
        };
        for completeness in ["complete", "partial"] {
            let held = rows(completeness, Some(&["primed_fury"]));
            assert_eq!(held.len(), 1);
            assert!(matches!(held[0].text, DatedText::Event { title: None, .. }));
            assert!(rows(completeness, Some(&["other"])).is_empty());
            assert!(rows(completeness, None).is_empty());
        }
        assert!(rows("unknown", Some(&["primed_fury"])).is_empty());
    }

    #[test]
    fn a_rotation_only_de_lists_is_named_from_its_packs() {
        let market = |items: Value| {
            json!({
                "calendar": { "resurgence": [rotation()], "primes": { "okina_prime_set": { "name": "Okina Prime" } } },
                "de": { "vault_rotation": [{ "activation": "2026-10-29T18:00:00Z", "items": items }] },
            })
        };
        let rows = events(Some(market(json!([pack("OkinaPrime")]))), None, Some(&[]));
        assert_eq!(rows.len(), 2);
        assert_eq!(
            rows[1].text,
            DatedText::Resurgence {
                sets: vec!["okina_prime_set".into()],
                others: 0,
                packs: Some(1)
            }
        );
        assert_eq!((rows[1].to, rows[1].reach), (None, Some(EventReach::None)));
        let rows = events(Some(market(json!([pack("Mystery")]))), None, Some(&[]));
        assert_eq!(rows[1].reach, Some(EventReach::Unknown));
    }

    #[test]
    fn baro_marks_held_stock_and_says_when_it_cannot_tell() {
        let visit = |stock: Value| json!({ "baro": { "activation": "2026-10-16T13:00:00Z", "expiry": "2026-10-18T13:00:00Z", "inventory": stock, "inventory_for": "2026-10-16T13:00:00.000Z" } });
        let stock = json!([{ "item": "Primed Fury", "slug": "primed_fury" }, { "item": "Ki'Teer Sekhara" }]);
        let first =
            |stock: &Value, owned| events(Some(visit(stock.clone())), None, owned).remove(0);
        let held = first(&stock, Some(&["primed_fury"]));
        assert_eq!(held.affects, Some(vec!["primed_fury".into()]));
        assert_eq!(held.reach, Some(EventReach::Hits));
        assert_eq!(first(&stock, None).reach, Some(EventReach::Scan));
        assert_eq!(first(&stock, Some(&[])).reach, Some(EventReach::None));
        let relic = "Types/Game/Projections/T3VoidProjectionVoltOdonataPrimeBronze";
        let (known, partial) = (
            [EventReach::None, EventReach::Hits],
            [EventReach::Unknown, EventReach::PartialHits],
        );
        for (paths, [none, hits], relics) in [
            (
                &["Upgrades/Skins/Weapons/Staff/TnRibbonStaffSkin"][..],
                known,
                None,
            ),
            (
                &["Weapons/Tenno/Melee/Swords/TnShinaiSword/TnShinaiSwordSkin"],
                known,
                None,
            ),
            (&["Types/Items/ShipDecos/TarotCardTennoConA"], known, None),
            (&[relic], known, Some(1)),
            (&[relic, relic], known, Some(2)),
            (&["Weapons/VoidTrader/PrismaNew"], partial, None),
            (
                &["Upgrades/Mods/Rifle/Expert/WeaponNewModExpert"],
                partial,
                None,
            ),
            (&[relic, "Weapons/VoidTrader/PrismaNew"], partial, None),
        ] {
            let mut stock = stock.clone();
            stock.as_array_mut().unwrap().extend(
                paths.iter().map(
                    |path| json!({ "item": "x", "unique": format!("/Lotus/StoreItems/{path}") }),
                ),
            );
            let missed = first(&stock, Some(&["other"]));
            assert_eq!(
                (missed.reach, missed.unidentified_relics),
                (Some(none), relics),
                "{paths:?}"
            );
            let held = first(&stock, Some(&["primed_fury"]));
            assert_eq!(
                (held.reach, held.unidentified_relics),
                (Some(hits), relics),
                "{paths:?}"
            );
        }
        // A relic the pipeline matched is an item like any other.
        let mut stock = stock.clone();
        stock.as_array_mut().unwrap().push(json!({ "item": "Neo O1 Relic", "slug": "neo_o1_relic", "unique": format!("/Lotus/StoreItems/{relic}") }));
        for (held, reach, affects) in [
            (
                &["neo_o1_relic"],
                EventReach::Hits,
                vec!["neo_o1_relic".into()],
            ),
            (&["other"], EventReach::None, vec![]),
        ] {
            let event = first(&stock, Some(held));
            assert_eq!(
                (event.reach, event.affects, event.unidentified_relics),
                (Some(reach), Some(affects), None)
            );
        }
        let unpublished = first(&json!([]), Some(&["primed_fury"]));
        assert_eq!(
            (unpublished.affects, unpublished.reach),
            (None, Some(EventReach::Unknown))
        );
        let mut past = visit(stock);
        past["baro"]["inventory_for"] = json!("2026-10-02T13:00:00Z");
        let past = events(Some(past), None, Some(&["primed_fury"])).remove(0);
        assert_eq!(past.reach, Some(EventReach::Unknown));
        assert!(matches!(past.text, DatedText::Baro { stock: 0, .. }));
    }

    fn goal(completeness: &str, disposition: Value, fetched: &str) -> Value {
        json!({
            "event_rewards": { "goals": { "g": {
                "id": "g", "source": "goal", "title": "Goal", "starts_at": "2026-10-14T00:00:00Z", "ends_at": "2026-10-20T00:00:00Z", "completeness": completeness,
                "groups": [{ "kind": "milestone", "credits": 50000, "rewards": [{ "name": "Primed Fury", "slug": "primed_fury" }, { "name": "Unknown Reward" }] }, { "kind": "final", "credits": 1000, "rewards": [] }],
            } } },
            "surface_provenance": { "world.goals": { "disposition": disposition, "attempted_at": fetched, "data_fetched_at": fetched } },
        })
    }

    #[test]
    fn partial_rewards_never_read_as_nothing_held() {
        let reach = |completeness: &str, owned| {
            events(
                Some(goal(
                    completeness,
                    json!("published_fresh"),
                    "2026-10-13T00:00:00Z",
                )),
                None,
                owned,
            )[0]
            .reach
        };
        let (hit, miss): (Option<&[&str]>, Option<&[&str]>) =
            (Some(&["primed_fury"]), Some(&["other"]));
        assert_eq!(reach("complete", hit), Some(EventReach::Hits));
        assert_eq!(reach("complete", miss), Some(EventReach::None));
        assert_eq!(reach("complete", None), Some(EventReach::Scan));
        assert_eq!(reach("partial", hit), Some(EventReach::PartialHits));
        assert_eq!(reach("partial", miss), Some(EventReach::Unknown));
        assert_eq!(reach("partial", None), Some(EventReach::Scan));
        assert_eq!(reach("unknown", hit), Some(EventReach::Unknown));
        assert_eq!(reach("unknown", None), Some(EventReach::Unknown));
        let rows = events(
            Some(goal(
                "partial",
                json!("published_fresh"),
                "2026-10-13T00:00:00Z",
            )),
            None,
            None,
        );
        assert!(
            matches!(rows[0].text, DatedText::Event { count: 2, credits, coverage: RewardCoverage::Partial, .. } if credits == 51_000.0)
        );
    }

    #[test]
    fn old_reward_data_says_its_age_and_a_failed_read_has_none() {
        let stale = |disposition: Value, fetched: &str| {
            events(
                Some(goal("complete", disposition, fetched)),
                None,
                Some(&[]),
            )
            .remove(0)
            .stale
        };
        let read = || json!("merged_partial");
        // At the age the pipeline warns at, and not a day before.
        assert_eq!(stale(read(), "2026-10-07T09:00:00Z"), None);
        assert_eq!(
            stale(read(), "2026-10-06T09:00:00Z"),
            Some(StaleRewards { days: Some(7.0) })
        );
        for disposition in [
            "empty_invalid",
            "empty_unavailable",
            "empty_unchanged",
            "preserved_invalid",
            "preserved_unavailable",
        ] {
            assert_eq!(
                stale(json!(disposition), "2026-10-13T00:00:00Z"),
                Some(StaleRewards { days: None }),
                "{disposition}"
            );
        }
        // A null disposition is not an observation; a missing one is a legacy row that is.
        assert_eq!(
            stale(Value::Null, "2026-10-13T00:00:00Z"),
            Some(StaleRewards { days: None })
        );
        let mut legacy = goal("complete", Value::Null, "2026-10-13T00:00:00Z");
        legacy["surface_provenance"]["world.goals"]
            .as_object_mut()
            .unwrap()
            .remove("disposition");
        assert_eq!(events(Some(legacy), None, None)[0].stale, None);
    }

    #[test]
    fn vault_matching_agrees_with_the_desktop_reminder() {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/notifications/vault.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            let held: Vec<&str> = case["held"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap())
                .collect();
            let market = &case["market"];
            let mut hits = vault_sets(&case["rotation"], market);
            hits.retain(|set| held_parts(market, &[set], &Some(held.clone())) != Some(vec![]));
            hits.sort_unstable();
            assert_eq!(json!(hits), case["expected"], "{}", case["name"]);
        }
    }

    #[test]
    fn vault_names_match_whole_words() {
        let market = json!({ "calendar": { "primes": {
            "bronco_prime_set": { "name": "Bronco Prime" }, "akbronco_prime_set": { "name": "Akbronco Prime" },
            "bo_prime_set": { "name": "Bo Prime" }, "limbo_prime_set": { "name": "Limbo Prime" },
            "cobra_and_crane_prime_set": { "name": "Cobra & Crane Prime" },
        } } });
        let rotation = json!({ "items": [pack("AkbroncoPrime"), pack("LimboPrime"), pack("CobraAndCranePrime")] });
        let mut sets = vault_sets(&rotation, &market);
        sets.sort_unstable();
        assert_eq!(
            sets,
            [
                "akbronco_prime_set",
                "cobra_and_crane_prime_set",
                "limbo_prime_set"
            ]
        );
    }
}
