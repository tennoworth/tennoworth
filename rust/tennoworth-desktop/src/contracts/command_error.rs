/// The fixed feedback/diagnostic category an error is reported under. Separate
/// from `ProblemCode`: this is the webview/feedback vocabulary whose strings
/// public issue reports quote, while `ProblemCode` is the stored problem
/// history. Values never carry text beyond the fixed identifier.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize, ts_rs::TS)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCategory {
    GameNotRunning,
    CredentialsNotFound,
    ScanBusy,
    EndpointRejected,
    PermissionDenied,
    NumericOutOfRange,
    NotFound,
    Timeout,
    SignatureError,
    ConnectionError,
    UnclassifiedError,
}

/// Typed command error serialized to the webview as `{ code, message }`. The SPA
/// maps `code` to its own error classes (`needs_login`, `needs_unlock`,
/// `keyring_unavailable`, `key_file_unreadable`, `no_pending`/`busy`, `pending_plan`,
/// `verdict_changed`, and `wfm`/`internal` shown verbatim).
/// Never carries the JWT, its key, or the WFM password.
#[derive(Debug, Clone, PartialEq, serde::Serialize, ts_rs::TS)]
pub struct CmdError {
    pub code: &'static str,
    pub message: String,
    /// Fixed diagnostic category, set where the failure is classified.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub category: Option<ErrorCategory>,
    /// HTTP status of the refused/failed request, captured at the boundary.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub http_status: Option<u16>,
}

impl CmdError {
    pub fn of(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            category: None,
            http_status: None,
        }
    }
    /// An error with its fixed diagnostic category and optional HTTP status.
    pub fn diagnostic(
        code: &'static str,
        message: impl Into<String>,
        category: ErrorCategory,
        http_status: Option<u16>,
    ) -> Self {
        Self {
            code,
            message: message.into(),
            category: Some(category),
            http_status,
        }
    }
    pub fn needs_login() -> Self {
        Self::of(
            "needs_login",
            "Sign in to warframe.market to create or edit listings.",
        )
    }
    pub fn needs_unlock() -> Self {
        Self::of(
            "needs_unlock",
            "Opening your saved warframe.market sign-in.",
        )
    }
    /// The key store did not answer; the detail names a daemon or wallet, never the key.
    pub fn keyring_unavailable(detail: &str) -> Self {
        Self::of(
            "keyring_unavailable",
            format!("Your system keyring didn't answer ({detail})."),
        )
    }
    /// The key file exists but cannot be read; no password store failed, so
    /// starting one would not help. The detail names the path, never the key.
    pub fn key_file_unreadable(detail: &str) -> Self {
        Self::of(
            "key_file_unreadable",
            format!("The sign-in key file couldn't be read ({detail})."),
        )
    }
    pub fn wfm(e: anyhow::Error) -> Self {
        use wfm_client::governor::AccessError;
        if let Some(access) = e.downcast_ref::<AccessError>() {
            let mut error = Self::of(access.code(), access.to_string());
            match access {
                AccessError::Transport => {
                    error.category = Some(ErrorCategory::ConnectionError);
                }
                AccessError::Http(status) => {
                    error.http_status = Some(*status);
                    error.category = Some(if *status == 404 {
                        ErrorCategory::NotFound
                    } else {
                        ErrorCategory::UnclassifiedError
                    });
                }
                _ => {}
            }
            return error;
        }
        Self::of("wfm", e.to_string())
    }
    pub fn internal(e: impl std::fmt::Display) -> Self {
        Self::of("internal", e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_category_vocabulary_is_the_eleven_shipped_strings() {
        let names: Vec<String> = [
            ErrorCategory::GameNotRunning,
            ErrorCategory::CredentialsNotFound,
            ErrorCategory::ScanBusy,
            ErrorCategory::EndpointRejected,
            ErrorCategory::PermissionDenied,
            ErrorCategory::NumericOutOfRange,
            ErrorCategory::NotFound,
            ErrorCategory::Timeout,
            ErrorCategory::SignatureError,
            ErrorCategory::ConnectionError,
            ErrorCategory::UnclassifiedError,
        ]
        .into_iter()
        .map(|category| {
            serde_json::to_value(category)
                .unwrap()
                .as_str()
                .unwrap()
                .to_string()
        })
        .collect();
        assert_eq!(
            names,
            [
                "game_not_running",
                "credentials_not_found",
                "scan_busy",
                "endpoint_rejected",
                "permission_denied",
                "numeric_out_of_range",
                "not_found",
                "timeout",
                "signature_error",
                "connection_error",
                "unclassified_error",
            ]
        );
    }

    #[test]
    fn optional_diagnostic_fields_are_omitted_when_absent() {
        let plain = serde_json::to_value(CmdError::of("busy", "wait")).unwrap();
        assert_eq!(
            plain,
            serde_json::json!({"code": "busy", "message": "wait"})
        );
        let typed = serde_json::to_value(CmdError::diagnostic(
            "scan_failed",
            "refused",
            ErrorCategory::EndpointRejected,
            Some(403),
        ))
        .unwrap();
        assert_eq!(
            typed,
            serde_json::json!({
                "code": "scan_failed",
                "message": "refused",
                "category": "endpoint_rejected",
                "http_status": 403,
            })
        );
    }

    #[test]
    fn wfm_errors_carry_the_http_status_from_the_access_error() {
        let transport = CmdError::wfm(anyhow::Error::new(
            wfm_client::governor::AccessError::Transport,
        ));
        assert_eq!(transport.category, Some(ErrorCategory::ConnectionError));
        assert_eq!(transport.http_status, None);
        let refused = CmdError::wfm(anyhow::Error::new(wfm_client::governor::AccessError::Http(
            403,
        )));
        assert_eq!(refused.category, Some(ErrorCategory::UnclassifiedError));
        assert_eq!(refused.http_status, Some(403));
        let missing = CmdError::wfm(anyhow::Error::new(wfm_client::governor::AccessError::Http(
            404,
        )));
        assert_eq!(missing.category, Some(ErrorCategory::NotFound));
    }
}
