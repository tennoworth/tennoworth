pub mod auth;
pub mod http;
pub mod identity;
pub mod market;
pub mod orders;
pub mod paths;
pub mod platform;
pub mod presence;
pub mod time;

pub fn user_agent() -> String {
    let (component, version) = APP_IDENTITY.get().cloned().unwrap_or_else(|| {
        (
            "wfm-trading".to_string(),
            env!("CARGO_PKG_VERSION").to_string(),
        )
    });
    wfm_client::user_agent(&component, &version)
}

static APP_IDENTITY: std::sync::OnceLock<(String, String)> = std::sync::OnceLock::new();

pub fn set_app_identity(component: &str, version: &str) {
    let _ = APP_IDENTITY.set((component.to_string(), version.to_string()));
}

pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
