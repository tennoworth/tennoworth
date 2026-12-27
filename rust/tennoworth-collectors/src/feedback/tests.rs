use super::contract::{validate, Report, ValidReport, MAX_PICTURE_BYTES, MAX_TEXT_BYTES};
use super::store::{
    KEEP_PRIVATE_DAYS, KEEP_REPORT_DAYS, MAX_BYTES, MAX_PICTURE_BYTES_PER_DAY, MAX_REPORTS_PER_DAY,
    MAX_TEXT_BYTES_PER_DAY,
};
use super::*;
use base64::Engine as _;
use rusqlite::Connection;
use serde_json::{json, Value};

const DAY: i64 = 86_400;

fn now() -> Timestamp {
    "2026-12-23T12:00:00Z".parse().unwrap()
}
fn after(days: i64) -> Timestamp {
    Timestamp::from_second(now().as_second() + days * DAY).unwrap()
}
fn store() -> Store {
    Store::new(Connection::open_in_memory().unwrap()).unwrap()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!("../../../../tests/fixtures/feedback.json")).unwrap()
}
fn answer(name: &str) -> StatusCode {
    let code = fixture()["answers"][name].as_u64().unwrap();
    StatusCode::from_u16(u16::try_from(code).unwrap()).unwrap()
}
fn sample() -> Value {
    fixture()["accepted"][0].clone()
}
fn parse(value: Value) -> Result<ValidReport, String> {
    let report: Report = serde_json::from_value(value).map_err(|e| e.to_string())?;
    validate(report).map_err(|e| e.0.to_string())
}
fn report(n: u32) -> ValidReport {
    let mut value = sample();
    value["ref"] = json!(format!("{n:064x}"));
    parse(value).unwrap()
}
/// A PNG by header and end marker, padded to `size`.
fn png(size: usize) -> Vec<u8> {
    let real = base64::engine::general_purpose::STANDARD
        .decode(sample()["picture"].as_str().unwrap())
        .unwrap();
    let (head, tail) = real.split_at(real.len() - 12);
    let mut out = head.to_vec();
    out.resize(size - tail.len(), 0);
    out.extend(tail);
    out
}
fn with_picture(bytes: &[u8]) -> Value {
    let mut value = sample();
    value["picture"] = json!(base64::engine::general_purpose::STANDARD.encode(bytes));
    value
}
fn command(store: &mut Store, args: &[&str], input: &str) -> anyhow::Result<String> {
    let args: Vec<String> = args.iter().map(|a| (*a).to_string()).collect();
    let mut out = Vec::new();
    cli::run(&args, store, now(), &mut input.as_bytes(), &mut out)?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

#[test]
fn the_shared_examples_are_accepted_and_refused_as_written() {
    for value in fixture()["accepted"].as_array().unwrap() {
        parse(value.clone()).unwrap();
    }
    for case in fixture()["refused"].as_array().unwrap() {
        let mut value = sample();
        for (key, change) in case["change"].as_object().unwrap() {
            value[key] = change.clone();
        }
        assert!(parse(value).is_err(), "{}", case["why"]);
    }
}

#[test]
fn the_shared_limits_and_types_are_the_ones_enforced() {
    let limit = |name: &str| usize::try_from(fixture()["limits"][name].as_u64().unwrap()).unwrap();
    let with = |key: &str, value: Value| {
        let mut report = sample();
        report[key] = value;
        parse(report)
    };
    for (key, name) in [
        ("contact", "contact_chars"),
        ("version", "version_chars"),
        ("os", "os_chars"),
    ] {
        assert!(with(key, json!("é".repeat(limit(name)))).is_ok(), "{key}");
        assert!(
            with(key, json!("é".repeat(limit(name) + 1))).is_err(),
            "{key}"
        );
    }
    assert_eq!(MAX_TEXT_BYTES, limit("text_bytes"));
    assert_eq!(MAX_PICTURE_BYTES, limit("picture_bytes"));
    let side = |pixels: usize| {
        let mut picture = png(100);
        picture[16..20].copy_from_slice(&u32::try_from(pixels).unwrap().to_be_bytes());
        parse(with_picture(&picture))
    };
    assert!(side(limit("picture_side")).is_ok());
    assert!(side(limit("picture_side") + 1).is_err());
    assert_eq!(
        json!(contract::Kind::ALL.map(contract::Kind::as_str)),
        fixture()["kinds"]
    );
}

#[test]
fn text_that_could_drive_the_maintainers_terminal_is_stripped() {
    let mut value = sample();
    value["text"] = json!("one\u{1b}[2J\r\ntwo\t\u{202e}three\u{9b}\u{0}");
    value["contact"] = json!("ten\u{1b}no\nStatus fixed");
    let clean = parse(value).unwrap();
    assert_eq!(clean.text, "one[2J\ntwo\tthree");
    assert_eq!(clean.contact.as_deref(), Some("tennoStatus fixed"));
}

#[test]
fn text_and_pictures_are_bounded() {
    let mut value = sample();
    value["text"] = json!("x".repeat(MAX_TEXT_BYTES));
    assert!(parse(value.clone()).is_ok());
    value["text"] = json!("x".repeat(MAX_TEXT_BYTES + 1));
    assert!(parse(value).is_err());
    assert!(parse(with_picture(&png(MAX_PICTURE_BYTES))).is_ok());
    assert!(parse(with_picture(&png(MAX_PICTURE_BYTES + 3))).is_err());
    let mut wide = png(100);
    wide[16..20].copy_from_slice(&9000u32.to_be_bytes());
    assert!(parse(with_picture(&wide)).is_err(), "too wide");
    let mut trailing = png(100);
    trailing.extend(b"<script>");
    assert!(
        parse(with_picture(&trailing)).is_err(),
        "data after the end"
    );
}

#[test]
fn sending_again_replaces_the_report_instead_of_adding_one() {
    let mut store = store();
    store.accept(&report(1), now()).unwrap();
    let mut corrected = report(1);
    corrected.text = "It sells for 8p.".into();
    corrected.picture = None;
    store.accept(&corrected, now()).unwrap();
    let all = store.list(true).unwrap();
    assert_eq!(all.len(), 1);
    assert_eq!(all[0].text, "It sells for 8p.");
    assert_eq!(all[0].picture_bytes, 0);
}

#[test]
fn a_report_being_worked_on_or_a_day_old_no_longer_changes() {
    let mut store = store();
    store.accept(&report(1), now()).unwrap();
    assert_eq!(
        store.accept(&report(1), after(2)),
        Err(StatusCode::CONFLICT)
    );
    store.set_status(1, "planned", Some(7)).unwrap();
    assert_eq!(store.accept(&report(1), now()), Err(StatusCode::CONFLICT));
}

#[test]
fn a_day_holds_a_bounded_number_of_reports_and_a_resend_still_lands() {
    let mut store = store();
    let many = u32::try_from(MAX_REPORTS_PER_DAY).unwrap();
    // One the maintainer files by hand takes nobody's place.
    command(&mut store, &["add", "idea"], "from Discord").unwrap();
    for n in 0..many {
        store.accept(&report(n), now()).unwrap();
    }
    assert_eq!(
        store.accept(&report(many), now()),
        Err(StatusCode::TOO_MANY_REQUESTS)
    );
    store.accept(&report(0), now()).unwrap();
    store.accept(&report(many), after(1)).unwrap();
}

/// As many full-size pictures as one day takes, sent `at` as reports 0..n.
fn fill_pictures(store: &mut Store, at: Timestamp) -> u32 {
    let n = MAX_PICTURE_BYTES_PER_DAY / i64::try_from(MAX_PICTURE_BYTES).unwrap();
    let n = u32::try_from(n).unwrap();
    for i in 0..n {
        store.accept(&with_full_picture(i), at).unwrap();
    }
    n
}
fn with_full_picture(n: u32) -> ValidReport {
    let mut report = report(n);
    report.picture = Some(png(MAX_PICTURE_BYTES));
    report
}

#[test]
fn a_day_holds_a_bounded_amount_of_pictures() {
    let mut store = store();
    let n = fill_pictures(&mut store, now());
    // The last one again replaces itself; one more picture does not fit, and
    // the same report is kept without it.
    store.accept(&with_full_picture(n - 1), now()).unwrap();
    let mut extra = with_full_picture(n);
    assert_eq!(
        store.accept(&extra, now()),
        Err(answer("send_without_picture"))
    );
    extra.picture = None;
    store.accept(&extra, now()).unwrap();
    // A handled report still answers that it was kept, not that the day is full.
    store.set_status(1, "fixed", None).unwrap();
    assert_eq!(
        store.accept(&with_full_picture(0), now()),
        Err(answer("already_kept"))
    );
}

#[test]
fn a_picture_added_after_midnight_uses_the_day_the_report_arrived() {
    let mut store = store();
    let late: Timestamp = "2026-12-23T23:50:00Z".parse().unwrap();
    let next: Timestamp = "2026-12-24T00:10:00Z".parse().unwrap();
    let n = fill_pictures(&mut store, late);
    let mut words = report(n);
    words.picture = None;
    store.accept(&words, late).unwrap();
    assert_eq!(
        store.accept(&with_full_picture(n), next),
        Err(answer("send_without_picture"))
    );
    store.accept(&with_full_picture(n + 1), next).unwrap();
}

#[test]
fn a_day_holds_a_bounded_amount_of_text() {
    let mut store = store();
    let mut long = report(0);
    long.picture = None;
    long.text = "é".repeat(MAX_TEXT_BYTES / 2);
    let fit = MAX_TEXT_BYTES_PER_DAY / i64::try_from(MAX_TEXT_BYTES).unwrap();
    for n in 0..fit {
        long.reference = format!("{n:064x}");
        store.accept(&long, now()).unwrap();
    }
    store.accept(&long, now()).unwrap();
    long.reference = "f".repeat(64);
    assert_eq!(store.accept(&long, now()), Err(answer("too_many")));
}

#[test]
fn every_day_at_its_limits_still_leaves_the_inbox_room() {
    let size = usize::try_from(MAX_TEXT_BYTES_PER_DAY / MAX_REPORTS_PER_DAY).unwrap();
    let full_day = |pictures: bool| {
        let mut store = store();
        let empty = store.used_bytes().unwrap();
        for n in 0..u32::try_from(MAX_REPORTS_PER_DAY).unwrap() {
            let mut r = report(n);
            r.text = "x".repeat(size);
            r.picture = pictures.then(|| {
                let share = MAX_PICTURE_BYTES_PER_DAY / MAX_REPORTS_PER_DAY;
                png(usize::try_from(share).unwrap())
            });
            store.accept(&r, now()).unwrap();
        }
        store.used_bytes().unwrap() - empty
    };
    let words = full_day(false);
    let pictures = full_day(true) - words;
    assert!(pictures >= MAX_PICTURE_BYTES_PER_DAY * 9 / 10);
    // Reports of the first and the last day overlap, hence one day more.
    let most = words * (KEEP_REPORT_DAYS + 1) + pictures * (KEEP_PRIVATE_DAYS + 1);
    assert!(most < MAX_BYTES * 95 / 100, "{most} of {MAX_BYTES}");
}

#[test]
fn a_nearly_full_inbox_keeps_the_words_and_leaves_out_the_picture() {
    let mut store = store();
    store.accept(&with_full_picture(1), now()).unwrap();
    store.pictures_stop_at = store.used_bytes().unwrap();
    // The same report again takes no new room.
    store.accept(&with_full_picture(1), now()).unwrap();
    let mut second = with_full_picture(2);
    assert_eq!(
        store.accept(&second, now()),
        Err(answer("send_without_picture"))
    );
    second.picture = None;
    store.accept(&second, now()).unwrap();
    // Deleting makes room again.
    store.delete(1).unwrap();
    store.accept(&with_full_picture(3), now()).unwrap();
}

#[test]
fn a_report_waits_for_a_maintainer_command_that_is_writing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("feedback.db");
    let mut store = Store::open(&path).unwrap();
    let command = Connection::open(&path).unwrap();
    command.execute_batch("BEGIN IMMEDIATE").unwrap();
    let writing = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        command.execute_batch("COMMIT").unwrap();
    });
    assert_eq!(store.accept(&report(1), now()), Ok(()));
    writing.join().unwrap();
}

#[test]
fn pictures_and_names_go_after_90_days_and_reports_after_a_year() {
    let mut store = store();
    store.accept(&report(1), now()).unwrap();
    let private = |store: &Store| {
        let e = store.find("1").unwrap();
        (e.picture_bytes > 0, e.contact.is_some())
    };
    store.tick(after(KEEP_PRIVATE_DAYS - 1)).unwrap();
    assert_eq!(private(&store), (true, true));
    store.tick(after(KEEP_PRIVATE_DAYS)).unwrap();
    assert_eq!(private(&store), (false, false));
    store.tick(after(KEEP_REPORT_DAYS - 1)).unwrap();
    assert_eq!(store.list(true).unwrap().len(), 1);
    store.tick(after(KEEP_REPORT_DAYS)).unwrap();
    assert!(store.list(true).unwrap().is_empty());
}

#[test]
fn a_full_database_refuses_the_report_and_keeps_the_rest() {
    let conn = Connection::open_in_memory().unwrap();
    let mut store = Store::new(conn).unwrap();
    store.accept(&report(1), now()).unwrap();
    assert_eq!(
        store.limit_pages_to_current(),
        MAX_BYTES,
        "the limit in production"
    );
    let mut big = report(2);
    big.picture = Some(png(MAX_PICTURE_BYTES));
    assert_eq!(
        store.accept(&big, now()),
        Err(StatusCode::SERVICE_UNAVAILABLE)
    );
    assert_eq!(store.list(true).unwrap().len(), 1);
}

#[test]
fn the_maintainer_commands_read_and_work_the_inbox() {
    let mut store = store();
    store.accept(&report(0xabc), now()).unwrap();
    let code = "0".repeat(8);
    assert!(command(&mut store, &["list"], "")
        .unwrap()
        .contains("#1  2026-12-23  new  wrong  desktop [picture]"));
    let shown = command(&mut store, &["show", &code], "").unwrap();
    assert!(shown.contains("arcane_energize") && shown.contains("  | Low ask: 62p"));
    let mut raw = Vec::new();
    let args = ["picture".to_string(), "1".to_string()];
    cli::run(&args, &mut store, now(), &mut "".as_bytes(), &mut raw).unwrap();
    assert!(raw.starts_with(b"\x89PNG"));

    command(&mut store, &["set", "1", "fixed", "--issue", "#812"], "").unwrap();
    assert!(command(&mut store, &["set", "1", "done"], "").is_err());
    assert_eq!(command(&mut store, &["list"], "").unwrap(), "No reports.\n");
    assert!(command(&mut store, &["list", "--all"], "")
        .unwrap()
        .contains("fixed (issue 812)"));

    command(
        &mut store,
        &["add", "idea", "--contact", "tenno"],
        "Daily tasks I can edit\n",
    )
    .unwrap();
    let added = store.find("2").unwrap();
    assert_eq!(
        (added.surface.as_str(), added.contact.as_deref()),
        ("discord", Some("tenno"))
    );
    assert!(command(&mut store, &["add", "idea", "--contact"], "x").is_err());

    assert!(command(&mut store, &["delete", "1", "99"], "").is_err());
    assert_eq!(store.list(true).unwrap().len(), 2, "a typo deletes nothing");
    command(&mut store, &["delete", "1", "2"], "").unwrap();
    assert!(store.list(true).unwrap().is_empty());
}

#[test]
fn a_code_shared_by_two_reports_picks_neither() {
    let mut store = store();
    store.accept(&report(1), now()).unwrap();
    store.accept(&report(2), now()).unwrap();
    let refused = store.find("00000000").unwrap_err().to_string();
    assert!(refused.contains("#1, #2"), "{refused}");
}

#[test]
fn the_notification_counts_by_type_and_says_nothing_else() {
    let mut store = store();
    assert_eq!(command(&mut store, &["pending"], "").unwrap(), "");
    let mut secret = report(1);
    secret.text = "@everyone secret words".into();
    store.accept(&secret, now()).unwrap();
    store.accept(&report(2), now()).unwrap();
    let mut idea = report(3);
    idea.kind = contract::Kind::Idea;
    store.accept(&idea, now()).unwrap();
    command(&mut store, &["add", "idea"], "typed in by hand").unwrap();

    let out = command(&mut store, &["pending"], "").unwrap();
    let (newest, message) = out.trim_end().split_once('\n').unwrap();
    assert_eq!(newest, "3");
    assert_eq!(
        serde_json::from_str::<Value>(message).unwrap(),
        json!({ "content": "3 new feedback reports: 2 wrong number, 1 idea", "allowed_mentions": { "parse": [] } })
    );

    // One that lands while the message is on its way is told next time.
    store.accept(&report(5), now()).unwrap();
    command(&mut store, &["announced", newest], "").unwrap();
    assert!(command(&mut store, &["pending"], "")
        .unwrap()
        .contains("1 new feedback report: 1 wrong number"));
}

#[test]
fn only_the_inbox_waits_longer_for_an_upload() {
    let inbox = Collector::new(store());
    assert_eq!(inbox.gate.timeout, Duration::from_secs(30));
    assert_eq!(crate::gate::Gate::new(1).timeout, Duration::from_secs(5));
}

struct Server {
    url: String,
    state: Arc<Collector>,
    client: reqwest::Client,
}
async fn serve(limit: u32) -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let state = Collector::with(store(), limit, now);
    let app = router(state.clone());
    tokio::spawn(async move { axum::serve(listener, app).await });
    Server {
        url,
        state,
        client: crate::test_client(),
    }
}
impl Server {
    async fn send(&self, body: &Value) -> u16 {
        let request = self
            .client
            .post(format!("{}/api/feedback/report", self.url));
        request.json(body).send().await.unwrap().status().as_u16()
    }
    async fn get(&self, path: &str) -> u16 {
        let request = self.client.get(format!("{}{path}", self.url));
        request.send().await.unwrap().status().as_u16()
    }
}

#[tokio::test]
async fn the_route_takes_a_full_report_and_reads_nothing_back() {
    let server = serve(100).await;
    let mut full = with_picture(&png(MAX_PICTURE_BYTES));
    full["text"] = json!("\n".repeat(MAX_TEXT_BYTES - 1) + "x");
    assert_eq!(
        server.send(&full).await,
        answer("kept"),
        "the largest report fits the body limit"
    );
    assert_eq!(server.send(&full).await, answer("kept"));
    assert_eq!(
        server.state.store.lock().unwrap().list(true).unwrap().len(),
        1
    );
    assert_eq!(server.send(&json!({ "v": 1 })).await, answer("invalid"));
    let mut huge = sample();
    huge["text"] = json!("x".repeat(MAX_BODY));
    assert_eq!(server.send(&huge).await, answer("too_large"));
    assert_eq!(server.get("/api/feedback/report").await, 405);
    for path in [
        "/api/feedback",
        "/api/feedback/reports",
        "/api/feedback/1",
        "/",
    ] {
        assert_eq!(server.get(path).await, 404, "{path}");
    }
}

#[tokio::test]
async fn the_monitor_hears_of_a_nearly_full_inbox_while_the_service_stays_healthy() {
    let server = serve(100).await;
    server.state.tick().unwrap();
    assert_eq!(server.get("/room").await, 204);
    server.state.store.lock().unwrap().nearly_full_at = 0;
    assert_eq!(server.get("/room").await, 507);
    assert_eq!(server.get("/health").await, 204);
}

#[tokio::test]
async fn a_picture_that_cannot_be_kept_has_its_own_answer() {
    let server = serve(100).await;
    server.state.store.lock().unwrap().pictures_stop_at = 0;
    let mut body = sample();
    assert_eq!(server.send(&body).await, 422);
    body["picture"] = Value::Null;
    assert_eq!(server.send(&body).await, 204);
}

#[tokio::test]
async fn health_needs_maintenance_and_survives_a_flood() {
    let server = serve(1).await;
    assert_eq!(server.get("/health").await, 503, "no maintenance yet");
    server.state.tick().unwrap();
    assert_eq!(server.send(&sample()).await, 204);
    assert_eq!(server.send(&sample()).await, 429);
    assert_eq!(server.get("/health").await, 204);
}
