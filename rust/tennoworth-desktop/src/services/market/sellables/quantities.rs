use std::collections::BTreeMap;

use crate::persistence::Db;

use super::MarketData;

/// The lowercased names of the items given in the trades since the latest
/// scan ([`Db::trades_since_scan`]), without the rank the game prints after a
/// mod or arcane.
fn given_since_scan(db: &Db) -> Result<std::collections::BTreeSet<String>, String> {
    let Some(id) = db.latest_snapshot_id().map_err(|e| e.to_string())? else {
        return Ok(Default::default());
    };
    Ok(db
        .trades_since_scan(id)
        .map_err(|e| e.to_string())?
        .iter()
        .flat_map(|trade| &trade.items)
        .filter(|item| item.direction == "given" && item.qty > 0)
        .map(|item| {
            crate::services::trading::trades::split_rank(&item.name)
                .0
                .to_lowercase()
        })
        .collect())
}

/// The copies one trade line moved, added at `rank`, or among the copies
/// named without one.
fn add_copies(
    moved: &mut BTreeMap<String, market_domain::holdings::TradedCopies>,
    slug: &str,
    rank: Option<u64>,
    copies: u32,
) {
    let entry = moved.entry(slug.to_owned()).or_default();
    let slot = match rank.and_then(|rank| u32::try_from(rank).ok()) {
        Some(rank) => entry.ranks.entry(rank).or_default(),
        None => &mut entry.copies,
    };
    *slot = slot.saturating_add(copies);
}

impl MarketData {
    /// The slug a trade line's item name (without the rank the game prints)
    /// stands for: a scanned row's, else the catalogue's, else a set's.
    fn traded_slug(&self, rows: &BTreeMap<String, String>, name: &str) -> Option<String> {
        let lower = name.to_lowercase();
        rows.get(&lower)
            .or_else(|| self.catalog.get(&lower))
            .cloned()
            .or_else(|| {
                self.set_to_parts
                    .iter()
                    .find(|(_, set)| {
                        let set = set.name.to_lowercase();
                        lower == set || lower == format!("{set} set")
                    })
                    .map(|(slug, _)| slug.clone())
            })
    }

    /// What the trades since the latest scan moved (`Db::trades_since_scan`),
    /// as holdings reads them. `rows` names each scanned row's slug by its
    /// lowercased display name. A line waiting for the scan goes to
    /// `settling` only when `scan_settles`: the next scan is coming and will
    /// adjust its listing.
    pub(crate) fn trade_window(
        &self,
        db: &Db,
        rows: &BTreeMap<String, String>,
        scan_settles: bool,
    ) -> Result<market_domain::holdings::TradeWindow, String> {
        use crate::persistence::LineOutcome;
        let mut window = market_domain::holdings::TradeWindow::default();
        let Some(id) = db.latest_snapshot_id().map_err(|e| e.to_string())? else {
            return Ok(window);
        };
        let trades = db.trades_since_scan(id).map_err(|e| e.to_string())?;
        for (item, outcome) in trades.iter().flat_map(crate::persistence::TradeRow::lines) {
            if item.qty <= 0 {
                continue;
            }
            let (base, logged) = crate::services::trading::trades::split_rank(&item.name);
            let Some(slug) = self.traded_slug(rows, base) else {
                // An item given that nothing names cannot add copies to any
                // listing; one received may be any item.
                window.unnamed |= item.direction == "received";
                continue;
            };
            match item.direction.as_str() {
                "received" => {
                    if self.set_to_parts.contains_key(&slug) {
                        window
                            .received
                            .extend(self.known_recipe_parts(&slug).into_keys());
                    }
                    window.received.insert(slug);
                }
                "given" => {
                    let copies = u32::try_from(item.qty).unwrap_or(u32::MAX);
                    let moved = if scan_settles && outcome == Some(LineOutcome::AwaitsScan) {
                        &mut window.settling
                    } else {
                        &mut window.given
                    };
                    add_copies(
                        moved,
                        &slug,
                        outcome.and_then(LineOutcome::rank).or(logged),
                        copies,
                    );
                    if self.set_to_parts.contains_key(&slug) {
                        for (part, count) in self.set_recipe(&slug)? {
                            add_copies(moved, &part, None, copies.saturating_mul(count));
                        }
                    }
                }
                _ => {}
            }
        }
        Ok(window)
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
    /// since the scan. `None` when the snapshot
    /// predates ranked rows, so its ranked copies are unknown.
    #[allow(clippy::type_complexity, reason = "slug → rank → (owned, unavailable)")]
    pub fn owned_ranked_quantities(
        &self,
        db: &Db,
    ) -> Result<Option<BTreeMap<String, BTreeMap<u32, (u32, u32)>>>, String> {
        let Some(ranks) = db.latest_snapshot_ranks().map_err(|e| e.to_string())? else {
            return Ok(None);
        };
        let traded = given_since_scan(db)?;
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

    /// Unranked copies in the latest snapshot: slug → (owned, leveled).
    /// Leveled copies carry XP and cannot be traded; trades since the scan
    /// are left to the caller.
    pub fn owned_quantities(&self, db: &Db) -> Result<BTreeMap<String, (u32, u32)>, String> {
        let mut owned = BTreeMap::<String, (u32, u32)>::new();
        for item in db.latest_snapshot_items().map_err(|e| e.to_string())? {
            let Some((_, slug)) = self.resolve(&item.slug) else {
                continue;
            };
            if !self.has_item(&slug) || slug.ends_with("_set") || slug.ends_with("_relic") {
                continue;
            }
            let row = owned.entry(slug).or_default();
            let count = u32::try_from(item.count).map_err(|_| "Inventory quantity is invalid.")?;
            let leveled =
                u32::try_from(item.leveled).map_err(|_| "Untradeable quantity is invalid.")?;
            row.0 = row
                .0
                .checked_add(count)
                .ok_or("Inventory quantity exceeds supported limits.")?;
            row.1 = row.1.saturating_add(leveled.min(count));
        }
        Ok(owned)
    }
    /// The latest snapshot's market rows, keyed as the webview keys them
    /// (`owned_key`), with what the trades since the scan moved. A fish's
    /// sizes and a relic's refinements are rows of their own; ranked copies
    /// are rows by rank.
    pub fn held_rows(
        &self,
        db: &Db,
    ) -> Result<
        (
            Vec<market_domain::holdings::HeldRow>,
            market_domain::holdings::TradeWindow,
        ),
        String,
    > {
        use market_domain::holdings::HeldRow;
        use market_domain::inventory::owned_key;
        let mut names = BTreeMap::<String, String>::new();
        let mut rows = BTreeMap::<String, HeldRow>::new();
        let quantity = |value: i64, error: &str| u32::try_from(value).map_err(|_| error.to_owned());
        for item in db.latest_snapshot_items().map_err(|e| e.to_string())? {
            // A relic's refinement is its own row, never listable from it but
            // counted for the verdict on a listing of that refinement.
            let relic = market_domain::inventory::resolve_path(&item.slug, self)
                .filter(|resolved| resolved.slug.ends_with("_relic") && resolved.subtype.is_some())
                .map(|resolved| (resolved.name, resolved.slug, resolved.subtype));
            let Some((name, slug, subtype)) = relic.or_else(|| self.resolve_row(&item.slug)) else {
                continue;
            };
            if !self.has_item(&slug) {
                continue;
            }
            names.insert(name.to_lowercase(), slug.clone());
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
            names.insert(name.to_lowercase(), slug.clone());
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
        let window = self.trade_window(db, &names, false)?;
        Ok((rows.into_values().collect(), window))
    }

    /// What holdings needs to know of each of `slugs` on the market; a slug
    /// off the market is left out.
    pub fn item_facts<'a>(
        &self,
        slugs: impl IntoIterator<Item = &'a str>,
    ) -> BTreeMap<String, market_domain::holdings::ItemFacts> {
        let named: std::collections::HashSet<&str> = self
            .path_to_info
            .values()
            .map(|info| info.slug.as_str())
            .collect();
        slugs
            .into_iter()
            .filter_map(|slug| {
                let entry = self.items.get(slug)?;
                let mut facts = market_domain::holdings::ItemFacts::from_snapshot(
                    entry.subtypes.clone(),
                    entry.ranked.as_ref(),
                );
                facts.ranked |= market_domain::inventory::ranked_tags(&entry.tags);
                facts.scanned = market_domain::inventory::scan_reads(&entry.tags);
                facts.named = named.contains(slug);
                Some((slug.to_owned(), facts))
            })
            .collect()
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

    /// Native holdings for the latest scan, read with `orders` when the caller
    /// has them. A crafting goal that no longer resolves keeps the parts it
    /// still names, as Sell's guidance does, rather than failing.
    pub fn latest_holdings(
        &self,
        db: &Db,
        orders: Option<Vec<market_domain::holdings::Listing>>,
    ) -> Result<market_domain::holdings::Holdings, String> {
        use market_domain::holdings::Scan;
        let plan = crate::services::trading::protection::ProtectionPlan::load(db)?;
        let scan = if db.list_snapshots(1).map_err(|e| e.to_string())?.is_empty() {
            Scan::Missing
        } else {
            Scan::Latest
        };
        let input = crate::services::trading::protection::holdings_input(
            db,
            self,
            &plan,
            self.held_rows(db)?,
            orders.ok_or_else(|| "Current orders are unavailable.".to_owned()),
            scan,
            &[],
        )?;
        Ok(market_domain::holdings::holdings(&input))
    }

    /// Each unranked item's copies by native holdings, a fish's sizes
    /// together: `copies` picks a row's figure.
    pub(super) fn holdings_by_slug(
        held: &market_domain::holdings::Holdings,
        copies: impl Fn(&market_domain::holdings::RowHolding) -> Option<u32>,
    ) -> BTreeMap<String, u32> {
        let mut out = BTreeMap::<String, u32>::new();
        for row in held.rows.values().filter(|row| {
            row.rank.is_none() && row.identity == market_domain::holdings::Identity::Listable
        }) {
            let count = out.entry(row.slug.clone()).or_default();
            *count = count.saturating_add(copies(row).unwrap_or(0));
        }
        out.retain(|_, count| *count > 0);
        out
    }

    /// A Trade Session's copies of each item and of each set its recipes
    /// name (`market_domain::trade_session::session_copies`), read with
    /// `orders` when they are known and whole. The planner and the send
    /// check both cap a send with these, so a plan made while the orders
    /// were unread is held to the estimate it was made from.
    pub fn session_caps(
        &self,
        db: &Db,
        orders: Option<&market_domain::orders::OwnSellBook>,
    ) -> Result<BTreeMap<String, market_domain::trade_session::SessionCopies>, String> {
        use market_domain::holdings::Scan;
        let plan = crate::services::trading::protection::ProtectionPlan::load(db)?;
        let scan = if db.list_snapshots(1).map_err(|e| e.to_string())?.is_empty() {
            Scan::Missing
        } else {
            Scan::Latest
        };
        let recipes = self.session_recipes();
        let slugs: Vec<&str> = recipes.keys().map(String::as_str).collect();
        let input = crate::services::trading::protection::holdings_input(
            db,
            self,
            &plan,
            self.held_rows(db)?,
            orders
                .ok_or_else(|| "Current orders are unavailable.".to_owned())
                .and_then(market_domain::orders::OwnSellBook::holdings),
            scan,
            &slugs,
        )?;
        let lots = orders
            .iter()
            .flat_map(|book| &book.orders)
            .filter(|order| order.rank.unwrap_or(0) == 0 && order.subtype.is_none())
            .map(|order| {
                (
                    order.slug.clone(),
                    market_domain::trade_session::LiveLot {
                        per_trade: order.per_trade,
                        visible: order.visible,
                    },
                )
            })
            .collect();
        Ok(market_domain::trade_session::session_copies(
            &input, &lots, &recipes,
        ))
    }

    /// The display name of each item in the latest scan, by slug.
    pub(super) fn scanned_names(&self, db: &Db) -> Result<BTreeMap<String, String>, String> {
        Ok(db
            .latest_snapshot_items()
            .map_err(|e| e.to_string())?
            .into_iter()
            .filter_map(|item| self.resolve(&item.slug))
            .map(|(name, slug)| (slug, name))
            .collect())
    }
}
