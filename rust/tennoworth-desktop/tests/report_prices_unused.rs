//! Contributor ids for price reports cost nothing, so one person can pose as
//! the five a published median needs (docs/price-reports.md). Until that is
//! solved the medians may be shown, never scored or judged by: no rule reads
//! them. A file that carries them to the screen is listed in `CARRIERS`, and
//! each view that shows them in `DISPLAYS` with the lines that mention them, so
//! a new use in either has to be added here deliberately.

#![cfg(test)]

use std::path::{Path, PathBuf};

/// Where the prices are published, what the app calls them, and the quartiles
/// nothing else in the client has.
const MARKERS: &[&str] = &[
    "reports/prices",
    "riven-prices",
    "community_riven_prices",
    "CommunityRivenPrice",
    "PlayersPrice",
    "p25",
    "p75",
];

/// Fetch, register and type the prices; none computes with them.
const CARRIERS: &[&str] = &[
    "rust/tennoworth-desktop/src/services/telemetry/reports/community.rs",
    "rust/tennoworth-desktop/src/shell/startup.rs",
    "frontend/src/adapters/desktop.ts",
    "frontend/src/adapters/services.ts",
    "frontend/src/contracts/price-reports.ts",
    "frontend/src/contracts/services.ts",
];

/// Views that print the prices, and how many of their lines mention `players`.
const DISPLAYS: &[(&str, usize)] = &[
    ("frontend/src/desktop/rivens/RivenOffer.svelte", 16),
    ("frontend/src/desktop/rivens/RivensPanel.svelte", 15),
];

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().to_string();
        if path.is_dir() {
            if !matches!(name.as_str(), "tests" | "node_modules" | "dev") {
                sources(&path, out);
            }
        } else if (name.ends_with(".rs") || name.ends_with(".ts") || name.ends_with(".svelte"))
            && !name.ends_with(".test.ts")
            && name != "tests.rs"
        {
            out.push(path);
        }
    }
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn reads_prices(text: &str) -> bool {
    MARKERS.iter().any(|marker| text.contains(marker))
        || (text.contains("/api/reports") && text.contains("/prices"))
}

#[test]
fn no_rule_reads_the_published_report_prices() {
    let repo = repo();
    let mut files = Vec::new();
    for root in [
        "rust/tennoworth-desktop/src",
        "rust/market-domain/src",
        "rust/market-domain-web/src",
        "rust/market-domain-wasm/src",
        "rust/wfm-scrape/src",
        "rust/game-acquisition/src",
        "rust/wfm-trading/src",
        "rust/wfm-client/src",
        "frontend/src",
    ] {
        sources(&repo.join(root), &mut files);
    }
    assert!(files.len() > 100, "the scan found {} files", files.len());
    let readers: Vec<_> = files
        .iter()
        .filter(|path| reads_prices(&std::fs::read_to_string(path).unwrap()))
        .map(|path| {
            path.strip_prefix(&repo)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    let unlisted: Vec<_> = readers
        .iter()
        .filter(|path| {
            !CARRIERS.contains(&path.as_str()) && !DISPLAYS.iter().any(|(file, _)| file == path)
        })
        .collect();
    assert!(
        unlisted.is_empty(),
        "report prices must not feed advice: {unlisted:?}"
    );
    for listed in CARRIERS.iter().chain(DISPLAYS.iter().map(|(file, _)| file)) {
        assert!(
            readers.iter().any(|path| path == listed),
            "{listed} no longer reads report prices; take it off the list"
        );
    }
}

#[test]
fn the_views_only_print_the_prices_they_are_listed_for() {
    for (file, lines) in DISPLAYS {
        let text = std::fs::read_to_string(repo().join(file)).unwrap();
        let found: Vec<_> = text
            .lines()
            .filter(|line| line.to_lowercase().contains("players"))
            .collect();
        assert_eq!(
            found.len(),
            *lines,
            "{file} uses players' prices in a new place. They may be shown, never sorted, \
             judged or suggested by; if this only shows them, update the count: {found:#?}"
        );
    }
}
