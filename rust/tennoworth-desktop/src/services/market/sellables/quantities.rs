use std::collections::BTreeMap;

use market_domain::math::sell_priority;

use crate::persistence::Db;

use super::MarketData;

impl MarketData {
    fn traded_set_parts(
        &self,
        traded: &std::collections::BTreeSet<String>,
    ) -> Result<std::collections::BTreeSet<String>, String> {
        let mut parts = std::collections::BTreeSet::new();
        for (slug, set) in &self.set_to_parts {
            if traded.contains(&set.name.to_lowercase())
                || traded.contains(&format!("{} set", set.name.to_lowercase()))
                || traded
                    .iter()
                    .any(|name| self.catalog.get(name) == Some(slug))
            {
                parts.extend(self.set_recipe(slug)?.into_keys());
            }
        }
        Ok(parts)
    }
    pub fn session_recipes(&self) -> BTreeMap<String, BTreeMap<String, u32>> {
        self.set_to_parts
            .keys()
            .filter_map(|slug| {
                let recipe = self.set_recipe(slug).ok()?;
                (recipe.values().map(|n| u64::from(*n)).sum::<u64>() <= 6)
                    .then(|| (slug.clone(), recipe))
            })
            .collect()
    }
    pub fn has_item(&self, slug: &str) -> bool {
        self.items.contains_key(slug)
    }

    /// A subtype the snapshot prices as a variant of the item, such as a
    /// fish's size, whose copies the scan counts under the item.
    pub fn prices_variant(&self, slug: &str, subtype: &str) -> bool {
        self.items
            .get(slug)
            .is_some_and(|entry| entry.subtypes.iter().any(|s| s == subtype))
    }

    pub fn set_recipe(&self, slug: &str) -> Result<BTreeMap<String, u32>, String> {
        let recipe = self
            .set_to_parts
            .get(slug)
            .filter(|s| !s.parts.is_empty())
            .ok_or_else(|| {
                format!("Recipe for {slug} is unresolved; keep its protection until reviewed.")
            })?;
        let mut parts = BTreeMap::<String, u32>::new();
        for part in &recipe.parts {
            let quantity = part
                .quantity
                .filter(|q| *q > 0)
                .ok_or_else(|| format!("Recipe quantities for {slug} are unresolved."))?;
            if !self.has_item(&part.slug) || part.slug.ends_with("_set") {
                return Err(format!("Recipe identity for {slug} is unresolved."));
            }
            let count = parts.entry(part.slug.clone()).or_default();
            *count = count
                .checked_add(quantity)
                .ok_or("Recipe quantities exceed supported limits.")?;
        }
        Ok(parts)
    }

    /// The parts of a set's recipe the market still names, for a recipe
    /// [`Self::set_recipe`] cannot resolve whole.
    pub fn known_recipe_parts(&self, slug: &str) -> BTreeMap<String, u32> {
        let mut parts = BTreeMap::<String, u32>::new();
        for part in self.set_to_parts.get(slug).map_or(&[][..], |s| &s.parts) {
            if let Some(quantity) = part.quantity.filter(|q| *q > 0) {
                if self.has_item(&part.slug) && !part.slug.ends_with("_set") {
                    let count = parts.entry(part.slug.clone()).or_default();
                    *count = count.saturating_add(quantity);
                }
            }
        }
        parts
    }

    /// Ranked copies in the latest snapshot: slug → rank → (owned, unavailable).
    /// Unavailable are the copies in use, or every copy of an item traded
    /// since the scan, as for unranked copies. `None` when the snapshot
    /// predates ranked rows, so its ranked copies are unknown.
    #[allow(clippy::type_complexity, reason = "slug → rank → (owned, unavailable)")]
    pub fn owned_ranked_quantities(
        &self,
        db: &Db,
    ) -> Result<Option<BTreeMap<String, BTreeMap<u32, (u32, u32)>>>, String> {
        let Some(ranks) = db.latest_snapshot_ranks().map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let traded = db.traded_names_since_scan().map_err(|e| e.to_string())?;
        let mut owned = BTreeMap::<String, BTreeMap<u32, (u32, u32)>>::new();
        for row in ranks {
            let Some((name, slug)) = self.resolve(&row.slug) else {
                continue;
            };
            if !self.has_item(&slug) {
                continue;
            }
            let rank = u32::try_from(row.rank).map_err(|_| "Inventory rank is invalid.")?;
            let count = u32::try_from(row.count).map_err(|_| "Inventory quantity is invalid.")?;
            let in_use = u32::try_from(row.in_use).map_err(|_| "Inventory quantity is invalid.")?;
            let unavailable = if traded.contains(&name.to_lowercase()) {
                count
            } else {
                in_use.min(count)
            };
            let slot = owned.entry(slug).or_default().entry(rank).or_default();
            slot.0 = slot
                .0
                .checked_add(count)
                .ok_or("Inventory quantity exceeds supported limits.")?;
            slot.1 = slot
                .1
                .checked_add(unavailable)
                .ok_or("Inventory quantity exceeds supported limits.")?;
        }
        Ok(Some(owned))
    }

    /// A snapshot's copies by rank, keyed by market slug instead of DE path.
    /// Paths the market does not list are left out; paths that share a slug
    /// are added together.
    pub fn copies_by_slug(
        &self,
        by_path: &BTreeMap<String, BTreeMap<i64, i64>>,
    ) -> BTreeMap<String, BTreeMap<u64, i64>> {
        let mut out = BTreeMap::<String, BTreeMap<u64, i64>>::new();
        for (path, ranks) in by_path {
            let Some((_, slug)) = self.resolve(path) else {
                continue;
            };
            if !self.has_item(&slug) {
                continue;
            }
            let slot = out.entry(slug).or_default();
            for (rank, count) in ranks {
                let Ok(rank) = u64::try_from(*rank) else {
                    continue;
                };
                *slot.entry(rank).or_default() += count;
            }
        }
        out
    }

    pub fn owned_quantities(&self, db: &Db) -> Result<BTreeMap<String, (u32, u32)>, String> {
        let traded = db.traded_names_since_scan().map_err(|e| e.to_string())?;
        let traded_parts = self.traded_set_parts(&traded)?;
        let mut owned = BTreeMap::<String, (u32, u32)>::new();
        for item in db.latest_snapshot_items().map_err(|e| e.to_string())? {
            let Some((name, slug)) = self.resolve(&item.slug) else {
                continue;
            };
            if !self.has_item(&slug) || slug.ends_with("_set") || slug.ends_with("_relic") {
                continue;
            }
            let traded_part = traded_parts.contains(&slug);
            let row = owned.entry(slug).or_default();
            let count = u32::try_from(item.count).map_err(|_| "Inventory quantity is invalid.")?;
            row.0 = row
                .0
                .checked_add(count)
                .ok_or("Inventory quantity exceeds supported limits.")?;
            let unavailable = if traded_part || traded.contains(&name.to_lowercase()) {
                count
            } else {
                u32::try_from(item.leveled).map_err(|_| "Untradeable quantity is invalid.")?
            };
            row.1 = row
                .1
                .checked_add(unavailable)
                .ok_or("Inventory quantity exceeds supported limits.")?;
        }
        Ok(owned)
    }
    /// The latest snapshot's market rows, keyed as the webview keys them
    /// (`owned_key`), with the slugs traded since the scan. A fish's sizes
    /// are rows of their own; ranked copies are rows by rank.
    pub fn held_rows(
        &self,
        db: &Db,
    ) -> Result<
        (
            Vec<market_domain::holdings::HeldRow>,
            std::collections::BTreeSet<String>,
        ),
        String,
    > {
        use market_domain::holdings::HeldRow;
        use market_domain::inventory::owned_key;
        let names = db.traded_names_since_scan().map_err(|e| e.to_string())?;
        let mut traded = self.traded_set_parts(&names)?;
        let mut rows = BTreeMap::<String, HeldRow>::new();
        let quantity = |value: i64, error: &str| u32::try_from(value).map_err(|_| error.to_owned());
        for item in db.latest_snapshot_items().map_err(|e| e.to_string())? {
            let Some((name, slug, subtype)) = self.resolve_row(&item.slug) else {
                continue;
            };
            if !self.has_item(&slug) {
                continue;
            }
            if names.contains(&name.to_lowercase()) {
                traded.insert(slug.clone());
            }
            let count = quantity(item.count, "Inventory quantity is invalid.")?;
            let leveled = quantity(item.leveled, "Untradeable quantity is invalid.")?;
            let key = owned_key(&slug, subtype.as_deref(), None);
            let row = rows.entry(key.clone()).or_insert_with(|| HeldRow {
                key,
                slug,
                subtype,
                rank: None,
                count: 0,
                leveled: 0,
                in_use: 0,
            });
            row.count = row
                .count
                .checked_add(count)
                .ok_or("Inventory quantity exceeds supported limits.")?;
            row.leveled = row.leveled.saturating_add(leveled);
        }
        for copies in db
            .latest_snapshot_ranks()
            .map_err(|e| e.to_string())?
            .unwrap_or_default()
        {
            let Some((name, slug)) = self.resolve(&copies.slug) else {
                continue;
            };
            if !self.has_item(&slug) {
                continue;
            }
            if names.contains(&name.to_lowercase()) {
                traded.insert(slug.clone());
            }
            let rank = u32::try_from(copies.rank).map_err(|_| "Inventory rank is invalid.")?;
            let count = quantity(copies.count, "Inventory quantity is invalid.")?;
            let in_use = quantity(copies.in_use, "Inventory quantity is invalid.")?;
            let key = owned_key(&slug, None, Some(rank));
            let row = rows.entry(key.clone()).or_insert_with(|| HeldRow {
                key,
                slug,
                subtype: None,
                rank: Some(rank),
                count: 0,
                leveled: 0,
                in_use: 0,
            });
            row.count = row
                .count
                .checked_add(count)
                .ok_or("Inventory quantity exceeds supported limits.")?;
            row.in_use = row.in_use.saturating_add(in_use.min(count));
        }
        Ok((rows.into_values().collect(), traded))
    }

    /// What holdings needs to know of a market item, `None` off the market.
    pub fn item_facts(&self, slug: &str) -> Option<market_domain::holdings::ItemFacts> {
        let entry = self.items.get(slug)?;
        Some(market_domain::holdings::ItemFacts {
            subtypes: entry.subtypes.clone(),
            priced_rank: entry
                .ranked
                .as_ref()
                .and_then(|tier| tier.get("rank"))
                .and_then(serde_json::Value::as_u64)
                .and_then(|rank| u32::try_from(rank).ok())
                .filter(|rank| *rank > 0),
        })
    }

    /// A set's recipe for holdings: whole, or the parts the market still
    /// names and why the rest does not resolve.
    pub fn holdings_recipe(&self, slug: &str) -> market_domain::holdings::Recipe {
        match self.set_recipe(slug) {
            Ok(parts) => market_domain::holdings::Recipe { parts, error: None },
            Err(error) => market_domain::holdings::Recipe {
                parts: self.known_recipe_parts(slug),
                error: Some(error),
            },
        }
    }

    pub fn session_quantities(&self, db: &Db) -> Result<BTreeMap<String, u32>, String> {
        self.sellable_inventory(db).map(|rows| {
            let mut quantities: BTreeMap<String, u32> = rows
                .into_iter()
                .map(|(slug, (_, count))| (slug, count))
                .collect();
            for (slug, parts) in self.session_recipes() {
                let count = parts
                    .iter()
                    .map(|(part, required)| quantities.get(part).copied().unwrap_or(0) / required)
                    .min()
                    .unwrap_or(0);
                quantities.insert(slug, count);
            }
            quantities
        })
    }

    pub(super) fn sellable_inventory(
        &self,
        db: &Db,
    ) -> Result<BTreeMap<String, (String, u32)>, String> {
        let protected =
            crate::services::trading::protection::ProtectionPlan::load(db)?.requirements(self)?;
        let reserve = i64::from(crate::services::trading::protection::reserve_copies(db)?);
        let traded = db.traded_names_since_scan().map_err(|e| e.to_string())?;
        let traded_parts = self.traded_set_parts(&traded)?;
        let mut owned = BTreeMap::<String, (String, i64, i64)>::new();
        for item in db.latest_snapshot_items().map_err(|e| e.to_string())? {
            let Some((name, slug)) = self.resolve(&item.slug) else {
                continue;
            };
            // The log has no rank identity. Require another scan for an item
            // given away since this snapshot instead of guessing which tier left.
            if traded.contains(&name.to_lowercase()) || traded_parts.contains(&slug) {
                continue;
            }
            let row = owned.entry(slug).or_insert((name, 0, 0));
            row.1 = row.1.saturating_add(item.count.max(0));
            row.2 = row.2.saturating_add(item.leveled.max(0));
        }
        Ok(owned
            .into_iter()
            .map(|(slug, (name, count, leveled))| {
                let keep = reserve.max(
                    leveled.saturating_add(i64::from(protected.get(&slug).copied().unwrap_or(0))),
                );
                let safe = sell_priority::sellable_qty(count, keep, leveled);
                (slug, (name, u32::try_from(safe).unwrap_or(0)))
            })
            .collect())
    }
}
