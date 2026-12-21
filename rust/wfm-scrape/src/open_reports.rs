//! `open-reports.json`: the "Price looks wrong" issues still open on GitHub,
//! by item, so a player about to report a price sees the report that already
//! exists and can add to it. The app and the site read this file; neither
//! calls GitHub.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use serde::{Deserialize, Serialize};

pub const FILE: &str = "open-reports.json";
/// The label the Price looks wrong form puts on every report. Missing, the
/// issues query answers an empty list, which would read as no open reports.
const LABEL_URL: &str = "https://api.github.com/repos/tennoworth/tennoworth/labels/wrong-number";
const ISSUES_URL: &str =
    "https://api.github.com/repos/tennoworth/tennoworth/issues?labels=wrong-number&state=open&per_page=100";
/// Ten pages is a thousand open price reports: past that the list is not
/// what needs attention.
const MAX_PAGES: usize = 10;
/// The app shows at most five per item; the newest are the ones to add to.
const MAX_PER_ITEM: usize = 5;
/// A list this old means GitHub has not been read for hours: worth an alert.
/// A shorter outage keeps the last list, which still points at the right reports.
pub const STALE: Duration = Duration::from_secs(6 * 3600);

/// An open report by number and the day it was opened. Never its title:
/// anyone can open one, and the apps name the item themselves.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OpenIssue {
    pub number: u32,
    pub opened: String,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct OpenReports {
    pub generated: String,
    pub items: BTreeMap<String, Vec<OpenIssue>>,
}

#[derive(Deserialize)]
struct GithubIssue {
    number: u32,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    pull_request: Option<serde_json::Value>,
}

/// The slug in the issue form's Item field, written by the app as
/// "Caustic Scope (caustic_scope)". A hand-written report without one names
/// no item and is left out.
pub fn item_slug(body: &str) -> Option<String> {
    let mut lines = body.lines().map(str::trim);
    lines.find(|line| line.eq_ignore_ascii_case("### Item"))?;
    let value = lines.find(|line| !line.is_empty())?;
    let (_, slug) = value.strip_suffix(')')?.rsplit_once('(')?;
    let valid = !slug.is_empty()
        && slug.len() <= 128
        && slug
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_');
    valid.then(|| slug.to_string())
}

pub fn group(pages: &[serde_json::Value], generated: &str) -> Result<OpenReports, String> {
    let mut items: BTreeMap<String, Vec<OpenIssue>> = BTreeMap::new();
    for page in pages {
        let issues: Vec<GithubIssue> =
            serde_json::from_value(page.clone()).map_err(|e| format!("GitHub issues: {e}"))?;
        for issue in issues.into_iter().filter(|i| i.pull_request.is_none()) {
            let Some(slug) = issue.body.as_deref().and_then(item_slug) else {
                continue;
            };
            let opened: String = issue.created_at.chars().take(10).collect();
            let opened = if opened.len() == 10
                && opened.chars().enumerate().all(|(i, c)| {
                    if i == 4 || i == 7 {
                        c == '-'
                    } else {
                        c.is_ascii_digit()
                    }
                }) {
                opened
            } else {
                String::new()
            };
            items.entry(slug).or_default().push(OpenIssue {
                number: issue.number,
                opened,
            });
        }
    }
    for issues in items.values_mut() {
        issues.sort_by_key(|i| std::cmp::Reverse(i.number));
        issues.dedup_by_key(|i| i.number);
        issues.truncate(MAX_PER_ITEM);
    }
    Ok(OpenReports {
        generated: generated.to_string(),
        items,
    })
}

fn next_page(link: Option<&str>) -> Option<String> {
    link?.split(',').find_map(|part| {
        let (url, rel) = part.split_once(';')?;
        rel.contains("rel=\"next\"").then(|| {
            url.trim()
                .trim_start_matches('<')
                .trim_end_matches('>')
                .to_string()
        })
    })
}

/// One page of issues and its `Link` header.
pub type Page = (serde_json::Value, Option<String>);

pub trait Fetch {
    fn page(&self, url: &str) -> Result<Page, String>;
}

pub struct LiveFetch {
    client: reqwest::blocking::Client,
}

impl LiveFetch {
    pub fn new() -> Result<Self, String> {
        let client = wfm_client::blocking_client_builder()
            .user_agent(wfm_client::user_agent(
                "wfm-scrape",
                env!("CARGO_PKG_VERSION"),
            ))
            .timeout(Duration::from_secs(30))
            .build()
            .map_err(|e| format!("build client: {e}"))?;
        Ok(LiveFetch { client })
    }
}

impl Fetch for LiveFetch {
    fn page(&self, url: &str) -> Result<Page, String> {
        let resp = self
            .client
            .get(url)
            .header(reqwest::header::ACCEPT, "application/vnd.github+json")
            .header("X-GitHub-Api-Version", "2022-11-28")
            .send()
            .map_err(|e| format!("{url}: {e}"))?;
        let status = resp.status();
        if !status.is_success() {
            return Err(format!("{url}: HTTP {status}"));
        }
        let link = resp
            .headers()
            .get(reqwest::header::LINK)
            .and_then(|v| v.to_str().ok())
            .map(str::to_string);
        let body = resp.json().map_err(|e| format!("{url}: {e}"))?;
        Ok((body, link))
    }
}

/// Fetch every page and write `<publish>/open-reports.json`. When GitHub cannot
/// be read the last file stays: an older list still points players at the
/// right reports.
pub fn refresh(fetch: &dyn Fetch, publish: &Path, generated: &str) -> Result<usize, String> {
    fetch.page(LABEL_URL)?;
    let mut pages = Vec::new();
    let mut url = Some(ISSUES_URL.to_string());
    while let Some(next) = url.take() {
        if pages.len() >= MAX_PAGES {
            break;
        }
        let (page, link) = fetch.page(&next)?;
        pages.push(page);
        url = next_page(link.as_deref());
    }
    let reports = group(&pages, generated)?;
    let bytes = serde_json::to_vec(&reports).map_err(|e| e.to_string())?;
    atomic_file::write(&publish.join(FILE), &bytes, atomic_file::Access::Default)
        .map_err(|e| format!("{}: {e}", publish.join(FILE).display()))?;
    Ok(reports.items.values().map(Vec::len).sum())
}

/// Whether a failed refresh should alert: only once the last good list is
/// stale, or when there has never been one.
pub fn alert_on_failure(last_list_age: Option<Duration>) -> bool {
    last_list_age.is_none_or(|age| age >= STALE)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    fn issue(number: u32, created: &str, body: &str) -> serde_json::Value {
        json!({"number": number, "title": "anything anyone wrote", "created_at": created, "body": body})
    }

    #[test]
    fn the_item_slug_comes_from_the_form_field_the_app_fills() {
        let body = "### Item\n\nCaustic Scope (caustic_scope)\n\n### What the app showed\n\n| Low ask | 9p |";
        assert_eq!(item_slug(body).as_deref(), Some("caustic_scope"));
        assert_eq!(
            item_slug("### Item\r\n\r\nArcane (Energize) (arcane_energize)\r\n").as_deref(),
            Some("arcane_energize")
        );
        // Typed by hand, or a slug that is not one.
        assert_eq!(item_slug("### Item\n\nCaustic Scope"), None);
        assert_eq!(item_slug("### Item\n\nX (../../etc)"), None);
        assert_eq!(item_slug("### Item\n\n_No response_"), None);
        assert_eq!(item_slug("Caustic Scope (caustic_scope)"), None);
        assert_eq!(
            item_slug("### What happened\n\nCaustic Scope (caustic_scope)"),
            None
        );
    }

    #[test]
    fn the_form_still_writes_what_the_job_reads() {
        let form = include_str!("../../../.github/ISSUE_TEMPLATE/wrong-number.yml");
        assert!(
            form.contains("labels: [wrong-number]"),
            "the label the job lists"
        );
        assert!(
            LABEL_URL.ends_with("/labels/wrong-number")
                && ISSUES_URL.contains("labels=wrong-number")
        );
        assert!(
            form.contains("    id: item\n    attributes:\n      label: Item\n"),
            "GitHub writes the label as the ### Item heading"
        );
    }

    #[test]
    fn reports_group_by_item_newest_first_by_number_and_day_only() {
        let mut many = (1..=8)
            .map(|n| {
                issue(
                    n,
                    "2026-12-0{n}T10:00:00Z",
                    "### Item\n\nLith C10 Relic (lith_c10_relic)",
                )
            })
            .collect::<Vec<_>>();
        many.push(json!({"number": 99, "created_at": "2026-12-01", "body": "### Item\n\nX (x)", "pull_request": {}}));
        many.push(issue(
            50,
            "2026-12-01T00:00:00Z",
            "### What happened\n\nbroke",
        ));
        many.push(issue(
            51,
            "not a date",
            "### Item\n\nCaustic Scope (caustic_scope)",
        ));
        let reports = group(&[json!(many)], "2026-12-21T00:00:00Z").unwrap();
        assert_eq!(
            reports.items.keys().collect::<Vec<_>>(),
            ["caustic_scope", "lith_c10_relic"]
        );
        let lith: Vec<u32> = reports.items["lith_c10_relic"]
            .iter()
            .map(|i| i.number)
            .collect();
        assert_eq!(lith, [8, 7, 6, 5, 4]);
        assert_eq!(
            reports.items["caustic_scope"],
            [OpenIssue {
                number: 51,
                opened: String::new()
            }]
        );
        assert!(!serde_json::to_string(&reports)
            .unwrap()
            .contains("anyone wrote"));
    }

    #[test]
    fn a_failed_refresh_alerts_only_once_the_list_is_stale() {
        assert!(!alert_on_failure(Some(Duration::from_secs(3600))));
        assert!(alert_on_failure(Some(STALE)));
        assert!(alert_on_failure(None));
    }

    struct Pages(RefCell<Vec<Result<Page, String>>>, RefCell<Vec<String>>);
    impl Fetch for Pages {
        fn page(&self, url: &str) -> Result<Page, String> {
            self.1.borrow_mut().push(url.to_string());
            self.0.borrow_mut().remove(0)
        }
    }

    #[test]
    fn every_page_is_read_and_a_failed_read_keeps_the_last_file() {
        let dir = std::env::temp_dir().join(format!("open-reports-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let next = "<https://api.github.com/repositories/1/issues?page=2>; rel=\"next\", <https://x/last>; rel=\"last\"";
        let label = || Ok((json!({"name": "wrong-number"}), None));
        let pages = Pages(
            RefCell::new(vec![
                label(),
                Ok((
                    json!([issue(3, "2026-12-20T10:00:00Z", "### Item\n\nA (a)")]),
                    Some(next.into()),
                )),
                Ok((
                    json!([issue(2, "2026-12-19T10:00:00Z", "### Item\n\nB (b)")]),
                    None,
                )),
            ]),
            RefCell::new(vec![]),
        );
        assert_eq!(
            refresh(&pages, dir.as_path(), "2026-12-21T00:00:00Z").unwrap(),
            2
        );
        assert_eq!(pages.1.borrow()[0], LABEL_URL);
        assert_eq!(
            pages.1.borrow()[2],
            "https://api.github.com/repositories/1/issues?page=2"
        );
        let written = std::fs::read_to_string(dir.as_path().join(FILE)).unwrap();
        assert_eq!(
            written,
            r#"{"generated":"2026-12-21T00:00:00Z","items":{"a":[{"number":3,"opened":"2026-12-20"}],"b":[{"number":2,"opened":"2026-12-19"}]}}"#
        );

        // A missing label, or GitHub refusing, keeps the last list.
        for failure in ["HTTP 404 (no such label)", "HTTP 403"] {
            let down = Pages(
                RefCell::new(vec![Err(failure.into())]),
                RefCell::new(vec![]),
            );
            assert!(refresh(&down, dir.as_path(), "2026-12-21T01:00:00Z").is_err());
            assert_eq!(
                std::fs::read_to_string(dir.as_path().join(FILE)).unwrap(),
                written
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
