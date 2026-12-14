//! WFM's API rules prefer the WebSocket to tight polling. The public
//! `newOrders` stream pushes every order anyone posts; the price-watch checker
//! uses it beside its 10-minute poll, so a new buy order over a watch's floor
//! notifies in seconds instead of minutes, at zero request cost.

use std::net::TcpStream;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use market_domain::listing;
use serde::{Deserialize, Serialize};
use tungstenite::client::IntoClientRequest;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::Message;

pub const WS_URL: &str = "wss://ws.warframe.market/socket";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NewOrder {
    pub id: String,
    /// "sell" | "buy".
    pub side: String,
    /// Per-unit price, normalized from the streamed lot total and perTrade.
    pub platinum: f64,
    pub quantity: u32,
    /// Absent on rankless items.
    pub rank: Option<u32>,
    pub subtype: Option<String>,
    /// WFM's 24-hex item id - the catalog maps it to a slug.
    pub item_id: String,
    pub user_name: Option<String>,
    pub user_status: Option<String>,
    pub visible: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum WsEvent {
    NewOrder(NewOrder),
    /// `cmd/subscribe/newOrders:ok` - the subscription is live.
    SubscribeOk,
    /// Periodic `reports/online` heartbeat; useful as a liveness signal.
    Online {
        connections: u64,
    },
    /// Anything else (unknown routes are data, not errors).
    Other,
}

/// Never errors: the stream must survive WFM adding routes.
pub fn parse_ws_event(text: &str) -> WsEvent {
    let Ok(v) = serde_json::from_str::<serde_json::Value>(text) else {
        return WsEvent::Other;
    };
    let route = v.get("route").and_then(|r| r.as_str()).unwrap_or("");
    match route {
        "@wfm|event/subscriptions/newOrder" => {
            let Some(p) = v.get("payload") else {
                return WsEvent::Other;
            };
            let s = |k: &str| p.get(k).and_then(|x| x.as_str()).map(String::from);
            let (Some(id), Some(side), Some(item_id)) = (s("id"), s("type"), s("itemId")) else {
                return WsEvent::Other;
            };
            let Some(platinum) = p
                .get("platinum")
                .and_then(|x| x.as_f64())
                .and_then(|price| {
                    listing::unit_price(price, listing::per_trade_lot(p.get("perTrade")))
                })
            else {
                return WsEvent::Other;
            };
            WsEvent::NewOrder(NewOrder {
                id,
                side,
                platinum,
                quantity: p.get("quantity").and_then(|x| x.as_u64()).unwrap_or(1) as u32,
                rank: p.get("rank").and_then(|x| x.as_u64()).map(|r| r as u32),
                subtype: s("subtype"),
                item_id,
                user_name: p
                    .get("user")
                    .and_then(|u| u.get("ingameName"))
                    .and_then(|x| x.as_str())
                    .map(String::from),
                user_status: p
                    .get("user")
                    .and_then(|u| u.get("status"))
                    .and_then(|x| x.as_str())
                    .map(String::from),
                visible: p.get("visible").and_then(|x| x.as_bool()).unwrap_or(true),
            })
        }
        "@wfm|cmd/subscribe/newOrders:ok" => WsEvent::SubscribeOk,
        "@wfm|event/reports/online" => WsEvent::Online {
            connections: v
                .get("payload")
                .and_then(|p| p.get("connections"))
                .and_then(|c| c.as_u64())
                .unwrap_or(0),
        },
        _ => WsEvent::Other,
    }
}

/// Does this streamed order satisfy a watch on `(rank, subtype)` at
/// `threshold`? Mirrors the poll path's semantics exactly:
///   - side "buy": someone BIDS at or above the threshold,
///   - side "sell": someone ASKS at or below the threshold,
///   - tier equality with the same defaults the poll uses (absent rank = 0,
///     absent subtype = "").
///
/// Hidden orders never match - no buyer can act on them either.
pub fn order_matches_watch(
    o: &NewOrder,
    watch_side: &str,
    threshold: i64,
    watch_rank: Option<u32>,
    watch_subtype: Option<&str>,
) -> bool {
    if !o.visible || o.side != watch_side || !o.platinum.is_finite() || o.platinum <= 0.0 {
        return false;
    }
    if o.rank.unwrap_or(0) != watch_rank.unwrap_or(0) {
        return false;
    }
    if o.subtype.as_deref().unwrap_or("") != watch_subtype.unwrap_or("") {
        return false;
    }
    match watch_side {
        "buy" => o.platinum >= threshold as f64,
        "sell" => o.platinum <= threshold as f64,
        _ => false,
    }
}

/// How long a silent socket is tolerated before the connection is declared
/// dead. WFM's `reports/online` heartbeat arrives about every 30 s, so two
/// missed heartbeats plus slack means real trouble, not a quiet minute.
pub const SILENCE_TIMEOUT: Duration = Duration::from_secs(180);

const READ_TICK: Duration = Duration::from_secs(5);

/// Subscribes with crossplay on; matching filters afterwards.
pub fn run_new_orders_stream(
    platform: &str,
    on_order: &mut dyn FnMut(NewOrder),
    stop: &dyn Fn() -> bool,
) -> Result<()> {
    let mut socket = open_socket(READ_TICK)?;

    let sub = serde_json::json!({
        "route": "@wfm|cmd/subscribe/newOrders",
        "payload": { "platform": platform, "crossplay": true }
    });
    socket
        .send(Message::Text(sub.to_string().into()))
        .context("ws subscribe")?;

    let mut last_frame = std::time::Instant::now();
    loop {
        if stop()
            || wfm_client::governor::process()
                .check(
                    wfm_client::governor::Kind::WebSocket,
                    &wfm_client::governor::context(),
                )
                .is_err()
        {
            let _ = socket.close(None);
            return Ok(());
        }
        if last_frame.elapsed() > SILENCE_TIMEOUT {
            bail!("stream silent for {}s", SILENCE_TIMEOUT.as_secs());
        }
        let msg = match socket.read() {
            Ok(m) => m,
            Err(tungstenite::Error::Io(e))
                if e.kind() == std::io::ErrorKind::WouldBlock
                    || e.kind() == std::io::ErrorKind::TimedOut =>
            {
                continue;
            }
            Err(e) => return Err(e).context("ws read"),
        };
        last_frame = std::time::Instant::now();
        match msg {
            Message::Text(t) => {
                if let WsEvent::NewOrder(o) = parse_ws_event(&t) {
                    on_order(o);
                }
            }
            Message::Ping(p) => {
                let _ = socket.send(Message::Pong(p));
            }
            Message::Close(_) => bail!("server closed the stream"),
            _ => {}
        }
    }
}

pub(crate) type Socket = tungstenite::WebSocket<MaybeTlsStream<TcpStream>>;

/// The market answered and refused the connection, or broke the protocol. Being
/// offline, a dropped connection and a normal close are none of these.
pub fn is_stream_fault(error: &anyhow::Error) -> bool {
    matches!(
        error.downcast_ref::<tungstenite::Error>(),
        Some(
            tungstenite::Error::Http(_)
                | tungstenite::Error::Protocol(_)
                | tungstenite::Error::Capacity(_)
                | tungstenite::Error::Utf8(_)
        )
    )
}

pub(crate) fn open_socket(tick: Duration) -> Result<Socket> {
    wfm_client::governor::process().check(
        wfm_client::governor::Kind::WebSocket,
        &wfm_client::governor::context(),
    )?;
    let mut req = WS_URL.into_client_request().context("ws request")?;
    req.headers_mut().insert(
        "Sec-WebSocket-Protocol",
        tungstenite::http::HeaderValue::from_static("wfm"),
    );
    req.headers_mut().insert(
        "User-Agent",
        wfm_client::user_agent("wfm-trading-ws", env!("CARGO_PKG_VERSION"))
            .parse()
            .context("ua header")?,
    );
    let (socket, _resp) = crate::http::connect_websocket(req).context("ws connect")?;
    match socket.get_ref() {
        MaybeTlsStream::Plain(s) => set_read_timeout(s, tick)?,
        MaybeTlsStream::Rustls(s) => set_read_timeout(s.get_ref(), tick)?,
        _ => {}
    }
    Ok(socket)
}

fn set_read_timeout(s: &TcpStream, tick: Duration) -> Result<()> {
    s.set_read_timeout(Some(tick)).context("read timeout")
}

#[cfg(test)]
mod tests {
    use super::*;

    // Captured from the live socket.
    const LIVE_ORDER: &str = r#"{"route":"@wfm|event/subscriptions/newOrder","payload":{"id":"6a865c6690780835bc5875e2","type":"buy","platinum":4,"quantity":1,"perTrade":1,"rank":0,"visible":true,"createdAt":"2026-08-20T01:46:14Z","updatedAt":"2026-08-20T01:46:14Z","itemId":"64c2ab1c66456704fef15835","user":{"id":"5d682f31a7a621026e8bd272","ingameName":"TechnoRaptor","slug":"technoraptor","reputation":79,"platform":"pc","crossplay":true,"locale":"en","status":"offline","activity":null,"lastSeen":"2026-08-20T01:31:56Z"}}}"#;

    #[test]
    fn a_refused_stream_is_a_fault_but_a_lost_connection_is_not() {
        use tungstenite::error::{Error, ProtocolError};
        let fault = |error: Error| is_stream_fault(&anyhow::Error::from(error).context("ws read"));
        assert!(fault(Error::Protocol(ProtocolError::HandshakeIncomplete)));
        let refused = tungstenite::http::Response::builder()
            .status(403)
            .body(None)
            .unwrap();
        assert!(fault(Error::Http(refused.into())));
        assert!(!fault(Error::Io(std::io::Error::other("offline"))));
        assert!(!fault(Error::ConnectionClosed));
        assert!(!is_stream_fault(&anyhow::anyhow!("stream silent for 90s")));
    }

    #[test]
    fn parses_a_live_new_order_frame() {
        let WsEvent::NewOrder(o) = parse_ws_event(LIVE_ORDER) else {
            panic!("expected NewOrder");
        };
        assert_eq!(o.side, "buy");
        assert_eq!(o.platinum, 4.0);
        assert_eq!(o.rank, Some(0));
        assert_eq!(o.item_id, "64c2ab1c66456704fef15835");
        assert_eq!(o.user_name.as_deref(), Some("TechnoRaptor"));
        assert_eq!(o.user_status.as_deref(), Some("offline"));
        assert!(o.visible);
    }

    #[test]
    fn streamed_lot_prices_match_the_shared_unit_price_fixture() {
        let cases: Vec<serde_json::Value> = serde_json::from_str(include_str!(
            "../../../../tests/fixtures/trade-session/prices.json"
        ))
        .unwrap();
        for case in cases {
            let mut frame: serde_json::Value = serde_json::from_str(LIVE_ORDER).unwrap();
            frame["payload"]["platinum"] = case["platinum"].clone();
            frame["payload"]["perTrade"] = case["per_trade"].clone();
            match (parse_ws_event(&frame.to_string()), case["unit"].as_f64()) {
                (WsEvent::NewOrder(order), Some(expected)) => assert_eq!(order.platinum, expected),
                (WsEvent::Other, None) => (),
                (actual, expected) => {
                    panic!("price fixture mismatch: {actual:?}, expected {expected:?}")
                }
            }
        }
        let mut frame: serde_json::Value = serde_json::from_str(LIVE_ORDER).unwrap();
        frame["payload"].as_object_mut().unwrap().remove("perTrade");
        let WsEvent::NewOrder(order) = parse_ws_event(&frame.to_string()) else {
            panic!("missing lot must mean one")
        };
        assert_eq!(order.platinum, 4.0);
    }

    #[test]
    fn bulk_watch_thresholds_compare_each_copy_not_the_lot_total() {
        let mut frame: serde_json::Value = serde_json::from_str(LIVE_ORDER).unwrap();
        frame["payload"]["platinum"] = serde_json::json!(60);
        frame["payload"]["perTrade"] = serde_json::json!(6);
        let WsEvent::NewOrder(buy) = parse_ws_event(&frame.to_string()) else {
            panic!("expected bulk order")
        };
        assert!(!order_matches_watch(&buy, "buy", 20, None, None));
        assert!(order_matches_watch(&buy, "buy", 10, None, None));
        frame["payload"]["type"] = serde_json::json!("sell");
        let WsEvent::NewOrder(sell) = parse_ws_event(&frame.to_string()) else {
            panic!("expected bulk order")
        };
        assert!(order_matches_watch(&sell, "sell", 10, None, None));
        assert!(!order_matches_watch(&sell, "sell", 9, None, None));
    }

    #[test]
    fn parses_control_frames_and_shrugs_at_the_unknown() {
        assert_eq!(
            parse_ws_event(r#"{"route":"@wfm|cmd/subscribe/newOrders:ok"}"#),
            WsEvent::SubscribeOk
        );
        assert_eq!(
            parse_ws_event(
                r#"{"route":"@wfm|event/reports/online","payload":{"connections":36972,"authorizedUsers":20628}}"#
            ),
            WsEvent::Online { connections: 36972 }
        );
        assert_eq!(
            parse_ws_event(r#"{"route":"@wfm|event/reports/newRoute","payload":{}}"#),
            WsEvent::Other
        );
        assert_eq!(parse_ws_event("not json"), WsEvent::Other);
        assert_eq!(
            parse_ws_event(
                r#"{"route":"@wfm|event/subscriptions/newOrder","payload":{"type":"buy"}}"#
            ),
            WsEvent::Other
        );
    }

    fn order(side: &str, plat: u32, rank: Option<u32>, subtype: Option<&str>) -> NewOrder {
        NewOrder {
            id: "x".into(),
            side: side.into(),
            platinum: f64::from(plat),
            quantity: 1,
            rank,
            subtype: subtype.map(String::from),
            item_id: "i".into(),
            user_name: None,
            user_status: None,
            visible: true,
        }
    }

    #[test]
    fn buy_watch_fires_at_or_above_threshold_sell_at_or_below() {
        assert!(order_matches_watch(
            &order("buy", 50, Some(0), None),
            "buy",
            50,
            None,
            None
        ));
        assert!(order_matches_watch(
            &order("buy", 51, Some(0), None),
            "buy",
            50,
            None,
            None
        ));
        assert!(!order_matches_watch(
            &order("buy", 49, Some(0), None),
            "buy",
            50,
            None,
            None
        ));
        assert!(order_matches_watch(
            &order("sell", 30, None, None),
            "sell",
            30,
            Some(0),
            None
        ));
        assert!(!order_matches_watch(
            &order("sell", 31, None, None),
            "sell",
            30,
            None,
            None
        ));
        assert!(!order_matches_watch(
            &order("sell", 1, None, None),
            "buy",
            1,
            None,
            None
        ));
    }

    #[test]
    fn tier_must_match_with_poll_path_defaults() {
        assert!(order_matches_watch(
            &order("buy", 99, None, None),
            "buy",
            1,
            Some(0),
            None
        ));
        assert!(!order_matches_watch(
            &order("buy", 99, Some(8), None),
            "buy",
            1,
            Some(0),
            None
        ));
        assert!(order_matches_watch(
            &order("buy", 99, None, Some("intact")),
            "buy",
            1,
            None,
            Some("intact")
        ));
        assert!(!order_matches_watch(
            &order("buy", 99, None, Some("radiant")),
            "buy",
            1,
            None,
            Some("intact")
        ));
    }

    #[test]
    fn hidden_orders_never_match() {
        let mut o = order("buy", 99, None, None);
        o.visible = false;
        assert!(!order_matches_watch(&o, "buy", 1, None, None));
    }
}
