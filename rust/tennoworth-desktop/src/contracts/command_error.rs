/// Typed command error serialized to the webview as `{ code, message }`. The SPA
/// maps `code` to its own error classes (`needs_login`, `needs_unlock`,
/// `keyring_unavailable`, `no_pending`/`busy`, `pending_plan`,
/// `verdict_changed`, and `wfm`/`internal` shown verbatim).
/// Never carries the JWT, its key, or the WFM password.
#[derive(Debug, PartialEq, serde::Serialize, ts_rs::TS)]
pub struct CmdError {
    pub code: &'static str,
    pub message: String,
}

impl CmdError {
    pub fn of(code: &'static str, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
    pub fn needs_login() -> Self {
        Self::of(
            "needs_login",
            "Log in to warframe.market to create or edit listings.",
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
    pub fn wfm(e: anyhow::Error) -> Self {
        if let Some(access) = e.downcast_ref::<wfm_client::governor::AccessError>() {
            return Self::of(access.code(), access.to_string());
        }
        Self::of("wfm", e.to_string())
    }
    pub fn internal(e: impl std::fmt::Display) -> Self {
        Self::of("internal", e.to_string())
    }
}
