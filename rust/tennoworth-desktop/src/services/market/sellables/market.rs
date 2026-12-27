use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use market_domain::scoring::UsageIndex;

use crate::services::market::cache::MarketCache;

use super::{MarketData, BUNDLED_MARKET};

/// Whether a snapshot stamped `candidate` is strictly older than the
/// compiled-in bundle.
///
/// The cache has already passed the market contract, so its stamp is readable;
/// an unreadable bundle stamp answers false, because a snapshot we cannot place
/// in time is not evidence that the cache is older.
fn stamp_older_than_bundle(candidate: Option<&str>) -> bool {
    static BUNDLED_AT: std::sync::OnceLock<Option<jiff::Timestamp>> = std::sync::OnceLock::new();
    let bundled = *BUNDLED_AT.get_or_init(|| {
        let bundle = serde_json::from_str::<MarketData>(BUNDLED_MARKET).ok()?;
        market_domain::stamp::parse_rfc3339(bundle.updated_at.as_deref()?)
    });
    match (
        candidate.and_then(market_domain::stamp::parse_rfc3339),
        bundled,
    ) {
        (Some(candidate), Some(bundle)) => candidate < bundle,
        _ => false,
    }
}

impl MarketData {
    /// Load the freshest market we hold: the app-data cache (last known-good from
    /// tennoworth.app) when it is at least as fresh as the compile-time bundle,
    /// else the bundle.
    ///
    /// "Freshest", not "cached": the bundle ships with each release, so a user
    /// who upgraded while holding a cache written before a rollback has a cache
    /// that is older than the bundle they just installed. Preferring the cache
    /// unconditionally would pin every native consumer to the rolled-back
    /// snapshot even though a newer one is compiled in.
    ///
    /// Shared: the cache keeps one parsed copy until `market.json` changes.
    pub fn load(cache: &MarketCache) -> Arc<MarketData> {
        cache.parsed_market(|body| {
            let cached = body.and_then(|body| serde_json::from_str::<MarketData>(&body).ok());
            match cached {
                Some(m) if !stamp_older_than_bundle(m.updated_at.as_deref()) => m,
                _ => Self::bundled(),
            }
        })
    }

    /// The snapshot the page starts from, and remembered as handed to it. `None`
    /// leaves the page on the bundled copy it can always load, including when
    /// the cache is older than that bundle: the tray ranks on the bundle then.
    pub fn hand_to_page(cache: &MarketCache) -> Option<String> {
        #[derive(serde::Deserialize)]
        struct Stamped {
            updated_at: Option<String>,
        }
        let body = cache.cached()?;
        let stamp = serde_json::from_str::<Stamped>(&body).ok()?.updated_at;
        if stamp_older_than_bundle(stamp.as_deref()) {
            return None;
        }
        cache.hand_over(&body);
        Some(body)
    }

    /// The raw snapshot the calendar advisor reads: the app-data cache, else
    /// the compile-time bundle. `None` when neither has an `items` map, so a
    /// malformed snapshot is never joined against the inventory.
    pub fn raw(cache: &MarketCache) -> Option<serde_json::Value> {
        cache
            .cached_market_value()
            .filter(|raw| !stamp_older_than_bundle(raw.get("updated_at").and_then(|v| v.as_str())))
            .or_else(Self::bundled_value)
            .filter(|raw| raw.get("items").is_some_and(serde_json::Value::is_object))
    }

    pub(super) fn bundled_value() -> Option<serde_json::Value> {
        serde_json::from_str(BUNDLED_MARKET).ok()
    }

    /// The sets a trade can be read as, the same way the Ledger reads them.
    pub fn ledger_sets(&self) -> Vec<market_domain::ledger::LedgerSet> {
        use market_domain::ledger::{LedgerSetsRequest, SetRecipe, SetRecipePart};
        market_domain::ledger::ledger_sets(&LedgerSetsRequest {
            catalog: self.catalog.clone(),
            set_to_parts: self
                .set_to_parts
                .iter()
                .map(|(slug, set)| {
                    let parts = set
                        .parts
                        .iter()
                        .map(|part| SetRecipePart {
                            slug: part.slug.clone(),
                            component_name: part.component_name.clone(),
                            quantity: part.quantity.map(f64::from),
                        })
                        .collect();
                    (
                        slug.clone(),
                        SetRecipe {
                            name: set.name.clone(),
                            parts,
                        },
                    )
                })
                .collect(),
        })
    }

    /// The slug a price report may name for a traded item, and whether the
    /// item has ranks or subtypes. None for names the catalog does not know,
    /// items without a market row, and rivens, whose price depends on stats
    /// the trade line does not carry.
    pub fn report_item(&self, name: &str) -> Option<(String, bool)> {
        // The snapshot does not carry WFM's max rank or subtypes, so these tags
        // stand in for them. Erring toward tiered only labels a price "rank
        // unknown"; erring the other way would mix ranks into one price.
        const TIERED: [&str; 5] = [
            "mod",
            "arcane_enhancement",
            "relic",
            "fish",
            "ayatan_sculpture",
        ];
        const UNREPORTED: [&str; 2] = ["riven_mod", "veiled_riven"];
        let slug = self.catalog.get(&name.trim().to_lowercase())?;
        let tags = &self.items.get(slug)?.tags;
        if tags.iter().any(|t| UNREPORTED.contains(&t.as_str())) {
            return None;
        }
        Some((
            slug.clone(),
            tags.iter().any(|t| TIERED.contains(&t.as_str())),
        ))
    }

    /// The rivens a raw inventory holds whose weapon this market knows, with
    /// their roll verdicts.
    pub fn held_rivens(
        &self,
        inventory: &serde_json::Value,
    ) -> Vec<market_domain::rivens::sold::HeldRiven> {
        self.rivens
            .as_ref()
            .map(|refs| market_domain::rivens::sold::held_rivens(inventory, refs))
            .unwrap_or_default()
    }

    #[cfg(test)]
    pub(crate) fn items_named(&self, slug: &str) -> bool {
        self.items.contains_key(slug)
    }

    pub(super) fn bundled() -> MarketData {
        serde_json::from_str(BUNDLED_MARKET).unwrap_or(MarketData {
            updated_at: None,
            items: HashMap::new(),
            catalog: HashMap::new(),
            path_to_info: HashMap::new(),
            usage: BTreeMap::new(),
            set_to_parts: HashMap::new(),
            relic_rewards: HashMap::new(),
            reward_names: HashMap::new(),
            rivens: None,
            released: BTreeMap::new(),
        })
    }

    /// The usage index the tray scores with: market-domain's, so a part's
    /// usage reads the same in the tray as in the Sell table.
    pub(super) fn usage_index(&self) -> UsageIndex<'_> {
        UsageIndex::from_sets(
            &self.usage,
            self.set_to_parts.iter().map(|(parent, set)| {
                (
                    parent.as_str(),
                    set.parts.iter().map(|part| part.slug.as_str()),
                )
            }),
            &self.released,
        )
    }
}
