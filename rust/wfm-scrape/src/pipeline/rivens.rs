use crate::clock;
use crate::ingest::{self, Http, RivenChildOutcome};
use jiff::Timestamp;
use std::collections::HashMap;

pub(super) struct RivenSources {
    pub(super) rivens: HashMap<String, serde_json::Value>,
    pub(super) riven_stats: HashMap<String, serde_json::Value>,
    pub(super) riven_stats_children: HashMap<String, RivenChildOutcome>,
    pub(super) pc_riven_stats_state: RivenChildOutcome,
}

pub(super) fn fetch(
    http: &dyn Http,
    rivens_old: &Option<HashMap<String, serde_json::Value>>,
    riven_stats_old: &Option<HashMap<String, serde_json::Value>>,
    now: Timestamp,
) -> RivenSources {
    eprintln!("Fetching riven dispositions...");
    // warframe.market's mirror is the source. DE's ExportWeapons used to
    // override it, but its join gate failed every cycle from 2026-08-23 (DE
    // lists ~840 weapons, WFM ~420 riven weapons, so the join never reached
    // 80%) and Update 45 set every disposition to 1.20, which WFM mirrored the
    // same day.
    let mut rivens = ingest::fetch_rivens(http);
    // The change log diffs what we are about to publish against what we
    // published before.
    if let Some(weapons) = rivens.get("weapons").and_then(|w| w.as_object()).cloned() {
        let changes = ingest::riven_change_log(&weapons, rivens_old.as_ref(), now);
        if !changes.is_empty() {
            rivens.insert("changes".into(), serde_json::Value::Array(changes));
        }
    }
    if let Some(ch) = rivens.get("changes").and_then(|c| c.as_array()) {
        let today = ch
            .iter()
            .filter(|c| {
                c.get("seen_at").and_then(|s| s.as_str()) == Some(clock::iso_z(now).as_str())
            })
            .count();
        eprintln!(
            "  {} weapons · {} changes in log ({} new this run)",
            rivens
                .get("weapons")
                .and_then(|w| w.as_object())
                .map(|w| w.len())
                .unwrap_or(0),
            ch.len(),
            today
        );
    }

    eprintln!("Fetching DE weekly riven stats...");
    // DE names the weapons by display name; the riven-weapons manifest already
    // fetched above maps those to slugs - no second request.
    let weapons_by_name: HashMap<String, String> = rivens
        .get("weapons")
        .and_then(|w| w.as_object())
        .map(|w| {
            w.iter()
                .filter_map(|(slug, row)| {
                    row.get("name")
                        .and_then(|n| n.as_str())
                        .map(|n| (n.to_lowercase(), slug.clone()))
                })
                .collect()
        })
        .unwrap_or_default();
    let (mut riven_stats, unmatched_stats, riven_stats_children) =
        ingest::fetch_riven_stats(http, &weapons_by_name);
    let pc_riven_stats_state = riven_stats_children
        .get("pc")
        .copied()
        .unwrap_or(ingest::RivenChildOutcome::Unavailable);
    if pc_riven_stats_state == ingest::RivenChildOutcome::Usable {
        ingest::carry_failed_riven_platforms(
            &mut riven_stats,
            riven_stats_old.as_ref(),
            &riven_stats_children,
        );
    }
    eprintln!(
        "  {} weapons · {unmatched_stats} DE rows without a WFM slug",
        riven_stats.len()
    );

    RivenSources {
        rivens,
        riven_stats,
        riven_stats_children,
        pc_riven_stats_state,
    }
}
