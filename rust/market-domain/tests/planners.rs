use market_domain::planners::*;
use serde_json::Value;
fn compare(actual: &Value, expected: &Value, path: &str) {
    match (actual, expected) {
        (Value::Number(a), Value::Number(b)) => {
            let a = a.as_f64().unwrap_or(f64::NAN);
            let b = b.as_f64().unwrap_or(f64::NAN);
            assert!(
                (a - b).abs() <= 1e-10_f64.max(b.abs() * 1e-12),
                "{path}: {a} != {b}"
            );
        }
        (Value::Array(a), Value::Array(b)) => {
            assert_eq!(a.len(), b.len(), "{path}");
            for (i, (a, b)) in a.iter().zip(b).enumerate() {
                compare(a, b, &format!("{path}[{i}]"));
            }
        }
        (Value::Object(a), Value::Object(b)) => {
            assert_eq!(a.len(), b.len(), "{path}: {actual} != {expected}");
            for (k, v) in b {
                compare(a.get(k).unwrap_or(&Value::Null), v, &format!("{path}.{k}"));
            }
        }
        _ => assert_eq!(actual, expected, "{path}"),
    }
}
#[test]
fn planner_shared_contracts() {
    let fixtures: Vec<Value> =
        serde_json::from_str(include_str!("../../../tests/fixtures/planners/cases.json")).unwrap();
    for case in fixtures {
        let input = case["input"].clone();
        let actual = match case["operation"].as_str().unwrap() {
            "sets" => {
                serde_json::to_value(set_recos(&serde_json::from_value(input).unwrap())).unwrap()
            }
            "relic" => {
                serde_json::to_value(relic_plan(&serde_json::from_value(input).unwrap())).unwrap()
            }
            "ducat" => {
                serde_json::to_value(ducat_plan(&serde_json::from_value(input).unwrap())).unwrap()
            }
            "build" => {
                serde_json::to_value(build_plan(&serde_json::from_value(input).unwrap())).unwrap()
            }
            _ => panic!("unknown fixture"),
        };
        compare(&actual, &case["expected"], case["name"].as_str().unwrap());
    }
}

#[test]
fn malformed_relic_rewards_are_rejected_before_planning() {
    for chance in [
        serde_json::json!(null),
        serde_json::json!("5"),
        serde_json::json!("invalid"),
    ] {
        let request = PlannerRequest {
            owned: vec![PlannerOwned {
                slug: "r".into(),
                name: "Relic".into(),
                count: 1.0,
                subtype: Some("intact".into()),
            }],
            market: serde_json::json!({"relic_rewards":{"r":[{"reward_slug":"a","reward_name":"A","rarity":"rare","chance":chance}]}}),
            limit: None,
        };
        assert!(validate_relic_request(&request).is_err());
    }
}

#[test]
fn owned_boundary_preserves_zero_and_rejects_inexact_quantities() {
    let row = PlannerOwned {
        slug: "a".into(),
        name: "A".into(),
        count: 0.0,
        subtype: None,
    };
    assert!(validate_owned(&[]).is_ok());
    assert!(validate_owned(std::slice::from_ref(&row)).is_ok());
    for count in [-1.0, 0.5, f64::NAN, f64::INFINITY, 9_007_199_254_740_992.0] {
        assert!(validate_owned(&[PlannerOwned {
            count,
            ..row.clone()
        }])
        .is_err());
    }
    let max = PlannerOwned {
        count: 9_007_199_254_740_991.0,
        ..row.clone()
    };
    assert!(validate_owned(std::slice::from_ref(&max)).is_ok());
    assert!(validate_owned(&[max, PlannerOwned { count: 1.0, ..row }]).is_err());
}

#[test]
fn market_numeric_strings_cannot_overflow_planner_outputs() {
    for market in [
        serde_json::json!({"items":{"a":{"low_sell":"1e308"}}}),
        serde_json::json!({"items":{"a":{"median_now":"inf"}}}),
        serde_json::json!({"set_to_parts":{"s":{"parts":[{"quantity":"1e308"}]}}}),
        serde_json::json!({"relic_rewards":{"r":[{"item_count":"1e308"}]}}),
    ] {
        assert!(validate_planner_market(&market).is_err());
    }
    assert!(validate_planner_market(
        &serde_json::json!({"items":{"a":{"low_sell":"12.5","avg":null}}})
    )
    .is_ok());
}

#[test]
fn subnormal_prices_cannot_turn_a_priced_ducat_ratio_into_null() {
    let mut request = DucatRequest {
        owned: vec![PlannerOwned {
            slug: "a".into(),
            name: "A".into(),
            count: 3.0,
            subtype: None,
        }],
        market: serde_json::json!({"items":{"a":{"low_sell":5e-324,"ducats":100}}}),
        target: 45.0,
        keep_above: Some(15.0),
        quantities_are_available: None,
    };
    assert!(validate_ducat_request(&request).is_err());
    request.market = serde_json::json!({"items":{"a":{"low_sell":0,"ducats":100}}});
    assert!(validate_ducat_request(&request).is_ok());
    let plan = ducat_plan(&request);
    assert!(plan
        .candidates
        .first()
        .is_some_and(|candidate| candidate.ducats_per_plat.is_none()));
    request.target = -1.0;
    assert!(validate_ducat_request(&request).is_ok());
    assert_eq!(ducat_plan(&request).plan.ducats, 0.0);
}

#[test]
fn an_unset_keep_above_holds_back_parts_worth_more_than_the_default() {
    let part = |slug: &str| PlannerOwned {
        slug: slug.into(),
        name: slug.into(),
        count: 2.0,
        subtype: None,
    };
    let request = DucatRequest {
        owned: vec![part("cheap"), part("dear")],
        market: serde_json::json!({"items":{
            "cheap":{"low_sell":KEEP_ABOVE_PLAT,"ducats":45},
            "dear":{"low_sell":KEEP_ABOVE_PLAT + 1.0,"ducats":100}
        }}),
        target: 1000.0,
        keep_above: None,
        quantities_are_available: None,
    };
    let plan = ducat_plan(&request).plan;
    let slugs = |rows: &[ScrapCandidate]| rows.iter().map(|r| r.slug.clone()).collect::<Vec<_>>();
    assert_eq!(slugs(&plan.picks), ["cheap"]);
    assert_eq!(slugs(&plan.held_back), ["dear"]);
}

#[test]
fn available_copies_offer_baro_loose_parts_only() {
    let row = |slug: &str, subtype: Option<&str>| PlannerOwned {
        slug: slug.into(),
        name: slug.into(),
        count: 2.0,
        subtype: subtype.map(Into::into),
    };
    let request = DucatRequest {
        owned: vec![
            row("part", Some("small")),
            row("part", None),
            row("thing_set", None),
        ],
        market: serde_json::json!({"items":{
            "part":{"low_sell":5,"ducats":45},
            "thing_set":{"low_sell":5,"ducats":100}
        }}),
        target: 0.0,
        keep_above: None,
        quantities_are_available: Some(true),
    };
    let candidates = ducat_plan(&request).candidates;
    let read: Vec<_> = candidates
        .iter()
        .map(|c| (c.slug.as_str(), c.spare))
        .collect();
    assert_eq!(read, [("part", 2.0)]);
}

// The webview sends each planner only the snapshot keys listed in
// market-keys.json. Run every planner on the bundled snapshot with the whole
// market and with only those keys: a planner that starts reading another key
// changes its answer here instead of silently in the app. The relic plan is
// sent less again (adapters/domain.ts relicPlan): only the rows of relics
// held intact, their reward tables, and the items those name. It runs on the
// same projection here, from an inventory that also holds refined relics, so
// a planner that starts reading another row, table or price fails here. The
// set planner likewise gets only the sets with a loose part owned, those
// copies and their prices (setRecos), run here from an inventory that holds
// no loose part of half the sets and some parts only as a subtype.
#[test]
fn planners_answer_the_same_from_their_declared_market_keys() {
    use market_domain::dispatch::DomainRequest;
    use serde_json::json;
    let keys: serde_json::Map<String, Value> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/planners/market-keys.json"
    ))
    .unwrap();
    let fields: Vec<String> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/planners/item-fields.json"
    ))
    .unwrap();
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../frontend/public/market.json"
    );
    let market: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let items = market["items"].as_object().unwrap();
    let owned: Vec<Value> = items
        .keys()
        .enumerate()
        .map(|(i, slug)| {
            let subtype = slug.ends_with("_relic").then_some("intact");
            json!({"slug": slug, "name": slug, "count": 1 + i % 5, "subtype": subtype})
        })
        .collect();
    // Every other line comes slugless, named as the catalog names it, as the
    // warframestat fallback sends them: the board then needs `catalog`.
    let names: std::collections::HashMap<&str, &str> = market["catalog"]
        .as_object()
        .unwrap()
        .iter()
        .filter_map(|(name, slug)| Some((slug.as_str()?, name.as_str())))
        .collect();
    let stock: Vec<Value> = items.iter().filter(|(_, item)| item.get("ducats").is_some()).take(40).enumerate()
        .map(|(i, (slug, item))| match names.get(slug.as_str()).filter(|_| i % 2 == 0) {
            Some(name) => json!({"item": name, "ducats": item["ducats"], "credits": 100_000}),
            None => json!({"item": slug, "slug": slug, "ducats": item["ducats"], "credits": 100_000}),
        }).collect();
    assert!(
        stock.iter().any(|line| line.get("slug").is_none()),
        "some stock lines must be slugless"
    );
    let sets = market["set_to_parts"].as_object().unwrap();
    let relics_owned: Vec<Value> = owned
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let mut row = row.clone();
            if row["subtype"] == "intact" && i % 3 == 0 {
                row["subtype"] = json!("radiant");
            }
            row
        })
        .collect();
    assert!(relics_owned.iter().any(|row| row["subtype"] == "radiant"));
    // The set planner's inventory leaves every other set without a loose part
    // and holds some parts only as a subtype, so its projection leaves out
    // sets, copies and prices a planner reading more would count.
    let part_slugs = |set: &Value| -> Vec<String> {
        set["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| part["slug"].as_str().map(str::to_owned))
            .collect()
    };
    let unheld: std::collections::HashSet<String> =
        sets.values().step_by(2).flat_map(part_slugs).collect();
    let mut sets_owned: Vec<Value> = owned
        .iter()
        .filter(|row| !unheld.contains(row["slug"].as_str().unwrap()))
        .cloned()
        .collect();
    sets_owned.extend(
        sets.values()
            .step_by(2)
            .take(40)
            .flat_map(part_slugs)
            .map(|slug| json!({"slug": slug, "name": slug, "count": 2, "subtype": "small"})),
    );
    let mut inputs: Vec<(&str, Value)> = vec![
        ("relic_plan", json!({"owned": relics_owned, "limit": 400})),
        ("set_recos", json!({"owned": sets_owned, "limit": 400})),
        ("complete_sets", json!({"owned": owned})),
        (
            "ducat_plan",
            json!({"owned": owned, "target": 900, "keepAbove": 15}),
        ),
        (
            "baro_value",
            json!({"stock": stock.clone(), "owned": owned}),
        ),
    ];
    for (slug, set) in sets.iter().take(8) {
        inputs.push(("build_plan", json!({"setSlug": slug, "setName": set["name"], "parts": set["parts"], "owned": owned, "recipes": market["recipes"]})));
    }
    let run = |operation: &str, input: &Value, market: Value| {
        let mut input = input.clone();
        input["market"] = market;
        let request: DomainRequest =
            serde_json::from_value(json!({"operation": operation, "input": input})).unwrap();
        serde_json::to_value(request.execute().unwrap()).unwrap()
    };
    for (operation, input) in &inputs {
        let mut declared: serde_json::Map<String, Value> = keys[*operation]
            .as_array()
            .unwrap()
            .iter()
            .map(|key| {
                let key = key.as_str().unwrap();
                (key.to_string(), market[key].clone())
            })
            .collect();
        if let Some(items) = declared.get_mut("items").and_then(Value::as_object_mut) {
            for item in items.values_mut().filter_map(Value::as_object_mut) {
                item.retain(|key, _| fields.contains(key));
            }
        }
        let mut sent = input.clone();
        match *operation {
            "relic_plan" => relic_projection(&mut sent, &mut declared),
            "set_recos" => set_projection(&mut sent, &mut declared),
            _ => {}
        }
        let full = run(operation, input, market.clone());
        assert!(
            full["result"].to_string().len() > 40,
            "{operation}: the bundled snapshot gives this case too little to compare"
        );
        compare(
            &run(operation, &sent, Value::Object(declared)),
            &full,
            operation,
        );
    }
    // The market browser's Baro list sends the same projection to its view op.
    let mut declared: serde_json::Map<String, Value> = keys["baro_stock_rank"]
        .as_array()
        .unwrap()
        .iter()
        .map(|key| {
            (
                key.as_str().unwrap().to_string(),
                market[key.as_str().unwrap()].clone(),
            )
        })
        .collect();
    for item in declared["items"]
        .as_object_mut()
        .unwrap()
        .values_mut()
        .filter_map(Value::as_object_mut)
    {
        item.retain(|key, _| fields.contains(key));
    }
    let rank = |market: Value| {
        market_domain::baro::stock_rank(&market_domain::baro::StockRankRequest {
            stock: serde_json::from_value(Value::Array(stock.clone())).unwrap(),
            market,
        })
    };
    let full = rank(market.clone());
    assert!(
        full.iter().filter(|row| row.price.is_some()).count() > 10,
        "too few priced stock lines to compare"
    );
    assert_eq!(rank(Value::Object(declared)), full, "baro_stock_rank");
}

/// The snapshot test above only sees a field the bundled snapshot happens to
/// exercise. A day-old item has no medians, so its one 200p ask is capped by
/// `thin_median` to 15p; a planner sent only the declared item fields must
/// price it the same, whatever today's snapshot holds.
#[test]
fn planners_price_a_thin_market_the_same_from_the_declared_item_fields() {
    use market_domain::dispatch::DomainRequest;
    use serde_json::json;
    let fields: Vec<String> = serde_json::from_str(include_str!(
        "../../../tests/fixtures/planners/item-fields.json"
    ))
    .unwrap();
    let thin = json!({"low_sell": 200, "vol": 1, "thin_median": 10, "ducats": 45});
    let market = json!({
        "items": {"thin_relic": thin, "thin_part": thin, "thin_set": thin},
        "relic_rewards": {"thin_relic": [
            {"reward_slug": "thin_part", "reward_name": "Thin Part", "rarity": "rare", "chance": 10}
        ]},
    });
    let owned = |slug: &str, subtype: Option<&str>| json!({"slug": slug, "name": slug, "count": 2, "subtype": subtype});
    let inputs = [
        (
            "relic_plan",
            json!({"owned": [owned("thin_relic", Some("intact"))], "limit": 3}),
        ),
        (
            "ducat_plan",
            json!({"owned": [owned("thin_part", None)], "target": 90, "keepAbove": 1000}),
        ),
        (
            "build_plan",
            json!({"setSlug": "thin_set", "setName": "Thin Set", "owned": [],
            "parts": [{"slug": "thin_part", "component_name": "Part"}], "recipes": null}),
        ),
    ];
    let run = |operation: &str, input: &Value, market: &Value| {
        let mut input = input.clone();
        input["market"] = market.clone();
        let request: DomainRequest =
            serde_json::from_value(json!({"operation": operation, "input": input})).unwrap();
        serde_json::to_value(request.execute().unwrap()).unwrap()
    };
    let keep = |market: &Value, kept: &dyn Fn(&str) -> bool| {
        let mut market = market.clone();
        for item in market["items"].as_object_mut().unwrap().values_mut() {
            item.as_object_mut().unwrap().retain(|key, _| kept(key));
        }
        market
    };
    let declared = keep(&market, &|key| fields.iter().any(|field| field == key));
    let unthinned = keep(&market, &|key| key != "thin_median");
    for (operation, input) in &inputs {
        let full = run(operation, input, &market);
        assert_ne!(
            full,
            run(operation, input, &unthinned),
            "{operation}: the case must price through thin_median"
        );
        compare(&run(operation, input, &declared), &full, operation);
    }
}

/// What the webview's relicPlan sends: the intact rows, their reward tables,
/// and the items those relics and rewards name.
fn relic_projection(input: &mut Value, market: &mut serde_json::Map<String, Value>) {
    let intact: Vec<Value> = input["owned"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["subtype"] == "intact")
        .cloned()
        .collect();
    let held: std::collections::HashSet<&str> = intact
        .iter()
        .filter_map(|row| row["slug"].as_str())
        .collect();
    let tables: serde_json::Map<String, Value> = market
        .get("relic_rewards")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(slug, _)| held.contains(slug.as_str()))
        .map(|(slug, table)| (slug.clone(), table.clone()))
        .collect();
    let mut priced: std::collections::HashSet<String> =
        held.iter().map(|slug| slug.to_string()).collect();
    for reward in tables.values().filter_map(Value::as_array).flatten() {
        if let Some(slug) = reward["reward_slug"].as_str() {
            priced.insert(slug.to_string());
        }
    }
    if let Some(items) = market.get_mut("items").and_then(Value::as_object_mut) {
        items.retain(|slug, _| priced.contains(slug));
    }
    market.insert("relic_rewards".into(), Value::Object(tables));
    input["owned"] = Value::Array(intact);
}

/// What the webview's setRecos sends: the sets with a loose part owned, the
/// loose copies of their parts, and the items those sets and parts name.
fn set_projection(input: &mut Value, market: &mut serde_json::Map<String, Value>) {
    let loose: Vec<Value> = input["owned"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row["subtype"].as_str().is_none_or(str::is_empty))
        .cloned()
        .collect();
    let have: std::collections::HashSet<&str> = loose
        .iter()
        .filter_map(|row| row["slug"].as_str())
        .collect();
    let parts = |set: &Value| -> Vec<String> {
        set["parts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|part| part["slug"].as_str().map(str::to_owned))
            .collect()
    };
    let sets: serde_json::Map<String, Value> = market
        .get("set_to_parts")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, set)| parts(set).iter().any(|slug| have.contains(slug.as_str())))
        .map(|(slug, set)| (slug.clone(), set.clone()))
        .collect();
    let named: std::collections::HashSet<String> = sets
        .iter()
        .flat_map(|(slug, set)| std::iter::once(slug.clone()).chain(parts(set)))
        .collect();
    if let Some(items) = market.get_mut("items").and_then(Value::as_object_mut) {
        items.retain(|slug, _| named.contains(slug));
    }
    market.insert("set_to_parts".into(), Value::Object(sets));
    let kept: Vec<Value> = loose
        .into_iter()
        .filter(|row| {
            row["slug"]
                .as_str()
                .is_some_and(|slug| named.contains(slug))
        })
        .collect();
    input["owned"] = Value::Array(kept);
}

/// The webview's setRecos sends only sets with a loose part owned, so a
/// planner that recommends a set the player holds no part of would never be
/// seen. Pinned on the whole snapshot, whatever order its sets come in: with
/// only subtyped copies and non-part items owned, there is nothing to
/// recommend.
#[test]
fn set_recos_recommends_nothing_without_a_loose_part() {
    use market_domain::dispatch::DomainRequest;
    use serde_json::json;
    let path = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../frontend/public/market.json"
    );
    let market: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let parts: std::collections::HashSet<&str> = market["set_to_parts"]
        .as_object()
        .unwrap()
        .values()
        .flat_map(|set| set["parts"].as_array().into_iter().flatten())
        .filter_map(|part| part["slug"].as_str())
        .collect();
    let owned: Vec<Value> = market["items"]
        .as_object()
        .unwrap()
        .keys()
        .map(|slug| match parts.contains(slug.as_str()) {
            true => json!({"slug": slug, "name": slug, "count": 2, "subtype": "small"}),
            false => json!({"slug": slug, "name": slug, "count": 2}),
        })
        .collect();
    let request: DomainRequest = serde_json::from_value(json!({
        "operation": "set_recos",
        "input": {"owned": owned, "limit": 400, "market": market},
    }))
    .unwrap();
    let result = serde_json::to_value(request.execute().unwrap()).unwrap();
    assert_eq!(result["result"], json!([]), "{result}");
}
