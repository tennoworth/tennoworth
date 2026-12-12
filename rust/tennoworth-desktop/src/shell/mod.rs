pub(crate) mod app_icon;
#[cfg(any(test, feature = "dev-harness"))]
mod devctl;
pub(crate) mod logging;
pub(crate) mod probe;
mod startup;
pub(crate) mod tray;
pub(crate) mod update;
pub(crate) mod update_notes;
mod webview_failures;
mod window_size;
pub(crate) use startup::run;
