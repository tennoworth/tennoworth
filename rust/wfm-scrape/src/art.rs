//! Item pictures, downloaded from the Warframe wiki and served from our host.
//!
//! The wiki (wiki.warframe.com, run by Weird Gloop) hosts the art; the art is
//! Digital Extremes'. We fetch politely and re-serve rather than hotlink:
//! - only `/images/` paths, which robots.txt allows (never `api.php` or
//!   `Special:` pages): 64px thumbnails - twice the 28px the lists draw - and,
//!   for the picture viewer, the original upload, which we scale to fit
//!   1024px and re-encode as lossy WebP so the viewer downloads little;
//! - one request at a time, a pause between them, and one per-run cap for
//!   both sizes, so the first fill spreads over several days;
//! - rechecks are conditional (`If-Modified-Since`; the wiki sends no ETag),
//!   so an unchanged file costs a 304 and no body;
//! - a missing file is remembered and retried after a month, not every run;
//! - a 429 or server error ends the run; the next one resumes.
//!
//! `build` saves the item → wiki-file sources from the warframestat bulk list
//! it already downloads (`item-art-sources.json` beside the CSV), so this step
//! never fetches that 44 MB list a second time.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub const WIKI: &str = "https://wiki.warframe.com";
pub const THUMB_PX: u32 = 64;
/// The picture viewer's pictures fit inside this square.
pub const LARGE_MAX_PX: u32 = 1024;
/// WebP quality for the picture viewer's pictures: well past visible loss at
/// that size, a fraction of the original's bytes.
const WEBP_QUALITY: f32 = 82.0;
pub const SOURCES_FILE: &str = "item-art-sources.json";
pub const STATE_FILE: &str = "item-art-state.json";
pub const MANIFEST_FILE: &str = "item-art.json";
pub const TEXT_FILE: &str = "item-text.json";
pub const DIR: &str = "item-art";
pub const CREDIT: &str =
    "Item images: Warframe Wiki (wiki.warframe.com) / © Digital Extremes. Not affiliated with Digital Extremes.";
/// Largest body accepted as a 64px thumbnail; anything bigger is not one.
const MAX_BYTES: usize = 256 * 1024;
/// Largest original upload accepted.
const MAX_ORIGINAL_BYTES: usize = 16 * 1024 * 1024;
/// Largest original side decoded; past this a file is not an item picture.
const MAX_DECODE_PX: u32 = 8192;
/// How long a replaced picture stays on disk for clients holding the old index.
const KEEP_REPLACED: Duration = Duration::from_secs(7 * 24 * 3600);

/// One warframestat item, reduced to what picks its picture and its text.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Source {
    pub path: String,
    pub name: String,
    #[serde(default)]
    pub category: Option<String>,
    /// The wiki file name, decoded (`AbatingLinkMod.png`), when warframestat
    /// records one.
    #[serde(default)]
    pub wiki: Option<String>,
    /// The in-game description, cleaned by [`clean_text`].
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// The effect lines at the highest rank (`levelStats`' last entry), cleaned.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<String>,
    /// The effect lines at every rank, rank 0 first (`levelStats` in order),
    /// cleaned; a rank whose lines all clean away stays, empty, so the index
    /// is still the rank.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ranks: Vec<Vec<String>>,
    /// Mod capacity at rank 0 (warframestat's `baseDrain`); negative for the
    /// auras and stances that add capacity.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub drain: Option<i32>,
}

fn stat_lines(rank: &serde_json::Value) -> Vec<String> {
    rank.get("stats")
        .and_then(|s| s.as_array())
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().and_then(clean_text))
        .collect()
}

/// Reduce the warframestat bulk list to [`Source`] rows.
pub fn sources_from_wfstat(raw: &serde_json::Value) -> Vec<Source> {
    raw.as_array()
        .map(|items| {
            items
                .iter()
                .filter_map(|it| {
                    let levels = it.get("levelStats").and_then(|l| l.as_array());
                    Some(Source {
                        path: it.get("uniqueName")?.as_str()?.to_string(),
                        name: it.get("name")?.as_str()?.to_string(),
                        category: it
                            .get("category")
                            .and_then(|c| c.as_str())
                            .map(str::to_string),
                        wiki: it
                            .get("wikiaThumbnail")
                            .and_then(|u| u.as_str())
                            .and_then(wiki_file),
                        description: it
                            .get("description")
                            .and_then(|d| d.as_str())
                            .and_then(clean_text),
                        stats: levels
                            .and_then(|l| l.last())
                            .map(stat_lines)
                            .unwrap_or_default(),
                        ranks: levels.into_iter().flatten().map(stat_lines).collect(),
                        drain: it
                            .get("baseDrain")
                            .and_then(|d| d.as_i64())
                            .and_then(|d| i32::try_from(d).ok()),
                    })
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Damage types by the token DE puts before (or, now and then, instead of)
/// their name, with the words that may already follow it.
const DAMAGE_TOKENS: &[(&str, &[&str])] = &[
    ("FIRE", &["Heat"]),
    ("FREEZE", &["Cold", "Freeze"]),
    ("ELECTRICITY", &["Electricity"]),
    ("POISON", &["Toxin"]),
    ("EXPLOSION", &["Blast"]),
    ("CORROSIVE", &["Corrosive"]),
    ("GAS", &["Gas"]),
    ("MAGNETIC", &["Magnetic"]),
    ("RADIATION", &["Radiation"]),
    ("VIRAL", &["Viral"]),
    ("IMPACT", &["Impact"]),
    ("PUNCTURE", &["Puncture"]),
    ("SLASH", &["Slash"]),
    ("RADIANT", &["Void"]),
    ("SENTIENT", &["Tau"]),
];
/// Key-binding tokens, which stand for a word of their own.
const KEY_TOKENS: &[(&str, &str)] = &[
    ("SECONDARY_FIRE", "Alt Fire"),
    ("ACTIVATE_ABILITY_1", "Ability 1"),
    ("PRE_ATTACK", "Aim"),
    ("USE", "Use"),
];

/// What a DE markup token reads as in plain text, given the text after it.
fn token_text(token: &str, after: &str) -> &'static str {
    if let Some((_, words)) = token
        .strip_prefix("DT_")
        .map(|t| t.strip_suffix("_COLOR").unwrap_or(t))
        .and_then(|t| DAMAGE_TOKENS.iter().find(|(name, _)| *name == t))
    {
        let next = after.trim_start_matches([' ', '\t']);
        return match words.first() {
            Some(name) if !words.iter().any(|w| next.starts_with(w)) => name,
            _ => "",
        };
    }
    KEY_TOKENS
        .iter()
        .find(|(name, _)| *name == token)
        .map_or("", |(_, text)| text)
}

/// Item text from warframestat as plain text: DE's `<TOKEN>` markup removed
/// (a damage token whose name does not follow becomes that name, a key token
/// its key), `\r\n` and the literal `\n` some stats carry turned into line
/// breaks, spaces collapsed, at most one blank line in a row, trimmed. `None`
/// when nothing is left.
pub fn clean_text(raw: &str) -> Option<String> {
    let raw = raw.replace("\r\n", "\n").replace("\\n", "\n");
    let mut plain = String::with_capacity(raw.len());
    let mut rest = raw.as_str();
    while let Some(open) = rest.find('<') {
        let (before, from) = rest.split_at(open);
        plain.push_str(before);
        let tag = from.get(1..).and_then(|t| {
            t.find('>')
                .map(|close| (t.get(..close), t.get(close + 1..)))
        });
        match tag {
            Some((Some(token), Some(after)))
                if !token.is_empty()
                    && token
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_') =>
            {
                plain.push_str(token_text(token, after));
                rest = after;
            }
            _ => {
                plain.push('<');
                rest = from.get(1..).unwrap_or_default();
            }
        }
    }
    plain.push_str(rest);
    let mut out = String::with_capacity(plain.len());
    let mut blank = false;
    for line in plain.lines() {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            blank = !out.is_empty();
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank { "\n\n" } else { "\n" });
        }
        blank = false;
        out.push_str(&line);
    }
    (!out.is_empty()).then_some(out)
}

/// What the picture viewer shows under an item's picture.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct ItemText {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub stats: Vec<String>,
    /// Every rank's effect lines, only when there is more than one rank: a
    /// single rank is already `stats`.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ranks: Vec<Vec<String>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub drain: Option<i32>,
}

impl ItemText {
    fn of(s: &Source) -> Self {
        ItemText {
            description: s.description.clone(),
            stats: s.stats.clone(),
            ranks: if s.ranks.len() > 1 {
                s.ranks.clone()
            } else {
                Vec::new()
            },
            drain: s.drain,
        }
    }
}

/// Relic reward tiers in the order a relic lists them, most likely first.
const RARITIES: &[&str] = &["common", "uncommon", "rare"];

/// A relic's rewards as one line, common first, then uncommon, then rare:
/// `Rewards: Ash Prime Chassis (rare), …`. `None` without a reward.
fn relic_rewards_text(rewards: &serde_json::Value) -> Option<String> {
    let mut named: Vec<(usize, String)> = rewards
        .as_array()?
        .iter()
        .filter_map(|r| {
            let name = r.get("reward_name")?.as_str()?.trim();
            if name.is_empty() {
                return None;
            }
            let rarity = r
                .get("rarity")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_lowercase();
            let count = r.get("item_count").and_then(|c| c.as_i64()).unwrap_or(1);
            let name = if count > 1 {
                format!("{count} × {name}")
            } else {
                name.to_string()
            };
            let order = RARITIES
                .iter()
                .position(|t| *t == rarity)
                .unwrap_or(RARITIES.len());
            Some(if rarity.is_empty() {
                (order, name)
            } else {
                (order, format!("{name} ({rarity})"))
            })
        })
        .collect();
    if named.is_empty() {
        return None;
    }
    named.sort_by_key(|(order, _)| *order);
    let names: Vec<String> = named.into_iter().map(|(_, n)| n).collect();
    Some(format!("Rewards: {}.", names.join(", ")))
}

/// Each market slug's text, from the source with text found by game path,
/// else by name. Slugs without text are left out.
pub fn item_text(market: &serde_json::Value, sources: &[Source]) -> BTreeMap<String, ItemText> {
    let Some(known) = known_slugs(market) else {
        return BTreeMap::new();
    };
    let path_to_slug: HashMap<&str, &str> = market
        .get("path_to_info")
        .and_then(|p| p.as_object())
        .map(|p| {
            p.iter()
                .filter_map(|(path, info)| Some((path.as_str(), info.get("slug")?.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    let name_to_slug: HashMap<String, &str> = market
        .get("catalog")
        .and_then(|c| c.as_object())
        .map(|c| {
            c.iter()
                .filter_map(|(n, s)| Some((n.to_lowercase(), s.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    let with_text: Vec<&Source> = sources
        .iter()
        .filter(|s| s.description.is_some() || !s.stats.is_empty())
        .collect();
    let mut out = BTreeMap::new();
    let by_path = with_text
        .iter()
        .filter_map(|s| Some((*path_to_slug.get(s.path.as_str())?, *s)));
    let by_name = with_text
        .iter()
        .filter(|s| !flawed(s))
        .filter_map(|s| Some((*name_to_slug.get(&s.name.to_lowercase())?, *s)));
    for (slug, s) in by_path.chain(by_name) {
        if known.contains(slug) {
            out.entry(slug.to_string())
                .or_insert_with(|| ItemText::of(s));
        }
    }
    // A set has no entry of its own in warframestat; it reads as the item it
    // builds. Its parts do not: a chassis is not the frame, so a part only
    // names what it builds and borrows that item's description, never its
    // stats.
    let base_text: HashMap<String, &Source> = with_text
        .iter()
        .rev()
        .map(|s| (s.name.to_lowercase(), *s))
        .collect();
    if let Some(sets) = market.get("set_to_parts").and_then(|s| s.as_object()) {
        for (set_slug, info) in sets {
            let Some(name) = info.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            let base = base_text.get(&name.to_lowercase());
            if let (Some(s), true) = (base, known.contains(set_slug.as_str())) {
                out.entry(set_slug.clone())
                    .or_insert_with(|| ItemText::of(s));
            }
            let part_of = match base.and_then(|s| s.description.as_deref()) {
                Some(d) => format!("Part of {name}.\n\n{d}"),
                None => format!("Part of {name}."),
            };
            for part in info
                .get("parts")
                .and_then(|p| p.as_array())
                .into_iter()
                .flatten()
                .filter_map(|p| p.get("slug").and_then(|s| s.as_str()))
                .filter(|slug| known.contains(*slug))
            {
                out.entry(part.to_string()).or_insert_with(|| ItemText {
                    description: Some(part_of.clone()),
                    ..ItemText::default()
                });
            }
        }
    }
    // The snapshot pairs only some sets with their parts (primes, mostly); the
    // rest are read by name, dropping only `COMPONENT_WORDS` as the picture
    // resolver does, so `Aeolak Barrel Blueprint` is part of `Aeolak`.
    let mut by_base: HashMap<String, &Source> = HashMap::new();
    for s in sources.iter().rev().chain(with_text.iter().rev().copied()) {
        by_base.insert(s.name.to_lowercase(), s);
    }
    let mut names: Vec<(&String, &str)> = name_to_slug.iter().map(|(n, s)| (n, *s)).collect();
    names.sort();
    for (name, slug) in names {
        if !known.contains(slug) || out.contains_key(slug) {
            continue;
        }
        let mut words: Vec<&str> = name.split_whitespace().collect();
        let mut dropped = Vec::new();
        while let Some(word) = words.pop_if(|w| COMPONENT_WORDS.contains(w)) {
            dropped.push(word);
            let Some(base) = by_base.get(&words.join(" ")) else {
                continue;
            };
            let text = if dropped == ["set"] {
                ItemText::of(base)
            } else {
                ItemText {
                    description: Some(match base.description.as_deref() {
                        Some(d) => format!("Part of {}.\n\n{d}", base.name),
                        None => format!("Part of {}.", base.name),
                    }),
                    ..ItemText::default()
                }
            };
            if text != ItemText::default() {
                out.insert(slug.to_string(), text);
            }
            break;
        }
    }
    // A relic is known by what it drops; the rewards follow any text of its
    // own as a paragraph.
    if let Some(relics) = market.get("relic_rewards").and_then(|r| r.as_object()) {
        for (slug, rewards) in relics {
            let Some(line) = known
                .contains(slug.as_str())
                .then(|| relic_rewards_text(rewards))
                .flatten()
            else {
                continue;
            };
            let text = out.entry(slug.clone()).or_default();
            text.description = Some(match text.description.take() {
                Some(own) => format!("{own}\n\n{line}"),
                None => line,
            });
        }
    }
    out
}

/// Write `publish/item-text.json`; returns how many items have text.
pub fn write_text(
    market: &serde_json::Value,
    sources: &[Source],
    publish: &Path,
    now: jiff::Timestamp,
) -> Result<usize, String> {
    let items = item_text(market, sources);
    let body = serde_json::to_vec(&serde_json::json!({
        "updated_at": crate::clock::iso_z(now),
        "items": items,
    }))
    .map_err(|e| e.to_string())?;
    write_atomic(&publish.join(TEXT_FILE), &body)?;
    Ok(items.len())
}

/// The file name in a wiki image URL: `…/images/AbatingLinkMod.png?37034`,
/// `…/images/thumb/X.png/64px-X.png` and the old Fandom form
/// `…/images/a/ab/X.png/revision/latest` all give `X.png`.
pub fn wiki_file(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let after = path.split("/images/").nth(1)?;
    after
        .split('/')
        .find(|seg| {
            let lower = seg.to_ascii_lowercase();
            [".png", ".jpg", ".jpeg", ".webp", ".gif"]
                .iter()
                .any(|ext| lower.ends_with(ext))
        })
        .map(percent_decode)
        .filter(|f| !f.is_empty())
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while let Some(&b) = bytes.get(i) {
        let hex = |j: usize| bytes.get(j).and_then(|c| (*c as char).to_digit(16));
        match (b, hex(i + 1), hex(i + 2)) {
            (b'%', Some(hi), Some(lo)) => {
                out.push((hi * 16 + lo) as u8);
                i += 3;
            }
            _ => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Categories whose wiki picture is the item name with spaces removed
/// (`Ash Prime` → `AshPrime.png`) when warframestat records none. A guess that
/// misses is a 404, remembered like any other missing file.
const NAMED_LIKE_ITEM: &[&str] = &[
    "Warframes",
    "Primary",
    "Secondary",
    "Melee",
    "Arch-Gun",
    "Arch-Melee",
    "Archwing",
    "Sentinels",
    "Fish",
    "Resources",
    "Misc",
    "Skins",
    "Arcanes",
];
const RELIC_ERAS: &[&str] = &["lith", "meso", "neo", "axi", "requiem", "vanguard"];
/// Trailing words that name a part of an item rather than the item, taken from
/// the part names in the market snapshot: `Aeolak Receiver Blueprint` and
/// `Furax Wraith Right Gauntlet` are pictured by `Aeolak` and `Furax Wraith`.
/// Only these words are ever dropped, so `Carving Mantis` never becomes
/// `Carving`.
const COMPONENT_WORDS: &[&str] = &[
    "set",
    "blueprint",
    "barrel",
    "barrels",
    "receiver",
    "receivers",
    "stock",
    "blade",
    "blades",
    "handle",
    "hilt",
    "guard",
    "aegis",
    "head",
    "link",
    "string",
    "grip",
    "upper",
    "lower",
    "limb",
    "limbs",
    "left",
    "right",
    "gauntlet",
    "chain",
    "stars",
    "pouch",
    "disc",
    "boot",
    "ornament",
    "chassis",
    "neuroptics",
    "systems",
    "harness",
    "wings",
    "carapace",
    "cerebrum",
    "subcortex",
    "engine",
    "engines",
    "avionics",
    "fuselage",
    "capsule",
    "casing",
    "weapon",
    "pod",
    "motor",
    "core",
    "bracket",
    "stabilizer",
    "heatsink",
    "locator",
    "band",
    "buckle",
    "collar",
];

/// Every slug the art and text steps describe: the snapshot's priced `items`
/// and every catalogue slug. `items` alone holds only what traded in the
/// volume window, which changes each sweep; keyed on it, a picture stored
/// yesterday went unlisted whenever its item had a quiet day. `None` when the
/// snapshot has no `items`.
fn known_slugs(market: &serde_json::Value) -> Option<BTreeSet<&str>> {
    let items = market.get("items").and_then(|i| i.as_object())?;
    let catalog = market
        .get("catalog")
        .and_then(|c| c.as_object())
        .into_iter()
        .flatten()
        .filter_map(|(_, s)| s.as_str());
    Some(items.keys().map(String::as_str).chain(catalog).collect())
}

fn compact(name: &str) -> String {
    name.chars().filter(|c| c.is_ascii_alphanumeric()).collect()
}

/// The guessed file names for a name, most likely first. The wiki keeps `&`
/// and `'` in most file names (`Cobra&CranePrime.png`,
/// `Champion'sBlessingMod.png`) but not all (`CatsEyeMod.png`), so a name with
/// either gets both spellings, the bare one first because it is what pictures
/// that were already found used.
fn guessed_files(name: &str, suffix: &str) -> Vec<String> {
    let bare = format!("{}{suffix}", compact(name));
    let kept: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '&' | '\''))
        .collect();
    let kept = format!("{kept}{suffix}");
    if kept == bare {
        vec![bare]
    } else {
        vec![bare, kept]
    }
}

/// A Flawed beginner mod: warframestat names it like the real mod, so matched
/// by name it would lend its card and weaker stats to the item the market
/// trades. Only a whole `Beginner` path segment counts; DE also has paths
/// like `.../WeaponCritChanceModBeginnerExpert` for real mods.
fn flawed(s: &Source) -> bool {
    s.path.split('/').any(|segment| segment == "Beginner")
}

/// Which wiki files may picture each known slug ([`known_slugs`]), most
/// likely first.
///
/// In order: a file warframestat names for the item's game path, then for its
/// name; a set and its parts share the set's picture (the wiki only has
/// generic part icons); a part or set still without one uses the item its name
/// starts with, a recorded file before a guessed one; a part only
/// `path_to_info` names tries the item its name starts with; an item without
/// a recorded file uses its name (mods their card, `<Name>Mod.png`); any
/// other part then tries the item its name starts with even when no source
/// names that item; a relic uses its era's intact icon. A guess never beats a
/// file reached through a recorded one, and a slug takes one recorded file,
/// never a Flawed mod's ([`flawed`]).
///
/// An item warframestat does not list yet (it lags each content update by
/// days) is guessed from the name and category the snapshot's `path_to_info`
/// carries for warframe.market's game path.
pub fn candidates(market: &serde_json::Value, sources: &[Source]) -> BTreeMap<String, Vec<String>> {
    let Some(known) = known_slugs(market) else {
        return BTreeMap::new();
    };
    let path_to_info = market.get("path_to_info").and_then(|p| p.as_object());
    let path_to_slug: HashMap<&str, &str> = path_to_info
        .map(|p| {
            p.iter()
                .filter_map(|(path, info)| Some((path.as_str(), info.get("slug")?.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    let name_to_slug: HashMap<String, &str> = market
        .get("catalog")
        .and_then(|c| c.as_object())
        .map(|c| {
            c.iter()
                .filter_map(|(n, s)| Some((n.to_lowercase(), s.as_str()?)))
                .collect()
        })
        .unwrap_or_default();
    let listed: HashSet<&str> = sources.iter().map(|s| s.path.as_str()).collect();
    let unlisted: Vec<Source> = path_to_info
        .into_iter()
        .flatten()
        .filter(|(path, _)| !listed.contains(path.as_str()))
        .filter_map(|(path, info)| {
            Some(Source {
                path: path.clone(),
                name: info.get("name")?.as_str()?.to_string(),
                category: info
                    .get("category")
                    .and_then(|c| c.as_str())
                    .map(str::to_string),
                ..Source::default()
            })
        })
        .collect();
    let sources: Vec<&Source> = sources.iter().chain(&unlisted).collect();

    let guess = |s: &Source| -> Vec<String> {
        match s.category.as_deref() {
            Some("Mods") => guessed_files(&s.name, "Mod.png"),
            Some(c) if NAMED_LIKE_ITEM.contains(&c) => guessed_files(&s.name, ".png"),
            _ => Vec::new(),
        }
    };
    let mut recorded: HashMap<String, &str> = HashMap::new();
    let mut guessed: HashMap<String, Vec<String>> = HashMap::new();
    // The name as written and the category, for guessing a part's base item
    // by its own name.
    let mut spelled: HashMap<String, (&str, Option<&str>)> = HashMap::new();
    for s in &sources {
        let name = s.name.to_lowercase();
        spelled
            .entry(name.clone())
            .or_insert((&s.name, s.category.as_deref()));
        match &s.wiki {
            Some(file) => {
                recorded.entry(name).or_insert(file);
            }
            None => {
                let files = guess(s);
                if !files.is_empty() {
                    guessed.entry(name).or_insert(files);
                }
            }
        }
    }
    let by_name = |name: &str| -> Vec<String> {
        match recorded.get(name) {
            Some(file) => vec![(*file).to_string()],
            None => guessed.get(name).cloned().unwrap_or_default(),
        }
    };

    let mut out: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut put = |slug: &str, files: &[String]| {
        if known.contains(slug) {
            let list = out.entry(slug.to_string()).or_default();
            for file in files {
                if !list.contains(file) {
                    list.push(file.clone());
                }
            }
        }
    };
    // One recorded file a slug, the first by path, then by name: sources
    // that share a name are different items (the Flawed beginner mods are
    // all named like the real one), so a second recorded file would be a
    // wrong picture, not a fallback.
    let mut has_recorded: HashSet<&str> = HashSet::new();
    let by_path = sources
        .iter()
        .filter_map(|s| Some((s.wiki.as_ref()?, *path_to_slug.get(s.path.as_str())?)));
    let by_name_recorded = sources
        .iter()
        .filter(|s| !flawed(s))
        .filter_map(|s| Some((s.wiki.as_ref()?, *name_to_slug.get(&s.name.to_lowercase())?)));
    for (file, slug) in by_path.chain(by_name_recorded) {
        if has_recorded.insert(slug) {
            put(slug, std::slice::from_ref(file));
        }
    }
    if let Some(sets) = market.get("set_to_parts").and_then(|s| s.as_object()) {
        for (set_slug, info) in sets {
            let files = info
                .get("name")
                .and_then(|n| n.as_str())
                .map(|n| by_name(&n.to_lowercase()))
                .unwrap_or_default();
            if files.is_empty() {
                continue;
            }
            put(set_slug, &files);
            for part in info
                .get("parts")
                .and_then(|p| p.as_array())
                .into_iter()
                .flatten()
            {
                if let Some(slug) = part.get("slug").and_then(|s| s.as_str()) {
                    put(slug, &files);
                }
            }
        }
    }
    let mut slug_to_name: HashMap<&str, &str> = HashMap::new();
    for (name, slug) in &name_to_slug {
        slug_to_name
            .entry(slug)
            .and_modify(|n| {
                if name.as_str() < *n {
                    *n = name;
                }
            })
            .or_insert(name);
    }
    // Each slug's trailing part words dropped one at a time, longest base
    // first: `aeolak receiver blueprint` gives `aeolak receiver`, `aeolak`.
    let bases_of = |slug: &str| -> Vec<String> {
        let Some(name) = slug_to_name.get(slug) else {
            return Vec::new();
        };
        let mut words: Vec<&str> = name.split_whitespace().collect();
        let mut bases = Vec::new();
        while words.last().is_some_and(|w| COMPONENT_WORDS.contains(w)) {
            words.pop();
            bases.push(words.join(" "));
        }
        bases
    };
    for &slug in &known {
        let bases = bases_of(slug);
        let files = bases
            .iter()
            .find_map(|b| recorded.get(b).map(|f| vec![(*f).to_string()]))
            .or_else(|| bases.iter().find_map(|b| guessed.get(b).cloned()));
        if let Some(files) = files {
            put(slug, &files);
        }
    }
    // A part of an item no source lists (a new prime's barrel) is pictured by
    // that item's own name, spelled as its part is: `Rauta Prime Barrel` gives
    // `RautaPrime.png`. Mods and arcanes are never parts, even when their name
    // ends in a part word (`Abating Link`).
    let base_guess = |slug: &str| -> Vec<String> {
        let Some((full, category)) = slug_to_name.get(slug).and_then(|n| spelled.get(*n)) else {
            return Vec::new();
        };
        let Some(base) = bases_of(slug).pop().filter(|b| !b.is_empty()) else {
            return Vec::new();
        };
        if !category.is_some_and(|c| c != "Mods" && c != "Arcanes") {
            return Vec::new();
        }
        let words = base.split_whitespace().count();
        let base: Vec<&str> = full.split_whitespace().take(words).collect();
        guessed_files(&base.join(" "), ".png")
    };
    // An item only `path_to_info` names has no picture yet to keep, so its
    // part takes the base item's name before its own, which the wiki never
    // has for a part.
    let unlisted_names: HashSet<String> = unlisted.iter().map(|s| s.name.to_lowercase()).collect();
    for &slug in &known {
        if slug_to_name
            .get(slug)
            .is_some_and(|n| unlisted_names.contains(*n))
        {
            put(slug, &base_guess(slug));
        }
    }
    for s in &sources {
        if let Some(slug) = name_to_slug.get(&s.name.to_lowercase()) {
            put(slug, &guess(s));
        }
    }
    // A set no source names (a new prime's) is pictured by the item it builds,
    // as the snapshot spells it, and so are its parts.
    if let Some(sets) = market.get("set_to_parts").and_then(|s| s.as_object()) {
        for (set_slug, info) in sets {
            let Some(name) = info.get("name").and_then(|n| n.as_str()) else {
                continue;
            };
            if !by_name(&name.to_lowercase()).is_empty() {
                continue;
            }
            let files = guessed_files(name, ".png");
            put(set_slug, &files);
            for part in info
                .get("parts")
                .and_then(|p| p.as_array())
                .into_iter()
                .flatten()
            {
                if let Some(slug) = part.get("slug").and_then(|s| s.as_str()) {
                    put(slug, &files);
                }
            }
        }
    }
    for &slug in &known {
        put(slug, &base_guess(slug));
    }
    for &slug in &known {
        let Some(era) = slug
            .strip_suffix("_relic")
            .and_then(|r| r.split('_').next())
        else {
            continue;
        };
        if RELIC_ERAS.contains(&era) {
            let mut chars = era.chars();
            let cap: String = chars
                .next()
                .map(|c| c.to_ascii_uppercase())
                .into_iter()
                .chain(chars)
                .collect();
            put(slug, &[format!("{cap}RelicIntact.png")]);
        }
    }
    out
}

/// Which wiki file pictures each known slug: its first candidate the wiki has
/// not answered as missing. A guess that 404s moves the item on to its next
/// candidate at the next run. When every candidate is missing, the one asked
/// longest ago, so each is rechecked in turn as its miss turns a month old: a
/// file that reaches the wiki late, or a stored one that 404'd once, is found
/// again without asking for more than one file a slug.
pub fn resolve(
    market: &serde_json::Value,
    sources: &[Source],
    state: &State,
) -> BTreeMap<String, String> {
    let missing = |file: &String| state.files.get(file).filter(|e| e.stored.is_none());
    candidates(market, sources)
        .into_iter()
        .filter_map(|(slug, files)| {
            // `checked_at` is `iso_z`, so its text order is its time order.
            let file = files
                .iter()
                .find(|f| missing(f).is_none())
                .or_else(|| {
                    files
                        .iter()
                        .min_by_key(|f| missing(f).map(|e| e.checked_at.clone()))
                })?
                .clone();
            Some((slug, file))
        })
        .collect()
}

/// What we know about one wiki file at one size.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// Published path (`item-art/<hash>.png`); `None` while the wiki has no file.
    #[serde(default)]
    pub stored: Option<String>,
    #[serde(default)]
    pub last_modified: Option<String>,
    /// RFC 3339 time of the last request for this file.
    pub checked_at: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct State {
    #[serde(default)]
    pub last_run: Option<String>,
    /// The 64px thumbnails.
    #[serde(default)]
    pub files: BTreeMap<String, Entry>,
    /// The picture viewer's pictures, made from the original uploads.
    #[serde(default)]
    pub large: BTreeMap<String, Entry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Thumb,
    Large,
}

impl State {
    fn entries(&self, size: Size) -> &BTreeMap<String, Entry> {
        match size {
            Size::Thumb => &self.files,
            Size::Large => &self.large,
        }
    }

    fn entries_mut(&mut self, size: Size) -> &mut BTreeMap<String, Entry> {
        match size {
            Size::Thumb => &mut self.files,
            Size::Large => &mut self.large,
        }
    }
}

pub struct Options {
    /// Requests per run, at most, across both sizes.
    pub budget: usize,
    /// Pause between requests.
    pub pace: Duration,
    /// A stored file is rechecked once this old.
    pub recheck: jiff::SignedDuration,
    /// A missing file is asked for again once this old.
    pub retry_missing: jiff::SignedDuration,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            budget: 600,
            pace: Duration::from_secs(1),
            // Wiki pictures rarely change; a monthly look keeps steady load near
            // 160 conditional requests a day across ~2,400 files at two sizes.
            recheck: market_domain::stamp::days(30),
            retry_missing: market_domain::stamp::days(30),
        }
    }
}

/// Which files to request this run, up to `budget`: thumbnails before large
/// pictures, and within each size never-seen files first, then due rechecks,
/// then due retries of missing files, oldest first.
pub fn plan(
    wanted: &BTreeMap<String, String>,
    state: &State,
    now: jiff::Timestamp,
    opts: &Options,
) -> Vec<(Size, String)> {
    let mut files: Vec<&String> = wanted.values().collect();
    files.sort();
    files.dedup();
    let age = |e: &Entry| crate::clock::parse_stamp(&e.checked_at).map(|t| now.duration_since(t));
    let mut out = Vec::new();
    for size in [Size::Thumb, Size::Large] {
        let known = state.entries(size);
        let mut fresh = Vec::new();
        let mut due: Vec<(jiff::SignedDuration, u8, &String)> = Vec::new();
        for f in &files {
            match known.get(*f) {
                None => fresh.push(*f),
                Some(e) => {
                    let (limit, rank) = if e.stored.is_some() {
                        (opts.recheck, 0)
                    } else {
                        (opts.retry_missing, 1)
                    };
                    match age(e) {
                        Some(a) if a < limit => {}
                        a => due.push((a.unwrap_or(jiff::SignedDuration::MAX), rank, f)),
                    }
                }
            }
        }
        due.sort_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0)).then(a.2.cmp(b.2)));
        out.extend(
            fresh
                .into_iter()
                .chain(due.into_iter().map(|(_, _, f)| f))
                .map(|f| (size, f.clone())),
        );
    }
    out.truncate(opts.budget);
    out
}

pub enum Fetched {
    Image {
        bytes: Vec<u8>,
        last_modified: Option<String>,
    },
    NotModified,
    Missing,
}

/// What to ask the wiki for: a thumbnail of a width, or the uploaded file.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ask {
    Thumb(u32),
    Original,
}

/// One wiki image request; `Err` means stop the run (rate limit, outage).
pub trait Fetch {
    fn get(&self, ask: Ask, file: &str, if_modified_since: Option<&str>)
        -> Result<Fetched, String>;
}

pub fn image_url(ask: Ask, file: &str) -> Result<String, String> {
    let mut url = reqwest::Url::parse(WIKI).map_err(|e| e.to_string())?;
    let mut segments = url
        .path_segments_mut()
        .map_err(|()| "wiki URL cannot take a path".to_string())?;
    match ask {
        Ask::Thumb(px) => {
            let name = format!("{px}px-{file}");
            segments.extend(["images", "thumb", file, name.as_str()]);
        }
        Ask::Original => {
            segments.extend(["images", file]);
        }
    }
    drop(segments);
    Ok(url.into())
}

pub struct LiveFetch {
    client: reqwest::blocking::Client,
}

impl LiveFetch {
    pub fn new() -> Result<Self, String> {
        let client = wfm_client::blocking_client_builder()
            .user_agent(wfm_client::user_agent(
                "wfm-scrape",
                env!("CARGO_PKG_VERSION"),
            ))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| format!("build client: {e}"))?;
        Ok(LiveFetch { client })
    }
}

impl Fetch for LiveFetch {
    fn get(
        &self,
        ask: Ask,
        file: &str,
        if_modified_since: Option<&str>,
    ) -> Result<Fetched, String> {
        use std::io::Read;
        let url = image_url(ask, file)?;
        let mut req = self.client.get(&url);
        if let Some(lm) = if_modified_since {
            req = req.header(reqwest::header::IF_MODIFIED_SINCE, lm);
        }
        let resp = req.send().map_err(|e| format!("{url}: {e}"))?;
        let status = resp.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(Fetched::NotModified);
        }
        // 404 is a missing file; MediaWiki answers 400 when a source image is
        // smaller than the thumbnail asked for - also nothing to store.
        if matches!(status.as_u16(), 400 | 404 | 410) {
            return Ok(Fetched::Missing);
        }
        if !status.is_success() {
            return Err(format!("{url}: HTTP {status}"));
        }
        let last_modified = resp
            .headers()
            .get(reqwest::header::LAST_MODIFIED)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        // An original can be any size; read no further than `run` would keep.
        let mut bytes = Vec::new();
        resp.take(MAX_ORIGINAL_BYTES as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|e| format!("{url}: read: {e}"))?;
        Ok(Fetched::Image {
            bytes,
            last_modified,
        })
    }
}

/// The picture's format from its first bytes; anything else is refused.
fn image_ext(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else if bytes.starts_with(b"GIF8") {
        Some("gif")
    } else {
        None
    }
}

/// FNV-1a: a stable content name, so a changed picture gets a new URL and the
/// old one can be cached forever. Not a security hash; nothing trusts it.
fn content_name(bytes: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("{h:016x}")
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    atomic_file::write(path, bytes, atomic_file::Access::Default).map_err(|e| e.to_string())
}

/// The picture viewer's picture from an original upload: scaled with Lanczos3
/// to fit inside [`LARGE_MAX_PX`] square (never up), alpha kept, encoded as
/// lossy WebP. `Err` says why the upload cannot be used.
pub fn large_picture(original: &[u8]) -> Result<Vec<u8>, String> {
    if original.len() > MAX_ORIGINAL_BYTES {
        return Err("original over 16 MiB".into());
    }
    if image_ext(original).is_none() {
        return Err("not an image".into());
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(original))
        .with_guessed_format()
        .map_err(|e| format!("read: {e}"))?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(MAX_DECODE_PX);
    limits.max_image_height = Some(MAX_DECODE_PX);
    reader.limits(limits);
    let decoded = reader.decode().map_err(|e| format!("decode: {e}"))?;
    let img = if decoded.width() > LARGE_MAX_PX || decoded.height() > LARGE_MAX_PX {
        decoded.resize(
            LARGE_MAX_PX,
            LARGE_MAX_PX,
            image::imageops::FilterType::Lanczos3,
        )
    } else {
        decoded
    };
    let (width, height) = (img.width(), img.height());
    if width == 0 || height == 0 {
        return Err("empty image".into());
    }
    let mut config = webp::WebPConfig::new().map_err(|()| "webp config".to_string())?;
    config.lossless = 0;
    config.quality = WEBP_QUALITY;
    config.alpha_compression = 1;
    config.method = 6;
    let encoded = if img.color().has_alpha() {
        let rgba = img.to_rgba8();
        webp::Encoder::from_rgba(&rgba, width, height)
            .encode_advanced(&config)
            .map(|m| m.to_vec())
    } else {
        let rgb = img.to_rgb8();
        webp::Encoder::from_rgb(&rgb, width, height)
            .encode_advanced(&config)
            .map(|m| m.to_vec())
    };
    encoded.map_err(|e| format!("encode: {e:?}"))
}

#[derive(Debug, Default, PartialEq)]
pub struct Summary {
    pub requested: usize,
    pub stored: usize,
    pub unchanged: usize,
    pub missing: usize,
    pub stopped: Option<String>,
    pub published: usize,
    pub published_large: usize,
}

/// Sends requests one at a time, pausing between them, until the budget is spent.
struct Pacer<'a> {
    fetch: &'a dyn Fetch,
    sleep: &'a dyn Fn(Duration),
    pace: Duration,
    left: usize,
    sent: usize,
}

impl Pacer<'_> {
    /// `None` once the budget is spent.
    fn ask(&mut self, ask: Ask, file: &str, ims: Option<&str>) -> Option<Result<Fetched, String>> {
        self.left = self.left.checked_sub(1)?;
        if self.sent > 0 {
            (self.sleep)(self.pace);
        }
        self.sent += 1;
        Some(self.fetch.get(ask, file, ims))
    }
}

/// One pass: request what [`plan`] picks, store new pictures under
/// `publish/item-art/`, update `state`, and write `publish/item-art.json`.
///
/// A large picture is made from the original upload by [`large_picture`].
pub fn run(
    wanted: &BTreeMap<String, String>,
    state: &mut State,
    fetch: &dyn Fetch,
    publish: &Path,
    now: jiff::Timestamp,
    opts: &Options,
    sleep: &dyn Fn(Duration),
) -> Result<Summary, String> {
    let dir = publish.join(DIR);
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    let stamp = crate::clock::iso_z(now);
    let mut summary = Summary::default();
    let mut pacer = Pacer {
        fetch,
        sleep,
        pace: opts.pace,
        left: opts.budget,
        sent: 0,
    };
    for (size, file) in plan(wanted, state, now, opts) {
        let prior = state.entries(size).get(&file).cloned().unwrap_or_default();
        let conditional = prior.stored.as_ref().and(prior.last_modified.as_deref());
        let ask = match size {
            Size::Thumb => Ask::Thumb(THUMB_PX),
            Size::Large => Ask::Original,
        };
        let outcome = match pacer.ask(ask, &file, conditional) {
            None => break,
            Some(Ok(o)) => o,
            Some(Err(e)) => {
                summary.stopped = Some(e);
                break;
            }
        };
        let missing = Entry {
            stored: None,
            last_modified: None,
            checked_at: stamp.clone(),
        };
        let entry = match outcome {
            Fetched::NotModified => {
                summary.unchanged += 1;
                Entry {
                    checked_at: stamp.clone(),
                    ..prior
                }
            }
            Fetched::Missing => {
                summary.missing += 1;
                missing
            }
            Fetched::Image {
                bytes,
                last_modified,
            } => {
                let picture = match size {
                    Size::Thumb => image_ext(&bytes)
                        .filter(|_| bytes.len() <= MAX_BYTES)
                        .map(|ext| (bytes, ext))
                        .ok_or_else(|| "not a thumbnail-sized image".to_string()),
                    Size::Large => large_picture(&bytes).map(|webp| (webp, "webp")),
                };
                match picture {
                    Err(why) => {
                        eprintln!("  item-art: {file}: {why}; skipped");
                        summary.missing += 1;
                        missing
                    }
                    Ok((bytes, ext)) => {
                        let rel = format!("{DIR}/{}.{ext}", content_name(&bytes));
                        let path = publish.join(&rel);
                        if !path.exists() {
                            write_atomic(&path, &bytes)?;
                        }
                        summary.stored += 1;
                        Entry {
                            stored: Some(rel),
                            last_modified,
                            checked_at: stamp.clone(),
                        }
                    }
                }
            }
        };
        state.entries_mut(size).insert(file, entry);
    }
    summary.requested = pacer.sent;
    state.last_run = Some(stamp.clone());

    let published = |size: Size| -> BTreeMap<&String, &String> {
        wanted
            .iter()
            .filter_map(|(slug, file)| {
                Some((slug, state.entries(size).get(file)?.stored.as_ref()?))
            })
            .collect()
    };
    let items = published(Size::Thumb);
    let large = published(Size::Large);
    summary.published = items.len();
    summary.published_large = large.len();
    let manifest = serde_json::json!({
        "updated_at": stamp,
        "credit": CREDIT,
        "items": items,
        "large": large,
    });
    let body = serde_json::to_vec(&manifest).map_err(|e| e.to_string())?;
    write_atomic(&publish.join(MANIFEST_FILE), &body)?;
    remove_replaced(&dir, state);
    Ok(summary)
}

/// Delete pictures no file entry of either size points at any more, once they
/// are a week old.
fn remove_replaced(dir: &Path, state: &State) {
    let live: std::collections::HashSet<PathBuf> = state
        .files
        .values()
        .chain(state.large.values())
        .filter_map(|e| e.stored.as_ref())
        .filter_map(|rel| Path::new(rel).file_name().map(|n| dir.join(n)))
        .collect();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.elapsed().ok())
            .is_some_and(|age| age > KEEP_REPLACED);
        if old && !live.contains(&path) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

pub fn write_sources(path: &Path, raw: &serde_json::Value) -> Result<usize, String> {
    let sources = sources_from_wfstat(raw);
    if sources.is_empty() {
        return Err("warframestat list had no items; keeping the previous sources".into());
    }
    let body = serde_json::to_vec(&sources).map_err(|e| e.to_string())?;
    write_atomic(path, &body)?;
    Ok(sources.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest-of-a-picture";

    /// A fresh folder under the system temp dir, removed on drop.
    struct TempDir(PathBuf);
    impl TempDir {
        fn new() -> Self {
            static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!("item-art-test-{}-{n}", std::process::id()));
            let _ = std::fs::remove_dir_all(&p);
            std::fs::create_dir_all(&p).unwrap();
            TempDir(p)
        }
        fn path(&self) -> &Path {
            &self.0
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn src(path: &str, name: &str, category: &str, wiki: Option<&str>) -> Source {
        Source {
            path: path.into(),
            name: name.into(),
            category: Some(category.into()),
            wiki: wiki.map(Into::into),
            ..Source::default()
        }
    }

    fn market() -> serde_json::Value {
        json!({
            "items": {
                "abating_link": {}, "arcane_energize": {}, "ash_prime_set": {}, "ash_prime_chassis": {},
                "soma_prime": {}, "axi_a1_relic": {}, "requiem_i_relic": {}, "vanguard_v1_relic": {}, "unpictured": {},
                "aeolak_set": {}, "aeolak_receiver_blueprint": {}, "furax_wraith_right_gauntlet": {},
                "quickening": {}, "carving_mantis": {}, "mortus_lungfish": {}, "azurite": {},
                "eidolon_lens_blueprint": {}, "kavasa_prime_kubrow_collar": {}, "arcane_velocity": {}
            },
            "catalog": {
                "arcane energize": "arcane_energize", "soma prime": "soma_prime", "ash prime chassis": "ash_prime_chassis",
                "aeolak set": "aeolak_set", "aeolak receiver blueprint": "aeolak_receiver_blueprint",
                "furax wraith right gauntlet": "furax_wraith_right_gauntlet", "quickening": "quickening",
                "carving mantis": "carving_mantis", "mortus lungfish": "mortus_lungfish", "azurite": "azurite",
                "eidolon lens blueprint": "eidolon_lens_blueprint",
                "kavasa prime kubrow collar": "kavasa_prime_kubrow_collar", "arcane velocity": "arcane_velocity"
            },
            "path_to_info": { "/Lotus/Mods/AbatingLink": { "slug": "abating_link" } },
            "set_to_parts": { "ash_prime_set": { "name": "Ash Prime", "parts": [{ "slug": "ash_prime_chassis" }] } }
        })
    }

    fn sources() -> Vec<Source> {
        vec![
            src(
                "/Lotus/Mods/AbatingLink",
                "Abating Link",
                "Mods",
                Some("AbatingLinkMod.png"),
            ),
            src(
                "/Lotus/Arcane/Energize",
                "Arcane Energize",
                "Arcanes",
                Some("ArcaneEnergize.png"),
            ),
            src("/Lotus/Frames/AshPrime", "Ash Prime", "Warframes", None),
            src("/Lotus/Weapons/SomaPrime", "Soma Prime", "Primary", None),
            src(
                "/Lotus/Parts/AshPrimeChassis",
                "Ash Prime Chassis",
                "Misc",
                None,
            ),
            src("/Lotus/Untraded", "Not On Market", "Mods", Some("Nope.png")),
            src(
                "/Lotus/Weapons/Aeolak",
                "Aeolak",
                "Primary",
                Some("Aeolak.png"),
            ),
            src("/Lotus/Weapons/FuraxWraith", "Furax Wraith", "Melee", None),
            src("/Lotus/Mods/Quickening", "Quickening", "Mods", None),
            src(
                "/Lotus/Weapons/Carving",
                "Carving",
                "Primary",
                Some("Carving.png"),
            ),
            src("/Lotus/Fish/Lungfish", "Mortus Lungfish", "Fish", None),
            src("/Lotus/Gems/Azurite", "Azurite", "Resources", None),
            src("/Lotus/Misc/EidolonLens", "Eidolon Lens", "Misc", None),
            src(
                "/Lotus/Skins/KavasaCollar",
                "Kavasa Prime Kubrow Collar",
                "Skins",
                None,
            ),
            src("/Lotus/Arcane/Velocity", "Arcane Velocity", "Arcanes", None),
            src("/Lotus/Pets/Adlet", "Adlet Core", "Pets", None),
        ]
    }

    #[test]
    fn wiki_file_reads_every_url_form() {
        assert_eq!(
            wiki_file("https://wiki.warframe.com/images/AbatingLinkMod.png?37034").as_deref(),
            Some("AbatingLinkMod.png")
        );
        assert_eq!(
            wiki_file("https://wiki.warframe.com/images/thumb/X.png/64px-X.png").as_deref(),
            Some("X.png")
        );
        assert_eq!(wiki_file("https://static.wikia.nocookie.net/warframe/images/a/ab/Rhino%27s_Roar.png/revision/latest").as_deref(), Some("Rhino's_Roar.png"));
        assert_eq!(wiki_file("https://wiki.warframe.com/w/Abating_Link"), None);
        assert_eq!(wiki_file(""), None);
    }

    #[test]
    fn resolve_pictures_items_from_path_name_set_and_era() {
        let got = resolve(&market(), &sources(), &State::default());
        let want: BTreeMap<String, String> = [
            ("abating_link", "AbatingLinkMod.png"),
            ("arcane_energize", "ArcaneEnergize.png"),
            ("ash_prime_set", "AshPrime.png"),
            ("ash_prime_chassis", "AshPrime.png"),
            ("soma_prime", "SomaPrime.png"),
            ("axi_a1_relic", "AxiRelicIntact.png"),
            ("requiem_i_relic", "RequiemRelicIntact.png"),
            ("vanguard_v1_relic", "VanguardRelicIntact.png"),
            ("aeolak_set", "Aeolak.png"),
            ("aeolak_receiver_blueprint", "Aeolak.png"),
            ("furax_wraith_right_gauntlet", "FuraxWraith.png"),
            ("quickening", "QuickeningMod.png"),
            ("mortus_lungfish", "MortusLungfish.png"),
            ("azurite", "Azurite.png"),
            ("eidolon_lens_blueprint", "EidolonLens.png"),
            ("kavasa_prime_kubrow_collar", "KavasaPrimeKubrowCollar.png"),
            ("arcane_velocity", "ArcaneVelocity.png"),
        ]
        .into_iter()
        .map(|(a, b)| (a.to_string(), b.to_string()))
        .collect();
        assert_eq!(got, want);
    }

    #[test]
    fn only_part_words_are_dropped_from_a_name() {
        let market = json!({
            "items": { "carving_mantis": {}, "carving_blueprint": {} },
            "catalog": { "carving mantis": "carving_mantis", "carving blueprint": "carving_blueprint" }
        });
        let sources = vec![src(
            "/Lotus/Weapons/Carving",
            "Carving",
            "Primary",
            Some("Carving.png"),
        )];
        let got = resolve(&market, &sources, &State::default());
        assert_eq!(got.get("carving_mantis"), None);
        assert_eq!(
            got.get("carving_blueprint").map(String::as_str),
            Some("Carving.png")
        );
    }

    #[test]
    fn a_recorded_picture_beats_a_guessed_one() {
        let market = json!({
            "items": { "bonewidow_capsule": {}, "lex_chassis_blueprint": {} },
            "catalog": {
                "bonewidow capsule": "bonewidow_capsule",
                "lex chassis blueprint": "lex_chassis_blueprint"
            }
        });
        let sources = vec![
            src(
                "/Lotus/Mechs/Bonewidow",
                "Bonewidow",
                "Warframes",
                Some("Bonewidow.png"),
            ),
            src(
                "/Lotus/Mechs/BonewidowCapsule",
                "Bonewidow Capsule",
                "Resources",
                None,
            ),
            src("/Lotus/Weapons/Lex", "Lex", "Secondary", Some("Lex.png")),
            src("/Lotus/Misc/LexChassis", "Lex Chassis", "Misc", None),
        ];
        let got = resolve(&market, &sources, &State::default());
        assert_eq!(got["bonewidow_capsule"], "Bonewidow.png");
        assert_eq!(got["lex_chassis_blueprint"], "Lex.png");
    }

    #[test]
    fn resolve_without_items_is_empty() {
        assert!(resolve(&json!({}), &sources(), &State::default()).is_empty());
    }

    fn missing_in(files: &[&str]) -> State {
        let mut state = State::default();
        for f in files {
            state.files.insert(
                (*f).to_string(),
                Entry {
                    stored: None,
                    last_modified: None,
                    checked_at: "2026-12-01T00:00:00Z".into(),
                },
            );
        }
        state
    }

    #[test]
    fn a_catalogue_item_with_no_price_is_still_pictured_and_described() {
        let market = json!({
            "items": { "abating_link": {} },
            "catalog": { "abating link": "abating_link", "quickening": "quickening" }
        });
        let mut sources = sources();
        sources.push(Source {
            description: Some("Quick.".into()),
            ..src(
                "/Lotus/Mods/Quickening",
                "Quickening",
                "Mods",
                Some("QuickeningMod.png"),
            )
        });
        let got = resolve(&market, &sources, &State::default());
        assert_eq!(got["quickening"], "QuickeningMod.png");
        assert_eq!(
            item_text(&market, &sources)["quickening"]
                .description
                .as_deref(),
            Some("Quick.")
        );
    }

    #[test]
    fn an_item_warframestat_lacks_is_guessed_from_path_to_info() {
        let market = json!({
            "items": { "point_attraction": {}, "rauta_prime_barrel": {}, "rauta_prime_set": {}, "arcane_barricade": {} },
            "catalog": {
                "point attraction": "point_attraction",
                "rauta prime barrel": "rauta_prime_barrel",
                "arcane barricade": "arcane_barricade"
            },
            "path_to_info": {
                "/Lotus/Mods/PointAttraction": { "slug": "point_attraction", "name": "Point Attraction", "category": "Mods" },
                "/Lotus/Parts/RautaPrimeBarrel": { "slug": "rauta_prime_barrel", "name": "Rauta Prime Barrel", "category": "Primary" },
                "/Lotus/Arcane/Barricade": { "slug": "arcane_barricade", "name": "Arcane Barricade", "category": "Arcanes" }
            },
            "set_to_parts": {
                "rauta_prime_set": { "name": "Rauta Prime", "parts": [{ "slug": "rauta_prime_barrel" }] }
            }
        });
        let got = candidates(&market, &[]);
        assert_eq!(got["point_attraction"], ["PointAttractionMod.png"]);
        assert_eq!(got["rauta_prime_set"], ["RautaPrime.png"]);
        assert_eq!(got["arcane_barricade"], ["ArcaneBarricade.png"]);
        // The base item first: the wiki has no picture of a part.
        assert_eq!(
            got["rauta_prime_barrel"],
            ["RautaPrime.png", "RautaPrimeBarrel.png"]
        );
    }

    #[test]
    fn a_namesake_recorded_file_is_never_a_fallback() {
        let market = json!({
            "items": { "serration": {} },
            "catalog": { "serration": "serration" },
            "path_to_info": { "/Lotus/Mods/Serration": { "slug": "serration" } }
        });
        let sources = vec![
            src(
                "/Lotus/Mods/Serration",
                "Serration",
                "Mods",
                Some("SerrationMod.png"),
            ),
            src(
                "/Lotus/Mods/SerrationBeginner",
                "Serration",
                "Mods",
                Some("FlawedSerrationMod.png"),
            ),
        ];
        assert_eq!(
            candidates(&market, &sources)["serration"],
            ["SerrationMod.png"]
        );
    }

    #[test]
    fn a_flawed_mod_never_pictures_or_describes_the_real_one() {
        let market = json!({
            "items": { "quick_thinking": {} },
            "catalog": { "quick thinking": "quick_thinking" },
            "path_to_info": {
                "/Lotus/Upgrades/Mods/Warframe/QuickThinking": {
                    "slug": "quick_thinking", "name": "Quick Thinking", "category": "Mods"
                }
            }
        });
        let sources = vec![Source {
            stats: vec!["+80% Damage to Energy".into()],
            ..src(
                "/Lotus/Upgrades/Mods/Warframe/Beginner/QuickThinkingBeginner",
                "Quick Thinking",
                "Mods",
                Some("FlawedQuickThinkingMod.png"),
            )
        }];
        assert_eq!(
            candidates(&market, &sources)["quick_thinking"],
            ["QuickThinkingMod.png"]
        );
        assert!(!item_text(&market, &sources).contains_key("quick_thinking"));
        // A real mod whose path merely contains the word keeps its file.
        let real = vec![src(
            "/Lotus/Upgrades/Mods/Rifle/WeaponCritChanceModBeginnerExpert",
            "Quick Thinking",
            "Mods",
            Some("QuickThinkingPrecept.png"),
        )];
        assert_eq!(
            candidates(&market, &real)["quick_thinking"][0],
            "QuickThinkingPrecept.png"
        );
    }

    #[test]
    fn when_every_candidate_is_missing_the_oldest_miss_is_asked_again() {
        let market = json!({
            "items": { "cats_eye": {} },
            "catalog": { "cat's eye": "cats_eye" }
        });
        let sources = vec![src("/Lotus/Mods/CatsEye", "Cat's Eye", "Mods", None)];
        let mut state = missing_in(&["CatsEyeMod.png", "Cat'sEyeMod.png"]);
        state.files.get_mut("CatsEyeMod.png").unwrap().checked_at = "2026-12-10T00:00:00Z".into();
        assert_eq!(
            resolve(&market, &sources, &state)["cats_eye"],
            "Cat'sEyeMod.png"
        );
        state.files.get_mut("Cat'sEyeMod.png").unwrap().checked_at = "2026-12-11T00:00:00Z".into();
        assert_eq!(
            resolve(&market, &sources, &state)["cats_eye"],
            "CatsEyeMod.png"
        );
    }

    #[test]
    fn a_part_word_ending_a_mod_name_is_not_a_part() {
        let market = json!({
            "items": { "abating_link": {} },
            "catalog": { "abating link": "abating_link" },
            "path_to_info": {
                "/Lotus/Mods/AbatingLink": { "slug": "abating_link", "name": "Abating Link", "category": "Mods" }
            }
        });
        assert_eq!(
            candidates(&market, &[])["abating_link"],
            ["AbatingLinkMod.png"]
        );
    }

    #[test]
    fn a_name_with_punctuation_tries_the_kept_spelling_after_a_miss() {
        let market = json!({
            "items": { "cobra_and_crane_prime_set": {}, "cats_eye": {} },
            "catalog": { "cobra & crane prime set": "cobra_and_crane_prime_set", "cat's eye": "cats_eye" }
        });
        let sources = vec![
            src(
                "/Lotus/Weapons/CobraCrane",
                "Cobra & Crane Prime",
                "Melee",
                None,
            ),
            src("/Lotus/Mods/CatsEye", "Cat's Eye", "Mods", None),
        ];
        assert_eq!(
            candidates(&market, &sources)["cobra_and_crane_prime_set"],
            ["CobraCranePrime.png", "Cobra&CranePrime.png"]
        );
        // A bare spelling the wiki has keeps its picture.
        let got = resolve(&market, &sources, &State::default());
        assert_eq!(got["cats_eye"], "CatsEyeMod.png");
        let got = resolve(&market, &sources, &missing_in(&["CobraCranePrime.png"]));
        assert_eq!(got["cobra_and_crane_prime_set"], "Cobra&CranePrime.png");
        // Every candidate missing at once: the first, by its equal stamp.
        let both = missing_in(&["CatsEyeMod.png", "Cat'sEyeMod.png"]);
        assert_eq!(
            resolve(&market, &sources, &both)["cats_eye"],
            "CatsEyeMod.png"
        );
    }

    fn at(s: &str) -> jiff::Timestamp {
        crate::clock::parse_stamp(s).unwrap()
    }

    fn wanted(files: &[&str]) -> BTreeMap<String, String> {
        files
            .iter()
            .map(|f| (f.to_lowercase(), f.to_string()))
            .collect()
    }

    #[test]
    fn a_stored_picture_is_rechecked_monthly_not_sooner() {
        let now = at("2026-11-10T00:00:00Z");
        let stored = |when: &str| Entry {
            stored: Some("item-art/x.png".into()),
            last_modified: None,
            checked_at: when.into(),
        };
        let mut state = State::default();
        state
            .files
            .insert("TenDays.png".into(), stored("2026-10-31T00:00:00Z"));
        state
            .files
            .insert("ThreeWeeks.png".into(), stored("2026-10-20T00:00:00Z"));
        state
            .files
            .insert("FiveWeeks.png".into(), stored("2026-10-06T00:00:00Z"));
        let w = wanted(&["TenDays.png", "ThreeWeeks.png", "FiveWeeks.png"]);
        assert_eq!(
            thumbs(&plan(&w, &state, now, &Options::default())),
            ["FiveWeeks.png"]
        );
    }

    #[test]
    fn plan_takes_new_files_first_then_due_rechecks_then_due_misses_within_budget() {
        let now = at("2026-11-10T00:00:00Z");
        let mut state = State::default();
        let e = |stored: bool, when: &str| Entry {
            stored: stored.then(|| "item-art/x.png".to_string()),
            last_modified: None,
            checked_at: when.into(),
        };
        state
            .files
            .insert("Fresh.png".into(), e(true, "2026-11-08T00:00:00Z"));
        state
            .files
            .insert("Old.png".into(), e(true, "2026-10-01T00:00:00Z"));
        state
            .files
            .insert("Older.png".into(), e(true, "2026-09-01T00:00:00Z"));
        state
            .files
            .insert("GoneRecent.png".into(), e(false, "2026-11-01T00:00:00Z"));
        state
            .files
            .insert("GoneLong.png".into(), e(false, "2026-09-01T00:00:00Z"));
        let w = wanted(&[
            "New.png",
            "Fresh.png",
            "Old.png",
            "Older.png",
            "GoneRecent.png",
            "GoneLong.png",
        ]);
        let opts = Options {
            budget: 10,
            ..Options::default()
        };
        assert_eq!(
            thumbs(&plan(&w, &state, now, &opts)),
            ["New.png", "Older.png", "Old.png", "GoneLong.png"]
        );
        let opts = Options {
            budget: 2,
            ..Options::default()
        };
        assert_eq!(
            thumbs(&plan(&w, &state, now, &opts)),
            ["New.png", "Older.png"]
        );
    }

    fn thumbs(planned: &[(Size, String)]) -> Vec<&str> {
        planned
            .iter()
            .filter(|(size, _)| *size == Size::Thumb)
            .map(|(_, f)| f.as_str())
            .collect()
    }

    #[test]
    fn plan_does_thumbnails_before_large_pictures_within_one_budget() {
        let now = at("2026-11-10T00:00:00Z");
        let e = |when: &str| Entry {
            stored: Some("item-art/x.png".into()),
            last_modified: None,
            checked_at: when.into(),
        };
        let mut state = State::default();
        state
            .files
            .insert("Due.png".into(), e("2026-09-01T00:00:00Z"));
        state
            .files
            .insert("Done.png".into(), e("2026-11-01T00:00:00Z"));
        state
            .large
            .insert("Due.png".into(), e("2026-09-01T00:00:00Z"));
        state
            .large
            .insert("Done.png".into(), e("2026-11-01T00:00:00Z"));
        let w = wanted(&["New.png", "Due.png", "Done.png"]);
        let all = plan(&w, &state, now, &Options::default());
        assert_eq!(
            all,
            [
                (Size::Thumb, "New.png".to_string()),
                (Size::Thumb, "Due.png".to_string()),
                (Size::Large, "New.png".to_string()),
                (Size::Large, "Due.png".to_string()),
            ]
        );
        let opts = Options {
            budget: 3,
            ..Options::default()
        };
        assert_eq!(plan(&w, &state, now, &opts), all[..3]);
    }

    struct Fake {
        answers: HashMap<String, Result<Fetched, String>>,
        asked: RefCell<Vec<(String, Option<String>)>>,
    }

    /// `A.png` for the 64px thumbnail, `orig/A.png` for the original.
    fn key(ask: Ask, file: &str) -> String {
        match ask {
            Ask::Thumb(THUMB_PX) => file.to_string(),
            Ask::Thumb(px) => format!("{px}/{file}"),
            Ask::Original => format!("orig/{file}"),
        }
    }

    impl Fake {
        fn new(answers: Vec<(&str, Result<Fetched, String>)>) -> Self {
            Fake {
                answers: answers
                    .into_iter()
                    .map(|(k, v)| (k.to_string(), v))
                    .collect(),
                asked: RefCell::new(vec![]),
            }
        }

        fn asked(&self) -> Vec<(String, Option<String>)> {
            self.asked.borrow().clone()
        }
    }

    impl Fetch for Fake {
        fn get(&self, ask: Ask, file: &str, ims: Option<&str>) -> Result<Fetched, String> {
            let k = key(ask, file);
            self.asked
                .borrow_mut()
                .push((k.clone(), ims.map(str::to_string)));
            match self.answers.get(&k) {
                Some(Ok(Fetched::Image {
                    bytes,
                    last_modified,
                })) => Ok(Fetched::Image {
                    bytes: bytes.clone(),
                    last_modified: last_modified.clone(),
                }),
                Some(Ok(Fetched::NotModified)) => Ok(Fetched::NotModified),
                Some(Ok(Fetched::Missing)) | None => Ok(Fetched::Missing),
                Some(Err(e)) => Err(e.clone()),
            }
        }
    }

    fn image(lm: &str) -> Result<Fetched, String> {
        Ok(Fetched::Image {
            bytes: PNG.to_vec(),
            last_modified: Some(lm.into()),
        })
    }

    fn manifest(dir: &Path) -> serde_json::Value {
        serde_json::from_slice(&std::fs::read(dir.join(MANIFEST_FILE)).unwrap()).unwrap()
    }

    fn budget(n: usize) -> Options {
        Options {
            budget: n,
            ..Options::default()
        }
    }

    fn checked(when: &str) -> Entry {
        Entry {
            stored: Some("item-art/abc.png".into()),
            last_modified: Some("LM".into()),
            checked_at: when.into(),
        }
    }

    #[test]
    fn run_stores_pictures_records_misses_and_publishes_the_index() {
        let dir = TempDir::new();
        let fake = Fake::new(vec![
            ("A.png", image("Tue, 03 Nov 2026 16:00:00 GMT")),
            ("B.png", Ok(Fetched::Missing)),
            (
                "C.png",
                Ok(Fetched::Image {
                    bytes: b"<html>".to_vec(),
                    last_modified: None,
                }),
            ),
        ]);
        let mut state = State::default();
        let pauses = RefCell::new(0);
        let w = wanted(&["A.png", "B.png", "C.png"]);
        let s = run(
            &w,
            &mut state,
            &fake,
            dir.path(),
            at("2026-11-03T17:00:00Z"),
            &budget(3),
            &|_| *pauses.borrow_mut() += 1,
        )
        .unwrap();
        assert_eq!(
            (s.requested, s.stored, s.missing, s.published),
            (3, 1, 2, 1)
        );
        assert_eq!(
            *pauses.borrow(),
            2,
            "a pause between requests, none before the first"
        );
        let manifest = manifest(dir.path());
        let rel = manifest["items"]["a.png"].as_str().unwrap();
        assert_eq!(std::fs::read(dir.path().join(rel)).unwrap(), PNG);
        assert_eq!(manifest["credit"], CREDIT);
        assert!(
            manifest["items"].get("b.png").is_none() && manifest["items"].get("c.png").is_none()
        );
        assert_eq!(state.files["B.png"].stored, None);
    }

    #[test]
    fn a_recheck_is_conditional_and_an_unchanged_file_keeps_its_picture() {
        let dir = TempDir::new();
        let mut state = State::default();
        state
            .files
            .insert("A.png".into(), checked("2026-10-01T00:00:00Z"));
        let fake = Fake::new(vec![("A.png", Ok(Fetched::NotModified))]);
        let s = run(
            &wanted(&["A.png"]),
            &mut state,
            &fake,
            dir.path(),
            at("2026-11-03T00:00:00Z"),
            &budget(1),
            &|_| {},
        )
        .unwrap();
        assert_eq!(
            fake.asked(),
            [("A.png".to_string(), Some("LM".to_string()))]
        );
        assert_eq!((s.unchanged, s.published), (1, 1));
        assert_eq!(
            state.files["A.png"].stored.as_deref(),
            Some("item-art/abc.png")
        );
        assert_eq!(state.files["A.png"].checked_at, "2026-11-03T00:00:00Z");
    }

    #[test]
    fn a_rate_limit_ends_the_run_and_keeps_what_was_done() {
        let dir = TempDir::new();
        let fake = Fake::new(vec![
            ("A.png", image("LM")),
            ("B.png", Err("HTTP 429".into())),
        ]);
        let mut state = State::default();
        let s = run(
            &wanted(&["A.png", "B.png", "C.png"]),
            &mut state,
            &fake,
            dir.path(),
            at("2026-11-03T00:00:00Z"),
            &Options::default(),
            &|_| {},
        )
        .unwrap();
        assert_eq!(s.stopped.as_deref(), Some("HTTP 429"));
        assert_eq!(
            fake.asked().len(),
            2,
            "nothing is requested after the refusal"
        );
        assert!(state.files.contains_key("A.png") && !state.files.contains_key("B.png"));
        assert_eq!(s.published, 1);
    }

    /// A real PNG: a colour gradient, its left quarter transparent when `alpha`.
    fn png(width: u32, height: u32, alpha: bool) -> Vec<u8> {
        let rgba = image::RgbaImage::from_fn(width, height, |x, y| {
            let a = if alpha && x < width / 4 { 0 } else { 255 };
            image::Rgba([(x % 256) as u8, (y % 256) as u8, ((x + y) % 256) as u8, a])
        });
        let img = if alpha {
            image::DynamicImage::ImageRgba8(rgba)
        } else {
            image::DynamicImage::ImageRgb8(image::DynamicImage::ImageRgba8(rgba).to_rgb8())
        };
        let mut out = std::io::Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    fn decode_webp(bytes: &[u8]) -> image::DynamicImage {
        image::load_from_memory_with_format(bytes, image::ImageFormat::WebP).unwrap()
    }

    fn is_lossy_webp(bytes: &[u8]) -> bool {
        let has = |chunk: &[u8]| bytes.windows(4).any(|w| w == chunk);
        bytes.starts_with(b"RIFF")
            && bytes.get(8..12) == Some(b"WEBP")
            && has(b"VP8 ")
            && !has(b"VP8L")
    }

    #[test]
    fn a_large_original_is_scaled_to_fit_keeping_its_shape() {
        let wide = decode_webp(&large_picture(&png(2048, 1024, false)).unwrap());
        assert_eq!((wide.width(), wide.height()), (1024, 512));
        let tall = decode_webp(&large_picture(&png(600, 3000, false)).unwrap());
        assert_eq!(tall.height(), 1024);
        assert!((204..=205).contains(&tall.width()), "{}", tall.width());
    }

    #[test]
    fn a_small_original_is_never_scaled_up() {
        let small = decode_webp(&large_picture(&png(300, 200, false)).unwrap());
        assert_eq!((small.width(), small.height()), (300, 200));
    }

    #[test]
    fn a_large_picture_is_lossy_webp_and_keeps_its_transparency() {
        let webp = large_picture(&png(1600, 1200, true)).unwrap();
        assert!(is_lossy_webp(&webp));
        let img = decode_webp(&webp).to_rgba8();
        assert_eq!((img.width(), img.height()), (1024, 768));
        assert_eq!(
            img.get_pixel(20, 400)[3],
            0,
            "the transparent part stays clear"
        );
        assert_eq!(img.get_pixel(900, 400)[3], 255);
        assert!(is_lossy_webp(
            &large_picture(&png(300, 200, false)).unwrap()
        ));
    }

    #[test]
    fn an_original_that_does_not_decode_is_refused() {
        assert!(large_picture(PNG).is_err());
        assert!(large_picture(b"<html>").is_err());
        assert!(large_picture(&[]).is_err());
    }

    #[test]
    fn the_large_picture_comes_from_the_original_and_is_rechecked_there() {
        let dir = TempDir::new();
        let mut state = State::default();
        for f in ["A.png", "B.png"] {
            state
                .files
                .insert(f.into(), checked("2026-11-01T00:00:00Z"));
        }
        let original = png(2000, 1000, true);
        let fake = Fake::new(vec![
            (
                "orig/A.png",
                Ok(Fetched::Image {
                    bytes: original.clone(),
                    last_modified: Some("ORIG".into()),
                }),
            ),
            ("orig/B.png", image("ORIG")),
        ]);
        let s = run(
            &wanted(&["A.png", "B.png"]),
            &mut state,
            &fake,
            dir.path(),
            at("2026-11-03T00:00:00Z"),
            &Options::default(),
            &|_| {},
        )
        .unwrap();
        assert_eq!(
            fake.asked(),
            [
                ("orig/A.png".to_string(), None),
                ("orig/B.png".to_string(), None)
            ]
        );
        assert_eq!((s.stored, s.missing, s.published_large), (1, 1, 1));
        assert_eq!(
            state.large["B.png"].stored, None,
            "an undecodable original is missing"
        );
        let manifest = manifest(dir.path());
        assert_eq!(manifest["items"]["a.png"], "item-art/abc.png");
        let rel = manifest["large"]["a.png"].as_str().unwrap();
        assert!(
            rel.starts_with("item-art/") && rel.ends_with(".webp"),
            "{rel}"
        );
        let stored = std::fs::read(dir.path().join(rel)).unwrap();
        assert!(is_lossy_webp(&stored));
        assert!(stored.len() < original.len());
        assert!(manifest["large"].get("b.png").is_none());

        let fake = Fake::new(vec![("orig/A.png", Ok(Fetched::NotModified))]);
        run(
            &wanted(&["A.png"]),
            &mut state,
            &fake,
            dir.path(),
            at("2026-12-10T00:00:00Z"),
            &Options::default(),
            &|_| {},
        )
        .unwrap();
        assert_eq!(
            fake.asked(),
            [
                ("A.png".to_string(), Some("LM".to_string())),
                ("orig/A.png".to_string(), Some("ORIG".to_string()))
            ]
        );
        assert_eq!(state.large["A.png"].stored.as_deref(), Some(rel));
    }

    #[test]
    fn a_server_error_on_an_original_ends_the_run() {
        let dir = TempDir::new();
        let fake = Fake::new(vec![
            ("A.png", image("LM")),
            ("orig/A.png", Err("HTTP 503".into())),
        ]);
        let mut state = State::default();
        let s = run(
            &wanted(&["A.png", "B.png"]),
            &mut state,
            &fake,
            dir.path(),
            at("2026-11-03T00:00:00Z"),
            &Options::default(),
            &|_| {},
        )
        .unwrap();
        assert_eq!(s.stopped.as_deref(), Some("HTTP 503"));
        assert_eq!(fake.asked().len(), 3);
        assert!(state.large.is_empty());
    }

    #[test]
    fn clean_text_reads_de_markup_as_plain_text() {
        for (raw, want) in [
            ("+60% <DT_PUNCTURE_COLOR>Puncture", "+60% Puncture"),
            (
                "Enemies explode on death, dealing 450 <DT_CORROSIVE_COLOR>Corrosive Damage (+45% Enemy Max Health) in a 10m radius.",
                "Enemies explode on death, dealing 450 Corrosive Damage (+45% Enemy Max Health) in a 10m radius.",
            ),
            (
                "+5% chance to apply <DT_SLASH_COLOR> on Critical",
                "+5% chance to apply Slash on Critical",
            ),
            (
                "On Roll: <DT_FREEZE_COLOR> Freeze enemies in a 3m radius",
                "On Roll: Freeze enemies in a 3m radius",
            ),
            ("+1% <DT_SENTIENT>Tau Resistance", "+1% Tau Resistance"),
            (
                "it consumes <LOWER_IS_BETTER>11 <ENERGY> Energy/s and",
                "it consumes 11 Energy/s and",
            ),
            (
                "Tap <ACTIVATE_ABILITY_1> again to detonate in-flight.",
                "Tap Ability 1 again to detonate in-flight.",
            ),
            (
                "Damage from Daggers reduces Armor by 1.\\n<LINE_SEPARATOR>\\nEnemies are revealed by Punch Through.",
                "Damage from Daggers reduces Armor by 1.\n\nEnemies are revealed by Punch Through.",
            ),
            (
                "Trade this Hex Treasure.\r\n\r\n\r\nLocation:  1999  (Höllvania) ",
                "Trade this Hex Treasure.\n\nLocation: 1999 (Höllvania)",
            ),
            ("File-a-Style<RETRO_TM> Binders", "File-a-Style Binders"),
            ("a < b and c > d", "a < b and c > d"),
        ] {
            assert_eq!(clean_text(raw).as_deref(), Some(want), "{raw}");
        }
        assert_eq!(clean_text("  <LINE_SEPARATOR> \r\n "), None);
        assert_eq!(clean_text(""), None);
    }

    #[test]
    fn sources_keep_the_description_and_the_top_rank_effect() {
        let raw = json!([{
            "uniqueName": "/Lotus/Upgrades/Mods/Rifle/Event/Nightwave/NightwaveHemaAugmentMod",
            "name": "Necrophagic Vigor",
            "category": "Mods",
            "wikiaThumbnail": "https://wiki.warframe.com/images/NecrophagicVigorMod.png?7f4eb",
            "description": "  A <DT_FIRE_COLOR>Heat mod. ",
            "baseDrain": 4,
            "levelStats": [
                { "stats": ["+10% for every 20 Health drained."] },
                { "stats": ["Reloading drains up to half your Health, +20% <DT_VIRAL_COLOR>Viral.", " ", "Capped at 360%."] }
            ]
        }, { "uniqueName": "/Lotus/Plain", "name": "Plain", "levelStats": [] }]);
        let sources = sources_from_wfstat(&raw);
        assert_eq!(sources[0].description.as_deref(), Some("A Heat mod."));
        assert_eq!(
            sources[0].stats,
            [
                "Reloading drains up to half your Health, +20% Viral.",
                "Capped at 360%."
            ]
        );
        assert_eq!(
            sources[0].ranks,
            [
                vec!["+10% for every 20 Health drained.".to_string()],
                vec![
                    "Reloading drains up to half your Health, +20% Viral.".to_string(),
                    "Capped at 360%.".to_string()
                ]
            ]
        );
        assert_eq!(sources[0].drain, Some(4));
        assert_eq!(
            (sources[1].description.clone(), sources[1].stats.len()),
            (None, 0)
        );
        assert_eq!((sources[1].ranks.len(), sources[1].drain), (0, None));
        assert_eq!(
            serde_json::to_value(&sources[1]).unwrap(),
            json!({"path": "/Lotus/Plain", "name": "Plain", "category": null, "wiki": null})
        );
    }

    #[test]
    fn a_sources_file_from_before_item_text_loads() {
        let old = r#"[{"path":"/Lotus/Mods/AbatingLink","name":"Abating Link","category":"Mods","wiki":"AbatingLinkMod.png"}]"#;
        let sources: Vec<Source> = serde_json::from_str(old).unwrap();
        assert_eq!(sources[0].wiki.as_deref(), Some("AbatingLinkMod.png"));
        assert_eq!(sources[0].description, None);
        assert!(sources[0].stats.is_empty());
        assert!(sources[0].ranks.is_empty());
        assert_eq!(sources[0].drain, None);
    }

    #[test]
    fn an_aura_keeps_its_negative_drain_and_a_blank_rank_keeps_its_place() {
        let raw = json!([{
            "uniqueName": "/Lotus/Upgrades/Mods/Aura/PlayerHealthAuraMod",
            "name": "Physique",
            "baseDrain": -2,
            "levelStats": [{ "stats": ["<LOWER_IS_BETTER>"] }, { "stats": ["+5% Health"] }]
        }]);
        let s = &sources_from_wfstat(&raw)[0];
        assert_eq!(s.drain, Some(-2));
        assert_eq!(s.ranks, [vec![], vec!["+5% Health".to_string()]]);
    }

    #[test]
    fn a_set_reads_as_its_base_item_and_a_part_names_it() {
        let market = json!({
            "items": { "soma_prime_set": {}, "soma_prime_barrel": {}, "ash_prime_set": {}, "lone_set": {} },
            "catalog": { "ash prime set": "ash_prime_set" },
            "set_to_parts": {
                "soma_prime_set": { "name": "Soma Prime", "parts": [{ "slug": "soma_prime_barrel" }] },
                "ash_prime_set": { "name": "Ash Prime", "parts": [] },
                "lone_set": { "name": "Lone", "parts": [] },
                "gone_set": { "name": "Soma Prime", "parts": [] }
            }
        });
        let text = |path: &str, name: &str, description: &str| Source {
            path: path.into(),
            name: name.into(),
            category: None,
            wiki: None,
            description: Some(description.into()),
            ..Source::default()
        };
        let sources = vec![
            text(
                "/Lotus/Weapons/SomaPrime",
                "Soma Prime",
                "Known for whole squads.",
            ),
            text(
                "/Lotus/Frames/AshPrime",
                "Ash Prime",
                "Distraction and subterfuge.",
            ),
            text(
                "/Lotus/Sets/AshPrime",
                "Ash Prime Set",
                "The set's own text.",
            ),
        ];
        let got = item_text(&market, &sources);
        assert_eq!(
            got.keys().collect::<Vec<_>>(),
            ["ash_prime_set", "soma_prime_barrel", "soma_prime_set"]
        );
        assert_eq!(
            got["soma_prime_set"].description.as_deref(),
            Some("Known for whole squads.")
        );
        assert_eq!(
            got["soma_prime_barrel"].description.as_deref(),
            Some("Part of Soma Prime.\n\nKnown for whole squads.")
        );
        assert_eq!(
            got["ash_prime_set"].description.as_deref(),
            Some("The set's own text."),
            "a set's own text wins"
        );
    }

    #[test]
    fn a_set_inherits_every_rank_and_the_drain_but_its_parts_do_not() {
        let market = json!({
            "items": { "primed_x": {}, "primed_x_set": {}, "primed_x_part": {},
                       "lone_part": {}, "flat": {} },
            "catalog": { "primed x": "primed_x", "flat": "flat" },
            "set_to_parts": {
                "primed_x_set": { "name": "Primed X", "parts": [{ "slug": "primed_x_part" }] },
                "nameless_set": { "name": "Nameless", "parts": [{ "slug": "lone_part" }] }
            }
        });
        let ranks = vec![vec!["+1".to_string()], vec!["+2".to_string()]];
        let sources = vec![
            Source {
                path: "/Lotus/PrimedX".into(),
                name: "Primed X".into(),
                description: Some("Sharper.".into()),
                stats: vec!["+2".into()],
                ranks: ranks.clone(),
                drain: Some(-4),
                ..Source::default()
            },
            Source {
                path: "/Lotus/Flat".into(),
                name: "Flat".into(),
                stats: vec!["+9".into()],
                ranks: vec![vec!["+9".into()]],
                drain: Some(6),
                ..Source::default()
            },
        ];
        let got = item_text(&market, &sources);
        assert_eq!(got["primed_x"].ranks, ranks);
        assert_eq!(got["primed_x"].drain, Some(-4));
        assert_eq!(
            got["primed_x_set"], got["primed_x"],
            "a set reads as its base"
        );
        assert_eq!(
            got["primed_x_part"],
            ItemText {
                description: Some("Part of Primed X.\n\nSharper.".into()),
                ..ItemText::default()
            },
            "a part never takes the item's ranks or stats"
        );
        assert_eq!(
            got["lone_part"].description.as_deref(),
            Some("Part of Nameless."),
            "a part of an item without text still names it"
        );

        let dir = TempDir::new();
        write_text(&market, &sources, dir.path(), at("2026-11-30T00:00:00Z")).unwrap();
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join(TEXT_FILE)).unwrap()).unwrap();
        assert_eq!(
            written["items"]["primed_x"],
            json!({ "description": "Sharper.", "stats": ["+2"], "ranks": [["+1"], ["+2"]], "drain": -4 })
        );
        assert_eq!(
            written["items"]["flat"],
            json!({ "stats": ["+9"], "drain": 6 }),
            "a single rank is only its stats"
        );
    }

    #[test]
    fn an_unpaired_part_or_set_is_read_by_its_name() {
        let market = json!({
            "items": { "aeolak_barrel_blueprint": {}, "aeolak_set": {}, "quiet_stock": {},
                       "carving_mantis": {}, "mute_set": {} },
            "catalog": { "aeolak barrel blueprint": "aeolak_barrel_blueprint",
                         "aeolak set": "aeolak_set", "quiet stock": "quiet_stock",
                         "carving mantis": "carving_mantis", "mute set": "mute_set" }
        });
        let sources = vec![
            Source {
                path: "/Lotus/Aeolak".into(),
                name: "Aeolak".into(),
                description: Some("A rifle.".into()),
                stats: vec!["+1".into()],
                ..Source::default()
            },
            Source {
                path: "/Lotus/Quiet".into(),
                name: "Quiet".into(),
                ..Source::default()
            },
            Source {
                path: "/Lotus/Carving".into(),
                name: "Carving".into(),
                description: Some("Not a mantis.".into()),
                ..Source::default()
            },
            Source {
                path: "/Lotus/Mute".into(),
                name: "Mute".into(),
                ..Source::default()
            },
        ];
        let got = item_text(&market, &sources);
        assert_eq!(
            got.keys().collect::<Vec<_>>(),
            ["aeolak_barrel_blueprint", "aeolak_set", "quiet_stock"],
            "only component words are dropped, and a set of an item without text has none"
        );
        assert_eq!(
            got["aeolak_barrel_blueprint"].description.as_deref(),
            Some("Part of Aeolak.\n\nA rifle.")
        );
        assert!(got["aeolak_barrel_blueprint"].stats.is_empty());
        assert_eq!(got["aeolak_set"].stats, ["+1"]);
        assert_eq!(
            got["quiet_stock"].description.as_deref(),
            Some("Part of Quiet.")
        );
    }

    #[test]
    fn a_relic_lists_its_rewards_common_first() {
        let market = json!({
            "items": { "lith_a1_relic": {}, "neo_b2_relic": {}, "axi_c3_relic": {}, "untraded_relic": {} },
            "catalog": { "neo b2 relic": "neo_b2_relic" },
            "relic_rewards": {
                "lith_a1_relic": [
                    { "reward_name": "Ash Prime Chassis", "rarity": "Rare" },
                    { "reward_name": "Soma Prime Barrel", "rarity": "Uncommon" },
                    { "reward_name": "Forma Blueprint", "rarity": "Common", "item_count": 2 },
                    { "reward_name": "Lex Prime Receiver", "rarity": "Common" }
                ],
                "neo_b2_relic": [{ "reward_name": "Nova Prime Systems", "rarity": "Rare" }],
                "axi_c3_relic": [],
                "gone_relic": [{ "reward_name": "Ghost", "rarity": "Rare" }]
            }
        });
        let sources = vec![Source {
            path: "/Lotus/NeoB2".into(),
            name: "Neo B2 Relic".into(),
            description: Some("A Void Relic.".into()),
            ..Source::default()
        }];
        let got = item_text(&market, &sources);
        assert_eq!(
            got.keys().collect::<Vec<_>>(),
            ["lith_a1_relic", "neo_b2_relic"]
        );
        assert_eq!(
            got["lith_a1_relic"].description.as_deref(),
            Some(
                "Rewards: 2 × Forma Blueprint (common), Lex Prime Receiver (common), \
                 Soma Prime Barrel (uncommon), Ash Prime Chassis (rare)."
            )
        );
        assert_eq!(
            got["neo_b2_relic"].description.as_deref(),
            Some("A Void Relic.\n\nRewards: Nova Prime Systems (rare).")
        );
    }

    #[test]
    fn item_text_finds_each_slug_by_path_then_name() {
        let market = json!({
            "items": { "abating_link": {}, "ash_prime_set": {}, "soma_prime": {}, "quiet": {} },
            "catalog": { "abating link": "abating_link", "ash prime set": "ash_prime_set",
                         "soma prime": "soma_prime", "quiet": "quiet", "untraded": "gone" },
            "path_to_info": { "/Lotus/Mods/AbatingLink": { "slug": "abating_link" } }
        });
        let text = |path: &str, name: &str, description: Option<&str>, stats: &[&str]| Source {
            path: path.into(),
            name: name.into(),
            category: None,
            wiki: None,
            description: description.map(Into::into),
            stats: stats.iter().map(|s| s.to_string()).collect(),
            ..Source::default()
        };
        let sources = vec![
            text(
                "/Lotus/Other/AbatingLink",
                "Abating Link",
                Some("by name"),
                &[],
            ),
            text(
                "/Lotus/Mods/AbatingLink",
                "Abating Link Mod",
                None,
                &["Max rank"],
            ),
            text("/Lotus/Sets/AshPrime", "Ash Prime Set", Some("A set."), &[]),
            text("/Lotus/Weapons/SomaPrime", "Soma Prime", None, &[]),
            text("/Lotus/Quiet", "Quiet", None, &[]),
            text(
                "/Lotus/Untraded",
                "Untraded",
                Some("Not on the market."),
                &[],
            ),
        ];
        let got = item_text(&market, &sources);
        // `gone` has no price this sweep but is still a catalogue item.
        assert_eq!(
            got.keys().collect::<Vec<_>>(),
            ["abating_link", "ash_prime_set", "gone"]
        );
        assert_eq!(
            got["abating_link"],
            ItemText {
                stats: vec!["Max rank".into()],
                ..ItemText::default()
            },
            "the game path wins over the name"
        );

        let dir = TempDir::new();
        assert_eq!(
            write_text(&market, &sources, dir.path(), at("2026-11-30T00:00:00Z")).unwrap(),
            3
        );
        let written: serde_json::Value =
            serde_json::from_slice(&std::fs::read(dir.path().join(TEXT_FILE)).unwrap()).unwrap();
        assert_eq!(
            written,
            json!({
                "updated_at": "2026-11-30T00:00:00Z",
                "items": {
                    "abating_link": { "stats": ["Max rank"] },
                    "ash_prime_set": { "description": "A set." },
                    "gone": { "description": "Not on the market." }
                }
            })
        );
    }

    #[test]
    fn a_state_file_from_before_large_pictures_loads() {
        let body = r#"{"last_run":"2026-11-20T00:00:00Z","files":{"A.png":{"stored":"item-art/abc.png","last_modified":"LM","checked_at":"2026-11-20T00:00:00Z"}}}"#;
        let state: State = serde_json::from_str(body).unwrap();
        assert_eq!(state.files["A.png"], checked("2026-11-20T00:00:00Z"));
        assert!(state.large.is_empty());
        let again = serde_json::to_value(&state).unwrap();
        assert_eq!(
            again["files"]["A.png"],
            json!({"stored":"item-art/abc.png","last_modified":"LM","checked_at":"2026-11-20T00:00:00Z"}),
            "a thumbnail entry keeps its shape"
        );
    }

    #[test]
    fn an_old_picture_still_stored_as_a_large_one_is_kept() {
        let dir = TempDir::new();
        let art = dir.path().join(DIR);
        std::fs::create_dir_all(&art).unwrap();
        let month_ago = std::time::SystemTime::now() - Duration::from_secs(30 * 24 * 3600);
        for name in ["large.png", "gone.png"] {
            let f = std::fs::File::create(art.join(name)).unwrap();
            f.set_modified(month_ago).unwrap();
        }
        let mut state = State::default();
        state.large.insert(
            "A.png".into(),
            Entry {
                stored: Some("item-art/large.png".into()),
                ..checked("2026-11-20T00:00:00Z")
            },
        );
        remove_replaced(&art, &state);
        assert!(art.join("large.png").exists());
        assert!(!art.join("gone.png").exists());
    }

    #[test]
    fn image_urls_ask_for_a_thumbnail_or_the_original_and_encode_the_name() {
        assert_eq!(
            image_url(Ask::Thumb(THUMB_PX), "AxiRelicIntact.png").unwrap(),
            "https://wiki.warframe.com/images/thumb/AxiRelicIntact.png/64px-AxiRelicIntact.png"
        );
        assert_eq!(
            image_url(Ask::Thumb(THUMB_PX), "Rhino's Roar.png").unwrap(),
            "https://wiki.warframe.com/images/thumb/Rhino's%20Roar.png/64px-Rhino's%20Roar.png"
        );
        assert_eq!(
            image_url(Ask::Original, "Rhino's Roar.png").unwrap(),
            "https://wiki.warframe.com/images/Rhino's%20Roar.png"
        );
    }
}
