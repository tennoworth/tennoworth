//! Strict RFC 3339 instants, the form every snapshot `updated_at` and market
//! stamp takes. jiff's own `Timestamp` parser accepts the wider ISO 8601 /
//! RFC 9557 family (`+0530`, `+05`, `,5`, `[Europe/Paris]`), which would let a
//! malformed snapshot pass the market contract, so the shape is checked here
//! before jiff reads the value.

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

/// `YYYY-MM-DD`, a `T`, `t` or space, `HH:MM:SS`, an optional fraction, then
/// `Z`, `z` or `±HH:MM`. Fraction digits past nanoseconds are dropped.
pub fn parse_rfc3339(s: &str) -> Option<Timestamp> {
    let b = s.as_bytes();
    let digits = |from: usize, to: usize| {
        b.get(from..to)
            .is_some_and(|d| d.iter().all(u8::is_ascii_digit))
    };
    let at = |i: usize, c: &[u8]| b.get(i).is_some_and(|x| c.contains(x));
    let shape = digits(0, 4)
        && at(4, b"-")
        && digits(5, 7)
        && at(7, b"-")
        && digits(8, 10)
        && at(10, b"Tt ")
        && digits(11, 13)
        && at(13, b":")
        && digits(14, 16)
        && at(16, b":")
        && digits(17, 19);
    if !shape {
        return None;
    }
    let mut end = 19;
    let mut fraction = "";
    if at(19, b".") {
        end = 20
            + b.get(20..)?
                .iter()
                .take_while(|c| c.is_ascii_digit())
                .count();
        if end == 20 {
            return None;
        }
        fraction = s.get(20..end.min(29))?;
    }
    let offset = s.get(end..)?;
    let zone = match offset.as_bytes() {
        [b'Z' | b'z'] => "Z".to_owned(),
        [b'+' | b'-', h1, h2, b':', m1, m2]
            if [h1, h2, m1, m2].iter().all(|c| c.is_ascii_digit()) =>
        {
            // Offsets of a day or more are not RFC 3339 offsets.
            let hours = u32::from(h1 - b'0') * 10 + u32::from(h2 - b'0');
            let minutes = u32::from(m1 - b'0') * 10 + u32::from(m2 - b'0');
            if hours > 23 || minutes > 59 {
                return None;
            }
            offset.to_owned()
        }
        _ => return None,
    };
    let date = s.get(0..10)?;
    let time = s.get(11..19)?;
    let normal = if fraction.is_empty() {
        format!("{date}T{time}{zone}")
    } else {
        format!("{date}T{time}.{fraction}{zone}")
    };
    normal.parse().ok()
}

/// The UTC calendar day of an instant.
pub fn utc_date(at: Timestamp) -> Date {
    at.to_zoned_datetime(TimeZone::UTC).date()
}

/// Midnight UTC opening `date`.
pub fn utc_midnight(date: Date) -> Option<Timestamp> {
    date.to_zoned_datetime(TimeZone::UTC)
        .ok()
        .map(|z| z.timestamp())
}

/// `n` whole days. Panics on overflow, as `Date + days` does.
pub const fn days(n: i64) -> SignedDuration {
    SignedDuration::from_hours(n * 24)
}

/// Whole days from `earlier` to `later`, truncated toward zero.
pub fn days_between(later: Date, earlier: Date) -> i64 {
    later.duration_since(earlier).as_hours() / 24
}

/// Whole days elapsed between two instants, truncated toward zero.
pub fn whole_days(later: Timestamp, earlier: Timestamp) -> i64 {
    later.duration_since(earlier).as_hours() / 24
}

const HOUR_MS: f64 = 3_600_000.0;

/// Which clock a freshness dot reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Clock {
    /// The price snapshot. A sweep every 3 hours, plus its jitter and run
    /// time, publishes inside 4; a five-hour-old book during a price spike
    /// must not look fresh.
    Market,
    /// The player's last scan: inventories move slower than the order book.
    Inventory,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Freshness {
    Fresh,
    Aging,
    Stale,
}

/// How fresh a stamp is on `clock` at `now_ms`, both epoch ms. A stamp that
/// is there but unreadable (NaN) is stale: a garbled snapshot must not look
/// current. A missing stamp never reaches here; the caller shows it as unknown.
pub fn freshness(clock: Clock, stamp_ms: f64, now_ms: f64) -> Freshness {
    let (fresh, aging) = match clock {
        Clock::Market => (4.0, 24.0),
        Clock::Inventory => (24.0, 24.0 * 7.0),
    };
    let hours = (now_ms - stamp_ms) / HOUR_MS;
    if hours <= fresh {
        Freshness::Fresh
    } else if hours <= aging {
        Freshness::Aging
    } else {
        Freshness::Stale
    }
}

/// A vendor surface older than this is called out beside the price snapshot.
const SURFACE_STALE_MS: f64 = 3.0 * 24.0 * HOUR_MS;

/// Whether a pipeline disposition means the surface's rows are evidence. No
/// disposition (an older snapshot) counts as evidence.
pub fn surface_has_evidence(disposition: Option<&str>) -> bool {
    disposition.is_none_or(|d| {
        matches!(
            d,
            "published_fresh"
                | "merged_partial"
                | "cleared_authoritative_empty"
                | "preserved_unchanged"
        )
    })
}

/// One vendor surface's stamps exactly as the snapshot carries them. The
/// values stay raw so a malformed snapshot is judged here, as the calendar
/// judges it, instead of failing the request.
#[derive(Debug, Clone, serde::Deserialize, ts_rs::TS)]
pub struct SurfaceStampRequest {
    /// `surface_provenance[key]`, or null.
    #[ts(type = "unknown")]
    pub provenance: serde_json::Value,
    /// `surface_fetched_at[key]`, read when the provenance has no usable time.
    #[ts(type = "unknown")]
    pub surface_fetched_at: serde_json::Value,
    /// The surface's own key is in the snapshot.
    pub present: bool,
    /// None when the clock is unreadable; an unreadable clock cannot vouch
    /// for a stamp, so a stamp is then shown as stale.
    pub now_ms: Option<f64>,
}

/// What the shell should say about a vendor surface's age: nothing (None), an
/// unknown age, or the stale stamp to show.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, ts_rs::TS)]
#[serde(tag = "kind", content = "stamp", rename_all = "lowercase")]
pub enum SurfaceAge {
    Unknown,
    Stale(String),
}

/// A value that is present in the JavaScript sense: not null, false, 0, NaN
/// or the empty string.
fn present(v: &serde_json::Value) -> bool {
    use serde_json::Value;
    match v {
        Value::Null | Value::Bool(false) => false,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// The shell's staleness warning for one vendor surface; tests/fixtures/
/// surface-freshness.json (`shell_warning`) holds the cases. A stamp must be
/// strict RFC 3339, as the pipeline writes it and the calendar reads it.
pub fn surface_age(r: &SurfaceStampRequest) -> Option<SurfaceAge> {
    let field = |k: &str| r.provenance.get(k).unwrap_or(&serde_json::Value::Null);
    let disposition = field("disposition");
    if present(disposition) {
        let named = disposition.as_str();
        // Anything that is not a known disposition, a non-string included,
        // says nothing about the rows' age.
        if !named.is_some_and(|d| {
            surface_has_evidence(Some(d))
                || d == "preserved_invalid"
                || d == "preserved_unavailable"
        }) {
            return Some(SurfaceAge::Unknown);
        }
        // The old payload is byte-for-byte current when its upstream content
        // hash was just revalidated; its download time remains audit metadata.
        if named == Some("preserved_unchanged") {
            return None;
        }
    }
    let fetched = field("data_fetched_at");
    let stamp = match fetched.as_str() {
        Some("") => &serde_json::Value::Null,
        Some(s) if parse_rfc3339(s).is_some() => fetched,
        _ => &r.surface_fetched_at,
    };
    if !present(stamp) {
        return (present(&r.provenance) || r.present).then_some(SurfaceAge::Unknown);
    }
    let Some((stamp, at)) = stamp.as_str().and_then(|s| Some((s, parse_rfc3339(s)?))) else {
        return Some(SurfaceAge::Unknown);
    };
    #[allow(
        clippy::cast_precision_loss,
        reason = "epoch ms fit an f64 exactly for any real date"
    )]
    let stamp_ms = at.as_millisecond() as f64;
    let fresh = r
        .now_ms
        .is_some_and(|now| now - stamp_ms < SURFACE_STALE_MS);
    (!fresh).then(|| SurfaceAge::Stale(stamp.to_owned()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;

    fn secs(s: &str) -> Option<(i64, i32)> {
        parse_rfc3339(s).map(|t| (t.as_second(), t.subsec_nanosecond()))
    }

    #[test]
    fn accepts_the_rfc_3339_forms() {
        let noon = Some((1_794_916_800, 0));
        assert_eq!(secs("2026-11-17T12:00:00Z"), noon);
        assert_eq!(secs("2026-11-17t12:00:00z"), noon);
        assert_eq!(secs("2026-11-17 12:00:00Z"), noon);
        assert_eq!(secs("2026-11-17T12:00:00+00:00"), noon);
        assert_eq!(secs("2026-11-17T12:00:00-00:00"), noon);
        assert_eq!(secs("2026-11-17T13:00:00+01:00"), noon);
        assert_eq!(
            secs("2026-11-17T12:00:00.250Z"),
            Some((1_794_916_800, 250_000_000))
        );
        assert_eq!(
            secs("2026-11-17T12:00:00.1234567891Z"),
            Some((1_794_916_800, 123_456_789))
        );
    }

    #[test]
    fn rejects_iso_8601_forms_outside_rfc_3339() {
        for s in [
            "2026-11-17T12:00:00+0530",
            "2026-11-17T12:00:00+05",
            "2026-11-17T12:00:00+24:00",
            "2026-11-17T12:00:00-23:59:59",
            "2026-11-17T12:00:00Z[UTC]",
            "2026-11-17T12:00:00+00:00[Europe/Paris]",
            "2026-11-17T12:00:00,5Z",
            "2026-11-17T12:00:00.Z",
            "2026-11-17T12:00Z",
            "2026-11-17T12:00:00",
            "20261117T120000Z",
            "2026-1-17T12:00:00Z",
            "2026-11-17",
            "2026-13-40T10:00:00Z",
            " 2026-11-17T12:00:00Z",
            "2026-11-17T12:00:00Z ",
            "+002026-11-17T12:00:00Z",
            "yesterday",
            "",
        ] {
            assert_eq!(secs(s), None, "{s}");
        }
    }

    #[test]
    fn utc_date_is_the_utc_day() {
        let late = parse_rfc3339("2026-11-17T23:30:00-05:00").unwrap();
        assert_eq!(utc_date(late), Date::constant(2026, 11, 18));
    }

    #[test]
    fn freshness_buckets_each_clock_and_calls_a_garbled_stamp_stale() {
        let now = 1_000.0 * HOUR_MS;
        let at = |hours: f64| now - hours * HOUR_MS;
        assert_eq!(freshness(Clock::Market, at(4.0), now), Freshness::Fresh);
        assert_eq!(freshness(Clock::Market, at(4.01), now), Freshness::Aging);
        assert_eq!(freshness(Clock::Market, at(24.0), now), Freshness::Aging);
        assert_eq!(freshness(Clock::Market, at(24.01), now), Freshness::Stale);
        assert_eq!(freshness(Clock::Inventory, at(24.0), now), Freshness::Fresh);
        assert_eq!(
            freshness(Clock::Inventory, at(24.01), now),
            Freshness::Aging
        );
        assert_eq!(
            freshness(Clock::Inventory, at(168.0), now),
            Freshness::Aging
        );
        assert_eq!(
            freshness(Clock::Inventory, at(168.01), now),
            Freshness::Stale
        );
        // A stamp in the future is fresh, not negative.
        assert_eq!(freshness(Clock::Market, at(-2.0), now), Freshness::Fresh);
        assert_eq!(freshness(Clock::Market, f64::NAN, now), Freshness::Stale);
    }

    #[test]
    fn surface_ages_follow_the_shared_freshness_fixture() {
        let fixture: serde_json::Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/surface-freshness.json"
        ))
        .unwrap();
        #[allow(clippy::cast_precision_loss, reason = "test epoch")]
        let now_ms = parse_rfc3339(fixture["now"].as_str().unwrap())
            .unwrap()
            .as_millisecond() as f64;
        for case in fixture["cases"].as_array().unwrap() {
            let legacy = case["disposition"].is_null();
            let request = if legacy {
                SurfaceStampRequest {
                    provenance: Value::Null,
                    surface_fetched_at: case["data_fetched_at"].clone(),
                    present: true,
                    now_ms: Some(now_ms),
                }
            } else {
                SurfaceStampRequest {
                    provenance: serde_json::json!({
                        "disposition": case["disposition"],
                        "data_fetched_at": case["data_fetched_at"],
                    }),
                    surface_fetched_at: Value::Null,
                    present: false,
                    now_ms: Some(now_ms),
                }
            };
            let expected = match case["shell_warning"].as_str() {
                None => None,
                Some("unknown") => Some(SurfaceAge::Unknown),
                Some(stamp) => Some(SurfaceAge::Stale(stamp.to_owned())),
            };
            assert_eq!(surface_age(&request), expected, "{}", case["name"]);
        }
    }

    #[test]
    fn a_malformed_snapshot_or_clock_is_judged_not_refused() {
        let at = |provenance: Value, fallback: Value, now_ms: Option<f64>| {
            surface_age(&SurfaceStampRequest {
                provenance,
                surface_fetched_at: fallback,
                present: true,
                now_ms,
            })
        };
        let now = Some(10.0 * 24.0 * HOUR_MS);
        let old = "1970-01-02T00:00:00Z";
        // A disposition that is not a string is not evidence.
        assert_eq!(
            at(
                serde_json::json!({"disposition": 5, "data_fetched_at": "1970-01-10T00:00:00Z"}),
                Value::Null,
                now
            ),
            Some(SurfaceAge::Unknown)
        );
        // A stamp that is not a string has no readable age.
        assert_eq!(
            at(Value::Null, serde_json::json!(12), now),
            Some(SurfaceAge::Unknown)
        );
        // An unreadable clock cannot vouch for a stamp.
        assert_eq!(
            at(Value::Null, serde_json::json!(old), None),
            Some(SurfaceAge::Stale(old.into()))
        );
        // Only strict RFC 3339 is a stamp: a bare date or a missing offset is
        // not, and an unusable provenance time falls back to the surface's.
        assert_eq!(
            at(Value::Null, serde_json::json!("1970-01-02"), now),
            Some(SurfaceAge::Unknown)
        );
        assert_eq!(
            at(Value::Null, serde_json::json!("1970-01-02T00:00:00"), now),
            Some(SurfaceAge::Unknown)
        );
        assert_eq!(
            at(
                serde_json::json!({"disposition": "merged_partial", "data_fetched_at": "1970-01-02"}),
                serde_json::json!("1970-01-10T00:00:00Z"),
                now
            ),
            None
        );
    }

    #[test]
    fn a_surface_turns_stale_at_three_days() {
        let now_ms = 10.0 * 24.0 * HOUR_MS;
        let request = |stamp: &str| SurfaceStampRequest {
            provenance: serde_json::json!({"disposition": "merged_partial", "data_fetched_at": stamp}),
            surface_fetched_at: Value::Null,
            present: true,
            now_ms: Some(now_ms),
        };
        // Epoch day 10 is 1970-01-11; three days before is 1970-01-08.
        assert_eq!(surface_age(&request("1970-01-08T00:00:01Z")), None);
        assert_eq!(
            surface_age(&request("1970-01-08T00:00:00Z")),
            Some(SurfaceAge::Stale("1970-01-08T00:00:00Z".into()))
        );
    }
}
