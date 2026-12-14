use anyhow::{Context, Result};
use reqwest::blocking::Client;
use std::net::TcpStream;
use tungstenite::client::IntoClientRequest;
use tungstenite::handshake::client::Response;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::WebSocket;

pub fn browser_client(timeout_secs: u64) -> Result<Client> {
    wfm_client::build_client_with_user_agent(timeout_secs, crate::user_agent())
        .context("building HTTP client")
}

pub fn wfm_client() -> Result<Client> {
    browser_client(30)
}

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
