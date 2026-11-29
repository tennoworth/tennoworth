//! Shared WFM headers, request scheduling, retry primitives and signed restrictions.
//! Authentication, response interpretation and mutation reconciliation stay in callers.

pub mod governor;
pub mod policy;
pub mod transport;

use std::time::Duration;

/// WFM quotes a bulk lot total; consumers comparing items need a unit price.
pub fn unit_price(platinum: f64, per_trade: Option<&serde_json::Value>) -> Option<f64> {
    let lot = match per_trade {
        None | Some(serde_json::Value::Null) => 1,
        Some(value) => value.as_u64()?,
    };
    (platinum.is_finite() && platinum > 0.0 && (1..=6).contains(&lot))
        .then(|| platinum / lot as f64)
}

/// Project identity for the `User-Agent` header, per warframe.market's API
/// rules (docs.warframe.market/docs/rules, ToS 2026-06-19 §11): a dedicated,
/// descriptive UA - project, version, and a way to reach us - is mandatory,
/// and browser spoofing is grounds for a block. Until 2026-08 this crate
/// impersonated Firefox on the theory that "a generic UA gets a 1015 or a JS
/// challenge"; probed 2026-08-16 against v1 + v2 (items, statistics, top
/// orders, ducats), the descriptive form is accepted everywhere.
pub const APP_NAME: &str = "TennoWorth";
pub const APP_HOME: &str = "https://tennoworth.app";
pub const APP_CONTACT: &str = "https://github.com/tennoworth/tennoworth/issues";

/// Build the project UA for one component: `TennoWorth/0.3.7 (tennoworth-desktop;
/// +https://tennoworth.app; https://github.com/tennoworth/tennoworth/issues)`.
/// `component` names the binary (users can run more than one), `version` is
/// that binary's version - the thing WFM staff would ask us to bump.
pub fn user_agent(component: &str, version: &str) -> String {
    format!("{APP_NAME}/{version} ({component}; +{APP_HOME}; {APP_CONTACT})")
}

/// This library's own UA - for the pipeline and tests. Binaries that carry a
/// user-visible version (the desktop app) should pass theirs to
/// [`user_agent`] instead.
pub fn default_user_agent() -> String {
    user_agent("wfm-client", env!("CARGO_PKG_VERSION"))
}

/// WFM requires these on every request - Cloudflare blocks without them.
pub const HEADER_CROSSPLAY: &str = "Crossplay";
pub const HEADER_PLATFORM: &str = "Platform";
pub const HEADER_LANGUAGE: &str = "Language";

/// Makes ring rustls's process-wide provider. reqwest is built with
/// `rustls-no-provider` and panics when it builds a client without one, and
/// tungstenite's TLS config panics when it cannot choose between compiled-in
/// providers; installing explicitly settles both whatever features the build
/// unifies. Later calls, or a provider installed first by a dependency, leave
/// the default as it is.
pub fn install_tls_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

/// The way to start a blocking client: the TLS provider is installed first.
#[allow(
    clippy::disallowed_methods,
    reason = "the one sanctioned construction: install_tls_provider runs first"
)]
pub fn blocking_client_builder() -> reqwest::blocking::ClientBuilder {
    install_tls_provider();
    reqwest::blocking::Client::builder()
}

/// The async counterpart of [`blocking_client_builder`].
#[allow(
    clippy::disallowed_methods,
    reason = "the one sanctioned construction: install_tls_provider runs first"
)]
pub fn client_builder() -> reqwest::ClientBuilder {
    install_tls_provider();
    reqwest::Client::builder()
}

/// Build a blocking reqwest client with the project UA and a shared timeout.
pub fn build_client(timeout_secs: u64) -> Result<reqwest::blocking::Client, reqwest::Error> {
    build_client_with_user_agent(timeout_secs, default_user_agent())
}

/// Keep transport policy uniform while callers retain their component identity.
pub fn build_client_with_user_agent(
    timeout_secs: u64,
    user_agent: impl Into<String>,
) -> Result<reqwest::blocking::Client, reqwest::Error> {
    blocking_client_builder()
        .retry(reqwest::retry::never())
        .redirect(redirect_policy())
        .user_agent(user_agent.into())
        .timeout(Duration::from_secs(timeout_secs))
        .build()
}

/// Add the three WFM-required headers to a request builder.
pub fn wfm_headers(
    builder: reqwest::blocking::RequestBuilder,
    platform: &str,
) -> reqwest::blocking::RequestBuilder {
    wfm_headers_for_language(builder, platform, "en")
}

/// [`wfm_headers`] with another `Language`. WFM then adds that language's
/// `i18n` entry beside English; a second header after `wfm_headers` would be
/// sent as a duplicate rather than replace it.
pub fn wfm_headers_for_language(
    builder: reqwest::blocking::RequestBuilder,
    platform: &str,
    language: &str,
) -> reqwest::blocking::RequestBuilder {
    builder
        .header(HEADER_CROSSPLAY, "true")
        .header(HEADER_PLATFORM, platform)
        .header(HEADER_LANGUAGE, language)
}

/// [`wfm_headers`] plus the JWT cookie + Origin/Referer an authed v2 call
/// needs. WFM's v2 endpoints rely on the cookie the website sets, not the
/// `Authorization` header - the v2 endpoints want the cookie-style JWT.
pub fn wfm_authed_headers(
    builder: reqwest::blocking::RequestBuilder,
    platform: &str,
    jwt: &str,
) -> reqwest::blocking::RequestBuilder {
    wfm_headers(builder, platform)
        .header("Cookie", format!("JWT={jwt}"))
        .header("Origin", "https://warframe.market")
        .header("Referer", "https://warframe.market/")
}

/// WFM account platforms. `pc` covers Steam & Epic. Canonical list - wfm-trading
/// re-exports this (see `wfm_trading::auth::PLATFORMS`).
pub const PLATFORMS: [&str; 4] = ["pc", "ps4", "xbox", "switch"];

/// Reject a mistyped platform up front - an unknown value would otherwise be
/// baked into an encrypted JWT or a scrape run and silently target the wrong
/// (or a non-existent) WFM market.
pub fn validate_platform(platform: &str) -> Result<(), String> {
    if !PLATFORMS.contains(&platform) {
        return Err(format!(
            "Unknown platform '{}'. Use one of: {}. (pc covers Steam & Epic.)",
            platform,
            PLATFORMS.join(", ")
        ));
    }
    Ok(())
}

/// Unwrap WFM's variable envelope: `data` field, `payload` field, or bare body.
pub fn unwrap_envelope(body: &serde_json::Value) -> &serde_json::Value {
    if let Some(data) = body.get("data") {
        return data;
    }
    if let Some(payload) = body.get("payload") {
        return payload;
    }
    body
}

/// Backoff before retry attempt `attempt` (0-indexed): 2s, 4s, 6s, ...
/// Shared so every retry loop in the workspace uses the same curve instead
/// of each hand-rolling its own (wfm-trading's order-mutation retries use this
/// too - see listing.rs's `send_with_retry`).
pub fn retry_backoff(attempt: u32) -> Duration {
    Duration::from_secs(2 * (attempt as u64 + 1))
}

/// Redirects involving WFM must not create hidden attempts outside the governor.
pub fn redirect_policy() -> reqwest::redirect::Policy {
    reqwest::redirect::Policy::custom(|attempt| {
        let wfm = |url: &reqwest::Url| {
            matches!(
                url.host_str(),
                Some("api.warframe.market" | "warframe.market")
            )
        };
        if wfm(attempt.url()) || attempt.previous().iter().any(wfm) {
            attempt.stop()
        } else if attempt.previous().len() >= 10 {
            attempt.error("Too many redirects")
        } else {
            attempt.follow()
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caller_identity_is_validated_when_building_the_client() {
        assert!(build_client_with_user_agent(20, user_agent("test-component", "1.2.3")).is_ok());
        assert!(build_client_with_user_agent(60, "invalid\nidentity").is_err());
        assert!(build_client(30).is_ok());
    }

    #[test]
    fn bulk_unit_prices_match_shared_fixture() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../tests/fixtures/trade-session/prices.json"
        ))
        .unwrap();
        for case in cases {
            assert_eq!(
                unit_price(case["platinum"].as_f64().unwrap(), case.get("per_trade")),
                case["unit"].as_f64(),
                "{case}"
            );
        }
    }

    #[test]
    fn unwrap_envelope_prefers_data_over_payload() {
        let body = serde_json::json!({"data": [1, 2], "payload": [3, 4]});
        assert_eq!(unwrap_envelope(&body), &serde_json::json!([1, 2]));
    }

    #[test]
    fn unwrap_envelope_falls_back_to_payload() {
        let body = serde_json::json!({"payload": [3, 4]});
        assert_eq!(unwrap_envelope(&body), &serde_json::json!([3, 4]));
    }

    #[test]
    fn retry_backoff_increases_2s_4s_6s() {
        assert_eq!(retry_backoff(0), Duration::from_secs(2));
        assert_eq!(retry_backoff(1), Duration::from_secs(4));
        assert_eq!(retry_backoff(2), Duration::from_secs(6));
    }

    #[test]
    fn validate_platform_accepts_known_rejects_unknown() {
        assert!(validate_platform("pc").is_ok());
        assert!(validate_platform("switch").is_ok());
        assert!(validate_platform("PC").is_err());
        assert!(validate_platform("playstation").is_err());
    }

    #[test]
    fn unwrap_envelope_uses_bare_body() {
        let body = serde_json::json!([1, 2, 3]);
        assert_eq!(unwrap_envelope(&body), &serde_json::json!([1, 2, 3]));
    }
}
