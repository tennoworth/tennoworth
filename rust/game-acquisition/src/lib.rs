//! game-acquisition - reads the player's inventory from the running game.
//!
//! Finds the Warframe process, scans its memory for the session credentials
//! the game itself uses, and fetches the inventory from DE with them. It knows
//! nothing about warframe.market. Like the trading crate it has **no
//! interactive terminal I/O**: the desktop shell drives it.

pub mod capability;
pub mod error;
pub mod inventory;
pub mod scan;

/// tests/fixtures/scan-error-categories.json holds the message text, failure
/// kind and diagnostic category each scan source produces: this asserts the
/// scan produces the text and kind, and the desktop's fixture test asserts the
/// kind maps to the category and HTTP status (the SPA now reads the typed
/// category instead of matching this text).
#[cfg(test)]
mod message_fixture_tests {
    use super::{
        error::{ScanError, ScanFailure},
        inventory, scan,
    };

    #[derive(serde::Deserialize)]
    struct Fixture {
        cases: Vec<Case>,
    }

    #[derive(serde::Deserialize)]
    struct Case {
        source: String,
        platform: Option<String>,
        message: String,
        failure: String,
        #[serde(rename = "httpStatus")]
        http_status: Option<u16>,
    }

    /// The message and typed failure each fixture source must still produce.
    fn produced(source: &str) -> Option<(String, ScanFailure)> {
        Some(match source {
            "game_not_running" => (
                inventory::NOT_RUNNING.to_string(),
                ScanFailure::GameNotRunning,
            ),
            "no_credentials" => (scan::no_creds_message(0), ScanFailure::CredentialsNotFound),
            "no_credentials_unusable_pattern" => {
                (scan::no_creds_message(2), ScanFailure::CredentialsNotFound)
            }
            "endpoint_forbidden" => (
                inventory::short_response_message(
                    reqwest::StatusCode::FORBIDDEN,
                    12,
                    scan::CredSource::RequestUrl,
                ),
                ScanFailure::EndpointRejected(403),
            ),
            "endpoint_not_found" => (
                inventory::short_response_message(
                    reqwest::StatusCode::NOT_FOUND,
                    9,
                    scan::CredSource::LoginId,
                ),
                ScanFailure::EndpointRejected(404),
            ),
            "scan_busy" => (
                ScanError::Busy.into_message(),
                ScanError::Busy.failure().expect("busy has a failure kind"),
            ),
            #[cfg(target_os = "linux")]
            "ptrace_denied" => (
                scan::ptrace_open_error(
                    "/proc/1/mem",
                    1,
                    std::io::Error::from(std::io::ErrorKind::PermissionDenied),
                )
                .to_string(),
                ScanFailure::PermissionDenied,
            ),
            #[cfg(windows)]
            "open_process_failed" => (
                scan::OPEN_PROCESS_FAILED.to_string(),
                ScanFailure::PermissionDenied,
            ),
            _ => return None,
        })
    }

    fn failure_name(failure: ScanFailure) -> &'static str {
        match failure {
            ScanFailure::GameNotRunning => "game_not_running",
            ScanFailure::Busy => "scan_busy",
            ScanFailure::CredentialsNotFound => "credentials_not_found",
            ScanFailure::PermissionDenied => "permission_denied",
            ScanFailure::EndpointRejected(_) => "endpoint_rejected",
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn only_a_refused_open_is_a_permission_failure() {
        use super::error::ScanFailure;
        let failure = |kind| {
            let error = scan::ptrace_open_error("/proc/1/mem", 1, std::io::Error::from(kind));
            ScanError::Failed(error.context("memory scan failed")).failure()
        };
        assert_eq!(
            failure(std::io::ErrorKind::PermissionDenied),
            Some(ScanFailure::PermissionDenied)
        );
        assert_eq!(failure(std::io::ErrorKind::NotFound), None);
    }

    #[test]
    fn scan_failures_still_produce_the_text_and_kind_the_spa_reports() {
        let fixture: Fixture = serde_json::from_str(include_str!(
            "../../../tests/fixtures/scan-error-categories.json"
        ))
        .expect("fixture parses");
        assert!(!fixture.cases.is_empty());
        for case in fixture.cases {
            let here = case
                .platform
                .as_deref()
                .is_none_or(|p| p == std::env::consts::OS);
            match produced(&case.source) {
                Some((text, failure)) => {
                    assert!(
                        text.starts_with(&case.message),
                        "{}: the scan now says {text:?}; update the fixture",
                        case.source
                    );
                    assert_eq!(
                        failure_name(failure),
                        case.failure,
                        "{}: the failure kind changed; update the fixture",
                        case.source
                    );
                    if let ScanFailure::EndpointRejected(status) = failure {
                        assert_eq!(
                            Some(status),
                            case.http_status,
                            "{}: the refused HTTP status changed",
                            case.source
                        );
                    }
                }
                None => assert!(!here, "{}: no producer for this source", case.source),
            }
        }
    }
}
