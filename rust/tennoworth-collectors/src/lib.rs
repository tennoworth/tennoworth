//! The collectors that run on the host: the opt-in daily installation count
//! (`usage`), opt-in anonymous price and riven-shape reports (`reports`), opt-in
//! problem codes (`diagnostics`), and the private inbox for reports players choose
//! to send (`feedback`). They share the request quota and serve loop in `gate`,
//! and nothing else: each binary is its own process with its own database and
//! quota, so none can starve another.

pub mod diagnostics;
pub mod feedback;
pub mod gate;
pub mod reports;
pub mod usage;

use jiff::civil::Date;
use jiff::tz::TimeZone;
use jiff::Timestamp;

#[cfg(test)]
/// The HTTP client the collector tests call their servers with. reqwest is
/// built with `rustls-no-provider` and panics building a client unless a rustls
/// provider is installed first.
#[allow(
    clippy::disallowed_methods,
    reason = "the one sanctioned construction: the provider is installed first"
)]
#[allow(
    deprecated,
    reason = "ring has no post-quantum key exchange; the updater links it, so it stays the one provider"
)]
pub(crate) fn test_client() -> reqwest::Client {
    let _ = rustls::crypto::ring::default_provider().install_default();
    reqwest::Client::new()
}

pub(crate) fn utc_date(at: Timestamp) -> Date {
    at.to_zoned_datetime(TimeZone::UTC).date()
}

/// RFC 3339 in UTC with a `+00:00` offset and a 0, 3, 6 or 9 digit fraction:
/// the shape the published `updated_at` has always had, which the usage page
/// prints verbatim.
pub(crate) fn rfc3339(at: Timestamp) -> String {
    let nanos = at.subsec_nanosecond();
    let fraction = if nanos == 0 {
        ""
    } else if nanos % 1_000_000 == 0 {
        "%.3f"
    } else if nanos % 1_000 == 0 {
        "%.6f"
    } else {
        "%.9f"
    };
    at.strftime(&format!("%Y-%m-%dT%H:%M:%S{fraction}+00:00"))
        .to_string()
}

pub(crate) fn add_days(date: Date, n: i64) -> Option<Date> {
    date.checked_add(jiff::SignedDuration::from_hours(n * 24))
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rfc3339_keeps_the_published_shape() {
        let at = |s: &str| rfc3339(s.parse().unwrap());
        assert_eq!(at("2026-11-17T12:00:00Z"), "2026-11-17T12:00:00+00:00");
        assert_eq!(
            at("2026-11-17T12:00:00.12Z"),
            "2026-11-17T12:00:00.120+00:00"
        );
        assert_eq!(
            at("2026-11-17T12:00:00.000250Z"),
            "2026-11-17T12:00:00.000250+00:00"
        );
        assert_eq!(
            at("2026-11-17T12:00:00.000000001Z"),
            "2026-11-17T12:00:00.000000001+00:00"
        );
        assert_eq!(at("2026-11-17T13:00:00+01:00"), "2026-11-17T12:00:00+00:00");
    }
}
