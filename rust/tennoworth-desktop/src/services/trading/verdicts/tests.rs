use super::*;
use crate::contracts::trading::{LogPosition, TradeEvent, TradeItem};
use crate::persistence::{LineOutcome, SnapshotItem, SnapshotRank};
use market_domain::listing::check_lines;
use market_domain::orders::OwnSellOrder;
use serde_json::{json, Map, Value};

fn fixture() -> Value {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../tests/fixtures/order-verdict/cases.json");
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

/// A fish's path: the bare one is its smallest size.
fn fish_path(slug: &str, subtype: Option<&str>) -> String {
    let size = match subtype {
        Some("medium") => "Medium",
        Some("large") => "Large",
        _ => "",
    };
    format!("/Lotus/Types/Items/Fish/Test/{slug}Item{size}")
}

fn is_fish(facts: &Value) -> bool {
    facts["subtypes"]
        .as_array()
        .is_some_and(|sizes| sizes.iter().any(|size| size == "large"))
}

/// The market a case's item facts come from: tags the scan reads (or does
/// not), a priced rank, a path for each item a path names, and a recipe for
/// each set, one with a part the market does not know when it is unresolved.
fn market_of(input: &Value) -> MarketData {
    let (mut items, mut paths, mut catalog, mut sets) =
        (Map::new(), Map::new(), Map::new(), Map::new());
    for (slug, facts) in input["items"].as_object().unwrap() {
        let ranked = facts["ranked"].as_bool().unwrap_or(false);
        let priced = facts["priced_rank"].as_u64();
        let tags = match (facts["scanned"].as_bool().unwrap_or(false), ranked) {
            (false, _) => json!(["ayatan_sculpture"]),
            (true, true) if priced.is_none() => json!(["mod"]),
            (true, _) => json!(["prime"]),
        };
        items.insert(
            slug.clone(),
            json!({
                "tags": tags,
                "subtypes": facts["subtypes"].clone(),
                "ranked": priced.map(|rank| json!({ "rank": rank })),
            }),
        );
        if facts["named"].as_bool().unwrap_or(false) {
            let path = if is_fish(facts) {
                fish_path(slug, None)
            } else {
                format!("/Lotus/Test/{slug}")
            };
            paths.insert(path, json!({ "name": slug, "slug": slug }));
        }
        catalog.insert(slug.clone(), json!(slug));
    }
    for (set, recipe) in input["recipes"].as_object().unwrap() {
        let mut parts: Vec<Value> = recipe["parts"]
            .as_object()
            .unwrap()
            .iter()
            .map(|(part, count)| json!({ "slug": part, "quantity": count }))
            .collect();
        if !recipe["error"].is_null() {
            parts.push(json!({ "slug": "unknown_part", "quantity": 1 }));
        }
        sets.insert(set.clone(), json!({ "name": set, "parts": parts }));
    }
    serde_json::from_value(json!({
        "items": items,
        "path_to_info": paths,
        "catalog": catalog,
        "set_to_parts": sets,
    }))
    .unwrap()
}

/// One trade of `items` (name, copies, direction), a while after the scan.
fn trade(
    db: &Db,
    at: i64,
    end: u64,
    items: Vec<(String, i64, &str)>,
    outcome: Option<LineOutcome>,
) {
    let event = TradeEvent {
        partner: "Buyer".into(),
        kind: "trade".into(),
        plat: 0,
        items: items
            .into_iter()
            .map(|(name, qty, direction)| TradeItem {
                name,
                qty,
                direction: direction.into(),
            })
            .collect(),
        log_stamp: None,
    };
    let position = LogPosition {
        session: "test".into(),
        start: end - 1,
        end,
        observed_after: at,
    };
    let outcomes = vec![outcome; event.items.len()];
    db.insert_trade(&event, at, &position, &outcomes).unwrap();
}

/// A case's trades: each item given, settling or received as its own line,
/// a copy at a rank named the way the log prints a mod's.
fn record_window(db: &Db, window: &Value) {
    let (_, taken) = db.latest_snapshot_stamp().unwrap().unwrap();
    let mut end = 1;
    let mut line = |name: String, qty: i64, direction: &str, outcome| {
        trade(db, taken + 60, end, vec![(name, qty, direction)], outcome);
        end += 1;
    };
    for (moved, outcome) in [("given", None), ("settling", Some(LineOutcome::AwaitsScan))] {
        for (slug, copies) in window[moved].as_object().into_iter().flatten() {
            if let Some(n) = copies["copies"].as_i64().filter(|n| *n > 0) {
                line(slug.clone(), n, "given", outcome);
            }
            for (rank, n) in copies["ranks"].as_object().into_iter().flatten() {
                line(
                    format!("{slug} (RARE RANK {rank})"),
                    n.as_i64().unwrap(),
                    "given",
                    outcome,
                );
            }
        }
    }
    for slug in window["received"].as_array().into_iter().flatten() {
        line(slug.as_str().unwrap().into(), 1, "received", None);
    }
    if window["unnamed"].as_bool().unwrap_or(false) {
        line("Something Nothing Names".into(), 1, "received", None);
    }
}

/// The database a case's scan, keep rules and trades are recorded in.
fn db_of(input: &Value) -> Db {
    let db = Db::open_in_memory().unwrap();
    let keep = &input["keep"];
    db.set_setting(
        "reserve-copies",
        &keep["reserve_copies"].as_u64().unwrap().to_string(),
    )
    .unwrap();
    if keep["ranked"] == true {
        db.set_setting("reserve-ranked-copies", "true").unwrap();
    }
    db.set_setting(
        "protected-selling-plan-v1",
        &json!({ "reserves": keep["reserves"], "goal": keep["goal"] }).to_string(),
    )
    .unwrap();
    let (mut items, mut ranks) = (Vec::new(), Vec::new());
    for row in input["rows"].as_array().unwrap() {
        let slug = row["slug"].as_str().unwrap();
        let count = row["count"].as_i64().unwrap();
        if let Some(rank) = row["rank"].as_i64() {
            ranks.push(SnapshotRank {
                slug: format!("/Lotus/Test/{slug}"),
                rank,
                count,
                in_use: row["in_use"].as_i64().unwrap_or(0),
            });
            continue;
        }
        let path = if is_fish(&input["items"][slug]) {
            fish_path(slug, row["subtype"].as_str())
        } else {
            format!("/Lotus/Test/{slug}")
        };
        items.push(SnapshotItem {
            slug: path,
            count,
            leveled: row["leveled"].as_i64().unwrap_or(0),
        });
    }
    for unnamed in 0..input["unresolved"].as_u64().unwrap() {
        items.push(SnapshotItem {
            slug: format!("/Lotus/Unknown/Entry{unnamed}"),
            count: 1,
            leveled: 0,
        });
    }
    db.record_snapshot("memory", None, &items, &ranks).unwrap();
    record_window(&db, &input["window"]);
    db
}

fn judge_of(input: &Value) -> Judge {
    Judge {
        evidence: serde_json::from_value(input["evidence"].clone()).unwrap(),
        book_at_scan: serde_json::from_value(input["book_at_scan"].clone()).unwrap(),
        started_at: input["started_at"].as_i64(),
        scan_settles: input["window"]["settling"]
            .as_object()
            .is_some_and(|settling| !settling.is_empty()),
    }
}

fn book_of(input: &Value) -> Option<OwnSellBook> {
    let orders = input["orders"].as_array()?;
    Some(OwnSellBook {
        orders: orders
            .iter()
            .map(|order| OwnSellOrder {
                id: order["id"].as_str().unwrap().into(),
                slug: order["slug"].as_str().unwrap().into(),
                rank: order["rank"].as_u64(),
                subtype: order["subtype"].as_str().map(Into::into),
                quantity: u32::try_from(order["quantity"].as_u64().unwrap()).unwrap(),
                platinum: 10,
                per_trade: 1,
                visible: true,
                created_at: order["created_at"].as_i64(),
            })
            .collect(),
        left_out: Vec::new(),
    })
}

/// Why a case cannot be recorded the way the app records a scan, if it
/// cannot: a recorded scan always counts what it could not name, and a relic
/// is named through the reward catalogue this test does not build.
fn inexpressible(input: &Value) -> Option<&'static str> {
    if input["unresolved"].is_null() {
        return Some("a recorded scan always counts what it could not name");
    }
    input["items"]
        .as_object()
        .unwrap()
        .keys()
        .any(|slug| slug.ends_with("_relic"))
        .then_some("a relic is named through the reward catalogue")
}

/// The order-verdict fixture, recorded as the app records a scan, its trades
/// and the account's orders: every surface's verdicts come from the same
/// database rows the domain cases describe.
#[test]
fn order_verdicts_match_the_fixture_from_a_recorded_scan() {
    let fixture = fixture();
    let mut skipped = Vec::new();
    for case in fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let mut input = fixture["base"].clone();
        for (key, value) in case["input"].as_object().unwrap() {
            input[key] = value.clone();
        }
        if let Some(why) = inexpressible(&input) {
            skipped.push((name, why));
            continue;
        }
        let market = market_of(&input);
        let db = db_of(&input);
        let judge = judge_of(&input);
        let book = book_of(&input);
        let verdicts = order_verdicts(&db, &market, &judge, book.as_ref()).unwrap();
        assert_eq!(verdicts.evidence, judge.evidence, "{name}");
        assert_eq!(
            serde_json::to_value(&verdicts.orders).unwrap(),
            case["expect"]["orders"],
            "{name}: verdicts"
        );
        if let Some(lines) = case["expect"].get("lines") {
            let muted = market_domain::listing::muted_in_setting(Some(
                &json!({ "muted": case.get("muted").cloned().unwrap_or(json!([])) }).to_string(),
            ));
            let book = book.as_ref().unwrap();
            let listings = book.holdings().unwrap();
            assert_eq!(
                serde_json::to_value(check_lines(&listings, &verdicts.orders, &muted)).unwrap(),
                *lines,
                "{name}: trade check lines"
            );
            let told = crate::services::trading::trade_check::judged_lines(
                &db,
                &market,
                &judge,
                book,
                &muted,
                str::to_owned,
            )
            .unwrap();
            assert_eq!(
                told.len(),
                lines.as_array().unwrap().len(),
                "{name}: {told:?}"
            );
        }
    }
    assert_eq!(
        skipped.len(),
        2,
        "a new case the recorded scan cannot express: {skipped:?}"
    );
}

#[test]
fn a_sale_waiting_for_a_scan_that_is_not_coming_counts_as_given() {
    let copies = |n| market_domain::holdings::TradedCopies {
        copies: n,
        ranks: BTreeMap::from([(3, 1)]),
    };
    let mut input: HoldingsInput = serde_json::from_value(fixture()["base"].clone()).unwrap();
    input.window.given.insert("barrel".into(), copies(1));
    input.window.settling.insert("barrel".into(), copies(2));
    input.window.settling.insert("receiver".into(), copies(1));
    let coming = Judge {
        scan_settles: true,
        ..Judge::default()
    };
    let mut settled = input.clone();
    coming.apply(&mut settled);
    assert_eq!(settled.window, input.window, "the coming scan settles them");

    Judge::default().apply(&mut input);
    assert!(input.window.settling.is_empty());
    assert_eq!(
        input.window.given,
        BTreeMap::from([
            (
                "barrel".to_owned(),
                market_domain::holdings::TradedCopies {
                    copies: 3,
                    ranks: BTreeMap::from([(3, 2)]),
                }
            ),
            ("receiver".to_owned(), copies(1)),
        ])
    );
}

#[test]
fn unread_or_partly_read_orders_leave_every_listing_unchecked() {
    let input = json!({
        "items": { "barrel": { "scanned": true, "named": true } },
        "recipes": {},
    });
    let market = market_of(&input);
    let db = Db::open_in_memory().unwrap();
    db.record_snapshot(
        "memory",
        None,
        &[SnapshotItem {
            slug: "/Lotus/Test/barrel".into(),
            count: 1,
            leveled: 0,
        }],
        &[],
    )
    .unwrap();
    let judge = Judge {
        evidence: Evidence::Watched,
        ..Judge::default()
    };
    let unread = order_verdicts(&db, &market, &judge, None).unwrap();
    assert!(unread.orders.is_empty());
    let order = OwnSellOrder {
        id: "o1".into(),
        slug: "barrel".into(),
        rank: None,
        subtype: None,
        quantity: 3,
        platinum: 10,
        per_trade: 1,
        visible: true,
        created_at: None,
    };
    let partial: OwnSellBook = OwnSellBook {
        orders: vec![order],
        left_out: vec![market_domain::orders::LeftOut::UnknownItem],
    };
    assert!(order_verdicts(&db, &market, &judge, Some(&partial))
        .unwrap()
        .orders
        .is_empty());
    assert_eq!(
        unread.evidence,
        Evidence::Watched,
        "the evidence is still said"
    );
    let (_, taken_at) = db.latest_snapshot_stamp().unwrap().unwrap();
    assert_eq!(
        unread.watched_until,
        Some(taken_at * 1000 + market_domain::holdings::SCAN_TRUSTED_MS),
        "a watched scan says when it stops being vouched for"
    );
    let unwatched = Judge {
        evidence: Evidence::Unwatched,
        ..Judge::default()
    };
    assert_eq!(
        order_verdicts(&db, &market, &unwatched, None)
            .unwrap()
            .watched_until,
        None
    );
}

/// The one-click fix is judged again against the orders read for it, so a
/// fix chosen before another order changed cannot cut a copy the keep rules
/// leave free.
#[test]
fn a_quantity_fix_is_judged_again_against_the_current_orders() {
    let input = json!({
        "items": {
            "murkray": { "scanned": true, "named": true, "subtypes": ["small", "medium", "large"] },
            "braton_prime_barrel": { "scanned": true, "named": true },
            "braton_prime_receiver": { "scanned": true, "named": true },
            "braton_prime_set": { "scanned": true, "named": false },
        },
        "recipes": {
            "braton_prime_set": { "parts": { "braton_prime_barrel": 1, "braton_prime_receiver": 1 } },
        },
    });
    let market = market_of(&input);
    let db = Db::open_in_memory().unwrap();
    db.record_snapshot(
        "memory",
        None,
        &[
            SnapshotItem {
                slug: fish_path("murkray", None),
                count: 2,
                leveled: 0,
            },
            SnapshotItem {
                slug: fish_path("murkray", Some("large")),
                count: 2,
                leveled: 0,
            },
            SnapshotItem {
                slug: "/Lotus/Test/braton_prime_barrel".into(),
                count: 4,
                leveled: 0,
            },
            SnapshotItem {
                slug: "/Lotus/Test/braton_prime_receiver".into(),
                count: 2,
                leveled: 0,
            },
        ],
        &[],
    )
    .unwrap();
    db.set_setting("reserve-copies", "1").unwrap();
    let watched = Judge {
        evidence: Evidence::Watched,
        started_at: Some(10_000_000),
        ..Judge::default()
    };
    let order = |id: &str, slug: &str, subtype: Option<&str>, quantity| OwnSellOrder {
        id: id.into(),
        slug: slug.into(),
        rank: None,
        subtype: subtype.map(Into::into),
        quantity,
        platinum: 20,
        per_trade: 1,
        visible: true,
        created_at: Some(1_000_000),
    };
    let book = |orders| OwnSellBook {
        orders,
        left_out: Vec::new(),
    };
    let fix = |judge: &Judge, book: &OwnSellBook, id: &str, kind, suggested| {
        quantity_fix(&db, &market, judge, book, id, kind, suggested)
    };

    // Own 4 barrels, keep 1, a set x1 and the barrel x3: the barrel fits 2.
    let with_set = book(vec![
        order("set", "braton_prime_set", None, 1),
        order("barrel", "braton_prime_barrel", None, 3),
    ]);
    assert_eq!(
        fix(&watched, &with_set, "barrel", QuantityKind::Kept, 2),
        Ok(QuantityFix::SetQuantity(2))
    );
    assert!(
        fix(&watched, &with_set, "barrel", QuantityKind::Kept, 1)
            .is_err_and(|e| e.code == "verdict_changed"),
        "never below what the keep rules leave"
    );
    assert!(
        fix(
            &Judge {
                evidence: Evidence::Unwatched,
                ..watched.clone()
            },
            &with_set,
            "barrel",
            QuantityKind::Kept,
            2
        )
        .is_err_and(|e| e.code == "verdict_changed"),
        "never on a scan the app cannot vouch for"
    );
    // The set listing deleted since: x3 is legitimate, so nothing is cut.
    let set_deleted = book(vec![order("barrel", "braton_prime_barrel", None, 3)]);
    assert!(fix(&watched, &set_deleted, "barrel", QuantityKind::Kept, 2)
        .is_err_and(|e| e.code == "verdict_changed"));
    assert!(fix(&watched, &set_deleted, "gone", QuantityKind::Kept, 2)
        .is_err_and(|e| e.code == "verdict_changed"));

    // Own 2 receivers, keep 1: the set x1 and a receiver x2 together list
    // more receivers than owned. Flagged, but never cut with one click.
    let over = book(vec![
        order("set", "braton_prime_set", None, 1),
        order("receiver", "braton_prime_receiver", None, 2),
    ]);
    let flagged = holdings(&db, &market, &watched, over.holdings()).unwrap();
    assert_eq!(
        flagged.orders["receiver"].kind,
        Some(QuantityKind::OverListed)
    );
    assert!(
        fix(&watched, &over, "receiver", QuantityKind::OverListed, 0)
            .is_err_and(|e| e.code == "verdict_changed")
    );

    // Murkray small x2 and large x2, keep 1: the first size cut leaves what
    // keep 1 leaves, so the other size is no longer offered a cut.
    let both = book(vec![
        order("small", "murkray", Some("small"), 2),
        order("large", "murkray", Some("large"), 2),
    ]);
    let sizes = holdings(&db, &market, &watched, both.holdings()).unwrap();
    let small = &sizes.orders["small"];
    assert_eq!(
        (small.kind, small.fits),
        (Some(QuantityKind::Kept), Some(1))
    );
    assert_eq!(
        fix(&watched, &both, "small", QuantityKind::Kept, 1),
        Ok(QuantityFix::SetQuantity(1))
    );
    let first_done = book(vec![
        order("small", "murkray", Some("small"), 1),
        order("large", "murkray", Some("large"), 2),
    ]);
    assert!(fix(&watched, &first_done, "large", QuantityKind::Kept, 1)
        .is_err_and(|e| e.code == "verdict_changed"));

    // A goal that no longer resolves offers no cut until it is reviewed.
    db.set_setting(
        "protected-selling-plan-v1",
        r#"{"reserves":{},"goal":"retired_set"}"#,
    )
    .unwrap();
    assert!(fix(&watched, &with_set, "barrel", QuantityKind::Kept, 2)
        .is_err_and(|e| e.code == "verdict_changed"));
}

#[test]
fn a_listing_of_nothing_owned_is_deleted_and_one_over_the_scan_lowered() {
    let input = json!({
        "items": {
            "barrel": { "scanned": true, "named": true },
            "receiver": { "scanned": true, "named": true },
        },
        "recipes": {},
    });
    let market = market_of(&input);
    let db = Db::open_in_memory().unwrap();
    db.record_snapshot(
        "memory",
        None,
        &[SnapshotItem {
            slug: "/Lotus/Test/barrel".into(),
            count: 1,
            leveled: 0,
        }],
        &[],
    )
    .unwrap();
    let watched = Judge {
        evidence: Evidence::Watched,
        started_at: Some(10_000_000),
        ..Judge::default()
    };
    let order = |id: &str, slug: &str, quantity| OwnSellOrder {
        id: id.into(),
        slug: slug.into(),
        rank: None,
        subtype: None,
        quantity,
        platinum: 20,
        per_trade: 1,
        visible: true,
        created_at: Some(1_000_000),
    };
    let book = OwnSellBook {
        orders: vec![
            order("barrel", "barrel", 3),
            order("receiver", "receiver", 1),
        ],
        left_out: Vec::new(),
    };
    let fix = |id: &str, kind, suggested| {
        quantity_fix(&db, &market, &watched, &book, id, kind, suggested)
    };
    assert_eq!(
        fix("barrel", QuantityKind::Excess, 1),
        Ok(QuantityFix::SetQuantity(1))
    );
    assert_eq!(
        fix("receiver", QuantityKind::NotOwned, 0),
        Ok(QuantityFix::Delete)
    );
    assert!(
        fix("receiver", QuantityKind::Excess, 0).is_err_and(|e| e.code == "verdict_changed"),
        "a fix chosen for another verdict"
    );
    let unwatched = Judge {
        evidence: Evidence::Unwatched,
        ..watched.clone()
    };
    assert!(
        quantity_fix(
            &db,
            &market,
            &unwatched,
            &book,
            "receiver",
            QuantityKind::NotOwned,
            0
        )
        .is_err_and(|e| e.code == "verdict_changed"),
        "a verdict to check is never fixed in one click"
    );
}

#[test]
fn gather_reads_the_scan_the_book_before_its_walk_and_the_scanner_from_the_app() {
    use crate::services::inventory::auto_scan::{AutoScanSettings, AutoScanState};
    use crate::services::wfm::session::WfmSession;
    use std::sync::Arc;
    use tauri::Manager;

    let app = tauri::test::mock_builder()
        .build(tauri::test::mock_context(tauri::test::noop_assets()))
        .unwrap();
    let db = Db::open_in_memory().unwrap();
    assert_eq!(
        Judge::gather(app.handle(), &db),
        Judge::default(),
        "nothing scanned judges nothing"
    );

    let id = db
        .record_snapshot(
            "memory",
            None,
            &[SnapshotItem {
                slug: "/Lotus/Test/a".into(),
                count: 2,
                leveled: 0,
            }],
            &[],
        )
        .unwrap();
    let started = crate::services::unix_now() - 30;
    db.save_allowance(crate::services::game_log::allowance::Observation::scanned(
        "account".into(),
        id,
        &json!({"TradesRemaining": 8}),
        None,
        None,
        started,
        started + 20,
    ))
    .unwrap();
    let path = std::env::temp_dir().join(format!("verdicts-gather-{}.jwt", std::process::id()));
    let session = Arc::new(WfmSession::for_test(path));
    // The name another test may leave the game log playing as, so the
    // evidence does not hang on which test ran first.
    session.debug_set_unlocked(wfm_trading::orders::listing::Unlocked {
        jwt: "jwt.header.body.sig".into(),
        username: "Tenno-One".into(),
        ingame_name: None,
        platform: "pc".into(),
        catalog: Arc::default(),
        id_to_item: Arc::default(),
    });
    let reads = Arc::clone(&session.require_signed_in().unwrap().reads);
    reads.start_read().keep_read_at(
        OwnSellBook {
            orders: vec![OwnSellOrder {
                id: "order".into(),
                slug: "a".into(),
                rank: None,
                subtype: None,
                quantity: 2,
                platinum: 10,
                per_trade: 1,
                visible: true,
                created_at: None,
            }],
            left_out: Vec::new(),
        },
        started - 5,
    );
    reads.note_walk(started);
    app.manage(session);
    app.manage(AutoScanState::new(AutoScanSettings {
        enabled: true,
        ..AutoScanSettings::default()
    }));

    assert_eq!(
        Judge::gather(app.handle(), &db),
        Judge {
            evidence: Evidence::Unwatched,
            book_at_scan: Some(BTreeMap::from([("order".to_owned(), 2)])),
            started_at: Some(started * 1000),
            scan_settles: true,
        },
        "a game scan the log did not follow, with the book read before its walk"
    );
    db.set_setting(crate::services::trading::trades::SETTING_AUTO_CLOSE, "off")
        .unwrap();
    assert!(
        !Judge::gather(app.handle(), &db).scan_settles,
        "no sale waits for a scan with the follow-up off"
    );
}
