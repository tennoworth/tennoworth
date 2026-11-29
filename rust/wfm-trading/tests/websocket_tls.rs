//! Its own test binary on purpose: an HTTP client built by an earlier test in
//! the same process would install the TLS provider and hide a missing install
//! on the WebSocket path.

use std::net::TcpListener;
use std::thread;

/// The live-order socket must reach its TLS handshake rather than panic while
/// building the rustls config. Nothing here speaks TLS, so the only acceptable
/// outcome is an error.
#[test]
fn websocket_tls_connect_returns_an_error_instead_of_panicking() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        drop(stream);
    });
    let result = wfm_trading::http::connect_websocket(format!("wss://localhost:{port}/socket"));
    assert!(result.is_err(), "nothing answered the TLS handshake");
    server.join().unwrap();
}
