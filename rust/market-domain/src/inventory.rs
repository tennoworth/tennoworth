use crate::js::JsNumber;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use ts_rs::TS;

pub const TRADEABLE_CATEGORIES: &[&str] = &[
    "MiscItems",
    "Recipes",
    "RawUpgrades",
    "Suits",
    "LongGuns",
    "Pistols",
    "Melee",
    "SpaceGuns",
    "SpaceMelee",
    "Sentinels",
    "SentinelWeapons",
];

/// warframe.market tags of items the game keeps in [`TRADEABLE_CATEGORIES`]
/// or in `Upgrades`: mods and arcanes, Recipes and MiscItems (parts,
/// blueprints, relics, fish, gems, lenses, Captura and Simulacrum scenes,
/// Ayatan stars, Necramech and hound parts) and whole weapons and frames. A
/// set counts through its parts.
const SCANNED_TAGS: &[&str] = &[
    "mod",
    "arcane_enhancement",
    "relic",
    "prime",
    "component",
    "blueprint",
    "set",
    "warframe",
    "weapon",
    "sentinel",
    "archwing",
    "necramech",
    "hound",
    "fish",
    "gem",
    "lens",
    "scene",
    "simulacrum",
    "misc",
    "ayatan_star",
    "fusion_core",
];

/// Tags of items kept in sections the scan never reads, which outweigh a
/// scanned tag: Ayatan sculptures (`FusionTreasures`), imprints
/// (`KubrowPetPrints`), keys (`LevelKeys`, `QuestKeys`; a Grendel locator is
/// tagged a mod) and arcane helmets (`FlavourItems`).
const UNSCANNED_TAGS: &[&str] = &[
    "ayatan_sculpture",
    "imprint",
    "key",
    "locator",
    "arcane_helmet",
];

/// Whether the scan reads the section an item with these market tags is kept
/// in. Unknown tags read as unscanned: an item the scan cannot see must never
/// be called a ghost.
pub fn scan_reads(tags: &[String]) -> bool {
    let tags: Vec<String> = tags
        .iter()
        .map(|tag| crate::tags::canonical_tag(tag))
        .collect();
    let has = |list: &[&str]| tags.iter().any(|tag| list.contains(&tag.as_str()));
    has(SCANNED_TAGS) && !has(UNSCANNED_TAGS)
}

/// Whether market `tags` name a mod or an arcane: an item listed by rank,
/// whose rank-0 copies the scan cannot count (it misses those kept in
/// `Upgrades`).
pub fn ranked_tags(tags: &[String]) -> bool {
    tags.iter().any(|tag| {
        matches!(
            crate::tags::canonical_tag(tag).as_str(),
            "mod" | "arcane_enhancement"
        )
    })
}

/// Whether market `tags` name an item Trade Session can list: a mod, an
/// arcane, a part or a whole weapon.
pub fn session_tags<'a>(tags: impl IntoIterator<Item = &'a str>) -> bool {
    tags.into_iter().any(|tag| {
        matches!(
            tag,
            "mod" | "arcane_enhancement" | "component" | "primary" | "secondary" | "melee"
        )
    })
}

/// Whether a complete scan without a count of `slug` means the player has
/// none: the scan reads the section the item is kept in ([`scan_reads`] of
/// its market `tags`) and can put a count against it, which takes a slug a DE
/// path maps to (`named`, from the snapshot's `path_to_info`) or a relic, named
/// by its refinement. A set has no path; it is counted through its parts.
pub fn absent_means_none(
    slug: &str,
    subtype: Option<&str>,
    tags: &[String],
    named: impl Fn(&str) -> bool,
) -> bool {
    scan_reads(tags) && ((subtype.is_some() && slug.ends_with("_relic")) || named(slug))
}

/// A row's item type: the catalog category, else the inventory section it was
/// read from. The `MiscItems` section reads as the catalog's `Misc`, so the
/// Sell type list offers one Misc rather than two near-synonyms.
fn row_type(category: Option<String>, section: String) -> String {
    match category.filter(|c| !c.is_empty()) {
        Some(category) => category,
        None if section == "MiscItems" => "Misc".into(),
        None => section,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct CatalogItem {
    pub name: String,
    pub category: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct InventoryPathInfo {
    pub name: String,
    pub slug: String,
    pub category: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, TS)]
pub struct InventoryMarket {
    #[serde(default)]
    pub catalog: BTreeMap<String, String>,
    #[serde(default)]
    pub path_to_info: BTreeMap<String, InventoryPathInfo>,
    /// Slug → the variants the snapshot prices apart (`subtypes` of its
    /// item entry). A fish's size is read against these; without them a
    /// scan counts every size as one item.
    #[serde(default)]
    pub subtypes: BTreeMap<String, Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, TS)]
pub struct InventoryRequest {
    #[ts(type = "unknown")]
    pub inventory: Value,
    pub catalog: Vec<(String, CatalogItem)>,
    pub market: InventoryMarket,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct OwnedItem {
    pub count: f64,
    pub name: String,
    #[serde(rename = "type")]
    pub item_type: String,
    pub slug: String,
    pub subtype: Option<String>,
    pub kept_lvl: Option<f64>,
    pub leveled: f64,
    /// The rank of a row of ranked copies (a mod or arcane above rank 0).
    /// Absent on the unranked row, which counts the copies the game stacks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub rank: Option<u32>,
    /// Of a ranked row's copies, those equipped in a loadout, or whose use
    /// the scan could not rule out. They are never offered for sale.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub in_use: Option<f64>,
    /// Where a ranked row's copies in use are equipped, so a player can see
    /// why a copy is held back without searching the arsenal.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub used_by: Option<UsedBy>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, TS)]
pub struct UsedBy {
    /// Every loadout that equips one of the row's copies, by name.
    pub loadouts: Vec<LoadoutName>,
    /// Copies held back because the scan could not tell where, or whether,
    /// they are equipped.
    pub unplaced: f64,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
pub struct LoadoutName {
    /// The inventory list the loadout belongs to (`Suits`, `LongGuns`,
    /// `OperatorLoadOuts`, …), for a view to word a loadout with no item.
    pub list: String,
    /// The game's name for the frame, weapon or companion that carries the
    /// loadout. Absent for a loadout no item carries, such as the operator's.
    pub name: Option<String>,
}

/// The owned-row key: `slug|subtype`, and `slug|subtype|rank` for ranked
/// copies, so no ranked row can share a key with the unranked one.
pub fn owned_key(slug: &str, subtype: Option<&str>, rank: Option<u32>) -> String {
    let base = format!("{slug}|{}", subtype.unwrap_or(""));
    match rank {
        Some(rank) => format!("{base}|{rank}"),
        None => base,
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, TS)]
pub struct NormalizedInventory {
    pub owned: Vec<(String, OwnedItem)>,
    #[ts(type = "Record<string, number>")]
    pub unresolved: BTreeMap<String, u32>,
    pub flat_count: u32,
}

pub struct FlatInventoryEntry {
    pub category: String,
    pub path: String,
    pub count: f64,
    pub xp: f64,
}

pub fn flatten_inventory(root: &Value) -> Result<Vec<FlatInventoryEntry>, String> {
    if !root.is_object() {
        return Err("Inventory must be an object".into());
    }
    let mut out = Vec::new();
    for category in TRADEABLE_CATEGORIES {
        let Some(entries) = root.get(category).and_then(Value::as_array) else {
            continue;
        };
        for entry in entries {
            let path_value = entry
                .get("ItemType")
                .filter(|v| !v.is_null())
                .or_else(|| entry.get("Type"));
            let Some(path) = path_value.and_then(Value::as_str).filter(|p| !p.is_empty()) else {
                continue;
            };
            let count = match entry.get("ItemCount").filter(|v| !v.is_null()) {
                None => 1.0,
                Some(v) => v
                    .as_f64()
                    .filter(|n| {
                        n.is_finite()
                            && *n >= 0.0
                            && n.fract() == 0.0
                            && *n <= 9_007_199_254_740_991.0
                    })
                    .ok_or_else(|| {
                        "Inventory count must be a nonnegative safe integer".to_string()
                    })?,
            };
            let xp = entry.get("XP").and_then(Value::as_f64).unwrap_or(0.0);
            out.push(FlatInventoryEntry {
                category: category.to_string(),
                path: path.into(),
                count,
                xp,
            });
        }
    }
    Ok(out)
}

fn kept_levels(root: &Value) -> BTreeMap<String, f64> {
    let mut out = BTreeMap::<String, f64>::new();
    for entry in root
        .get("Upgrades")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(path) = entry
            .get("ItemType")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty())
        else {
            continue;
        };
        let level = entry
            .get("UpgradeFingerprint")
            .and_then(Value::as_str)
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|v| v.get("lvl").and_then(Value::as_f64))
            .unwrap_or(0.0);
        if level > out.get(path).copied().unwrap_or(-1.0) {
            out.insert(path.into(), level);
        }
    }
    out
}

/// Ranked copies of one DE path at one rank, as the scan found them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedCopies {
    pub path: String,
    pub rank: u32,
    pub count: u32,
    /// Copies equipped in a loadout, or whose use cannot be ruled out.
    pub in_use: u32,
    /// The loadouts that equip any of these copies.
    pub loadouts: BTreeSet<Loadout>,
    /// Of `in_use`, the copies no loadout names: without an id, or in an
    /// inventory where no loadout names anything.
    pub unplaced: u32,
}

/// A loadout that equips a ranked copy: the inventory list it sits in, and
/// the DE path of the item carrying it, absent for one no item carries (the
/// operator's).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct Loadout {
    pub list: String,
    pub path: Option<String>,
}

/// The highest rank any tradeable mod or arcane reaches. A fingerprint above
/// it is not a rank this reads.
const MAX_RANK: f64 = 30.0;

/// Ranked mods and arcanes. The game keeps each ranked copy in `Upgrades`
/// with its rank in the fingerprint, apart from the unranked stacks in
/// `RawUpgrades`. A copy is in use when a loadout lists its `ItemId`: the
/// configs of every frame, weapon, companion and operator name their equipped
/// upgrades in arrays called `Upgrades`. A copy without an id, or an
/// inventory in which no loadout names anything, counts as in use, so an
/// unexpected shape withholds copies instead of offering an equipped one.
/// Rivens are left out: they are priced and sold by their rolls.
pub fn ranked_copies(root: &Value) -> Result<Vec<RankedCopies>, String> {
    let mut equipped = HashMap::<&str, BTreeSet<(&str, Option<&str>)>>::new();
    if let Some(object) = root.as_object() {
        for (key, value) in object {
            if key != "Upgrades" && key != "RawUpgrades" {
                loadout_references(value, key, None, &mut equipped);
            }
        }
    }
    let mut out = BTreeMap::<(String, u32), RankedCopies>::new();
    for entry in root
        .get("Upgrades")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(path) = entry
            .get("ItemType")
            .and_then(Value::as_str)
            .filter(|p| !p.is_empty() && !p.contains("/Randomized/"))
        else {
            continue;
        };
        let Some(rank) = entry
            .get("UpgradeFingerprint")
            .and_then(Value::as_str)
            .and_then(|raw| serde_json::from_str::<Value>(raw).ok())
            .and_then(|v| v.get("lvl").and_then(Value::as_f64))
            .filter(|lvl| lvl.fract() == 0.0 && (1.0..=MAX_RANK).contains(lvl))
        else {
            continue;
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a whole number from 1 to MAX_RANK"
        )]
        let rank = rank as u32;
        let count = match entry.get("ItemCount").filter(|v| !v.is_null()) {
            None => 1,
            Some(v) => v
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .ok_or_else(|| "Inventory count must be a nonnegative safe integer".to_string())?,
        };
        let id = entry.get("ItemId").and_then(object_id);
        let slot = out
            .entry((path.to_owned(), rank))
            .or_insert_with(|| RankedCopies {
                path: path.to_owned(),
                rank,
                count: 0,
                in_use: 0,
                loadouts: BTreeSet::new(),
                unplaced: 0,
            });
        slot.count = slot
            .count
            .checked_add(count)
            .ok_or("Inventory quantity exceeds supported limits")?;
        match id.filter(|_| !equipped.is_empty()) {
            None => {
                slot.in_use = slot.in_use.saturating_add(count);
                slot.unplaced = slot.unplaced.saturating_add(count);
            }
            Some(id) => {
                if let Some(loadouts) = equipped.get(id) {
                    slot.in_use = slot.in_use.saturating_add(count);
                    slot.loadouts
                        .extend(loadouts.iter().map(|(list, path)| Loadout {
                            list: (*list).to_owned(),
                            path: path.map(str::to_owned),
                        }));
                }
            }
        }
    }
    Ok(out.into_values().filter(|c| c.count > 0).collect())
}

/// An id as the inventory writes it: `{"$oid": "…"}` or a bare string.
fn object_id(value: &Value) -> Option<&str> {
    value
        .as_str()
        .or_else(|| value.get("$oid").and_then(Value::as_str))
        .filter(|id| !id.is_empty())
}

/// Every id a loadout lists under a key named `Upgrades`, anywhere below
/// `value`, with the inventory list it is in and the nearest item above it
/// (the frame or weapon whose configs hold the loadout).
fn loadout_references<'a>(
    value: &'a Value,
    list: &'a str,
    owner: Option<&'a str>,
    out: &mut HashMap<&'a str, BTreeSet<(&'a str, Option<&'a str>)>>,
) {
    match value {
        Value::Object(object) => {
            let owner = object
                .get("ItemType")
                .and_then(Value::as_str)
                .filter(|p| !p.is_empty())
                .or(owner);
            for (key, child) in object {
                if key == "Upgrades" {
                    if let Some(slots) = child.as_array() {
                        for id in slots.iter().filter_map(object_id) {
                            out.entry(id).or_default().insert((list, owner));
                        }
                    }
                }
                loadout_references(child, list, owner, out);
            }
        }
        Value::Array(items) => {
            for item in items {
                loadout_references(item, list, owner, out);
            }
        }
        _ => {}
    }
}

/// The lookups a DE inventory path is resolved against. The webview's
/// normalization request and the desktop's cached market snapshot store them
/// differently; both answer through this so tray, sessions and table agree.
pub trait PathTables {
    /// Pre-baked `path_to_info` entry: `(name, slug, category)`.
    fn path_info(&self, path: &str) -> Option<(&str, &str, Option<&str>)>;
    /// Catalog entry for a DE path: `(display name, category)`.
    fn catalog_entry(&self, path: &str) -> Option<(&str, Option<&str>)>;
    /// Market slug for a lowercased display name.
    fn slug_for(&self, lower_name: &str) -> Option<&str>;
    /// The variants the snapshot prices apart for a slug, if it names any.
    fn subtypes(&self, _slug: &str) -> Option<&[String]> {
        None
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedPath {
    pub name: String,
    pub slug: String,
    pub category: Option<String>,
    /// The warframe.market subtype the path is: a refined relic's refinement
    /// (`intact`, …), a fish's size (`small`, `adorned`, …) or a weapon part's
    /// version (`blueprint` or `crafted`).
    pub subtype: Option<String>,
}

const FISH_ROOT: &str = "/Lotus/Types/Items/Fish/";

/// A fish's sizes, smallest first, under each name warframe.market gives
/// them: one fish is `small`/`medium`/`large`, another
/// `basic`/`adorned`/`magnificent`.
const FISH_SIZES: [[&str; 2]; 3] = [
    ["small", "basic"],
    ["medium", "adorned"],
    ["large", "magnificent"],
];

/// A fish size's place among its fish's sizes, smallest first, under either
/// naming: `None` for a subtype that is no fish size.
pub fn fish_size_index(subtype: &str) -> Option<usize> {
    FISH_SIZES.iter().position(|names| names.contains(&subtype))
}

/// The small size's path and the size index of a fish path. The game keeps
/// a path per size: the small fish's own, and that path with `Medium` or
/// `Large` before or after its closing `Item` (`…FishAItemLarge`,
/// `…FishALargeItem`).
fn fish_size(path: &str) -> Option<(String, usize)> {
    if !path.starts_with(FISH_ROOT) {
        return None;
    }
    for (size, word) in [(1, "Medium"), (2, "Large")] {
        let base = path
            .strip_suffix(&format!("Item{word}"))
            .or_else(|| path.strip_suffix(&format!("{word}Item")));
        if let Some(base) = base {
            return Some((format!("{base}Item"), size));
        }
    }
    Some((path.to_owned(), 0))
}

/// The two versions warframe.market sells some weapon parts in.
const BLUEPRINT: &str = "blueprint";
const CRAFTED: &str = "crafted";

/// Whether a subtype says blueprint or built part, rather than a relic's
/// refinement or a fish's size.
pub fn is_build_version(subtype: &str) -> bool {
    [BLUEPRINT, CRAFTED].contains(&subtype)
}

const RECIPES_ROOT: &str = "/Lotus/Types/Recipes/";

/// The version of a part a path is. The game keeps a part's blueprint and the
/// part it builds under one name in its recipe folder, the blueprint's closed
/// by `Blueprint`: `…BowGripBlueprint` builds `…BowGrip`. Nothing outside that
/// folder is told apart.
fn build_version(path: &str) -> Option<&'static str> {
    path.starts_with(RECIPES_ROOT)
        .then(|| match path.ends_with("Blueprint") {
            true => BLUEPRINT,
            false => CRAFTED,
        })
}

/// Resolve a DE item path to its market identity, or `None` when nothing
/// tradeable matches. Order: pre-baked `path_to_info`, the catalog (retrying
/// with a `Component`/`Blueprint` suffix trimmed), and finally a name guessed
/// from the path, accepted only on an exact market-catalog hit so a bad guess
/// can never invent an item. A catalog name without a market entry falls back
/// to [`slug_guess`]; callers that need a live market row check it themselves.
pub fn resolve_path(path: &str, tables: &impl PathTables) -> Option<ResolvedPath> {
    let Some((small, size)) = fish_size(path) else {
        let mut resolved = resolve_unsized(path, tables)?;
        if resolved.subtype.is_none() {
            resolved.subtype = build_version(path)
                .filter(|version| {
                    tables
                        .subtypes(&resolved.slug)
                        .is_some_and(|subtypes| subtypes.iter().any(|s| s == version))
                })
                .map(str::to_owned);
        }
        return Some(resolved);
    };
    let mut resolved = resolve_unsized(&small, tables).or_else(|| resolve_unsized(path, tables))?;
    if let Some(subtypes) = tables.subtypes(&resolved.slug) {
        resolved.subtype = FISH_SIZES
            .get(size)
            .and_then(|names| {
                names
                    .iter()
                    .find(|name| subtypes.iter().any(|s| s == *name))
            })
            .map(|name| (*name).to_owned());
    }
    Some(resolved)
}

/// [`resolve_path`] without a fish's size or a part's version.
fn resolve_unsized(path: &str, tables: &impl PathTables) -> Option<ResolvedPath> {
    if let Some((name, slug, category)) = tables
        .path_info(path)
        .filter(|(_, slug, _)| !slug.is_empty())
    {
        return Some(ResolvedPath {
            name: name.into(),
            slug: slug.into(),
            category: category.map(Into::into),
            subtype: None,
        });
    }
    let info = tables.catalog_entry(path).or_else(|| {
        ["Component", "Blueprint"].iter().find_map(|suffix| {
            path.strip_suffix(suffix)
                .and_then(|p| tables.catalog_entry(p))
        })
    });
    let Some((name, category)) = info else {
        return path_guess_candidates(path)
            .into_iter()
            .find_map(|candidate| {
                let slug = tables
                    .slug_for(&candidate.to_lowercase())
                    .filter(|s| !s.is_empty())?
                    .to_owned();
                Some(ResolvedPath {
                    name: candidate,
                    slug,
                    category: None,
                    subtype: None,
                })
            });
    };
    if let Some((base, refinement)) = name.rsplit_once(' ') {
        if ["Intact", "Exceptional", "Flawless", "Radiant"].contains(&refinement) {
            if let Some(slug) = tables
                .slug_for(&format!("{} relic", base.to_lowercase()))
                .filter(|s| !s.is_empty())
            {
                return Some(ResolvedPath {
                    name: format!("{base} Relic ({refinement})"),
                    slug: slug.into(),
                    category: Some("Relics".into()),
                    subtype: Some(refinement.to_lowercase()),
                });
            }
        }
    }
    let slug = tables
        .slug_for(&name.to_lowercase())
        .map_or_else(|| slug_guess(name), str::to_owned);
    Some(ResolvedPath {
        name: name.into(),
        slug,
        category: category.map(Into::into),
        subtype: None,
    })
}

struct RequestTables<'a> {
    catalog: BTreeMap<&'a str, &'a CatalogItem>,
    market: &'a InventoryMarket,
}

impl PathTables for RequestTables<'_> {
    fn path_info(&self, path: &str) -> Option<(&str, &str, Option<&str>)> {
        self.market.path_to_info.get(path).map(|info| {
            (
                info.name.as_str(),
                info.slug.as_str(),
                info.category.as_deref(),
            )
        })
    }
    fn catalog_entry(&self, path: &str) -> Option<(&str, Option<&str>)> {
        self.catalog
            .get(path)
            .map(|info| (info.name.as_str(), info.category.as_deref()))
    }
    fn slug_for(&self, lower_name: &str) -> Option<&str> {
        self.market.catalog.get(lower_name).map(String::as_str)
    }
    fn subtypes(&self, slug: &str) -> Option<&[String]> {
        self.market.subtypes.get(slug).map(Vec::as_slice)
    }
}

pub fn normalize_inventory(request: InventoryRequest) -> Result<NormalizedInventory, String> {
    let flat = flatten_inventory(&request.inventory)?;
    let kept = kept_levels(&request.inventory);
    let tables = RequestTables {
        catalog: request
            .catalog
            .iter()
            .map(|(path, info)| (path.as_str(), info))
            .collect(),
        market: &request.market,
    };
    let mut output = NormalizedInventory {
        owned: Vec::new(),
        unresolved: BTreeMap::new(),
        flat_count: u32::try_from(flat.len()).map_err(|_| "Inventory has too many rows")?,
    };
    let mut positions = BTreeMap::new();
    for item in flat {
        let resolved = resolve_path(&item.path, &tables).filter(|r| !r.slug.is_empty());
        let Some(ResolvedPath {
            name,
            slug,
            category,
            subtype,
        }) = resolved
        else {
            *output.unresolved.entry(item.category).or_default() += 1;
            continue;
        };
        let key = owned_key(&slug, subtype.as_deref(), None);
        let index = *positions.entry(key.clone()).or_insert_with(|| {
            let index = output.owned.len();
            output.owned.push((
                key,
                OwnedItem {
                    count: 0.0,
                    name,
                    slug,
                    item_type: row_type(category, item.category),
                    subtype,
                    kept_lvl: None,
                    leveled: 0.0,
                    rank: None,
                    in_use: None,
                    used_by: None,
                },
            ));
            index
        });
        let Some((_, row)) = output.owned.get_mut(index) else {
            return Err("Inventory aggregation failed".into());
        };
        row.count += item.count;
        if row.count > 9_007_199_254_740_991.0 {
            return Err("Inventory total exceeds safe integer range".into());
        }
        if item.xp > 0.0 {
            row.leveled += item.count;
        }
        if let Some(level) = kept.get(&item.path) {
            if row.kept_lvl.is_none_or(|previous| *level > previous) {
                row.kept_lvl = Some(*level);
            }
        }
    }
    for copies in ranked_copies(&request.inventory)? {
        let Some(ResolvedPath {
            name,
            slug,
            category,
            ..
        }) = resolve_path(&copies.path, &tables).filter(|r| !r.slug.is_empty())
        else {
            continue;
        };
        let key = owned_key(&slug, None, Some(copies.rank));
        let item_type = category
            .filter(|c| !c.is_empty())
            .or_else(|| {
                positions
                    .get(&owned_key(&slug, None, None))
                    .and_then(|i| output.owned.get(*i))
                    .map(|(_, row)| row.item_type.clone())
            })
            .unwrap_or_else(|| "RawUpgrades".into());
        let index = *positions.entry(key.clone()).or_insert_with(|| {
            let index = output.owned.len();
            output.owned.push((
                key,
                OwnedItem {
                    count: 0.0,
                    name,
                    slug,
                    item_type,
                    subtype: None,
                    kept_lvl: None,
                    leveled: 0.0,
                    rank: Some(copies.rank),
                    in_use: Some(0.0),
                    used_by: None,
                },
            ));
            index
        });
        let Some((_, row)) = output.owned.get_mut(index) else {
            return Err("Inventory aggregation failed".into());
        };
        row.count += f64::from(copies.count);
        row.in_use = Some(row.in_use.unwrap_or(0.0) + f64::from(copies.in_use));
        if copies.in_use > 0 {
            let used_by = row.used_by.get_or_insert_with(UsedBy::default);
            used_by.unplaced += f64::from(copies.unplaced);
            used_by
                .loadouts
                .extend(copies.loadouts.iter().map(|loadout| {
                    LoadoutName {
                        list: loadout.list.clone(),
                        name: loadout
                            .path
                            .as_deref()
                            .and_then(|path| loadout_item_name(path, &tables)),
                    }
                }));
            // A name first, so the list reads alphabetically, and the
            // operator's loadouts after the named ones.
            used_by.loadouts.sort_by(|a, b| {
                (a.name.is_none(), &a.name, &a.list).cmp(&(b.name.is_none(), &b.name, &b.list))
            });
            used_by.loadouts.dedup();
        }
    }
    Ok(output)
}

/// The game's name for the item carrying a loadout. Frames and weapons are
/// not market items, so the catalog answers first; a path it does not know
/// still reads better as its own words than as nothing.
fn loadout_item_name(path: &str, tables: &impl PathTables) -> Option<String> {
    tables
        .catalog_entry(path)
        .map(|(name, _)| name.to_owned())
        .or_else(|| tables.path_info(path).map(|(name, _, _)| name.to_owned()))
        .or_else(|| path_name_guess(path))
}

pub fn path_name_guess(path: &str) -> Option<String> {
    let mut base = path.rsplit('/').next().unwrap_or("");
    for suffix in ["Blueprint", "Component"] {
        if let Some(trimmed) = base.strip_suffix(suffix) {
            base = trimmed;
        }
    }
    if base.is_empty() {
        return None;
    }
    Some(decamel(base))
}

/// Display-name candidates for a path no catalog resolved, in the order the
/// last-resort lookup should try them against WFM's own catalog.
///
/// `path_name_guess` strips the `Blueprint`/`Component` suffix, but WFM keeps
/// `Blueprint` in a part's name ("Caliban Prime Systems Blueprint") while the DE
/// path carries it too - so the stripped guess alone can never match one. WFM
/// also calls a prime Warframe's helmet slot "Neuroptics" where the path says
/// "Helmet". Only an exact catalog hit counts, so a wider candidate list cannot
/// fabricate an item.
pub fn path_guess_candidates(path: &str) -> Vec<String> {
    let Some(guess) = path_name_guess(path) else {
        return Vec::new();
    };
    let base = path.rsplit('/').next().unwrap_or("");
    let mut names = vec![guess.clone()];
    if base.ends_with("Blueprint") || base.ends_with("Component") {
        names.push(format!("{guess} Blueprint"));
    }
    let aliases: Vec<String> = names
        .iter()
        .filter(|name| name.contains("Helmet"))
        .map(|name| name.replace("Helmet", "Neuroptics"))
        .collect();
    names.extend(aliases);
    names
}

/// Insert a space between a lowercase/digit and an uppercase letter
/// (`/([a-z0-9])([A-Z])/g` → `$1 $2`).
fn decamel(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len() + 4);
    for (i, &c) in chars.iter().enumerate() {
        if i > 0 && c.is_ascii_uppercase() {
            let prev = chars.get(i.saturating_sub(1)).copied().unwrap_or_default();
            if prev.is_ascii_lowercase() || prev.is_ascii_digit() {
                out.push(' ');
            }
        }
        out.push(c);
    }
    out
}

/// Strip non-alphanumerics (keep spaces), trim, lowercase, collapse whitespace
/// to underscores - WFM's own slug shape. Pinned by tests/fixtures/name-guess.
pub fn slug_guess(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == ' ' {
                c
            } else {
                ' '
            }
        })
        .collect::<String>();
    // Collapse runs of whitespace to single underscores; trims ends implicitly
    // (split_whitespace drops leading/trailing/empty tokens).
    cleaned
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
        .to_lowercase()
}

#[derive(Debug, Clone, Deserialize, TS)]
pub struct DiffOwnedRequest {
    /// The last scan's `[key, count]` pairs; `null` when there is none.
    pub previous: Option<Vec<(String, JsNumber)>>,
    pub current: Vec<(String, JsNumber)>,
}

/// `[key, delta]` for each key of the current scan whose count moved since
/// the previous one, in the current scan's order. A key encodes the slug and
/// the subtype, so each relic refinement is its own entry. Negative is sold
/// or consumed, positive farmed; a new key's delta is its whole count.
pub fn diff_owned(request: &DiffOwnedRequest) -> Vec<(String, f64)> {
    let Some(previous) = &request.previous else {
        return Vec::new();
    };
    let before: HashMap<&str, f64> = previous.iter().map(|(k, n)| (k.as_str(), n.0)).collect();
    request
        .current
        .iter()
        .filter_map(|(key, count)| {
            let before = before.get(key.as_str()).copied().unwrap_or(0.0);
            #[allow(clippy::float_cmp, reason = "the views compare counts with !==")]
            let moved = count.0 != before;
            moved.then(|| (key.clone(), count.0 - before))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[derive(Deserialize)]
    struct Case {
        name: String,
        request: InventoryRequest,
        expected: NormalizedInventory,
    }
    #[derive(Deserialize)]
    struct Fixture {
        cases: Vec<Case>,
    }
    #[test]
    fn invalid_counts_do_not_become_sellable_copies() {
        for count in [
            serde_json::json!(-1),
            serde_json::json!(1.5),
            serde_json::json!("3"),
            serde_json::json!(9_007_199_254_740_992_u64),
        ] {
            assert!(flatten_inventory(
                &serde_json::json!({"MiscItems":[{"ItemType":"/Lotus/Part","ItemCount":count}]})
            )
            .is_err());
        }
        assert!(flatten_inventory(&Value::Null).is_err());
    }

    #[test]
    fn matches_shared_frontend_fixture() {
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../tests/fixtures/inventory-normalization.json"
        ))
        .unwrap();
        for case in fixture.cases {
            assert_eq!(
                normalize_inventory(case.request).unwrap(),
                case.expected,
                "{}",
                case.name
            );
        }
    }

    #[test]
    fn diff_owned_reports_moved_counts_of_the_current_scan() {
        let pairs = |p: &[(&str, f64)]| {
            p.iter()
                .map(|(k, n)| ((*k).to_owned(), JsNumber(*n)))
                .collect::<Vec<_>>()
        };
        let diff = |previous: Option<&[(&str, f64)]>, current: &[(&str, f64)]| {
            diff_owned(&DiffOwnedRequest {
                previous: previous.map(pairs),
                current: pairs(current),
            })
        };
        assert!(diff(None, &[("a", 5.0)]).is_empty());
        assert_eq!(
            diff(Some(&[("axi", 3.0)]), &[("axi", 10.0)]),
            [("axi".to_owned(), 7.0)]
        );
        assert_eq!(
            diff(Some(&[("vitality", 51.0)]), &[("vitality", 48.0)]),
            [("vitality".to_owned(), -3.0)]
        );
        assert_eq!(
            diff(Some(&[]), &[("new_item", 4.0)]),
            [("new_item".to_owned(), 4.0)]
        );
        assert!(diff(Some(&[("x", 5.0)]), &[("x", 5.0)]).is_empty());
        assert_eq!(
            diff(Some(&[("gone", 5.0)]), &[("kept", 5.0)]),
            [("kept".to_owned(), 5.0)]
        );
    }
}
