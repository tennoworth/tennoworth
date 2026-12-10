//! Statistics carried between sweeps, so a sweep refetches an item's
//! `/statistics` only when they are due, while its live book is read every
//! sweep.
//!
//! The policy is the one an offline replay validated against the observation corpus
//! (2026-09-16 to 2026-10-13, 317 sweeps): refresh on first sight, on an
//! unusable cached entry, when the item reappears after an absence, when the
//! last book actually fetched was empty, and when the cached entry's age
//! reaches the interval. It also refreshes an item whose
//! series is young (first traded within the week, fewer than seven traded
//! days) or that arrived in the catalogue within the week and has not traded
//! yet: a launch item's first fetch is otherwise its price for a day.
//! Everything else reuses the cache. Each trigger is
//! evidence a production run has before it fetches; a gate crossing that only
//! fresh statistics would reveal is not one.
//!
//! The file is written once, after a sweep completes, by atomic replacement.
//! A missing, unreadable or foreign file means an empty cache, which is a full
//! refresh: never a failed sweep.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::scrape::{StatsStage, YOUNG_SPAN_DAYS};

/// Bumped whenever an entry's meaning changes; a reader discards other formats.
pub const FORMAT: u32 = 1;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    /// `None` when the statistics payload was empty: an unusable entry that is
    /// refreshed on the next sweep.
    pub stage: Option<StatsStage>,
    /// UTC, `YYYY-MM-DDTHH:MM:SSZ`; an unreadable stamp counts as due.
    pub fetched_at: String,
    /// The last book this item's sweep fetched held no live orders, which
    /// contradicts statistics that made it eligible.
    pub empty_book: bool,
    /// When a sweep first met this item in a catalogue the cache already
    /// knew, so a new item can be told from one a fresh cache has never seen.
    /// Absent for every item a bootstrap fetched.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_seen: Option<String>,
}

impl Entry {
    /// A young series, or a new item that has not traded yet: either way the
    /// next sweep's statistics can differ from these by a whole day of trades.
    fn young(&self, now: Timestamp) -> bool {
        let Some(stage) = &self.stage else {
            return false;
        };
        let today = crate::clock::utc_day(market_domain::stamp::utc_date(now));
        if stage.first_traded_day.is_some() {
            return stage.is_young(today);
        }
        self.first_seen
            .as_deref()
            .and_then(crate::clock::parse_stamp)
            .is_some_and(|seen| {
                now.duration_since(seen) < market_domain::stamp::days(YOUNG_SPAN_DAYS)
            })
    }
}

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub struct Cache {
    pub format: u32,
    /// Slugs the last completed sweep attempted, to recognise a reappearance.
    pub present: BTreeSet<String>,
    pub entries: BTreeMap<String, Entry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Bootstrap,
    UnusableCache,
    Reappeared,
    EmptyBook,
    Young,
    Scheduled,
}

impl Reason {
    pub fn label(self) -> &'static str {
        match self {
            Reason::Bootstrap => "bootstrap",
            Reason::UnusableCache => "unusable_cache",
            Reason::Reappeared => "reappeared",
            Reason::EmptyBook => "empty_book",
            Reason::Young => "young",
            Reason::Scheduled => "scheduled",
        }
    }
}

impl Cache {
    pub fn empty() -> Self {
        Cache {
            format: FORMAT,
            ..Cache::default()
        }
    }

    /// Read the cache, or explain why it starts empty.
    pub fn load(path: &Path) -> (Self, Option<String>) {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return (
                    Cache::empty(),
                    Some("no statistics cache yet; refreshing every item".into()),
                )
            }
            Err(e) => {
                return (
                    Cache::empty(),
                    Some(format!(
                        "statistics cache unreadable ({e}); refreshing every item"
                    )),
                )
            }
        };
        match serde_json::from_str::<Cache>(&raw) {
            Ok(cache) if cache.format == FORMAT => (cache, None),
            Ok(cache) => (
                Cache::empty(),
                Some(format!(
                    "statistics cache format {} is not {FORMAT}; refreshing every item",
                    cache.format
                )),
            ),
            Err(e) => (
                Cache::empty(),
                Some(format!(
                    "statistics cache malformed ({e}); refreshing every item"
                )),
            ),
        }
    }

    /// Whether `slug` needs fresh statistics at `now`, and why. `None` reuses
    /// the cached entry.
    pub fn due(
        &self,
        slug: &str,
        now: Timestamp,
        interval: jiff::SignedDuration,
    ) -> Option<Reason> {
        let Some(entry) = self.entries.get(slug) else {
            return Some(Reason::Bootstrap);
        };
        if entry.stage.is_none() {
            Some(Reason::UnusableCache)
        } else if !self.present.contains(slug) {
            Some(Reason::Reappeared)
        } else if entry.empty_book {
            Some(Reason::EmptyBook)
        } else if entry.young(now) {
            Some(Reason::Young)
        } else if crate::clock::parse_stamp(&entry.fetched_at)
            .is_none_or(|fetched| now.duration_since(fetched) >= interval)
        {
            Some(Reason::Scheduled)
        } else {
            None
        }
    }

    /// Replace the file atomically. The caller only saves after a completed
    /// sweep, so a failed one leaves the previous cache in place.
    pub fn save(&self, path: &Path) -> Result<(), String> {
        if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
            std::fs::create_dir_all(parent).map_err(|e| format!("mkdir {parent:?}: {e}"))?;
        }
        let json =
            serde_json::to_string(self).map_err(|e| format!("serialize statistics cache: {e}"))?;
        atomic_file::write(path, json.as_bytes(), atomic_file::Access::Default)
            .map_err(|e| format!("write statistics cache {e}"))
    }
}

/// Parse an interval such as `6h`, `90m` or `1d`.
pub fn parse_interval(raw: &str) -> Result<jiff::SignedDuration, String> {
    let (number, unit) = raw.split_at(raw.find(|c: char| !c.is_ascii_digit()).unwrap_or(raw.len()));
    let n: i64 = number
        .parse()
        .map_err(|_| format!("invalid --stats-interval: {raw}"))?;
    let duration = match unit {
        "m" => jiff::SignedDuration::from_mins(n),
        "h" => jiff::SignedDuration::from_hours(n),
        "d" => market_domain::stamp::days(n),
        _ => {
            return Err(format!(
                "invalid --stats-interval unit in {raw}; use m, h or d"
            ))
        }
    };
    if n <= 0 {
        return Err(format!("--stats-interval must be positive: {raw}"));
    }
    Ok(duration)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stage() -> StatsStage {
        StatsStage {
            pick: None,
            volume_48h: 8.0,
            median_now: 26.0,
            median_90d: 25.0,
            medians_7d: vec![25.0, 26.0],
            donch_top_90d: 30.0,
            donch_bot_90d: 20.0,
            avg_price_48h: 26.0,
            vol_28d: 4.0,
            ranked: None,
            subtypes: vec![],
            traded_days: 30,
            first_traded_day: Some(0),
        }
    }
    fn at(hour: i64) -> Timestamp {
        Timestamp::UNIX_EPOCH + jiff::SignedDuration::from_hours(hour)
    }

    #[test]
    fn each_trigger_matches_the_validated_policy() {
        let six = jiff::SignedDuration::from_hours(6);
        let mut cache = Cache::empty();
        assert_eq!(cache.due("a", at(0), six), Some(Reason::Bootstrap));
        cache.present.insert("a".into());
        cache.entries.insert(
            "a".into(),
            Entry {
                stage: Some(stage()),
                fetched_at: crate::clock::iso_z(at(0)),
                empty_book: false,
                first_seen: None,
            },
        );
        assert_eq!(cache.due("a", at(2), six), None);
        assert_eq!(cache.due("a", at(4), six), None);
        assert_eq!(cache.due("a", at(6), six), Some(Reason::Scheduled));
        cache.entries.get_mut("a").unwrap().empty_book = true;
        assert_eq!(cache.due("a", at(2), six), Some(Reason::EmptyBook));
        cache.entries.get_mut("a").unwrap().empty_book = false;
        cache.present.clear();
        assert_eq!(cache.due("a", at(2), six), Some(Reason::Reappeared));
        cache.present.insert("a".into());
        cache.entries.get_mut("a").unwrap().fetched_at = "garbled".into();
        assert_eq!(cache.due("a", at(2), six), Some(Reason::Scheduled));
        cache.entries.get_mut("a").unwrap().stage = None;
        assert_eq!(cache.due("a", at(2), six), Some(Reason::UnusableCache));
    }

    #[test]
    fn a_young_series_or_a_new_untraded_item_refreshes_every_sweep() {
        let interval = jiff::SignedDuration::from_hours(24);
        let now = at(24 * 20);
        let today = 20;
        let entry = |traded_days, first_traded_day, first_seen: Option<i64>| Entry {
            stage: Some(StatsStage {
                traded_days,
                first_traded_day,
                ..stage()
            }),
            fetched_at: crate::clock::iso_z(now - jiff::SignedDuration::from_hours(3)),
            empty_book: false,
            first_seen: first_seen.map(|h| crate::clock::iso_z(at(h))),
        };
        let mut cache = Cache::empty();
        cache.present.insert("a".into());
        let mut due = |e: Entry| {
            cache.entries.insert("a".into(), e);
            cache.due("a", now, interval)
        };
        // Two traded days, the first yesterday: refetched three hours later.
        assert_eq!(due(entry(2, Some(today - 1), None)), Some(Reason::Young));
        // A week of trading is a series; so is a first trade weeks ago.
        assert_eq!(due(entry(7, Some(today - 6), None)), None);
        assert_eq!(due(entry(2, Some(today - 7), None)), None);
        // Untraded: young only while its arrival is under a week old.
        assert_eq!(due(entry(0, None, Some(24 * 15))), Some(Reason::Young));
        assert_eq!(due(entry(0, None, Some(24 * 13))), None);
        // Untraded and never seen arriving: an old quiet item, or a bootstrap.
        assert_eq!(due(entry(0, None, None)), None);
        // An entry cached before the fields existed reads as not young.
        let old: Entry = serde_json::from_value(serde_json::json!({
            "stage": {
                "pick": null, "volume_48h": 1.0, "median_now": 0.0, "median_90d": 0.0,
                "medians_7d": [], "donch_top_90d": 0.0, "donch_bot_90d": 0.0,
                "avg_price_48h": 9.0
            },
            "fetched_at": crate::clock::iso_z(now),
            "empty_book": false
        }))
        .unwrap();
        assert_eq!(due(old), None);
    }

    #[test]
    fn a_missing_or_foreign_file_starts_empty_and_a_saved_one_round_trips() {
        let dir = std::env::temp_dir().join(format!("wfm-stats-cache-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("state/stats-cache.json");
        let (cache, note) = Cache::load(&path);
        assert_eq!(cache, Cache::empty());
        assert!(note.unwrap().contains("no statistics cache"));

        let mut saved = Cache::empty();
        saved.present.insert("a".into());
        saved.entries.insert(
            "a".into(),
            Entry {
                stage: Some(stage()),
                fetched_at: crate::clock::iso_z(at(3)),
                empty_book: true,
                first_seen: Some(crate::clock::iso_z(at(1))),
            },
        );
        saved.save(&path).unwrap();
        assert_eq!(Cache::load(&path), (saved, None));

        std::fs::write(&path, "{not json").unwrap();
        assert!(Cache::load(&path).1.unwrap().contains("malformed"));
        std::fs::write(&path, r#"{"format":99,"present":[],"entries":{}}"#).unwrap();
        assert_eq!(Cache::load(&path).0, Cache::empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn intervals_parse_in_minutes_hours_and_days() {
        assert_eq!(
            parse_interval("6h").unwrap(),
            jiff::SignedDuration::from_hours(6)
        );
        assert_eq!(
            parse_interval("90m").unwrap(),
            jiff::SignedDuration::from_mins(90)
        );
        assert_eq!(parse_interval("1d").unwrap(), market_domain::stamp::days(1));
        for bad in ["", "h", "6", "6x", "0h", "-1h"] {
            assert!(parse_interval(bad).is_err(), "{bad}");
        }
    }
}
