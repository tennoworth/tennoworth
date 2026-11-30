//! Item text for the picture viewer: an item's description, its effect at
//! the highest rank and, for a mod, every rank with its capacity cost, from the host's `item-text.json` (written by
//! `tennoworth-pipeline art` from warframestat). Fetched from tennoworth.app,
//! kept on disk and in memory, and refreshed at most daily, exactly like the
//! picture index; offline it answers from the last copy on disk. Any failure is
//! no text, never an error.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use super::art::valid_slug;

const TEXT_FILE: &str = "item-text.json";
const MAX_TEXT: usize = 8 * 1024 * 1024;
/// The host rewrites the file once a day; asking more often finds nothing new.
const FRESH: Duration = Duration::from_secs(24 * 3600);
/// After a failed fetch, wait this long before asking again.
const RETRY: Duration = Duration::from_secs(3600);

/// What the picture viewer shows under an item's picture.
#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "camelCase")]
pub struct ItemText {
    /// The in-game description, plain text; paragraphs are separated by a
    /// blank line.
    pub description: Option<String>,
    /// The effect lines at the highest rank (a mod's or arcane's maxed stats).
    pub stats: Vec<String>,
    /// The effect lines at every rank, rank 0 first; empty unless the item has
    /// more than one rank. A rank may have no lines.
    pub ranks: Vec<Vec<String>>,
    /// Mod capacity at rank 0: the cost at rank `r` is `drain + r`. Negative
    /// for auras and stances, which add capacity instead, `|drain| + r` of it.
    pub drain: Option<i32>,
}

pub struct TextStore {
    dir: PathBuf,
    base: String,
    texts: Mutex<Option<(Instant, HashMap<String, ItemText>)>>,
}

impl TextStore {
    pub fn new(dir: PathBuf) -> Self {
        TextStore {
            dir,
            base: super::art::base(),
            texts: Mutex::new(None),
        }
    }

    /// The text for `slug`, or `None` when the host has none.
    pub fn text(&self, slug: &str) -> Option<ItemText> {
        if !valid_slug(slug) {
            return None;
        }
        let mut guard = self.texts.lock().ok()?;
        let due = guard
            .as_ref()
            .is_none_or(|(next, _)| Instant::now() >= *next);
        if due {
            let fetched = self
                .fetch()
                .and_then(|body| parse(&body).map(|map| (body, map)));
            *guard = Some(match fetched {
                Some((body, map)) => {
                    if std::fs::create_dir_all(&self.dir).is_ok() {
                        let _ = super::cache::write_atomic(&self.dir.join(TEXT_FILE), &body);
                    }
                    (Instant::now() + FRESH, map)
                }
                None => {
                    // Keep what we had; offline on first use, read the last copy on disk.
                    let held = guard.take().map(|(_, map)| map).or_else(|| {
                        std::fs::read(self.dir.join(TEXT_FILE))
                            .ok()
                            .and_then(|b| parse(&b))
                    });
                    (Instant::now() + RETRY, held.unwrap_or_default())
                }
            });
        }
        guard.as_ref()?.1.get(slug).cloned()
    }

    fn fetch(&self) -> Option<Vec<u8>> {
        use std::io::Read;
        let client = super::cache::artifact_client()?;
        let resp = client
            .get(format!("{}/{TEXT_FILE}", self.base))
            .send()
            .ok()?;
        if !resp.status().is_success() {
            return None;
        }
        let mut raw = Vec::new();
        resp.take(MAX_TEXT as u64 + 1).read_to_end(&mut raw).ok()?;
        (raw.len() <= MAX_TEXT).then_some(raw)
    }

    #[cfg(test)]
    fn offline(dir: PathBuf) -> Self {
        TextStore {
            dir,
            base: "http://127.0.0.1:9".into(),
            texts: Mutex::new(None),
        }
    }
}

/// The `items` map, keeping only plain slugs with some text; `None` when the
/// body is not an item-text file at all.
fn parse(body: &[u8]) -> Option<HashMap<String, ItemText>> {
    let doc: serde_json::Value = serde_json::from_slice(body).ok()?;
    let items = doc.get("items")?.as_object()?;
    Some(
        items
            .iter()
            .filter(|(slug, _)| valid_slug(slug))
            .filter_map(|(slug, entry)| {
                let text = ItemText {
                    description: entry
                        .get("description")
                        .and_then(|d| d.as_str())
                        .filter(|d| !d.is_empty())
                        .map(str::to_string),
                    stats: entry
                        .get("stats")
                        .and_then(|s| s.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|s| s.as_str())
                        .filter(|s| !s.is_empty())
                        .map(str::to_string)
                        .collect(),
                    ranks: entry
                        .get("ranks")
                        .and_then(|r| r.as_array())
                        .into_iter()
                        .flatten()
                        .map(|rank| {
                            rank.as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(|s| s.as_str())
                                .map(str::to_string)
                                .collect()
                        })
                        .collect(),
                    drain: entry
                        .get("drain")
                        .and_then(|d| d.as_i64())
                        .and_then(|d| i32::try_from(d).ok()),
                };
                (text.description.is_some() || !text.stats.is_empty()).then(|| (slug.clone(), text))
            })
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const BODY: &[u8] = br#"{"updated_at":"2026-11-30T00:00:00Z","items":{
        "necrophagic_vigor":{"stats":["+20% for every 20 Health drained.",7,""]},
        "primed_flow":{"stats":["+185% Energy Max"],"ranks":[["+15% Energy Max"],[],["+185% Energy Max"]],"drain":4},
        "physique":{"stats":["+18% Health"],"drain":-2,"ranks":"odd"},
        "ash_prime_set":{"description":"Distraction and subterfuge."},
        "Bad Slug":{"description":"x"},
        "../escape":{"description":"x"},
        "empty":{"description":"","stats":[]},
        "odd":"not an object"}}"#;

    fn temp_dir() -> PathBuf {
        static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!("tw-text-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&p);
        std::fs::create_dir_all(&p).unwrap();
        p
    }

    #[test]
    fn the_file_keeps_plain_slugs_with_text() {
        let map = parse(BODY).unwrap();
        let mut slugs: Vec<&str> = map.keys().map(String::as_str).collect();
        slugs.sort();
        assert_eq!(
            slugs,
            [
                "ash_prime_set",
                "necrophagic_vigor",
                "physique",
                "primed_flow"
            ]
        );
        assert_eq!(
            map["necrophagic_vigor"],
            ItemText {
                stats: vec!["+20% for every 20 Health drained.".into()],
                ..ItemText::default()
            },
            "a file from before ranks and drain still reads"
        );
        assert_eq!(
            map["primed_flow"].ranks,
            [
                vec!["+15% Energy Max".to_string()],
                vec![],
                vec!["+185% Energy Max".to_string()]
            ]
        );
        assert_eq!(map["primed_flow"].drain, Some(4));
        assert_eq!(
            (map["physique"].ranks.len(), map["physique"].drain),
            (0, Some(-2))
        );
        assert_eq!(
            map["ash_prime_set"].description.as_deref(),
            Some("Distraction and subterfuge.")
        );
        assert!(parse(b"[]").is_none());
        assert!(parse(b"not json").is_none());
        assert!(parse(br#"{"updated_at":"x"}"#).is_none());
    }

    #[test]
    fn offline_the_last_copy_on_disk_answers() {
        let dir = temp_dir();
        std::fs::write(dir.join(TEXT_FILE), BODY).unwrap();
        let store = TextStore::offline(dir.clone());
        assert_eq!(
            store.text("ash_prime_set").and_then(|t| t.description),
            Some("Distraction and subterfuge.".to_string())
        );
        assert_eq!(store.text("no_such_item"), None);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_malformed_slug_is_never_looked_up() {
        let dir = temp_dir();
        std::fs::write(dir.join(TEXT_FILE), BODY).unwrap();
        let store = TextStore::offline(dir.clone());
        for slug in [
            "",
            "Bad Slug",
            "../escape",
            "ash_prime_set/../x",
            "ASH_PRIME_SET",
        ] {
            assert_eq!(store.text(slug), None, "{slug:?}");
        }
        assert!(
            store.texts.lock().unwrap().is_none(),
            "a refused slug costs no fetch"
        );
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn with_nothing_cached_and_no_network_there_is_no_text() {
        let dir = temp_dir();
        let store = TextStore::offline(dir.join("missing"));
        assert_eq!(store.text("ash_prime_set"), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
