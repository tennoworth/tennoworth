use std::collections::HashMap;
use std::sync::OnceLock;

use market_domain::inventory::{resolve_path, CatalogItem, PathTables};

use super::{MarketData, BUNDLED_CATALOG};

/// The bundled catalog (DE path → name, category), parsed once: it is
/// compile-time data. A parse failure leaves it empty; `path_to_info` still
/// resolves the pre-baked parts.
fn bundled_catalog() -> &'static HashMap<String, CatalogItem> {
    static CATALOG: OnceLock<HashMap<String, CatalogItem>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str::<Vec<(String, CatalogItem)>>(BUNDLED_CATALOG)
            .unwrap_or_default()
            .into_iter()
            .collect()
    })
}

impl PathTables for MarketData {
    fn path_info(&self, path: &str) -> Option<(&str, &str, Option<&str>)> {
        self.path_to_info
            .get(path)
            .map(|info| (info.name.as_str(), info.slug.as_str(), None))
    }
    fn catalog_entry(&self, path: &str) -> Option<(&str, Option<&str>)> {
        bundled_catalog()
            .get(path)
            .map(|info| (info.name.as_str(), info.category.as_deref()))
    }
    fn slug_for(&self, lower_name: &str) -> Option<&str> {
        self.catalog.get(lower_name).map(String::as_str)
    }
    fn subtypes(&self, slug: &str) -> Option<&[String]> {
        self.items
            .get(slug)
            .map(|entry| entry.subtypes.as_slice())
            .filter(|subtypes| !subtypes.is_empty())
    }
}

impl MarketData {
    /// Resolve a DE item path to `(display name, WFM slug)` with the same rules
    /// as the webview's inventory table. Refined relics are left out: the tray,
    /// trade sessions and overlay count by slug alone, and a relic slug without
    /// its refinement would merge four different items. A fish's sizes count
    /// under the fish.
    pub(super) fn resolve(&self, path: &str) -> Option<(String, String)> {
        self.resolve_row(path).map(|(name, slug, _)| (name, slug))
    }

    /// [`Self::resolve`] with the variant priced apart (a fish's size) the
    /// path is, so a row keys as the webview's does.
    pub(super) fn resolve_row(&self, path: &str) -> Option<(String, String, Option<String>)> {
        resolve_path(path, self)
            .filter(|resolved| {
                resolved
                    .subtype
                    .as_deref()
                    .is_none_or(|subtype| self.prices_variant(&resolved.slug, subtype))
            })
            .map(|resolved| (resolved.name, resolved.slug, resolved.subtype))
    }
}
