//! Build gate: the full-shape `market.json` the `build` stage renders from the
//! frozen build fixtures.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    reason = "integration-test helpers may panic to fail the test and are never shipped"
)]

mod common;
use common::*;

#[test]
fn build_produces_full_shape_market_json() {
    let dir = stage_fixtures("build");
    let out = run(
        &[
            "build",
            "--fixtures-dir",
            dir.to_str().unwrap(),
            "--now",
            "2026-07-01T12:00:00Z",
        ],
        &dir,
    );
    assert!(
        out.status.success(),
        "build failed:\n{}",
        String::from_utf8_lossy(&out.stderr)
    );

    let market_path = dir.join("market.json");
    assert!(market_path.exists(), "market.json not written");
    let snap: serde_json::Value = serde_json::from_slice(&std::fs::read(&market_path).unwrap())
        .expect("market.json is valid JSON");

    // The site's prerendered pages refresh from the slim copy written beside it.
    let public: serde_json::Value = serde_json::from_slice(
        &std::fs::read(dir.join("market-public.json")).expect("market-public.json written"),
    )
    .expect("market-public.json is valid JSON");
    assert_eq!(public["updated_at"], snap["updated_at"]);
    let home: serde_json::Value = serde_json::from_slice(
        &std::fs::read(dir.join("market-home.json")).expect("market-home.json written"),
    )
    .expect("market-home.json is valid JSON");
    assert_eq!(home["items"], snap["items"]);
    assert!(home.get("path_to_info").is_none());
    assert_eq!(
        public["items"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>(),
        snap["items"]
            .as_object()
            .unwrap()
            .keys()
            .collect::<Vec<_>>()
    );

    // The homepage's hand-off strip renders these as they are, so they ship in
    // its copy and name priced rows.
    assert_eq!(home["handoff_sample"], snap["handoff_sample"]);
    assert!(public.get("handoff_sample").is_none());
    // The vaulted chassis first, then the rising mod, then the most traded
    // row left; each scored at its clearing price for the sample count.
    assert_eq!(
        snap["handoff_sample"],
        serde_json::json!([
            { "slug": "volt_prime_chassis", "owned": 3, "score": 75 },
            { "slug": "primed_continuity", "owned": 1, "score": 42 },
            { "slug": "volt_prime_chassis_blueprint", "owned": 2, "score": 38 },
        ])
    );
    let obj = snap.as_object().expect("market.json is an object");
    for key in [
        "updated_at",
        "platform",
        "item_count",
        "catalog_count",
        "source",
        "catalog",
        "items",
        "path_to_info",
        "set_to_parts",
        "relic_rewards",
        "vault_status",
        "baro",
        "surface_fetched_at",
    ] {
        assert!(obj.contains_key(key), "missing required key {key}");
    }

    let items = obj["items"].as_object().expect("items is an object");
    assert!(!items.is_empty(), "empty items");
    assert!(
        items.contains_key("primed_continuity"),
        "missing primed_continuity"
    );

    let priced = items
        .values()
        .filter(|it| {
            it["low_sell"].as_f64().unwrap_or(0.0) > 0.0
                || it["avg"].as_f64().unwrap_or(0.0) > 0.0
                || it["median_90d"].as_f64().unwrap_or(0.0) > 0.0
        })
        .count();
    assert!(
        priced as f64 / items.len() as f64 >= 0.9,
        "only {priced}/{} items priced",
        items.len()
    );

    let volumed = items
        .values()
        .filter(|it| it["vol"].as_f64().unwrap_or(0.0) > 0.0)
        .count();
    assert!(
        volumed as f64 / items.len() as f64 >= 0.9,
        "only {volumed}/{} items volumed",
        items.len()
    );

    assert!(
        obj["catalog"]
            .as_object()
            .map(|c| !c.is_empty())
            .unwrap_or(false),
        "empty catalog"
    );

    let catalog_path = dir.join("wfstat-catalog.json");
    assert!(catalog_path.exists(), "wfstat-catalog.json not written");
    let catalog: serde_json::Value = serde_json::from_slice(&std::fs::read(&catalog_path).unwrap())
        .expect("wfstat-catalog.json is valid JSON");
    assert!(
        !catalog.as_array().unwrap_or(&vec![]).is_empty(),
        "empty wfstat-catalog"
    );

    let _ = std::fs::remove_dir_all(&dir);
}

/// The box runs `build` from its data directory with no checkout above it.
/// The flags alone must say where the CSV is read and where the lock and the
/// WFM state live; falling back to a checkout would write into it again.
#[test]
fn build_reads_and_locks_the_named_data_dir_outside_a_checkout() {
    let root = std::env::temp_dir().join(format!("wfm-scrape-dirs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let (data, publish) = (root.join("scrape"), root.join("public"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&publish).unwrap();
    let out = run(
        &[
            "build",
            "--data-dir",
            data.to_str().unwrap(),
            "--publish-dir",
            publish.to_str().unwrap(),
        ],
        &root,
    );
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success());
    assert!(
        stderr.contains(&format!(
            "{} not found",
            data.join("wfm_results.csv").display()
        )),
        "{stderr}"
    );
    assert!(
        data.join(".wfm-output.lock").exists(),
        "the lock belongs in the data dir"
    );
    assert!(!root.join(".wfm-output.lock").exists());
    std::fs::remove_dir_all(&root).unwrap();
}

/// The desk's advice ships in the homepage's copy, and a history that cannot
/// be read costs the advice its year, never the prices.
#[test]
fn build_publishes_the_sell_board_without_a_readable_history() {
    let (said, dir) = build_with_history(|path| std::fs::create_dir(path).unwrap());
    assert!(said.contains("sell board: read"), "{said}");
    let read = |name: &str| read_json(&dir.join(name));
    let board = &read("market.json")["sell_board"];
    assert_eq!(board["sell_now"], serde_json::json!(["primed_continuity"]));
    assert_eq!(
        board["answers"]["primed_continuity"],
        serde_json::json!({ "act": "sell_now", "basis": "price" })
    );
    assert_eq!(&read("market-home.json")["sell_board"], board);
    assert!(read("market-public.json").get("sell_board").is_none());
}

#[test]
fn the_sell_board_reads_the_year_beside_the_output() {
    let year: Vec<f64> = (0..365)
        .map(|day| if day < 200 { 8.0 } else { 19.0 })
        .collect();
    let history = serde_json::json!({
        "generated_at": "2026-07-01T00:00:00Z", "start": "2025-07-01", "days": 365,
        "through": "2026-06-30", "missing_days": [],
        "items": { "volt_prime_chassis_blueprint": { "median": year, "volume": vec![9; 365] } },
    });
    let (_, dir) = build_with_history(|path| std::fs::write(path, history.to_string()).unwrap());
    let answers = &read_json(&dir.join("market.json"))["sell_board"]["answers"];
    assert_eq!(
        answers["volt_prime_chassis_blueprint"]["cause"]["kind"], "year_high",
        "{answers}"
    );
}

fn read_json(path: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

/// The build fixtures with one item at its 90-day high.
fn build_with_history(write: impl FnOnce(&std::path::Path)) -> (String, std::path::PathBuf) {
    let dir = stage_fixtures("build");
    let csv = dir.join("wfm_results.csv");
    let rows = std::fs::read_to_string(&csv).unwrap();
    let risen = rows.replace("384,43.2,37,33,", "384,43.2,45,33,");
    assert_ne!(rows, risen);
    std::fs::write(&csv, risen).unwrap();
    // Vaulted long enough ago that only its price has anything to say.
    let prior = dir.join("prior-market.json");
    let mut market = read_json(&prior);
    let calendar = serde_json::json!({ "primes": { "volt_prime_set": {
        "name": "Volt Prime", "vaulted": true, "released": "2015-03-25", "vault_date": "2016-01-01"
    } } });
    market
        .as_object_mut()
        .unwrap()
        .insert("calendar".into(), calendar);
    std::fs::write(&prior, market.to_string()).unwrap();
    write(&dir.join("history.json"));
    let out = run(
        &[
            "build",
            "--fixtures-dir",
            dir.to_str().unwrap(),
            "--now",
            "2026-07-01T12:00:00Z",
        ],
        &dir,
    );
    let said = String::from_utf8_lossy(&out.stderr).into_owned();
    assert!(out.status.success(), "build failed:\n{said}");
    (said, dir)
}
