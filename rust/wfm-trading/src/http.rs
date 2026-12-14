use anyhow::{Context, Result};
use reqwest::blocking::Client;
use std::net::TcpStream;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::client::Response;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::WebSocket;

/// Keep the desktop identity while sharing WFM transport policy.
pub fn browser_client(timeout_secs: u64) -> Result<Client> {
    wfm_client::build_client_with_user_agent(timeout_secs, crate::user_agent())
        .context("building HTTP client")
}

/// The 30-second browser client the listing/order routes use.
pub fn wfm_client() -> Result<Client> {
    browser_client(30)
}

/// Opens a WebSocket with the TLS provider installed first. tungstenite's TLS
/// config otherwise picks the provider from rustls's crate features, and panics
/// when the build compiles in more than one.
#[allow(
    clippy::disallowed_methods,
    reason = "the one sanctioned connect: install_tls_provider runs first"
)]
pub fn connect_websocket(
    request: impl IntoClientRequest,
) -> tungstenite::Result<(WebSocket<MaybeTlsStream<TcpStream>>, Response)> {
    wfm_client::install_tls_provider();
    tungstenite::connect(request)
}
