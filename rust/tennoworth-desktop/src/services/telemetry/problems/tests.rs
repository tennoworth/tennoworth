use super::*;
use crate::services::diagnostics::{NotDone, ProblemHistory};
use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

fn fixture() -> Value {
    serde_json::from_str(include_str!(
        "../../../../../../tests/fixtures/diagnostics-report.json"
    ))
    .unwrap()
}

fn at(text: &str) -> Timestamp {
    text.parse().unwrap()
}

/// One entry of the history: hour, version, area, code and how many times.
fn entry(hour: &str, version: &str, area: &str, code: &str, count: u32) -> Value {
    json!({ "hour": hour, "version": version, "area": area, "code": code, "count": count })
}

fn history(entries: &[Value]) -> ProblemHistory {
    ProblemHistory {
        available: true,
        enabled: true,
        saved: true,
        entries: entries
            .iter()
            .map(|entry| serde_json::from_value(entry.clone()).unwrap())
            .collect(),
    }
}

fn agree(db: &Db, now: &str) -> Problems {
    db.set_settings(&consent_rows(db, true, at(now)).unwrap())
        .unwrap();
    Problems::new(true, true)
}

fn offered(db: &Db, problems: &Problems, now: &str, held: &ProblemHistory) -> Vec<Report> {
    prepare(db, problems, at(now), || Ok(held.clone()))
        .unwrap()
        .1
}

fn codes(reports: &[Report]) -> Vec<(ProblemCode, Count)> {
    reports
        .iter()
        .flat_map(|report| report.problems.iter().map(|p| (p.code, p.count)))
        .collect()
}

#[test]
fn a_report_reads_as_the_shared_example() {
    let mut denied = entry(
        "2026-12-20T10:00:00Z",
        "0.10.118",
        "scan",
        "permission_denied",
        1,
    );
    let mut http = entry(
        "2026-12-20T11:00:00Z",
        "0.10.118",
        "market",
        "http_error",
        2,
    );
    denied["http_status"] = Value::Null;
    http["http_status"] = json!(503);
    let made = reports(&history(&[denied, http]), 0, i64::MAX, Os::Windows).unwrap();
    assert_eq!(made.len(), 1);
    let mut sent = serde_json::to_value(&made[0]).unwrap();
    let expected = &fixture()["accepted"][0];
    let token = sent["token"].as_str().unwrap().to_string();
    assert_eq!(token.len(), 64);
    assert!(token
        .bytes()
        .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)));
    sent["token"] = expected["token"].clone();
    assert_eq!(&sent, expected);
    for example in fixture()["accepted"].as_array().unwrap() {
        let report: Report = serde_json::from_value(example.clone()).unwrap();
        assert_eq!(&serde_json::to_value(&report).unwrap(), example);
    }
}

#[test]
fn counts_and_areas_match_the_shared_list() {
    for case in fixture()["counts"].as_array().unwrap() {
        let times = u32::try_from(case["times"].as_u64().unwrap()).unwrap();
        assert_eq!(
            serde_json::to_value(Count::of(times)).unwrap(),
            case["count"]
        );
    }
    for (area, codes) in fixture()["codes"].as_object().unwrap() {
        for code in codes.as_array().unwrap() {
            let code: ProblemCode = serde_json::from_value(code.clone()).unwrap();
            assert_eq!(&serde_json::to_value(code.area()).unwrap(), area);
        }
    }
}

#[test]
fn nothing_from_before_the_player_agreed_is_sent() {
    let db = Db::open_in_memory().unwrap();
    let problems = agree(&db, "2026-12-20T10:20:00Z");
    let held = history(&[
        entry("2026-12-19T10:00:00Z", "0.10.118", "scan", "scan_busy", 1),
        // The hour the player agreed in may hold something from before it.
        entry("2026-12-20T10:00:00Z", "0.10.118", "crash", "panic", 1),
        entry(
            "2026-12-20T11:00:00Z",
            "0.10.118",
            "overlay",
            "ocr_failed",
            12,
        ),
        // This hour is not over, so it waits for the next report.
        entry(
            "2026-12-20T12:00:00Z",
            "0.10.118",
            "scan",
            "endpoint_rejected",
            1,
        ),
    ]);
    let made = offered(&db, &problems, "2026-12-20T12:30:00Z", &held);
    assert_eq!(codes(&made), [(ProblemCode::OcrFailed, Count::Many)]);
}

#[test]
fn a_day_has_one_report_a_version_and_nothing_is_sent_twice() {
    let db = Db::open_in_memory().unwrap();
    let problems = agree(&db, "2026-12-20T00:00:00Z");
    let mut entries = vec![
        entry("2026-12-20T01:00:00Z", "0.10.118", "scan", "scan_busy", 1),
        entry("2026-12-20T02:00:00Z", "0.10.118", "scan", "scan_busy", 1),
        entry("2026-12-20T02:00:00Z", "0.10.119", "scan", "scan_busy", 1),
    ];
    let first = offered(&db, &problems, "2026-12-20T03:10:00Z", &history(&entries));
    assert_eq!(
        codes(&first),
        [
            (ProblemCode::ScanBusy, Count::Few),
            (ProblemCode::ScanBusy, Count::One)
        ]
    );
    assert_ne!(first[0].version, first[1].version);
    assert_ne!(first[0].token, first[1].token);

    // Not delivered: offered again as it was, after a restart too.
    entries.push(entry(
        "2026-12-20T04:00:00Z",
        "0.10.119",
        "crash",
        "panic",
        1,
    ));
    let restarted = Problems::new(true, true);
    let again = offered(&db, &restarted, "2026-12-20T05:00:00Z", &history(&entries));
    assert_eq!(again, first);

    for report in &first {
        settle(&db, &problems, report.token, at("2026-12-20T05:00:00Z")).unwrap();
    }
    assert!(offered(&db, &problems, "2026-12-20T23:59:00Z", &history(&entries)).is_empty());
    let next = offered(&db, &problems, "2026-12-21T00:00:00Z", &history(&entries));
    assert_eq!(codes(&next), [(ProblemCode::Panic, Count::One)]);
}

#[test]
fn a_report_delivered_late_counts_as_that_days() {
    let db = Db::open_in_memory().unwrap();
    let problems = agree(&db, "2026-12-20T00:00:00Z");
    let mut entries = vec![entry(
        "2026-12-20T01:00:00Z",
        "0.10.118",
        "scan",
        "scan_busy",
        1,
    )];
    let late = offered(&db, &problems, "2026-12-20T03:00:00Z", &history(&entries));
    entries.push(entry(
        "2026-12-20T20:00:00Z",
        "0.10.118",
        "crash",
        "panic",
        1,
    ));
    settle(&db, &problems, late[0].token, at("2026-12-21T08:00:00Z")).unwrap();
    assert!(offered(&db, &problems, "2026-12-21T09:00:00Z", &history(&entries)).is_empty());
    assert_eq!(
        codes(&offered(
            &db,
            &problems,
            "2026-12-22T09:00:00Z",
            &history(&entries)
        )),
        [(ProblemCode::Panic, Count::One)]
    );
}

#[test]
fn an_undeliverable_report_is_dropped_after_a_week() {
    let db = Db::open_in_memory().unwrap();
    let problems = agree(&db, "2026-12-01T00:00:00Z");
    let held = history(&[entry(
        "2026-12-01T01:00:00Z",
        "0.10.118",
        "scan",
        "scan_busy",
        1,
    )]);
    let first = offered(&db, &problems, "2026-12-01T03:00:00Z", &held);
    assert_eq!(
        offered(&db, &problems, "2026-12-08T03:00:00Z", &held),
        first
    );
    assert!(offered(&db, &problems, "2026-12-09T03:00:00Z", &held).is_empty());
}

#[test]
fn nothing_is_made_when_nothing_broke_or_the_history_is_off() {
    let db = Db::open_in_memory().unwrap();
    let problems = agree(&db, "2026-12-20T00:00:00Z");
    assert!(offered(&db, &problems, "2026-12-20T03:00:00Z", &history(&[])).is_empty());
    let mut held = history(&[entry(
        "2026-12-20T01:00:00Z",
        "0.10.118",
        "scan",
        "scan_busy",
        1,
    )]);
    // An empty pass does not use up the day.
    assert_eq!(
        offered(&db, &problems, "2026-12-20T03:00:00Z", &held).len(),
        1
    );
    held.enabled = false;
    assert!(offered(&db, &problems, "2026-12-20T03:00:00Z", &held).is_empty());
    assert!(
        load(&db).unwrap().waiting.is_empty(),
        "the codes are gone too"
    );
    assert!(prepare(&db, &problems, at("2026-12-20T03:00:00Z"), || Err(NotDone)).is_err());
}

#[test]
fn deleting_the_history_deletes_what_was_taken_from_it() {
    let db = Db::open_in_memory().unwrap();
    let problems = agree(&db, "2026-12-20T00:00:00Z");
    let held = history(&[entry(
        "2026-12-20T01:00:00Z",
        "0.10.118",
        "scan",
        "scan_busy",
        1,
    )]);
    let now = "2026-12-20T03:00:00Z";
    assert_eq!(offered(&db, &problems, now, &held).len(), 1);
    problems
        .forget_waiting(&db, at("2026-12-20T03:00:00Z"))
        .unwrap();
    assert!(load(&db).unwrap().waiting.is_empty());

    // Read before it was deleted, stored after: refused.
    let raced = prepare(&db, &problems, at("2026-12-21T03:00:00Z"), || {
        problems
            .forget_waiting(&db, at("2026-12-20T03:00:00Z"))
            .unwrap();
        Ok(history(&[entry(
            "2026-12-20T04:00:00Z",
            "0.10.118",
            "crash",
            "panic",
            1,
        )]))
    });
    assert!(raced.unwrap().1.is_empty());
    assert!(load(&db).unwrap().waiting.is_empty());

    let never = Db::open_in_memory().unwrap();
    Problems::new(true, false)
        .forget_waiting(&never, at("2026-12-20T03:00:00Z"))
        .unwrap();
    assert_eq!(never.get_setting(QUEUE).unwrap(), None);
}

#[test]
fn a_damaged_queue_sends_nothing() {
    let db = Db::open_in_memory().unwrap();
    let problems = agree(&db, "2026-12-20T00:00:00Z");
    let held = history(&[entry(
        "2026-12-20T01:00:00Z",
        "0.10.118",
        "scan",
        "scan_busy",
        1,
    )]);
    for broken in ["", "{}", "{broken"] {
        db.set_setting(QUEUE, broken).unwrap();
        assert!(prepare(&db, &problems, at("2026-12-20T03:00:00Z"), || Ok(
            held.clone()
        ))
        .is_err());
        assert!(!readable(&db));
    }
    // Deleting the history still works, and starts over from now.
    problems
        .forget_waiting(&db, at("2026-12-20T03:20:00Z"))
        .unwrap();
    assert!(readable(&db));
    assert!(offered(&db, &problems, "2026-12-20T05:00:00Z", &held).is_empty());
    let later = history(&[entry(
        "2026-12-20T04:00:00Z",
        "0.10.118",
        "scan",
        "scan_busy",
        1,
    )]);
    assert_eq!(
        offered(&db, &problems, "2026-12-20T05:00:00Z", &later).len(),
        1
    );
}

struct Service {
    url: String,
    requests: tokio::sync::mpsc::UnboundedReceiver<String>,
}

/// Answers each request with the next status, or holds the last one open.
async fn service(answers: &'static [u16]) -> Service {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let (seen, requests) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        let mut answers = answers.iter();
        loop {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut data = Vec::new();
            loop {
                let mut chunk = [0u8; 4096];
                let read = socket.read(&mut chunk).await.unwrap();
                data.extend_from_slice(&chunk[..read]);
                let text = String::from_utf8_lossy(&data).to_string();
                let length = text
                    .to_lowercase()
                    .lines()
                    .find_map(|line| line.strip_prefix("content-length: ")?.parse::<usize>().ok());
                if let (Some((_, body)), Some(length)) = (text.split_once("\r\n\r\n"), length) {
                    if body.len() >= length {
                        break;
                    }
                }
                if read == 0 {
                    break;
                }
            }
            let _ = seen.send(String::from_utf8(data).unwrap());
            let Some(status) = answers.next() else {
                std::future::pending::<()>().await;
                return;
            };
            let _ = socket
                .write_all(
                    format!(
                        "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    )
                    .as_bytes(),
                )
                .await;
        }
    });
    Service { url, requests }
}

fn sample() -> Report {
    serde_json::from_value(fixture()["accepted"][0].clone()).unwrap()
}

#[tokio::test]
async fn a_request_carries_the_report_and_nothing_about_the_player() {
    let mut service = service(&[204]).await;
    let problems = Problems::new(true, true);
    let signal = problems.switch.now();
    let client = usage::client().unwrap();
    assert!(deliver(&client, &service.url, &sample(), &problems.switch, signal).await);
    let request = service.requests.recv().await.unwrap();
    let (head, body) = request.split_once("\r\n\r\n").unwrap();
    assert_eq!(
        serde_json::from_str::<Value>(body).unwrap(),
        fixture()["accepted"][0]
    );
    for field in [
        "cookie:",
        "authorization:",
        "user-agent:",
        "platform:",
        "language:",
        "referer:",
    ] {
        assert!(!head.to_lowercase().contains(field), "{field}");
    }
}

#[tokio::test]
async fn only_a_final_answer_settles_a_report() {
    let answers = fixture()["answers"].clone();
    let listed =
        |name: &str| -> Vec<u16> { serde_json::from_value(answers[name].clone()).unwrap() };
    let problems = Problems::new(true, true);
    let signal = problems.switch.now();
    let client = usage::client().unwrap();
    // The last group is not the service's: a proxy's challenge, a route that is
    // not there yet, a redirect.
    for (statuses, settled) in [
        (listed("counted"), true),
        (listed("final"), true),
        (listed("later"), false),
        (vec![401, 403, 404, 405, 422, 302, 500, 502], false),
    ] {
        for status in statuses {
            let service = service(Vec::leak(vec![status])).await;
            let done = deliver(&client, &service.url, &sample(), &problems.switch, signal).await;
            assert_eq!(done, settled, "{status}");
        }
    }
    assert!(
        !deliver(
            &client,
            "http://127.0.0.1:1/",
            &sample(),
            &problems.switch,
            signal
        )
        .await
    );
}

#[tokio::test]
async fn lowering_the_level_or_deleting_the_history_stops_a_request_at_once() {
    let client = usage::client().unwrap();
    for stop in [
        (|problems: &Problems| problems.switch(false)) as fn(&Problems),
        |problems| {
            problems
                .forget_waiting(&Db::open_in_memory().unwrap(), Timestamp::now())
                .unwrap();
        },
    ] {
        let mut service = service(&[]).await;
        let problems = Problems::new(true, true);
        let signal = problems.switch.now();
        let report = sample();
        let sending = deliver(&client, &service.url, &report, &problems.switch, signal);
        let stopping = async {
            service.requests.recv().await.unwrap();
            stop(&problems);
        };
        let (done, ()) = tokio::time::timeout(Duration::from_secs(3), async {
            tokio::join!(sending, stopping)
        })
        .await
        .expect("cancelled, not timed out");
        assert!(!done);

        // Made before the change, so agreeing again does not let it out.
        problems.switch(true);
        let mut answering = self::service(&[204]).await;
        assert!(!deliver(&client, &answering.url, &report, &problems.switch, signal).await);
        assert!(answering.requests.try_recv().is_err());
    }
}
