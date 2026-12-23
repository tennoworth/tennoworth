//! Consent and daily tokens stay in Rust; this client never shares WFM credentials.
use crate::persistence::Db;
use jiff::Timestamp;
use market_domain::stamp::utc_date;
use rand::{rngs::SysRng, TryRng};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tauri::Manager;
use tokio::sync::watch;

const CONSENT: &str = "usage.consent-v1";
const DAILY: &str = "usage.daily-v1";
const ENDPOINT: &str = "https://tennoworth.app/api/usage/check-in";

pub struct Usage {
    consent: watch::Sender<bool>,
    available: bool,
}

impl Usage {
    pub(super) fn new(available: bool, on: bool) -> Self {
        Self {
            consent: watch::channel(on).0,
            available,
        }
    }

    pub(super) fn available(&self) -> bool {
        self.available
    }

    pub(super) fn is_on(&self) -> bool {
        *self.consent.borrow()
    }

    /// Takes effect at once: a request in flight is cancelled.
    pub(super) fn switch(&self, on: bool) {
        self.consent
            .send_if_modified(|now| std::mem::replace(now, on) != on);
    }
}
#[derive(Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct DailyState {
    day: String,
    token: String,
    /// Set only once the service has accepted the day's check-in.
    attempted: bool,
    /// Attempts spent on this day. Absent in state written before this field
    /// existed, hence the default.
    #[serde(default)]
    attempts: u32,
}

/// How many times one day may be offered before the app stops asking. The loop
/// polls every 60 seconds, so this bounds a day of outage to ten requests per
/// install instead of 1440, while still covering the case that loses counts today:
/// the app started before the network was up.
const MAX_ATTEMPTS_PER_DAY: u32 = 10;
/// How often the loop wakes to check for consent changes, rollover and an
/// unconfirmed day. Settings and docs/usage-counting.md state both of these to
/// users, so tests/fixtures/usage/check-in.json pins them on each side.
const RETRY_INTERVAL_SECS: u64 = 60;

pub(crate) fn allowed() -> bool {
    !cfg!(any(debug_assertions, test))
        && crate::services::is_user_session()
        && std::env::var("TENNOWORTH_DISABLE_USAGE").ok().as_deref() != Some("1")
}
pub(super) fn opted_in(db: &Db) -> bool {
    db.get_setting(CONSENT).ok().flatten().as_deref() == Some("true")
}

/// What to store when this kind of sharing changes.
pub(super) fn consent_rows(on: bool) -> Vec<super::Row> {
    vec![(CONSENT, on.to_string())]
}

fn readable(raw: &str) -> Option<DailyState> {
    let state: DailyState = serde_json::from_str(raw).ok()?;
    let dated = state.day.is_empty() || state.day.parse::<jiff::civil::Date>().is_ok();
    dated.then_some(state)
}

fn store(db: &Db, state: &DailyState) -> Result<(), ()> {
    let raw = serde_json::to_string(state).map_err(|_| ())?;
    db.set_setting(DAILY, &raw).map_err(|_| ())
}

fn prepare(db: &Db, day: &str) -> Result<Option<DailyState>, ()> {
    let raw = db.get_setting(DAILY).map_err(|_| ())?;
    let mut state: DailyState = match &raw {
        // Whether today was already counted is lost with the record, so today
        // counts as done and the next day is offered as usual.
        Some(raw) => readable(raw).unwrap_or_else(|| DailyState {
            day: day.into(),
            attempted: true,
            ..DailyState::default()
        }),
        None => DailyState::default(),
    };
    if state.day.as_str() > day {
        return Ok(None);
    }
    if state.day != day {
        let mut bytes = [0u8; 32];
        SysRng.try_fill_bytes(&mut bytes).map_err(|_| ())?;
        let random = super::hex(&bytes);
        state = DailyState {
            day: day.into(),
            token: format!("{day}.{random}"),
            attempted: false,
            attempts: 0,
        };
    }
    if state.attempted {
        if raw.is_some_and(|raw| readable(&raw).is_none()) {
            store(db, &state)?;
        }
        return Ok(None);
    }
    if state.attempts >= MAX_ATTEMPTS_PER_DAY {
        return Ok(None);
    }
    // The day is only finished by `confirm`, so a send that never landed
    // leaves it retryable.
    state.attempts += 1;
    store(db, &state)?;
    Ok(Some(state))
}

/// Record that the service accepted this day's check-in. Scoped to the token the
/// caller actually sent, so a send that lands after midnight cannot close the day
/// that has since started.
fn confirm(db: &Db, day: &str, token: &str) {
    let Ok(Some(raw)) = db.get_setting(DAILY) else {
        return;
    };
    let Ok(mut state) = serde_json::from_str::<DailyState>(&raw) else {
        return;
    };
    if state.day != day || state.token != token {
        return;
    }
    state.attempted = true;
    let _ = store(db, &state);
}
pub(crate) fn client() -> Result<reqwest::Client, reqwest::Error> {
    wfm_client::client_builder()
        .timeout(Duration::from_secs(5))
        .retry(reqwest::retry::never())
        .redirect(reqwest::redirect::Policy::none())
        .cookie_store(false)
        .build()
}
async fn report(client: &reqwest::Client, endpoint: &str, token: &str) -> bool {
    client
        .post(endpoint)
        .json(&serde_json::json!({"token":token}))
        .send()
        .await
        .is_ok_and(|response| response.status() == reqwest::StatusCode::NO_CONTENT)
}
async fn report_if_enabled(
    client: &reqwest::Client,
    endpoint: &str,
    token: &str,
    consent: &mut watch::Receiver<bool>,
) -> bool {
    if !*consent.borrow_and_update() {
        return false;
    }
    tokio::select! {
        biased;
        _ = consent.changed() => false,
        sent = report(client, endpoint, token) => sent,
    }
}
pub(super) fn start(app: tauri::AppHandle, on: bool) {
    let available = allowed();
    let usage = Usage::new(available, available && on);
    let mut receiver = usage.consent.subscribe();
    app.manage(usage);
    if !available {
        return;
    }
    tauri::async_runtime::spawn(async move {
        let Ok(client) = client() else { return };
        loop {
            if *receiver.borrow_and_update() && opted_in(&app.state::<Db>()) {
                let now = Timestamp::now();
                let prepared = prepare(&app.state::<Db>(), &utc_date(now).to_string());
                if let Ok(Some(daily)) = prepared {
                    if report_if_enabled(&client, ENDPOINT, &daily.token, &mut receiver).await {
                        confirm(&app.state::<Db>(), &daily.day, &daily.token);
                    }
                }
            }
            tokio::select! {
                _ = receiver.changed() => {},
                _ = tokio::time::sleep(Duration::from_secs(RETRY_INTERVAL_SECS)) => {},
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::services::telemetry::problems::Problems;
    use crate::services::telemetry::reports::PriceReports;
    use crate::services::telemetry::sharing::{choose, Kinds, Sharing, SharingLevel};
    #[tokio::test]
    async fn no_connection_without_consent_and_minimal_payload_after_opt_in() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!(
            "http://{}/api/usage/check-in",
            listener.local_addr().unwrap()
        );
        let (sender, mut consent) = watch::channel(false);
        let http = client().unwrap();
        assert!(!report_if_enabled(&http, &endpoint, "test-token", &mut consent).await);
        listener.set_nonblocking(true).unwrap();
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            std::io::ErrorKind::WouldBlock
        );
        listener.set_nonblocking(false).unwrap();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            socket
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut data = Vec::new();
            loop {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                data.extend(byte);
                if data.ends_with(b"\r\n\r\n") {
                    break;
                }
            }
            let headers = String::from_utf8(data).unwrap().to_lowercase();
            let length: usize = headers
                .lines()
                .find_map(|line| line.strip_prefix("content-length: "))
                .unwrap()
                .parse()
                .unwrap();
            let mut body = vec![0; length];
            socket.read_exact(&mut body).unwrap();
            socket
                .write_all(b"HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n")
                .unwrap();
            (headers, body)
        });
        sender.send_replace(true);
        assert!(report_if_enabled(&http, &endpoint, "test-token", &mut consent).await);
        let (headers, body) = server.join().unwrap();
        for field in [
            "cookie:",
            "authorization:",
            "user-agent:",
            "platform:",
            "language:",
            "referer:",
        ] {
            assert!(!headers.contains(field));
        }
        assert_eq!(
            serde_json::from_slice::<serde_json::Value>(&body).unwrap(),
            serde_json::json!({"token":"test-token"})
        );
    }
    #[tokio::test]
    async fn withdrawal_cancels_an_inflight_request() {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let endpoint = format!("http://{}/", listener.local_addr().unwrap());
        let (sender, mut consent) = watch::channel(true);
        let server = tokio::spawn(async move {
            let (_socket, _) = listener.accept().await.unwrap();
            sender.send_replace(false);
            tokio::time::sleep(Duration::from_secs(1)).await;
        });
        assert!(!tokio::time::timeout(
            Duration::from_millis(500),
            report_if_enabled(&client().unwrap(), &endpoint, "test-token", &mut consent)
        )
        .await
        .unwrap());
        server.abort();
    }
    #[test]
    fn consent_is_explicit_and_tests_are_excluded() {
        let db = Db::open_in_memory().unwrap();
        assert!(!opted_in(&db));
        assert!(!allowed());
        for value in ["false", "1", "TRUE", "null", "{broken"] {
            db.set_setting(CONSENT, value).unwrap();
            assert!(!opted_in(&db));
        }
        db.set_setting(CONSENT, "true").unwrap();
        assert!(opted_in(&db));
    }
    #[test]
    fn retries_restarts_rollover_and_clock_rollback() {
        let db = Db::open_in_memory().unwrap();
        let first = prepare(&db, "2026-09-11").unwrap().unwrap();
        // A retry carries the day's token: that identity is what lets the service
        // dedupe it, so offering the day again cannot inflate the count.
        let retry = prepare(&db, "2026-09-11").unwrap().unwrap();
        assert_eq!(first.token, retry.token);
        confirm(&db, "2026-09-11", &retry.token);
        assert!(prepare(&db, "2026-09-11").unwrap().is_none());
        let tomorrow = prepare(&db, "2026-09-12").unwrap().unwrap();
        assert_ne!(first.token, tomorrow.token);
        // A clock rollback must not reopen the day that was already confirmed.
        assert!(prepare(&db, "2026-09-11").unwrap().is_none());
        assert!(prepare(&db, "2026-09-12").unwrap().is_some());
    }
    #[test]
    fn persistence_failures_stop_withdrawal_and_prevent_unsaved_attempts() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let db = Db::open(&path).unwrap();
        let usage = Usage::new(true, false);
        let share = |level| {
            let kinds = Kinds {
                usage: &usage,
                prices: &PriceReports::new(true, false),
                problems: &Problems::new(true, false),
            };
            choose(&db, &Sharing::default(), &kinds, level, Timestamp::now())
        };
        share(SharingLevel::Count).unwrap();
        let conn = rusqlite::Connection::open(&path).unwrap();
        conn.execute_batch("CREATE TRIGGER fail_setting BEFORE INSERT ON setting BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
        assert!(share(SharingLevel::Nothing).is_err());
        assert!(!*usage.consent.borrow());
        assert!(prepare(&db, "2026-09-11").is_err());
        assert!(db.get_setting(DAILY).unwrap().is_none());
        conn.execute_batch("DROP TRIGGER fail_setting;").unwrap();
        share(SharingLevel::Nothing).unwrap();
        drop(db);
        assert!(!opted_in(&Db::open(&path).unwrap()));
    }
    #[test]
    fn daily_attempt_survives_a_real_database_reopen_and_consent_toggles() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.db");
        let db = Db::open(&path).unwrap();
        let first = prepare(&db, "2026-09-11").unwrap().unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        db.set_setting(CONSENT, "false").unwrap();
        db.set_setting(CONSENT, "true").unwrap();
        // The recorded attempt survived the reopen, so the day is still open with
        // the same token - until the service confirms it.
        assert_eq!(
            prepare(&db, "2026-09-11").unwrap().unwrap().token,
            first.token
        );
        confirm(&db, "2026-09-11", &first.token);
        assert!(prepare(&db, "2026-09-11").unwrap().is_none());
        assert_ne!(
            first.token,
            prepare(&db, "2026-09-12").unwrap().unwrap().token
        );
    }
    #[test]
    fn the_stated_retry_terms_are_the_ones_the_client_uses() {
        let terms: serde_json::Value = serde_json::from_str(include_str!(
            "../../../../../tests/fixtures/usage/check-in.json"
        ))
        .unwrap();
        assert_eq!(terms["max_attempts_per_day"], MAX_ATTEMPTS_PER_DAY);
        assert_eq!(terms["retry_interval_seconds"], RETRY_INTERVAL_SECS);
    }

    /// An outage must not become a request every minute for a whole day.
    #[test]
    fn a_days_retries_are_bounded() {
        let db = Db::open_in_memory().unwrap();
        let mut offered = 0;
        while prepare(&db, "2026-09-11").unwrap().is_some() {
            offered += 1;
        }
        assert_eq!(offered, MAX_ATTEMPTS_PER_DAY);
        // The cap is per day: tomorrow starts over.
        assert!(prepare(&db, "2026-09-12").unwrap().is_some());
    }

    /// A confirmation belongs to the token it carries. One that lands after midnight
    /// must not close the day that has since begun.
    #[test]
    fn a_late_confirmation_does_not_close_the_new_day() {
        let db = Db::open_in_memory().unwrap();
        let yesterday = prepare(&db, "2026-09-11").unwrap().unwrap();
        let today = prepare(&db, "2026-09-12").unwrap().unwrap();
        confirm(&db, "2026-09-11", &yesterday.token);
        assert_ne!(today.token, yesterday.token);
        assert!(prepare(&db, "2026-09-12").unwrap().is_some());
    }

    #[test]
    fn a_confirmation_for_another_token_is_ignored() {
        let db = Db::open_in_memory().unwrap();
        let _ = prepare(&db, "2026-09-11").unwrap().unwrap();
        confirm(&db, "2026-09-11", "2026-09-11.deadbeef");
        assert!(
            prepare(&db, "2026-09-11").unwrap().is_some(),
            "a stale confirmation must leave the day open"
        );
    }

    /// An unconfirmed day has to stay offerable: one transient failure, offline
    /// at the one moment the app tried, must not lose the day.
    #[test]
    fn an_unconfirmed_check_in_stays_retryable() {
        let db = Db::open_in_memory().unwrap();
        let first = prepare(&db, "2026-09-11").unwrap().unwrap();
        let retry = prepare(&db, "2026-09-11").unwrap();
        assert!(
            retry.is_some(),
            "a day whose check-in was never confirmed must stay retryable"
        );
        assert_eq!(
            first.token,
            retry.expect("retry").token,
            "the retry must carry the day's token, which is what lets the service dedupe it"
        );
    }

    #[test]
    fn a_damaged_day_is_not_counted_twice_and_the_next_one_is_counted() {
        for broken in ["", "{", r#"{"day":"soon","token":"x","attempted":false}"#] {
            let db = Db::open_in_memory().unwrap();
            db.set_setting(DAILY, broken).unwrap();
            assert!(prepare(&db, "2026-12-23").unwrap().is_none(), "{broken}");
            assert!(prepare(&db, "2026-12-23").unwrap().is_none(), "{broken}");
            let next = prepare(&db, "2026-12-24").unwrap().unwrap();
            assert!(next.token.starts_with("2026-12-24."));
        }
    }
}
