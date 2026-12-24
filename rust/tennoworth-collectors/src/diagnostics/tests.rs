use super::{cli, contract::*, store::*, *};
use serde_json::{json, Value};

const DAY: i64 = 24 * 60 * 60;

fn now() -> Timestamp {
    "2026-12-23T12:00:00Z".parse().unwrap()
}
fn days_later(days: i64) -> Timestamp {
    Timestamp::from_second(now().as_second() + days * DAY).unwrap()
}
fn store() -> Store {
    Store::new(rusqlite::Connection::open_in_memory().unwrap()).unwrap()
}
fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../tests/fixtures/diagnostics-report.json"
    ))
    .unwrap()
}
fn sample() -> Value {
    fixture()["accepted"][0].clone()
}
fn parse(body: &Value) -> Option<ValidReport> {
    validate(serde_json::from_value(body.clone()).ok()?).ok()
}
fn report(token: usize, version: &str, os: &str, problems: &[(&str, &str)]) -> ValidReport {
    let problems: Vec<Value> = problems
        .iter()
        .map(|(code, count)| json!({ "code": code, "count": count }))
        .collect();
    parse(&json!({
        "v": 1, "token": format!("{token:064x}"), "version": version, "os": os, "problems": problems
    }))
    .unwrap()
}
fn counts(store: &Store, args: &[&str], at: Timestamp) -> anyhow::Result<String> {
    let args: Vec<String> = std::iter::once("counts")
        .chain(args.iter().copied())
        .map(String::from)
        .collect();
    let mut out = Vec::new();
    cli::run(&args, store, at, &mut out)?;
    Ok(String::from_utf8(out).unwrap())
}

#[test]
fn the_contract_takes_the_shared_examples_and_refuses_the_rest() {
    let fixture = fixture();
    for body in fixture["accepted"].as_array().unwrap() {
        assert!(parse(body).is_some(), "{body}");
    }
    for case in fixture["refused"].as_array().unwrap() {
        let mut body = sample();
        for (field, value) in case["change"].as_object().unwrap() {
            body[field] = value.clone();
        }
        assert!(parse(&body).is_none(), "{}", case["why"]);
    }
    for field in ["v", "token", "version", "os", "problems"] {
        let mut body = sample();
        body.as_object_mut().unwrap().remove(field);
        assert!(parse(&body).is_none(), "without {field}");
    }
}

#[test]
fn the_codes_are_exactly_the_shared_list() {
    let fixture = fixture();
    let shared: std::collections::BTreeSet<(String, String)> = fixture["codes"]
        .as_object()
        .unwrap()
        .iter()
        .flat_map(|(area, codes)| {
            codes
                .as_array()
                .unwrap()
                .iter()
                .map(move |code| (area.clone(), code.as_str().unwrap().to_string()))
        })
        .collect();
    let here = CODES
        .iter()
        .map(|(area, code)| (area.to_string(), code.to_string()))
        .collect();
    assert_eq!(shared, here);
    assert_eq!(CODES.len(), shared.len(), "no code is listed twice");
}

#[test]
fn a_retry_is_counted_once_even_after_midnight() {
    let mut store = store();
    let sent = report(1, "0.10.118", "windows", &[("panic", "one")]);
    for at in [now(), now(), days_later(1), days_later(KEEP_TOKEN_DAYS - 1)] {
        store.tick(at).unwrap();
        assert_eq!(store.accept(&sent, at), Ok(()));
    }
    let totals = store.totals(30, days_later(KEEP_TOKEN_DAYS - 1)).unwrap();
    assert_eq!(totals.len(), 1);
    assert_eq!(totals[0].reports(), 1);
}

#[test]
fn only_totals_and_a_bare_token_are_stored() {
    let mut store = store();
    store
        .accept(
            &report(
                7,
                "0.10.118",
                "linux",
                &[("panic", "one"), ("ocr_failed", "many")],
            ),
            now(),
        )
        .unwrap();
    let conn = store.connection();
    let columns = |table: &str| -> Vec<String> {
        conn.prepare(&format!("SELECT name FROM pragma_table_info('{table}')"))
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    assert_eq!(columns("seen"), ["token", "day"]);
    assert_eq!(
        columns("total"),
        ["day", "version", "os", "code", "one", "few", "many"]
    );
    assert_eq!(
        columns("month"),
        [
            "first_day",
            "version",
            "code",
            "windows",
            "linux",
            "one",
            "few",
            "many",
            "busiest_day"
        ]
    );
    assert_eq!(columns("full_day"), ["day"]);
    let tables: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type='table'",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(tables, 4);
}

#[test]
fn tokens_go_after_two_weeks_and_totals_after_a_year() {
    let mut store = store();
    store
        .accept(
            &report(1, "0.10.118", "windows", &[("panic", "one")]),
            now(),
        )
        .unwrap();
    let tokens = |store: &Store| -> i64 {
        store
            .connection()
            .query_row("SELECT count(*) FROM seen", [], |r| r.get(0))
            .unwrap()
    };
    store.tick(days_later(KEEP_TOKEN_DAYS - 1)).unwrap();
    assert_eq!(tokens(&store), 1);
    store.tick(days_later(KEEP_TOKEN_DAYS)).unwrap();
    assert_eq!(tokens(&store), 0);
    // The month began 22 days before the report.
    let gone = KEEP_TOTALS_DAYS - 22;
    store.tick(days_later(gone - 1)).unwrap();
    let left = store.totals(KEEP_TOTALS_DAYS, days_later(gone - 1));
    assert_eq!(left.unwrap().len(), 1);
    store.tick(days_later(gone)).unwrap();
    for table in ["total", "month"] {
        let rows: i64 = store
            .connection()
            .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 0, "{table}");
    }
}

#[test]
fn days_are_folded_into_months_that_keep_the_busiest_day() {
    let mut store = store();
    let sent: [(i64, &str, &str); 6] = [
        (0, "windows", "one"),
        (0, "linux", "few"),
        (0, "linux", "few"),
        (1, "linux", "many"),
        (1, "windows", "one"),
        (10, "linux", "one"),
    ];
    for (token, (day, os, count)) in sent.into_iter().enumerate() {
        let sent = report(token, "0.10.118", os, &[("panic", count)]);
        store.accept(&sent, days_later(day)).unwrap();
    }
    let daily = |store: &Store| -> Vec<i64> {
        store
            .connection()
            .prepare("SELECT DISTINCT day FROM total ORDER BY day")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap()
    };
    let first = now().as_second() / DAY;
    let at = days_later(KEEP_DAILY_DAYS - 1);
    store.tick(at).unwrap();
    assert_eq!(daily(&store), [first, first + 1, first + 10]);
    let before = store.totals(60, at).unwrap();
    for day in KEEP_DAILY_DAYS..=KEEP_DAILY_DAYS + 1 {
        store.tick(days_later(day)).unwrap();
        store.tick(days_later(day)).unwrap();
        assert_eq!(store.totals(60, days_later(day)).unwrap(), before);
    }
    assert_eq!(daily(&store), [first + 10]);
    assert_eq!(
        before,
        [Total {
            code: "panic".into(),
            version: "0.10.118".into(),
            windows: 2,
            linux: 4,
            busiest_day: 3,
            one: 3,
            few: 2,
            many: 1,
        }]
    );
    let after = days_later(KEEP_DAILY_DAYS + 1);
    let recent = store.totals(KEEP_DAILY_DAYS, after).unwrap();
    assert_eq!(recent[0].reports(), 1, "months stay out of a short range");
    let whole = counts(&store, &["--days", "30"], after).unwrap();
    assert!(whole.contains("whole months from 2026-12"), "{whole}");
    assert!(!counts(&store, &["--days", "14"], after)
        .unwrap()
        .contains("whole months"));
    let next_month = store.totals(20, days_later(40)).unwrap();
    assert!(next_month.is_empty(), "December ended before the range");
}

#[test]
fn a_day_takes_a_bounded_number_of_reports_and_versions() {
    let mut store = store();
    for n in 0..MAX_VERSIONS_PER_DAY as usize {
        let version = format!("9.9.{n}");
        assert_eq!(
            store.accept(&report(n, &version, "linux", &[("panic", "one")]), now()),
            Ok(())
        );
    }
    for (token, version) in [(90_000, "9.9.999"), (90_002, "0.10.118")] {
        let past = report(token, version, "linux", &[("panic", "one")]);
        assert_eq!(store.accept(&past, now()), Ok(()));
    }
    let totals = store.totals(1, now()).unwrap();
    assert_eq!(totals.len(), MAX_VERSIONS_PER_DAY as usize + 1);
    assert_eq!((&*totals[0].version, totals[0].reports()), (OTHER, 2));
    let table = counts(&store, &["--version", "other"], now()).unwrap();
    let note = "Reports from any version,\nthe one asked for included, may be in it";
    assert!(table.contains(note), "{table}");
    assert!(!table.contains("Full days"), "{table}");
    let missing = counts(&store, &["--version", "0.10.118"], now()).unwrap();
    assert!(missing.starts_with("No reports"), "{missing}");
    assert!(missing.contains(note), "{missing}");
    let elsewhere = counts(&store, &["--code", "ocr_failed"], now()).unwrap();
    assert!(!elsewhere.contains("'other'"), "{elsewhere}");
    for n in MAX_VERSIONS_PER_DAY as usize..MAX_REPORTS_PER_DAY as usize - 2 {
        assert_eq!(
            store.accept(&report(n, "9.9.1", "linux", &[("panic", "one")]), now()),
            Ok(()),
            "a version already seen today still counts"
        );
    }
    let next = report(90_001, "9.9.1", "linux", &[("panic", "one")]);
    assert_eq!(
        store.accept(&next, now()),
        Err(StatusCode::TOO_MANY_REQUESTS)
    );
    assert!(counts(&store, &[], now())
        .unwrap()
        .contains("refused later reports: 2026-12-23."));
    let retry = report(5, "9.9.5", "linux", &[("panic", "one")]);
    assert_eq!(
        store.accept(&retry, now()),
        Ok(()),
        "a retry is not a new report"
    );
    assert_eq!(store.accept(&next, days_later(1)), Ok(()));
}

#[test]
fn full_days_are_listed_for_every_day_the_table_covers() {
    let store = store();
    let today = now().as_second() / DAY;
    // 30 October, 10 November and 9 December.
    for ago in [54, 43, 14] {
        store
            .connection()
            .execute("INSERT INTO full_day(day) VALUES(?1)", [today - ago])
            .unwrap();
    }
    let month = counts(&store, &["--days", "30"], now()).unwrap();
    assert!(month.contains("whole months from 2026-11"), "{month}");
    assert!(
        month.contains("later reports: 2026-11-10, 2026-12-09."),
        "{month}"
    );
    let short = counts(&store, &["--days", "14"], now()).unwrap();
    assert!(!short.contains("Full days"), "{short}");
}

#[test]
fn a_long_range_never_names_a_month_that_is_gone() {
    let mut store = store();
    let at = |date: &str| -> Timestamp { format!("{date}T12:00:00Z").parse().unwrap() };
    store
        .accept(
            &report(1, "0.10.118", "linux", &[("panic", "one")]),
            at("2026-01-20"),
        )
        .unwrap();
    for (today, days, from, there) in [
        ("2026-12-31", "365", "2026-01", true),
        ("2027-01-01", "365", "2026-02", false),
        ("2027-01-10", "360", "2026-02", false),
    ] {
        store.tick(at(today)).unwrap();
        let table = counts(&store, &["--days", days], at(today)).unwrap();
        assert!(
            table.contains(&format!("whole months from {from} are")),
            "{today}: {table}"
        );
        assert_eq!(table.contains(".panic"), there);
    }
}

#[test]
fn what_is_deleted_leaves_the_database_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("diagnostics.db");
    let mut store = Store::open(&path).unwrap();
    let sent = report(0xfeed_face, "77.66.55", "linux", &[("panic", "one")]);
    store.accept(&sent, now()).unwrap();
    let holds = |text: &str| {
        let file = std::fs::read(&path).unwrap();
        file.windows(text.len()).any(|part| part == text.as_bytes())
    };
    assert!(holds(&sent.token) && holds("77.66.55linuxpanic"));
    store.tick(days_later(KEEP_DAILY_DAYS)).unwrap();
    assert!(!holds(&sent.token), "the token");
    assert!(!holds("77.66.55linuxpanic"), "the day's row");
    assert!(holds("77.66.55panic"), "the month's row");
    store.tick(days_later(KEEP_TOTALS_DAYS)).unwrap();
    assert!(!holds("77.66.55"), "the month's row");
}

#[test]
fn a_full_database_refuses_the_report_and_counts_nothing() {
    let mut store = store();
    store
        .accept(
            &report(1, "0.10.118", "windows", &[("panic", "one")]),
            now(),
        )
        .unwrap();
    store
        .connection()
        .execute_batch("PRAGMA max_page_count=1; CREATE TEMP TRIGGER full BEFORE INSERT ON total BEGIN SELECT RAISE(ABORT, 'full'); END;")
        .unwrap();
    let refused = report(2, "0.10.118", "windows", &[("panic", "one")]);
    assert_eq!(
        store.accept(&refused, now()),
        Err(StatusCode::SERVICE_UNAVAILABLE)
    );
    store
        .connection()
        .execute_batch("DROP TRIGGER full")
        .unwrap();
    assert_eq!(
        store.accept(&refused, now()),
        Ok(()),
        "its token was not used up"
    );
    assert_eq!(store.totals(1, now()).unwrap()[0].reports(), 2);
}

#[test]
fn counts_read_by_code_and_version_and_say_what_they_cannot_show() {
    let mut store = store();
    let mut token = 0;
    let mut send = |version: &str, os: &str, code: &str, count: &str, day: i64| {
        token += 1;
        store
            .accept(
                &report(token, version, os, &[(code, count)]),
                days_later(day),
            )
            .unwrap();
    };
    for day in 0..3 {
        send("0.10.118", "windows", "permission_denied", "few", day);
    }
    send("0.10.118", "linux", "permission_denied", "many", 2);
    send("0.10.119", "linux", "permission_denied", "one", 2);
    send("0.10.119", "linux", "ocr_failed", "one", 2);
    let today = days_later(2);

    let all = counts(&store, &[], today).unwrap();
    let rows: Vec<Vec<&str>> = all
        .lines()
        .skip(1)
        .take_while(|line| !line.is_empty())
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(
        rows,
        [
            vec![
                "scan.permission_denied",
                "0.10.118",
                "4",
                "3",
                "1",
                "2",
                "0",
                "3",
                "1"
            ],
            vec![
                "overlay.ocr_failed",
                "0.10.119",
                "1",
                "0",
                "1",
                "1",
                "1",
                "0",
                "0"
            ],
            vec![
                "scan.permission_denied",
                "0.10.119",
                "1",
                "0",
                "1",
                "1",
                "1",
                "0",
                "0"
            ],
        ]
    );
    assert!(all.contains("they are not players"));
    assert!(all.contains("no failure rate"));
    assert!(all.contains("can be a week or more"));
    assert!(all.contains("one player's whole report"));

    let one_day = counts(
        &store,
        &[
            "--days",
            "1",
            "--code",
            "permission_denied",
            "--version",
            "0.10.118",
        ],
        today,
    )
    .unwrap();
    assert!(one_day.lines().nth(1).unwrap().contains(" 2 "));
    assert!(!one_day.contains("0.10.119"));
    assert!(counts(&store, &["--version", "0.10.1"], today)
        .unwrap()
        .starts_with("No reports"));
    for wrong in [
        &["--days", "0"][..],
        &["--days", "366"],
        &["--days"],
        &["--code", "made_up"],
        &["--version", "new"],
        &["--all", "1"],
    ] {
        assert!(counts(&store, wrong, today).is_err(), "{wrong:?}");
    }
    assert!(cli::run(&["erase".into()], &store, today, &mut Vec::new()).is_err());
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
            .post(format!("{}/api/diagnostics/report", self.url));
        request.json(body).send().await.unwrap().status().as_u16()
    }
    async fn get(&self, path: &str) -> u16 {
        let request = self.client.get(format!("{}{path}", self.url));
        request.send().await.unwrap().status().as_u16()
    }
}

#[tokio::test]
async fn the_route_takes_every_code_at_once_and_reads_nothing_back() {
    let server = serve(100).await;
    let mut all = sample();
    all["problems"] = CODES
        .iter()
        .map(|(_, code)| json!({ "code": code, "count": "many" }))
        .collect();
    let answers = fixture()["answers"].clone();
    let final_answers: Vec<u16> = serde_json::from_value(answers["final"].clone()).unwrap();
    assert_eq!(answers["counted"], json!([204]));
    assert_eq!(server.send(&all).await, 204, "the largest report fits");
    assert_eq!(server.send(&all).await, 204);
    let totals = server.state.store.lock().unwrap().totals(1, now()).unwrap();
    assert_eq!(totals.len(), CODES.len());
    assert!(totals.iter().all(|t| t.reports() == 1));
    assert_eq!(server.send(&json!({ "v": 1 })).await, final_answers[0]);
    let mut huge = sample();
    huge["token"] = json!("a".repeat(MAX_BODY));
    assert_eq!(server.send(&huge).await, final_answers[1]);
    assert_eq!(server.get("/api/diagnostics/report").await, 405);
    for path in [
        "/api/diagnostics",
        "/api/diagnostics/counts",
        "/counts",
        "/",
    ] {
        assert_eq!(server.get(path).await, 404, "{path}");
    }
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
