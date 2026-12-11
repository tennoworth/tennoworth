use super::Http;
use crate::clock;
use jiff::Timestamp;
use std::collections::{HashMap, HashSet};

/// An estimated vault within this many days marks a prime `vaulting-soon`. The
/// advisor's pre-vault hold uses the same horizon; `tests/fixtures/vault-soon.json`
/// holds both to it.
const VAULT_SOON_DAYS: i64 = 60;

/// Primes returned to the drop tables for good, with the date and the source
/// that says so. WFCD's `vaulted` flag still read true for Update 45's Prime
/// Legends the day after they unvaulted; this list holds them available from
/// their date on, whatever WFCD says, so it needs no change when WFCD agrees.
const PERMANENT_UNVAULTS: &str = include_str!("permanent-unvaults.json");

/// Each permanently unvaulted prime's lowercased name → the date it left the
/// vault, for entries whose date has come. An unreadable list is empty; a test
/// holds the shipped one readable.
fn permanent_unvaults(now: Timestamp) -> HashMap<String, String> {
    let doc: serde_json::Value = serde_json::from_str(PERMANENT_UNVAULTS).unwrap_or_default();
    let mut out = HashMap::new();
    for entry in doc
        .get("unvaults")
        .and_then(|u| u.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default()
    {
        let Some(since) = entry.get("since").and_then(|s| s.as_str()) else {
            continue;
        };
        if !clock::parse_isoformat_utc(since).is_some_and(|at| at <= now) {
            continue;
        }
        for name in entry
            .get("primes")
            .and_then(|p| p.as_array())
            .map(Vec::as_slice)
            .unwrap_or_default()
            .iter()
            .filter_map(|n| n.as_str())
        {
            out.insert(name.to_lowercase(), since.to_string());
        }
    }
    out
}

/// What WFCD's item sources say about the vault this cycle.
#[derive(Debug, Default)]
pub struct VaultFacts {
    /// Slug → `vaulted` / `vaulting-soon` / `available`, for each prime set,
    /// its blueprint and its parts.
    pub status: HashMap<String, String>,
    /// Set slug → WFCD's `vaultDate`, for sets it records as vaulted.
    pub vault_dates: HashMap<String, String>,
    /// Set slug → the date it was permanently unvaulted
    /// ([`PERMANENT_UNVAULTS`]); its set, blueprint and parts read `available`.
    pub unvaulted: HashMap<String, String>,
    /// False when any source failed, so the caller can merge with prior.
    pub complete: bool,
}

/// Fetch prime vault status from WFCD warframe-items sources.
///
/// WFCD lists a prime's parts as `components` holding only `uniqueName` and
/// `itemCount` (the `name` they once carried is gone), so a part resolves
/// through `path_to_info` by its DE path; a component that still has a name
/// also matches by name. A component that resolves to a set (another weapon
/// built into this one) is not this prime's part and keeps its own status.
pub fn fetch_vault_status(
    http: &dyn Http,
    catalog: &HashMap<String, String>,
    path_to_info: &HashMap<String, serde_json::Value>,
    now: Timestamp,
) -> VaultFacts {
    let urls = [
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/Warframes.json",
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/Primary.json",
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/Secondary.json",
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/Melee.json",
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/Archwing.json",
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/Arch-Gun.json",
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/Arch-Melee.json",
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/SentinelWeapons.json",
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/Sentinels.json",
        "https://raw.githubusercontent.com/WFCD/warframe-items/master/data/json/Pets.json",
    ];
    let vault_soon_cutoff = now + market_domain::stamp::days(VAULT_SOON_DAYS);
    let mut out = HashMap::new();
    let mut vault_dates = HashMap::new();
    let legends = permanent_unvaults(now);
    let mut unresolved: Vec<&str> = Vec::new();
    let unvaulted: HashMap<String, String> = legends
        .iter()
        .filter_map(|(name, since)| match catalog.get(&format!("{name} set")) {
            Some(slug) => Some((slug.clone(), since.clone())),
            None => {
                unresolved.push(name);
                None
            }
        })
        .collect();
    if !unresolved.is_empty() {
        // Such a prime's calendar row gets no `unvaulted`, so no verdict; a
        // naming difference with warframe.market is the usual cause.
        unresolved.sort_unstable();
        eprintln!(
            "  warning: permanent unvaults with no '<name> set' in the catalogue: {}",
            unresolved.join(", ")
        );
    }
    let mut complete = true;

    for url in &urls {
        let arr = match http.get_json(url) {
            Ok(b) => b,
            Err(e) => {
                eprintln!("  warning: could not fetch {url}: {e}");
                complete = false;
                continue;
            }
        };
        let items = match arr.as_array() {
            Some(a) => a,
            None => {
                complete = false;
                continue;
            }
        };
        for parent in items {
            let parent_name = parent.get("name").and_then(|n| n.as_str()).unwrap_or("");
            if !parent_name.contains("Prime") {
                continue;
            }
            // A permanently unvaulted prime keeps a past estimated date, which
            // would otherwise read as vaulting soon.
            let legend = legends.contains_key(&parent_name.to_lowercase());
            let vaulted = !legend
                && parent
                    .get("vaulted")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
            let est_raw = parent.get("estimatedVaultDate").and_then(|d| d.as_str());
            let mut soon = false;
            if !vaulted && !legend {
                if let Some(est) = est_raw {
                    let fixed = est.replace('Z', "+00:00");
                    if let Some(est_dt) = clock::parse_isoformat_utc(&fixed) {
                        if est_dt < vault_soon_cutoff {
                            soon = true;
                        }
                    }
                }
            }
            let status = if vaulted {
                "vaulted"
            } else if soon {
                "vaulting-soon"
            } else {
                "available"
            };

            let set_name = format!("{parent_name} set").to_lowercase();
            if vaulted {
                // An unreadable date would replace a good one and leave the
                // advisor no day to count the post-vault hold from.
                if let (Some(slug), Some(date)) = (
                    catalog.get(&set_name),
                    parent
                        .get("vaultDate")
                        .and_then(|d| d.as_str())
                        .filter(|d| {
                            clock::parse_isoformat_utc(&d.replace('Z', "+00:00")).is_some()
                        }),
                ) {
                    vault_dates.insert(slug.clone(), date.to_string());
                }
            }
            let mut slugs: Vec<&str> =
                [set_name, format!("{parent_name} blueprint").to_lowercase()]
                    .iter()
                    .filter_map(|nm| catalog.get(nm).map(String::as_str))
                    .collect();
            for comp in parent
                .get("components")
                .and_then(|c| c.as_array())
                .map(Vec::as_slice)
                .unwrap_or_default()
            {
                // WFCD names a warframe part by its `...Component` path, which
                // only warframestat's parent walk registers; WFM's gameRef is the
                // `...Blueprint` sibling, so try that too, as the DE joins do.
                let by_path = comp
                    .get("uniqueName")
                    .and_then(|u| u.as_str())
                    .and_then(|u| {
                        path_to_info.get(u).or_else(|| {
                            u.strip_suffix("Component")
                                .and_then(|stem| path_to_info.get(&format!("{stem}Blueprint")))
                        })
                    })
                    .and_then(|info| info.get("slug"))
                    .and_then(|s| s.as_str())
                    .filter(|slug| !slug.ends_with("_set"));
                slugs.extend(by_path);
                let cn = comp.get("name").and_then(|n| n.as_str()).unwrap_or("");
                if cn.is_empty() {
                    continue;
                }
                for nm in [
                    format!("{parent_name} {cn}").to_lowercase(),
                    format!("{parent_name} {cn} blueprint").to_lowercase(),
                ] {
                    slugs.extend(catalog.get(&nm).map(String::as_str));
                }
            }
            for slug in slugs {
                out.insert(slug.to_string(), status.to_string());
            }
        }
    }
    VaultFacts {
        status: out,
        vault_dates,
        unvaulted,
        complete,
    }
}

/// Bring the calendar's `vaulted` flag in line with this cycle's vault status.
///
/// The two come from the same WFCD item data by different routes: the status
/// from the GitHub source, the calendar from warframestat's API, which serves an
/// older copy. On 2026-10-01 Xaku, Quassus and Trumna Prime were vaulted in the
/// former and not in the latter, so the advisor skipped its post-vault hold for
/// them and could say "sell now" during the ramp it exists to protect. A prime
/// the status calls vaulted is marked vaulted here and dated by WFCD's
/// `vaultDate`, which replaces any other: warframestat's older copy dated
/// Lavos, Cedo and Dual Zoren Prime by their 2026-11-12 estimate, and they
/// vaulted on 2026-12-09. Without a `vaultDate`, a prime with no vault date
/// takes its estimated date once that date has passed. Nothing is ever
/// unvaulted on the status's word: a Resurgence reprint is not an unvault.
/// Only a permanent unvault ([`PERMANENT_UNVAULTS`]) clears `vaulted`, and it
/// records its date as `unvaulted` for the advisor; installed apps that do not
/// know the key read the row as an ordinary unvaulted prime.
/// Returns how many rows changed.
pub fn align_calendar_with_vault_status(
    calendar: &mut HashMap<String, serde_json::Value>,
    vault: &VaultFacts,
    now: Timestamp,
) -> usize {
    let vault_status = &vault.status;
    let Some(primes) = calendar.get_mut("primes").and_then(|p| p.as_object_mut()) else {
        return 0;
    };
    let mut aligned = 0;
    for (slug, row) in primes.iter_mut() {
        if let Some(since) = vault.unvaulted.get(slug) {
            let Some(row) = row.as_object_mut() else {
                continue;
            };
            let before = (row.get("vaulted").cloned(), row.get("unvaulted").cloned());
            row.insert("vaulted".into(), serde_json::Value::Bool(false));
            row.insert("unvaulted".into(), serde_json::Value::String(since.clone()));
            aligned +=
                usize::from(before != (row.get("vaulted").cloned(), row.get("unvaulted").cloned()));
            continue;
        }
        if vault_status.get(slug).map(String::as_str) != Some("vaulted") {
            continue;
        }
        let Some(row) = row.as_object_mut() else {
            continue;
        };
        let mut changed = false;
        if let Some(date) = vault.vault_dates.get(slug) {
            if row.get("vault_date").and_then(|d| d.as_str()) != Some(date) {
                row.insert("vault_date".into(), serde_json::Value::String(date.clone()));
                changed = true;
            }
        }
        if row.get("vaulted").and_then(|v| v.as_bool()) == Some(true) {
            aligned += usize::from(changed);
            continue;
        }
        row.insert("vaulted".into(), serde_json::Value::Bool(true));
        if !row.contains_key("vault_date") {
            let passed = row
                .get("est_vault_date")
                .and_then(|d| d.as_str())
                .filter(|d| {
                    clock::parse_isoformat_utc(&d.replace('Z', "+00:00"))
                        .is_some_and(|at| at <= now)
                })
                .map(str::to_string);
            if let Some(date) = passed {
                row.insert("vault_date".into(), serde_json::Value::String(date));
            }
        }
        aligned += 1;
    }
    aligned
}

/// Keep the vaults an earlier cycle recorded when this cycle's WFCD read was
/// partial.
///
/// [`align_calendar_with_vault_status`] can only vault what this cycle's
/// status names. When a WFCD file fails, `vault_status` merges over its prior
/// map and keeps the prime vaulted, while the calendar row falls back to
/// warframestat's older copy: not vaulted, with a passed estimate. The advisor
/// then skips the post-vault hold beside a "Vaulted" badge. So a row the
/// prior calendar had vaulted stays vaulted, with the prior `vault_date` when
/// the row has none, unless a permanent unvault names it. Returns how many
/// rows changed.
pub fn carry_prior_vaults(
    calendar: &mut HashMap<String, serde_json::Value>,
    prior: Option<&HashMap<String, serde_json::Value>>,
    vault: &VaultFacts,
) -> usize {
    if vault.complete {
        return 0;
    }
    let Some(prior_primes) = prior
        .and_then(|p| p.get("primes"))
        .and_then(|p| p.as_object())
    else {
        return 0;
    };
    let Some(primes) = calendar.get_mut("primes").and_then(|p| p.as_object_mut()) else {
        return 0;
    };
    let mut carried = 0;
    for (slug, row) in primes.iter_mut() {
        if vault.unvaulted.contains_key(slug) {
            continue;
        }
        let Some(before) = prior_primes.get(slug).and_then(|r| r.as_object()) else {
            continue;
        };
        let Some(row) = row.as_object_mut() else {
            continue;
        };
        if before.get("vaulted").and_then(|v| v.as_bool()) != Some(true)
            || row.get("vaulted").and_then(|v| v.as_bool()) == Some(true)
        {
            continue;
        }
        row.insert("vaulted".into(), serde_json::Value::Bool(true));
        if let Some(date) = before
            .get("vault_date")
            .filter(|_| !row.contains_key("vault_date"))
        {
            row.insert("vault_date".into(), date.clone());
        }
        carried += 1;
    }
    carried
}

/// How recent a WFM listing must be to date a prime set warframestat lacks:
/// the launch window the advisor's new-prime rule reads, with room to spare.
const LISTED_FILL_DAYS: i64 = 60;

/// Date the prime sets warframestat's catalogue does not date yet by the day
/// warframe.market listed them.
///
/// warframestat lags each content update by days, and the advisor's launch
/// rule needs `released`: without a row, Kullervo, Rauta and Vitrica Prime
/// had no verdict in the launch week, the one window where "sell now" is
/// the answer. WFM lists a new prime the day it ships, so its listing day is
/// the release day within hours. The row is not vaulted and has no estimate;
/// warframestat's own row replaces it once it arrives. Returns how many rows
/// were added.
///
/// Only a gap in a working calendar is filled. When warframestat produced no
/// primes at all (its bulk fetch failed), nothing is added: every old prime
/// would otherwise read as an unvaulted one and replace the prior calendar.
/// A set listed more than [`LISTED_FILL_DAYS`] ago is not new, and one whose
/// `gameRef` warframestat already dates (`known_path`, see
/// [`wfstat_dated_paths`]) is a naming mismatch or a re-created WFM item, not
/// a launch: neither is dated by its listing. Runs before
/// [`align_calendar_with_vault_status`], so the vault status can still
/// correct a row it adds.
pub fn date_unlisted_primes(
    calendar: &mut HashMap<String, serde_json::Value>,
    catalog: &HashMap<String, String>,
    meta: &HashMap<String, crate::pipeline::render::CatalogItemMeta>,
    known_path: impl Fn(&str) -> bool,
    now: Timestamp,
) -> usize {
    let mut added = serde_json::Map::new();
    let Some(dated) = calendar
        .get("primes")
        .and_then(|p| p.as_object())
        .filter(|p| !p.is_empty())
    else {
        return 0;
    };
    let cutoff = now - market_domain::stamp::days(LISTED_FILL_DAYS);
    for (name, slug) in catalog {
        let Some(base) = name.strip_suffix(" prime set") else {
            continue;
        };
        if dated.contains_key(slug) {
            continue;
        }
        let Some(m) = meta.get(slug) else {
            continue;
        };
        let Some(listed) = m
            .listed
            .as_ref()
            .filter(|day| clock::parse_isoformat_utc(day).is_some_and(|at| at >= cutoff))
        else {
            continue;
        };
        if m.game_ref.as_deref().is_some_and(&known_path) {
            continue;
        }
        let display = m
            .name
            .as_deref()
            .and_then(|n| n.strip_suffix(" Set"))
            .map(str::to_string)
            .unwrap_or_else(|| format!("{base} prime"));
        added.insert(
            slug.clone(),
            serde_json::json!({ "name": display, "released": listed, "vaulted": false }),
        );
    }
    let count = added.len();
    if count > 0 {
        let primes = calendar
            .entry("primes".to_string())
            .or_insert_with(|| serde_json::Value::Object(serde_json::Map::new()));
        if let Some(primes) = primes.as_object_mut() {
            primes.extend(added);
        }
    }
    count
}

/// A warframestat item's `releaseDate`, only when it reads as a date. The one
/// test of "dated" that [`fetch_calendar`]'s rows and [`wfstat_dated_paths`]
/// share: an empty or unreadable date written as `released` gives the
/// advisor no launch day, and its row blocks the listing-day fill.
fn wfstat_release_date(item: &serde_json::Value) -> Option<&str> {
    item.get("releaseDate")
        .and_then(|d| d.as_str())
        .filter(|d| clock::parse_isoformat_utc(d).is_some())
}

/// The `uniqueName`s warframestat's bulk catalogue carries with a readable
/// `releaseDate`: the paths [`date_unlisted_primes`] may treat as already
/// dated. warframestat lists an upcoming prime before its release with no
/// date, and [`fetch_calendar`] gives that entry no row; counting its path as
/// known would leave the prime with no launch row at all in its launch week.
pub fn wfstat_dated_paths(wfstat_raw: Option<&serde_json::Value>) -> HashSet<&str> {
    wfstat_raw
        .and_then(|raw| raw.as_array())
        .map(Vec::as_slice)
        .unwrap_or_default()
        .iter()
        .filter(|item| wfstat_release_date(item).is_some())
        .filter_map(|item| item.get("uniqueName").and_then(|u| u.as_str()))
        .collect()
}

pub const WFSTAT_VAULT_TRADER_URL: &str = "https://api.warframestat.us/pc/vaultTrader/";

/// The price-shock calendar the hold/sell advisor reasons over, as one
/// `calendar` surface in market.json:
///
/// - `primes: {set_slug: {name, released, vaulted, vault_date,
///   est_vault_date, unvaulted}}` - per prime set, from warframestat's item catalog
///   (WFCD warframe-items carries `releaseDate` / `vaultDate` /
///   `estimatedVaultDate` / `vaulted`; the same payload the build already
///   downloads for the resolver, so no extra request). A prime set
///   warframestat does not date yet gains a row afterwards from its
///   warframe.market listing day ([`date_unlisted_primes`]).
/// - `resurgence: [{from, to, frames: [set_slug]}]` - every Prime Resurgence
///   rotation warframestat knows (its `vaultTrader.schedule` is the full
///   history since 2022, one entry per rotation with the pack name and its
///   expiry; a rotation runs from the previous expiry to its own), plus
///   `resurgence_current` for the one running now. Only the current one also
///   carries `sets` (every prime set Varzia sells, weapons included) and
///   `relics` (the relics she reissues), read from her stock by DE path.
///
/// Why: a set's price has three predictable shocks - Prime Access release
/// (day-1 flood), vaulting (supply cap, months-long ramp), and Resurgence
/// (Varzia sells the relics again for four weeks → temporary flood). Dates
/// make those computable per owned set instead of folklore.
///
/// Set names → WFM slugs via the catalog (`name_lower → slug`; a set is
/// "<name> set"). Unmatched names are dropped and counted in the warning.
pub fn fetch_calendar(
    http: &dyn Http,
    wfstat_raw: Option<&serde_json::Value>,
    catalog: &HashMap<String, String>,
) -> HashMap<String, serde_json::Value> {
    let mut out = HashMap::new();

    // ---- primes: release / vault dates ----
    let mut primes = serde_json::Map::new();
    let mut unmatched = 0usize;
    if let Some(items) = wfstat_raw.and_then(|v| v.as_array()) {
        for it in items {
            let Some(name) = it.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            if !name.ends_with(" Prime") {
                continue;
            }
            let Some(released) = wfstat_release_date(it) else {
                continue;
            };
            let Some(slug) = catalog.get(&format!("{} set", name.to_lowercase())) else {
                unmatched += 1;
                continue;
            };
            let mut row = serde_json::Map::new();
            row.insert("name".into(), serde_json::Value::String(name.into()));
            row.insert(
                "released".into(),
                serde_json::Value::String(released.into()),
            );
            row.insert(
                "vaulted".into(),
                serde_json::Value::Bool(
                    it.get("vaulted").and_then(|v| v.as_bool()).unwrap_or(false),
                ),
            );
            for (src, dst) in [
                ("vaultDate", "vault_date"),
                ("estimatedVaultDate", "est_vault_date"),
            ] {
                if let Some(d) = it.get(src).and_then(|d| d.as_str()) {
                    row.insert(dst.into(), serde_json::Value::String(d.into()));
                }
            }
            primes.insert(slug.clone(), serde_json::Value::Object(row));
        }
    }
    if unmatched > 0 {
        eprintln!(
            "  calendar: {unmatched} primes with release dates have no WFM set in the catalog"
        );
    }
    if !primes.is_empty() {
        out.insert("primes".into(), serde_json::Value::Object(primes));
    }

    // ---- resurgence rotations ----
    let by_path: HashMap<&str, &serde_json::Value> = wfstat_raw
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|it| Some((it.get("uniqueName")?.as_str()?, it)))
        .collect();
    match http.get_json(WFSTAT_VAULT_TRADER_URL) {
        Ok(vt) => {
            let (rotations, current) = resurgence_rotations(&vt, catalog, &by_path);
            if !rotations.is_empty() {
                out.insert("resurgence".into(), serde_json::Value::Array(rotations));
            }
            if let Some(c) = current {
                out.insert("resurgence_current".into(), c);
            }
        }
        Err(e) => eprintln!("  warning: could not fetch {WFSTAT_VAULT_TRADER_URL}: {e}"),
    }
    out
}

/// "M P V Revenant Baruuk Prime Dual Pack" → ["Revenant Prime", "Baruuk Prime"];
/// "Nezha & Octavia Prime Dual Pack" → ["Nezha Prime", "Octavia Prime"];
/// "M P V Oberon Prime Single Pack" → ["Oberon Prime"]. "Last Chance Item C"
/// and anything else without "Prime" → [].
pub fn frames_in_pack_name(name: &str) -> Vec<String> {
    let mut s = name.trim();
    for prefix in ["M P V ", "MPV "] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest;
        }
    }
    for suffix in [" Dual Pack", " Single Pack", " Pack"] {
        if let Some(rest) = s.strip_suffix(suffix) {
            s = rest;
        }
    }
    let Some(base) = s.strip_suffix(" Prime") else {
        return vec![];
    };
    base.replace(" & ", " ")
        .split_whitespace()
        .filter(|w| !w.is_empty())
        .map(|w| format!("{w} Prime"))
        .collect()
}

/// What Varzia is actually selling this rotation, by DE path: the prime sets
/// (frames and their weapons) and the relics reissued for them. Her stock is
/// listed under `/Lotus/StoreItems/...`; the item catalogue keys the same item
/// without that segment, so the join is a lookup, never a name guess. A relic
/// is a "Void Projection" whose catalogue name carries its refinement ("Lith
/// B12 Intact"), mapped to WFM's refinement-free relic slug. Anything that does
/// not resolve is dropped: an unknown item is not evidence of a reprint.
fn current_offer(
    inventory: &[serde_json::Value],
    catalog: &HashMap<String, String>,
    by_path: &HashMap<&str, &serde_json::Value>,
) -> (Vec<serde_json::Value>, Vec<serde_json::Value>) {
    let mut sets = Vec::new();
    let mut relics = Vec::new();
    for entry in inventory {
        let Some(path) = entry.get("uniqueName").and_then(|u| u.as_str()) else {
            continue;
        };
        let path = path.replacen("/Lotus/StoreItems/", "/Lotus/", 1);
        let Some(item) = by_path.get(path.as_str()) else {
            continue;
        };
        let Some(name) = item.get("name").and_then(|n| n.as_str()) else {
            continue;
        };
        let slug = if item.get("category").and_then(|c| c.as_str()) == Some("Relics") {
            ["Intact", "Exceptional", "Flawless", "Radiant"]
                .iter()
                .find_map(|r| name.strip_suffix(&format!(" {r}")))
                .and_then(|base| catalog.get(&format!("{} relic", base.to_lowercase())))
                .map(|s| (s, &mut relics))
        } else if name.ends_with(" Prime") {
            catalog
                .get(&format!("{} set", name.to_lowercase()))
                .map(|s| (s, &mut sets))
        } else {
            None
        };
        if let Some((slug, list)) = slug {
            let value = serde_json::Value::String(slug.clone());
            if !list.contains(&value) {
                list.push(value);
            }
        }
    }
    (sets, relics)
}

/// Rotations from a `vaultTrader` payload: consecutive `schedule` entries
/// bound each window (`from` = previous expiry or `initialStart`, `to` =
/// own expiry). Returns (all rotations with ≥1 resolvable frame, the current
/// one from activation/expiry). Only the current one can say what Varzia
/// sells: the schedule keeps pack names, not stock.
pub fn resurgence_rotations(
    vt: &serde_json::Value,
    catalog: &HashMap<String, String>,
    by_path: &HashMap<&str, &serde_json::Value>,
) -> (Vec<serde_json::Value>, Option<serde_json::Value>) {
    let slugs_for = |pack: &str| -> Vec<serde_json::Value> {
        frames_in_pack_name(pack)
            .iter()
            .filter_map(|f| catalog.get(&format!("{} set", f.to_lowercase())))
            .map(|s| serde_json::Value::String(s.clone()))
            .collect()
    };
    let mut rotations = Vec::new();
    let mut prev_expiry: Option<String> = vt
        .get("initialStart")
        .and_then(|s| s.as_str())
        .map(String::from);
    if let Some(sched) = vt.get("schedule").and_then(|s| s.as_array()) {
        for entry in sched {
            let Some(expiry) = entry.get("expiry").and_then(|e| e.as_str()) else {
                continue;
            };
            let pack = entry.get("item").and_then(|i| i.as_str()).unwrap_or("");
            let frames = slugs_for(pack);
            if !frames.is_empty() {
                if let Some(from) = &prev_expiry {
                    rotations.push(serde_json::json!({
                        "from": from,
                        "to": expiry,
                        "pack": pack,
                        "frames": frames,
                    }));
                }
            }
            prev_expiry = Some(expiry.to_string());
        }
    }
    let current = match (
        vt.get("activation").and_then(|a| a.as_str()),
        vt.get("expiry").and_then(|e| e.as_str()),
    ) {
        (Some(from), Some(to)) => {
            // The current pack is whichever inventory entry names frames.
            let mut frames: Vec<serde_json::Value> = Vec::new();
            let inventory = vt
                .get("inventory")
                .and_then(|i| i.as_array())
                .map(Vec::as_slice)
                .unwrap_or_default();
            for e in inventory {
                if let Some(item) = e.get("item").and_then(|i| i.as_str()) {
                    for f in slugs_for(item) {
                        if !frames.contains(&f) {
                            frames.push(f);
                        }
                    }
                }
            }
            let (sets, relics) = current_offer(inventory, catalog, by_path);
            Some(serde_json::json!({
                "from": from, "to": to, "frames": frames, "sets": sets, "relics": relics,
            }))
        }
        _ => None,
    };
    (rotations, current)
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_vaulting_soon_horizon_matches_the_shared_fixture() {
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../../tests/fixtures/vault-soon.json"))
                .unwrap();
        assert_eq!(Some(super::VAULT_SOON_DAYS), fixture["days"].as_i64());
    }

    #[test]
    fn the_permanent_unvault_list_reads_and_applies_from_its_date() {
        let before = super::permanent_unvaults("2026-12-08T23:59:59Z".parse().unwrap());
        assert!(before.is_empty());
        let after = super::permanent_unvaults("2026-12-09T00:00:00Z".parse().unwrap());
        // Update 45's Prime Legends: ten frames and 19 weapons, companions and
        // archwing. The notes also name Bronco and Akbronco Prime, which were
        // never vaulted, so the unvault brings them no new supply.
        assert_eq!(after.len(), 29);
        assert!(!after.contains_key("bronco prime"));
        assert!(!after.contains_key("akbronco prime"));
        assert_eq!(
            after.get("ash prime").map(String::as_str),
            Some("2026-12-09")
        );
        assert!(after.contains_key("odonata prime"));
        assert!(!after.contains_key("lavos prime"));
    }
}
