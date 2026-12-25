//! The readers' `history.json` contract, shared by the producer's tests
//! (wfm-scrape `pipeline/history.rs`), the desktop cache (which refuses a
//! refresh that fails it, so a rejected body never replaces a good cached
//! copy) and the webview's `historyProblem` (frontend/src/domain/history.ts).
//! The cases are tests/fixtures/history/cases.json, which both languages read.

use std::collections::{BTreeMap, BTreeSet};

use jiff::civil::Date;
use serde::de::{DeserializeOwned, IgnoredAny};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use ts_rs::TS;

use crate::stamp;

/// The longest window a reader accepts, in days.
const MAX_DAYS: u64 = 4000;

/// The field that makes `doc` unusable, or `None` when it is a history
/// document: a real date window of 1..=4000 days, an RFC 3339
/// `generated_at`, an `items` object, a `through` inside the window and a
/// gap list of strings. Per-item series are checked where they are read.
pub fn history_problem(doc: &Value) -> Option<&'static str> {
    let iso_day = |v: &Value| {
        v.as_str()
            .filter(|s| s.len() == 10 && s.as_bytes().get(4) == Some(&b'-'))
            .and_then(|s| Date::strptime("%Y-%m-%d", s).ok())
    };
    let Some(o) = doc.as_object() else {
        return Some("document");
    };
    let Some(start) = o.get("start").and_then(iso_day) else {
        return Some("start");
    };
    // JSON has one number type: 365.0 is the integer 365, as it is to the
    // webview.
    let Some(days) = o
        .get("days")
        .and_then(Value::as_f64)
        .filter(|d| d.fract() == 0.0 && (1.0..=MAX_DAYS as f64).contains(d))
    else {
        return Some("days");
    };
    if o.get("generated_at")
        .and_then(Value::as_str)
        .and_then(stamp::parse_rfc3339)
        .is_none()
    {
        return Some("generated_at");
    }
    if !o.get("items").is_some_and(Value::is_object) {
        return Some("items");
    }
    match o.get("through") {
        None | Some(Value::Null) => {}
        Some(v) => {
            let end = start + stamp::days(days as i64 - 1);
            if !iso_day(v).is_some_and(|t| t >= start && t <= end) {
                return Some("through");
            }
        }
    }
    match o.get("missing_days") {
        None | Some(Value::Null) => None,
        Some(v) if v.as_array().is_some_and(|a| a.iter().all(Value::is_string)) => None,
        Some(_) => Some("missing_days"),
    }
}

/// A fetched `history.json`'s `generated_at`, when the body is a document
/// the readers accept.
pub fn validated_history_stamp(body: &str) -> Option<String> {
    let doc = read::<IgnoredAny>(body)?;
    doc.generated_at?.as_str().map(str::to_string)
}

/// The document's own fields, with each item's series read as `T`. The file is
/// ~10 MB and holds three million numbers, which as a [`Value`] take 240 MB,
/// so a reader names the part it wants.
#[derive(Deserialize)]
struct Document<T> {
    start: Option<Value>,
    days: Option<Value>,
    generated_at: Option<Value>,
    through: Option<Value>,
    missing_days: Option<Value>,
    items: Option<BTreeMap<String, T>>,
}

/// `None` for a body that is not a history document the readers accept.
fn read<T: DeserializeOwned>(body: &str) -> Option<Document<T>> {
    // A struct can also be read from an array, which is no document.
    if !body.trim_start().starts_with('{') {
        return None;
    }
    let doc: Document<T> = serde_json::from_str(body).ok()?;
    let outline = json!({
        "start": doc.start, "days": doc.days, "generated_at": doc.generated_at,
        "through": doc.through, "missing_days": doc.missing_days,
        "items": doc.items.is_some().then(|| json!({})),
    });
    history_problem(&outline).is_none().then_some(doc)
}

/// The start date and daily medians of the items `market`'s prime calendar
/// dates, in the shape the advisor reads: it looks at no other item's history.
/// `None` for a body that is not a history document.
pub fn dated_medians(body: &str, market: &Value) -> Option<Value> {
    #[derive(Deserialize)]
    struct Series {
        median: Vec<Option<f64>>,
    }
    let doc = read::<Series>(body)?;
    let mut items = doc.items?;
    let dated: BTreeSet<String> = crate::advisor::dated_slugs(market, items.keys());
    items.retain(|slug, _| dated.contains(slug));
    let medians: serde_json::Map<String, Value> = items
        .into_iter()
        .map(|(slug, series)| (slug, json!({ "median": series.median })))
        .collect();
    // The window ends on the last day held, so a file that does not name that
    // day still says how old it is.
    let through = doc.through.filter(|day| !day.is_null()).or_else(|| {
        let start = Date::strptime("%Y-%m-%d", doc.start.as_ref()?.as_str()?).ok()?;
        let end = start + stamp::days(doc.days.as_ref()?.as_f64()? as i64 - 1);
        Some(end.to_string().into())
    });
    Some(json!({ "start": doc.start, "through": through, "items": medians }))
}

/// The fields of a snapshot item that say how WFM tiers it.
#[derive(Debug, Clone, Default, Deserialize, Serialize, TS)]
pub struct TierFacts {
    #[serde(default)]
    pub tags: Vec<String>,
    /// The variants the snapshot prices apart.
    #[serde(default)]
    pub subtypes: Vec<String>,
}

/// Whether `history.json` holds this item as an untiered series, the only
/// kind the hosted item page shows beside the snapshot's own price. The
/// producer narrows an item WFM trades in subtypes to one tier and labels the
/// series with it: a relic's intact refinement, a fish's commonest size, the
/// blueprint of an item also sold crafted, an unrevealed riven. The snapshot
/// names those by the relic or fish tag (a fish that trades in one size lists
/// no subtypes) or by the variants it prices apart. The cases in
/// tests/fixtures/history/untiered.json are items of the published files.
pub fn untiered_history(item: &TierFacts) -> bool {
    item.subtypes.is_empty() && !item.tags.iter().any(|tag| tag == "relic" || tag == "fish")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn untiered_items_are_the_shared_cases() {
        let cases: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/history/untiered.json"
        ))
        .unwrap();
        for case in cases.as_array().unwrap() {
            let item: TierFacts = serde_json::from_value(case["item"].clone()).unwrap();
            assert_eq!(
                untiered_history(&item),
                case["untiered"].as_bool().unwrap(),
                "{}",
                case["name"]
            );
        }
    }

    #[test]
    fn the_contract_is_the_shared_one() {
        let cases: Value =
            serde_json::from_str(include_str!("../../../tests/fixtures/history/cases.json"))
                .unwrap();
        for case in cases.as_array().unwrap() {
            assert_eq!(
                history_problem(&case["body"]).is_none(),
                case["valid"].as_bool().unwrap(),
                "{}",
                case["name"]
            );
            let body = case["body"].to_string();
            assert_eq!(
                validated_history_stamp(&body).is_some(),
                case["valid"].as_bool().unwrap(),
                "{}",
                case["name"]
            );
        }
    }
}
