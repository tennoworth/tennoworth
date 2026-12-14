use crate::error::{Classified, ScanFailure};
use anyhow::{anyhow, bail, Result};
use regex::bytes::Regex;

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, LazyLock, RwLock};
use std::time::{Duration, Instant};
use sysinfo::System;

/// Session secrets while a play session is live: never print `account_id` / `nonce`.
pub struct SessionInfo {
    pub account_id: String,
    pub nonce: String,
    pub build: Option<String>,
    pub ct: String,
    pub cred_hits: usize,
    pub distinct_creds: usize,
    pub source: CredSource,
}

/// Where the scan found the session, in the order it prefers them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredSource {
    /// A request URL the game built: the freshest evidence, when it is there.
    /// Since the 2026-12-11 build it is in memory only around the game's own
    /// inventory request.
    RequestUrl,
    /// The login data's own `"id"` beside its `"Nonce"`. The game keeps this
    /// for the whole session, and `id` is the account id the request URL
    /// carried.
    LoginId,
    /// The login data's `"CrossSaveOriginalAccountId"`, used only when no
    /// `"id"` was found in the same object. It equals `id` except on an account
    /// merged by cross-save, where the inventory request then proves or refuses
    /// it.
    LoginCrossSave,
}

static FINDER: std::sync::Mutex<Finder> = std::sync::Mutex::new(Finder {
    sys: None,
    last: None,
    reported: false,
});

struct Finder {
    sys: Option<System>,
    last: Option<u32>,
    reported: bool,
}

fn lookup_kind() -> sysinfo::ProcessRefreshKind {
    sysinfo::ProcessRefreshKind::nothing()
        .with_exe(sysinfo::UpdateKind::OnlyIfNotSet)
        .without_tasks()
}

fn refresh(sys: &mut System, which: sysinfo::ProcessesToUpdate<'_>) {
    sys.refresh_processes_specifics(which, true, lookup_kind());
}

pub fn find_wf_pid() -> Option<u32> {
    let mut guard = FINDER
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    find_with(&mut guard, System::new, matches_warframe)
}

fn find_with(
    finder: &mut Finder,
    new_system: impl FnOnce() -> Result<System, sysinfo::Error>,
    is_game: fn(&sysinfo::Process) -> bool,
) -> Option<u32> {
    let sys = match &mut finder.sys {
        Some(sys) => sys,
        slot => match new_system() {
            Ok(sys) => slot.insert(sys),
            Err(e) => {
                if !std::mem::replace(&mut finder.reported, true) {
                    eprintln!("tennoworth: could not read the process list: {e}");
                }
                return None;
            }
        },
    };
    locate(sys, &mut finder.last, is_game)
}

fn locate(
    sys: &mut System,
    last: &mut Option<u32>,
    is_game: fn(&sysinfo::Process) -> bool,
) -> Option<u32> {
    if let Some(pid) = *last {
        let pid = sysinfo::Pid::from_u32(pid);
        refresh(sys, sysinfo::ProcessesToUpdate::Some(&[pid]));
        if sys.process(pid).is_some_and(is_game) {
            return *last;
        }
    }
    refresh(sys, sysinfo::ProcessesToUpdate::All);
    *last = pick_game_pid(
        sys.processes()
            .values()
            .filter(|process| is_game(process))
            .map(|process| (process.pid().as_u32(), process.thread_kind().is_some())),
    );
    *last
}

/// Under Proton dozens of the game's threads share its comm, and a different
/// thread id each call made the automatic scanner see a "new" game every tick
/// and never scan. Threads are skipped and the lowest pid keeps it stable.
fn pick_game_pid(matches: impl IntoIterator<Item = (u32, bool)>) -> Option<u32> {
    matches
        .into_iter()
        .filter(|&(_, is_thread)| !is_thread)
        .map(|(pid, _)| pid)
        .min()
}

pub fn matches_warframe(p: &sysinfo::Process) -> bool {
    // /proc/<pid>/comm is capped at 15 chars, so "Warframe.x64.exe" arrives as
    // "Warframe.x64.ex".
    let name = p.name().to_string_lossy();
    if name.starts_with("Warframe.x64") || name == "Warframe.exe" {
        return true;
    }
    // Wine / Proton give a real exe path; some setups have a comm that differs
    // from the file name.
    if let Some(exe) = p.exe() {
        let s = exe.to_string_lossy();
        if s.contains("Warframe.x64.exe") || s.ends_with("/Warframe.exe") {
            return true;
        }
    }
    false
}

// The form the game's own request URLs carry (confirmed in a May 2026 memory scan).
pub const DEFAULT_CRED_PATTERN: &str = r"accountId=([0-9a-fA-F]{24})&nonce=([0-9]{6,})";
pub const DEFAULT_BUILD_PATTERN: &str = r#""BuildLabel":"([0-9.]+)/[A-Za-z0-9]+"#;
pub const DEFAULT_CT_PATTERN: &str = r"&ct=([A-Z]{2,4})\b";

/// The login data's nonce. The account id is found by walking the object this
/// sits in, because the 2026-12-11 build writes `"id"` after `"Nonce"` and a
/// single forward pattern cannot tell the object's own `"id"` from a nested
/// one.
const LOGIN_NONCE_PATTERN: &str = r#""Nonce":[ \t\r\n]*([0-9]+)"#;

const LOGIN_MEMBER_PATTERN: &str =
    r#""(id|CrossSaveOriginalAccountId|ClientType)":[ \t\r\n]*"([0-9A-Za-z]{1,32})""#;

/// How far around a `"Nonce"` the scan looks for the rest of its object, each
/// way. The login data is a few kilobytes.
const LOGIN_WINDOW: usize = 32 * 1024;

const MAX_LOGIN_CANDIDATES: usize = 64;

/// Bytes carried from one chunk into the next, so a match straddling the
/// boundary is still seen whole: a login object of up to [`LOGIN_WINDOW`] each
/// side of its nonce lies within one chunk.
const OVERLAP: usize = 2 * LOGIN_WINDOW + 128;
const _: () = assert!(OVERLAP >= 2 * LOGIN_WINDOW);

#[allow(
    clippy::unwrap_used,
    reason = "compile-time constant patterns are exercised by the test suite"
)]
static LOGIN_NONCE: LazyLock<Regex> = LazyLock::new(|| Regex::new(LOGIN_NONCE_PATTERN).unwrap());

#[allow(
    clippy::unwrap_used,
    reason = "compile-time constant patterns are exercised by the test suite"
)]
static LOGIN_MEMBER: LazyLock<Regex> = LazyLock::new(|| Regex::new(LOGIN_MEMBER_PATTERN).unwrap());

const MAX_PATTERN_LEN: usize = 512;

pub struct ScanPatterns {
    cred: Regex,
    build: Regex,
    ct: Regex,
}

impl Default for ScanPatterns {
    #[allow(
        clippy::unwrap_used,
        reason = "compile-time constant patterns are exercised by the test suite"
    )]
    fn default() -> Self {
        ScanPatterns {
            cred: Regex::new(DEFAULT_CRED_PATTERN).unwrap(),
            build: Regex::new(DEFAULT_BUILD_PATTERN).unwrap(),
            ct: Regex::new(DEFAULT_CT_PATTERN).unwrap(),
        }
    }
}

/// The scan fields of the signed `definitions.json` payload. Every field is optional: a definitions
/// file that only fixes the credential pattern leaves the other two alone.
#[derive(Debug, Default, serde::Deserialize, serde::Serialize)]
pub struct ScanDefinitions {
    /// Bumped by us for humans reading the file; the app does not gate on it.
    #[serde(default)]
    pub version: Option<u32>,
    #[serde(default)]
    pub cred_pattern: Option<String>,
    #[serde(default)]
    pub build_pattern: Option<String>,
    #[serde(default)]
    pub ct_pattern: Option<String>,
}

#[derive(Debug, PartialEq)]
pub struct PatternRejection {
    pub field: &'static str,
    pub reason: String,
}

fn guaranteed_captures(pattern: &str) -> Option<HashSet<usize>> {
    let hir = regex_syntax::ParserBuilder::new()
        .utf8(false)
        .build()
        .parse(pattern)
        .ok()?;
    Some(guaranteed(&hir))
}

fn guaranteed(hir: &regex_syntax::hir::Hir) -> HashSet<usize> {
    use regex_syntax::hir::HirKind;
    match hir.kind() {
        HirKind::Capture(capture) => {
            let mut set = guaranteed(&capture.sub);
            set.insert(capture.index as usize);
            set
        }
        HirKind::Concat(parts) => parts.iter().flat_map(guaranteed).collect(),
        HirKind::Alternation(branches) => {
            let mut branches = branches.iter();
            let Some(first) = branches.next() else {
                return HashSet::new();
            };
            let mut acc = guaranteed(first);
            for branch in branches {
                let other = guaranteed(branch);
                acc.retain(|index| other.contains(index));
            }
            acc
        }
        HirKind::Repetition(repetition) => {
            if repetition.min == 0 {
                HashSet::new()
            } else {
                guaranteed(&repetition.sub)
            }
        }
        HirKind::Empty | HirKind::Literal(_) | HirKind::Class(_) | HirKind::Look(_) => {
            HashSet::new()
        }
    }
}

/// Each pattern falls back to the compiled-in default on its own, so one bad
/// entry cannot disable scanning: the definitions file exists to fix a broken
/// scan without a release.
pub fn patterns_from_definitions(defs: &ScanDefinitions) -> (ScanPatterns, Vec<PatternRejection>) {
    let mut rejections = Vec::new();
    let default = ScanPatterns::default();

    fn build_one(
        field: &'static str,
        supplied: Option<&String>,
        groups: usize,
        fallback: Regex,
        rejections: &mut Vec<PatternRejection>,
    ) -> Regex {
        let Some(raw) = supplied else { return fallback };
        if raw.is_empty() {
            return fallback;
        }
        if raw.len() > MAX_PATTERN_LEN {
            rejections.push(PatternRejection {
                field,
                reason: format!("{} bytes exceeds the {MAX_PATTERN_LEN}-byte cap", raw.len()),
            });
            return fallback;
        }
        let compiled = match Regex::new(raw) {
            Ok(re) => re,
            Err(e) => {
                rejections.push(PatternRejection {
                    field,
                    reason: format!("does not compile: {e}"),
                });
                return fallback;
            }
        };
        let have = compiled.captures_len().saturating_sub(1);
        if have < groups {
            rejections.push(PatternRejection {
                field,
                reason: format!("needs {groups} capture group(s), has {have}"),
            });
            return fallback;
        }
        let required: HashSet<usize> = (1..=groups).collect();
        if !guaranteed_captures(raw).is_some_and(|captures| required.is_subset(&captures)) {
            rejections.push(PatternRejection {
                field,
                reason: format!(
                    "capture group(s) 1..{groups} are not guaranteed to participate in every \
                     match; a top-level alternation or an optional group makes them optional. \
                     Put a rotated alternative inside the capture, as `(a|b)`, not around it"
                ),
            });
            return fallback;
        }
        compiled
    }

    let cred = build_one(
        "cred_pattern",
        defs.cred_pattern.as_ref(),
        2,
        default.cred,
        &mut rejections,
    );
    let build = build_one(
        "build_pattern",
        defs.build_pattern.as_ref(),
        1,
        default.build,
        &mut rejections,
    );
    let ct = build_one(
        "ct_pattern",
        defs.ct_pattern.as_ref(),
        1,
        default.ct,
        &mut rejections,
    );

    (ScanPatterns { cred, build, ct }, rejections)
}

static INSTALLED: LazyLock<RwLock<Arc<ScanPatterns>>> =
    LazyLock::new(|| RwLock::new(Arc::new(ScanPatterns::default())));

pub fn install_patterns(patterns: ScanPatterns) {
    *INSTALLED
        .write()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = Arc::new(patterns);
}

pub fn current_patterns() -> Arc<ScanPatterns> {
    Arc::clone(
        &INSTALLED
            .read()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

/// Exceeding any ceiling fails the scan rather than returning what was
/// collected: a partial credential set looks complete to everything downstream.
#[derive(Debug, Clone)]
pub struct ScanBudget {
    pub max_elapsed: Duration,
    pub started: Instant,
    pub max_matches: usize,
    pub max_capture_len: usize,
    pub max_entries: usize,
    pub max_bytes: usize,
}

impl Default for ScanBudget {
    fn default() -> Self {
        Self {
            max_elapsed: Duration::from_secs(120),
            started: Instant::now(),
            max_matches: 20_000,
            max_capture_len: 4 * 1024,
            max_entries: 4_096,
            max_bytes: 1024 * 1024,
        }
    }
}

fn aggregate_match(
    haystack: &[u8],
    pats: &ScanPatterns,
    counts: &mut PatternCounts,
    budget: &ScanBudget,
) -> Result<()> {
    counts.charge_time(budget)?;
    for cap in pats.cred.captures_iter(haystack) {
        counts.charge_match(budget)?;
        let (Some(aid), Some(nonce)) = (cap.get(1), cap.get(2)) else {
            counts.cred_matches_without_groups += 1;
            continue;
        };
        counts.charge_value(aid.as_bytes().len(), budget)?;
        counts.charge_value(nonce.as_bytes().len(), budget)?;
        let aid = String::from_utf8_lossy(aid.as_bytes()).to_ascii_lowercase();
        let nonce = String::from_utf8_lossy(nonce.as_bytes()).into_owned();
        if !counts.creds.contains_key(&(aid.clone(), nonce.clone())) {
            counts.charge_entry(counts.creds.len(), budget)?;
        }
        *counts.creds.entry((aid, nonce)).or_insert(0) += 1;
    }
    counts.charge_time(budget)?;
    for cap in pats.build.captures_iter(haystack) {
        counts.charge_match(budget)?;
        let Some(m) = cap.get(1) else { continue };
        counts.charge_value(m.as_bytes().len(), budget)?;
        let value = String::from_utf8_lossy(m.as_bytes()).into_owned();
        if !counts.builds.contains_key(&value) {
            counts.charge_entry(counts.builds.len(), budget)?;
        }
        *counts.builds.entry(value).or_insert(0) += 1;
    }
    counts.charge_time(budget)?;
    for cap in pats.ct.captures_iter(haystack) {
        counts.charge_match(budget)?;
        let Some(m) = cap.get(1) else { continue };
        counts.charge_value(m.as_bytes().len(), budget)?;
        let value = String::from_utf8_lossy(m.as_bytes()).into_owned();
        if !counts.cts.contains_key(&value) {
            counts.charge_entry(counts.cts.len(), budget)?;
        }
        *counts.cts.entry(value).or_insert(0) += 1;
    }
    counts.charge_time(budget)?;
    aggregate_login(haystack, counts, budget)
}

/// Collect the session from the game's login data: each `"Nonce"` paired
/// with the `"id"` of the same JSON object, before or after it.
fn aggregate_login(haystack: &[u8], counts: &mut PatternCounts, budget: &ScanBudget) -> Result<()> {
    for cap in LOGIN_NONCE.captures_iter(haystack) {
        counts.charge_match(budget)?;
        let (Some(whole), Some(nonce)) = (cap.get(0), cap.get(1)) else {
            continue;
        };
        let cut = whole.end() == haystack.len();
        if cut || !is_nonce(&String::from_utf8_lossy(nonce.as_bytes())) {
            continue;
        }
        let members = login_members(haystack, whole.start(), whole.end());
        let (id, own) = match (members.id, members.cross_save) {
            (Some(id), _) => (id, true),
            (None, Some(id)) => (id, false),
            (None, None) => continue,
        };
        counts.charge_value(id.len(), budget)?;
        counts.charge_value(nonce.as_bytes().len(), budget)?;
        let key = (
            String::from_utf8_lossy(id).to_ascii_lowercase(),
            String::from_utf8_lossy(nonce.as_bytes()).into_owned(),
        );
        let tally = if own {
            &counts.login_ids
        } else {
            &counts.login_cross_saves
        };
        if !tally.contains_key(&key) {
            counts.charge_entry(tally.len(), budget)?;
        }
        let tally = if own {
            &mut counts.login_ids
        } else {
            &mut counts.login_cross_saves
        };
        *tally.entry(key).or_insert(0) += 1;
        if let Some(ct) = members.client_type {
            counts.charge_value(ct.len(), budget)?;
            let value = String::from_utf8_lossy(ct).into_owned();
            if !counts.login_cts.contains_key(&value) {
                counts.charge_entry(counts.login_cts.len(), budget)?;
            }
            *counts.login_cts.entry(value).or_insert(0) += 1;
        }
    }
    Ok(())
}

#[derive(Default)]
struct LoginMembers<'a> {
    id: Option<&'a [u8]>,
    cross_save: Option<&'a [u8]>,
    client_type: Option<&'a [u8]>,
}

impl<'a> LoginMembers<'a> {
    fn take(&mut self, key: &[u8], value: &'a [u8]) {
        let text = std::str::from_utf8(value).unwrap_or_default();
        let slot = match key {
            b"id" if is_account_id(text) => &mut self.id,
            b"CrossSaveOriginalAccountId" if is_account_id(text) => &mut self.cross_save,
            b"ClientType" if is_platform_tag(text) => &mut self.client_type,
            _ => return,
        };
        if slot.is_none() {
            *slot = Some(value);
        }
    }
}

fn login_members(hay: &[u8], nonce_at: usize, nonce_end: usize) -> LoginMembers<'_> {
    let mut members = LoginMembers::default();
    walk_members(hay, nonce_end, |_, key, value| {
        members.take(key, value);
        false
    });
    let start = nonce_at.saturating_sub(LOGIN_WINDOW);
    let before = hay.get(start..nonce_at).unwrap_or_default();
    let candidates: Vec<_> = LOGIN_MEMBER
        .captures_iter(before)
        .filter_map(|cap| Some((cap.get(0)?.end(), cap.get(1)?, cap.get(2)?)))
        .collect();
    let nearest = candidates.len().saturating_sub(MAX_LOGIN_CANDIDATES);
    for (end, key, value) in candidates.into_iter().skip(nearest) {
        let mut reached = false;
        walk_members(hay, start + end, |at, _, _| {
            reached = at == nonce_at;
            reached
        });
        if reached {
            members.take(key.as_bytes(), value.as_bytes());
        }
    }
    members
}

fn walk_members<'a>(
    hay: &'a [u8],
    from: usize,
    mut visit: impl FnMut(usize, &'a [u8], &'a [u8]) -> bool,
) {
    let end = hay.len().min(from.saturating_add(LOGIN_WINDOW));
    let hay = hay.get(..end).unwrap_or_default();
    let mut depth = 0usize;
    let mut i = from;
    while let Some(&byte) = hay.get(i) {
        match byte {
            b'"' => {
                let Some(close) = string_end(hay, i) else {
                    return;
                };
                let colon = skip_space(hay, close + 1);
                if depth == 0 && hay.get(colon) == Some(&b':') {
                    let key = hay.get(i + 1..close).unwrap_or_default();
                    let (value, next) = scalar(hay, skip_space(hay, colon + 1));
                    if visit(i, key, value) {
                        return;
                    }
                    i = next;
                } else {
                    i = close + 1;
                }
                continue;
            }
            b'{' | b'[' => depth += 1,
            b'}' | b']' => {
                if depth == 0 {
                    return;
                }
                depth -= 1;
            }
            _ => {}
        }
        i += 1;
    }
}

fn string_end(hay: &[u8], open: usize) -> Option<usize> {
    let mut i = open + 1;
    loop {
        match hay.get(i)? {
            b'\\' => i += 2,
            b'"' => return Some(i),
            _ => i += 1,
        }
    }
}

fn skip_space(hay: &[u8], mut i: usize) -> usize {
    while hay
        .get(i)
        .is_some_and(|b| matches!(b, b' ' | b'\t' | b'\r' | b'\n'))
    {
        i += 1;
    }
    i
}

fn scalar(hay: &[u8], at: usize) -> (&[u8], usize) {
    match hay.get(at) {
        Some(b'"') => match string_end(hay, at) {
            Some(close) => (hay.get(at + 1..close).unwrap_or_default(), close + 1),
            None => (&[], at),
        },
        Some(b) if b.is_ascii_digit() => {
            let len = hay
                .get(at..)
                .unwrap_or_default()
                .iter()
                .take_while(|b| b.is_ascii_digit())
                .count();
            (hay.get(at..at + len).unwrap_or_default(), at + len)
        }
        _ => (&[], at),
    }
}

fn budget_exceeded(what: &str, limit: u64) -> String {
    format!(
        "Scan budget exceeded: {what} reached {limit}. The scan was stopped rather than \
         returning a partial result, because a partial credential set is indistinguishable \
         from a complete one. A definitions override is the likely cause - resetting it \
         restores the built-in patterns."
    )
}

#[derive(Default)]
struct PatternCounts {
    creds: HashMap<(String, String), usize>,
    builds: HashMap<String, usize>,
    cts: HashMap<String, usize>,
    login_ids: HashMap<(String, String), usize>,
    login_cross_saves: HashMap<(String, String), usize>,
    /// The login data's `"ClientType"`, for when no request URL carried `ct`.
    login_cts: HashMap<String, usize>,
    cred_matches_without_groups: usize,
    matches: usize,
    bytes: usize,
}

impl PatternCounts {
    fn charge_time(&self, budget: &ScanBudget) -> Result<()> {
        if budget.started.elapsed() >= budget.max_elapsed {
            bail!(
                "{}",
                budget_exceeded("elapsed seconds", budget.max_elapsed.as_secs())
            );
        }
        Ok(())
    }

    fn charge_match(&mut self, budget: &ScanBudget) -> Result<()> {
        self.matches += 1;
        if self.matches > budget.max_matches {
            bail!(
                "{}",
                budget_exceeded("matches examined", budget.max_matches as u64)
            );
        }
        self.charge_time(budget)
    }

    fn charge_value(&mut self, len: usize, budget: &ScanBudget) -> Result<()> {
        if len > budget.max_capture_len {
            bail!(
                "{}",
                budget_exceeded("capture bytes", budget.max_capture_len as u64)
            );
        }
        self.bytes += len;
        if self.bytes > budget.max_bytes {
            bail!(
                "{}",
                budget_exceeded("retained bytes", budget.max_bytes as u64)
            );
        }
        Ok(())
    }

    fn charge_entry(&self, held: usize, budget: &ScanBudget) -> Result<()> {
        if held >= budget.max_entries {
            bail!(
                "{}",
                budget_exceeded("distinct entries", budget.max_entries as u64)
            );
        }
        Ok(())
    }
}

fn is_account_id(value: &str) -> bool {
    value.len() == 24 && value.bytes().all(|b| b.is_ascii_hexdigit())
}

fn is_nonce(value: &str) -> bool {
    (6..=32).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_digit())
}

/// A build label is a dotted numeric version, e.g. `38.1.2`.
fn is_build_label(value: &str) -> bool {
    !value.is_empty()
        && value.len() <= 16
        && !value.starts_with('.')
        && !value.ends_with('.')
        && value.bytes().all(|b| b.is_ascii_digit() || b == b'.')
}

/// A platform tag is the short uppercase token DE sends as `ct`.
fn is_platform_tag(value: &str) -> bool {
    (2..=4).contains(&value.len()) && value.bytes().all(|b| b.is_ascii_uppercase())
}

fn pick_dominant(counts: PatternCounts) -> Result<SessionInfo> {
    let unusable = counts.cred_matches_without_groups;
    let (creds, source) = [
        (counts.creds, CredSource::RequestUrl),
        (counts.login_ids, CredSource::LoginId),
        (counts.login_cross_saves, CredSource::LoginCrossSave),
    ]
    .into_iter()
    .find(|(creds, _)| !creds.is_empty())
    .unwrap_or((HashMap::new(), CredSource::RequestUrl));
    let total_distinct = creds.len();
    let ((aid, nonce), hits) = match creds.into_iter().max_by_key(|(_, v)| *v) {
        Some(pair) => pair,
        None => {
            return Err(anyhow!(Classified {
                failure: ScanFailure::CredentialsNotFound,
                message: no_creds_message(unusable),
            }))
        }
    };
    // Captured values are forwarded to DE as request parameters, the User-Agent
    // and `appVersion`, so a shape DE never produces is refused, and a build
    // label carrying control characters cannot reach a header.
    if !is_account_id(&aid) || !is_nonce(&nonce) {
        bail!(
            "The captured accountId/nonce pair does not have the shape DE produces: \
             a 24-digit hexadecimal account id and a numeric nonce are required, and \
             this pair was not used. A definitions override is the likely cause - \
             resetting it restores the built-in patterns."
        );
    }
    let build = counts
        .builds
        .into_iter()
        .filter(|(k, _)| is_build_label(k))
        .max_by_key(|(_, v)| *v)
        .map(|(k, _)| k);
    let dominant_tag = |tags: HashMap<String, usize>| {
        tags.into_iter()
            .filter(|(k, _)| is_platform_tag(k))
            .max_by_key(|(_, v)| *v)
            .map(|(k, _)| k)
    };
    let ct = dominant_tag(counts.cts)
        .or_else(|| dominant_tag(counts.login_cts))
        .unwrap_or_else(|| "STM".to_string());
    Ok(SessionInfo {
        account_id: aid,
        nonce,
        build,
        ct,
        cred_hits: hits,
        distinct_creds: total_distinct,
        source,
    })
}

#[cfg(windows)]
pub(super) const OPEN_PROCESS_FAILED: &str =
    "OpenProcess failed - not running as same user, or pid is wrong";

/// A pattern that matched but yielded no value is fixed by correcting the
/// definitions file, unlike one that never matched, so say which happened.
pub(super) fn no_creds_message(cred_matches_without_groups: usize) -> String {
    let mut msg = String::from(
        "No accountId/nonce pair found in WF memory.\n\
         Make sure you're logged in and past the login screen, then retry.\n\
         If it keeps failing, a game update may have moved the session.",
    );
    if cred_matches_without_groups > 0 {
        msg.push_str(&format!(
            "\n\nThe configured cred pattern matched {cred_matches_without_groups} time(s), \
             but capture groups 1 and 2 did not both participate, so no value can be read. \
             A top-level alternation or an optional group breaks the pattern; it must capture \
             the account id and the nonce as groups 1 and 2."
        ));
    }
    msg
}

/// The kernel checks ptrace access at open, so the capability is effective for
/// the two opens only; a game running as another user needs it for `maps` too.
#[cfg(target_os = "linux")]
fn open_process(pid: u32) -> Result<(std::fs::File, std::fs::File)> {
    use anyhow::Context;
    use std::fs::File;

    let maps_path = format!("/proc/{pid}/maps");
    let mem_path = format!("/proc/{pid}/mem");
    let _raised = crate::capability::PtraceRaised::raise();
    let maps_file = File::open(&maps_path)
        .with_context(|| format!("cannot open {maps_path} - does PID {pid} exist?"))?;
    let mem_file = File::open(&mem_path).map_err(|e| ptrace_open_error(&mem_path, pid, e))?;
    Ok((maps_file, mem_file))
}

#[cfg(target_os = "linux")]
pub fn check_access(pid: u32) -> Result<()> {
    open_process(pid).map(drop)
}

#[cfg(target_os = "linux")]
pub fn scan_session(pid: u32) -> Result<SessionInfo> {
    use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};

    let pats = current_patterns();

    let (maps_file, mut mem_file) = open_process(pid)?;

    let mut counts = PatternCounts::default();
    let budget = ScanBudget::default();
    const CHUNK: usize = 4 * 1024 * 1024;
    let mut hay = vec![0u8; OVERLAP + CHUNK];

    let skip_substrings = ["[vvar]", "[vsyscall]", "[vdso]", "/dev/", "/SYSV"];

    for line in BufReader::new(maps_file).lines() {
        let line = line?;
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 5 {
            continue;
        }
        let addr_range = parts.first().copied().unwrap_or("");
        let perms = parts.get(1).copied().unwrap_or("");
        let path = parts.get(5).copied().unwrap_or("");
        if !perms.contains('r') {
            continue;
        }
        if skip_substrings.iter().any(|s| path.contains(s)) {
            continue;
        }
        let (start_s, end_s) = match addr_range.split_once('-') {
            Some(p) => p,
            None => continue,
        };
        let start: u64 = u64::from_str_radix(start_s, 16)?;
        let end: u64 = u64::from_str_radix(end_s, 16)?;
        let mut offset = start;
        let mut tail_len = 0usize;
        while offset < end {
            let want = std::cmp::min(CHUNK as u64, end - offset) as usize;
            if mem_file.seek(SeekFrom::Start(offset)).is_err() {
                break;
            }
            #[allow(
                clippy::indexing_slicing,
                reason = "buffer sizing keeps tail_len + want within hay"
            )]
            let n = match mem_file.read(&mut hay[tail_len..tail_len + want]) {
                Ok(0) => break,
                Ok(n) => n,
                Err(_) => break,
            };
            let total = tail_len + n;
            #[allow(
                clippy::indexing_slicing,
                reason = "total cannot exceed the initialized buffer prefix"
            )]
            aggregate_match(&hay[..total], &pats, &mut counts, &budget)?;
            let keep = std::cmp::min(OVERLAP, n);
            hay.copy_within(total - keep..total, 0);
            tail_len = keep;
            offset += n as u64;
        }
    }

    pick_dominant(counts)
}

// AppImage: the kernel ignores file capabilities on its nosuid mount, and the
// mount path is gone after one run, so only relaxing Yama works. A local
// binary is offered both routes: the capability is confined to one binary but
// reaches every process, root's included, while ptrace scope 0 reaches only
// the user's own processes but opens them all to each other.
#[cfg(target_os = "linux")]
pub(super) fn ptrace_open_error(mem_path: &str, pid: u32, e: std::io::Error) -> anyhow::Error {
    if e.kind() != std::io::ErrorKind::PermissionDenied {
        return anyhow!(
            "cannot open {mem_path}: {e}\n\
             PID {pid} may have exited - restart Warframe past the title screen and retry."
        );
    }
    let appimage = std::env::var_os("APPIMAGE").and_then(|p| p.to_str().map(str::to_owned));
    let scope = std::fs::read_to_string("/proc/sys/kernel/yama/ptrace_scope")
        .ok()
        .map(|s| s.trim().to_owned());

    let mut msg = match &appimage {
        Some(_) => format!(
            "Permission denied reading {mem_path} - reading the game's memory needs \
             permission to ptrace it.\n\
             `setcap` does not work for an AppImage: it runs from a temporary mount that \
             ignores file capabilities, and the path changes every launch.\n\
             Allow same-user ptrace instead:\n  \
             sudo sysctl kernel.yama.ptrace_scope=0\n\
             To keep it across reboots:\n  \
             echo 'kernel.yama.ptrace_scope=0' | sudo tee /etc/sysctl.d/10-tennoworth.conf\n\
             Launching the app itself with sudo is not the alternative: it is a \
             networked GUI that holds your WFM credentials."
        ),
        None => {
            let bin = std::env::current_exe()
                .ok()
                .and_then(|p| p.to_str().map(str::to_owned))
                .unwrap_or_else(|| "tennoworth-desktop".to_string());
            format!(
                "Permission denied reading {mem_path} - reading the game's memory needs \
                 CAP_SYS_PTRACE or a relaxed ptrace scope.\n\
                 Either grant this binary the capability (re-run after every rebuild or upgrade, \
                 which clears it):\n  \
                 sudo setcap cap_sys_ptrace=p \"{bin}\"\n\
                 or allow same-user ptrace system-wide:\n  \
                 sudo sysctl kernel.yama.ptrace_scope=0\n\
                 They trade differently. The capability is held by this binary alone, but it can \
                 read any process, root's included, and code that gets into the app as you - a \
                 GTK module named in your own settings, say - can use it. The ptrace scope covers \
                 only your own processes, but lets each of them read the others.\n\
                 Launching the app itself with sudo is not the alternative: it is a \
                 networked GUI that holds your WFM credentials."
            )
        }
    };

    // Whether any of this is needed is decided by kernel.yama.ptrace_scope, not by
    // Proton vs native: at scope 1 the game is a child of Steam, not of us. The
    // scope found is named so the user can tell "expected" from "misconfigured".
    match scope.as_deref() {
        // Yama makes 3 one-way: the sysctl write is refused until a reboot, so the
        // only route is config plus a reboot.
        Some("3") => msg.push_str(
            "\n\nkernel.yama.ptrace_scope is 3 (ptrace disabled). This cannot be lowered \
             while the machine is running - the sysctl write is refused once it reaches 3.\n\
             Set it for the next boot and reboot:\n  \
             echo 'kernel.yama.ptrace_scope=0' | sudo tee /etc/sysctl.d/10-tennoworth.conf",
        ),
        Some("0") => msg.push_str(
            "\n\nkernel.yama.ptrace_scope is 0, so this normally would not be needed -\n\
             the game may be running as a different user (a separate Steam or\n\
             Flatpak account), which same-user ptrace does not cover.",
        ),
        Some(s) => msg.push_str(&format!(
            "\n\nkernel.yama.ptrace_scope is {s}: only a process's own descendants\n\
             may read its memory, and the game is a child of Steam, not of us.\n\
             That is the usual desktop default, so this step is expected here -\n\
             it is not caused by Proton, and a native launch behaves the same."
        )),
        None => {}
    }
    anyhow!(Classified {
        failure: ScanFailure::PermissionDenied,
        message: msg,
    })
}

#[cfg(target_os = "windows")]
pub fn check_access(pid: u32) -> Result<()> {
    use anyhow::Context;
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    // SAFETY: OpenProcess takes no pointers; a handle it returns is closed
    // exactly once, here.
    unsafe {
        let opened = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
        if opened.is_null() {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::PermissionDenied {
                return Err(error).context(Classified {
                    failure: ScanFailure::PermissionDenied,
                    message: OPEN_PROCESS_FAILED.to_string(),
                });
            }
            return Err(error).context(OPEN_PROCESS_FAILED);
        }
        CloseHandle(opened);
    }
    Ok(())
}

#[cfg(target_os = "windows")]
pub fn scan_session(pid: u32) -> Result<SessionInfo> {
    use anyhow::Context;
    use windows_sys::Win32::Foundation::{CloseHandle, HANDLE};
    use windows_sys::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows_sys::Win32::System::Memory::{
        VirtualQueryEx, MEMORY_BASIC_INFORMATION, MEM_COMMIT, PAGE_GUARD, PAGE_NOACCESS,
    };
    use windows_sys::Win32::System::Threading::{
        OpenProcess, PROCESS_QUERY_INFORMATION, PROCESS_VM_READ,
    };

    let pats = current_patterns();

    struct ProcessHandle(HANDLE);
    impl Drop for ProcessHandle {
        fn drop(&mut self) {
            // SAFETY: the handle came from a successful OpenProcess and is
            // closed exactly once, here.
            unsafe { CloseHandle(self.0) };
        }
    }

    unsafe {
        let opened = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
        if opened.is_null() {
            let error = std::io::Error::last_os_error();
            if error.kind() == std::io::ErrorKind::PermissionDenied {
                return Err(error).context(Classified {
                    failure: ScanFailure::PermissionDenied,
                    message: OPEN_PROCESS_FAILED.to_string(),
                });
            }
            return Err(error).context(OPEN_PROCESS_FAILED);
        }
        let process = ProcessHandle(opened);
        let handle: HANDLE = process.0;

        let mut counts = PatternCounts::default();
        let budget = ScanBudget::default();
        let mut addr: usize = 0;
        let mut mbi = MEMORY_BASIC_INFORMATION::default();
        let mbi_size = std::mem::size_of::<MEMORY_BASIC_INFORMATION>();

        const CHUNK: usize = 4 * 1024 * 1024;
        let mut hay = vec![0u8; OVERLAP + CHUNK];

        loop {
            let q = VirtualQueryEx(handle, addr as *const _, &mut mbi, mbi_size);
            if q == 0 {
                break;
            }
            let base = mbi.BaseAddress as usize;
            let next = base.wrapping_add(mbi.RegionSize);
            let readable =
                mbi.State == MEM_COMMIT && (mbi.Protect & (PAGE_NOACCESS | PAGE_GUARD)) == 0;
            if readable && next > base {
                let end = next;
                let mut offset = base;
                let mut tail_len = 0usize;
                while offset < end {
                    let want = std::cmp::min(CHUNK, end - offset);
                    let mut read_n: usize = 0;
                    #[allow(
                        clippy::indexing_slicing,
                        reason = "tail_len is bounded by overlap and the buffer reserves overlap + CHUNK"
                    )]
                    let ok = ReadProcessMemory(
                        handle,
                        offset as *const _,
                        hay[tail_len..].as_mut_ptr() as *mut _,
                        want,
                        &mut read_n,
                    );
                    if ok == 0 || read_n == 0 {
                        break;
                    }
                    let total = tail_len + read_n;
                    #[allow(
                        clippy::indexing_slicing,
                        reason = "ReadProcessMemory returns at most want bytes, so total fits the buffer"
                    )]
                    aggregate_match(&hay[..total], &pats, &mut counts, &budget)?;
                    let keep = std::cmp::min(OVERLAP, read_n);
                    hay.copy_within(total - keep..total, 0);
                    tail_len = keep;
                    offset += read_n;
                }
            }
            addr = next;
            if addr <= base {
                break;
            }
        }

        drop(process);
        pick_dominant(counts)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defs(cred: Option<&str>, build: Option<&str>, ct: Option<&str>) -> ScanDefinitions {
        ScanDefinitions {
            version: Some(1),
            cred_pattern: cred.map(str::to_string),
            build_pattern: build.map(str::to_string),
            ct_pattern: ct.map(str::to_string),
        }
    }

    fn creds_found(p: &ScanPatterns, hay: &[u8]) -> Vec<(String, String)> {
        p.cred
            .captures_iter(hay)
            .filter_map(|c| {
                Some((
                    String::from_utf8_lossy(c.get(1)?.as_bytes()).into_owned(),
                    String::from_utf8_lossy(c.get(2)?.as_bytes()).into_owned(),
                ))
            })
            .collect()
    }

    #[test]
    fn game_pid_ignores_threads_and_is_order_independent() {
        let table = [(17100, true), (17046, false), (17052, true), (17488, true)];
        let reversed: Vec<_> = table.iter().rev().copied().collect();
        assert_eq!(pick_game_pid(table), Some(17046));
        assert_eq!(pick_game_pid(reversed), Some(17046));
    }

    #[test]
    fn game_pid_is_none_when_only_threads_match() {
        assert_eq!(pick_game_pid([(17052, true)]), None);
        assert_eq!(pick_game_pid([]), None);
    }

    #[test]
    fn the_lockfile_carries_one_regex_syntax() {
        let lock = std::fs::read_to_string(
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../Cargo.lock"),
        )
        .unwrap();
        let copies = lock
            .lines()
            .filter(|line| line.trim() == r#"name = "regex-syntax""#)
            .count();
        assert_eq!(
            copies, 1,
            "Cargo.lock carries {copies} regex-syntax versions"
        );
    }

    #[test]
    fn a_failed_process_table_reads_as_not_running_and_is_retried() {
        fn is_this_test(process: &sysinfo::Process) -> bool {
            process.pid().as_u32() == std::process::id()
        }
        let mut finder = Finder {
            sys: None,
            last: None,
            reported: false,
        };
        let failed = find_with(
            &mut finder,
            || Err(sysinfo::Error::Unsupported),
            is_this_test,
        );
        assert_eq!(failed, None);
        assert!(finder.sys.is_none() && finder.reported);
        assert_eq!(
            find_with(&mut finder, System::new, is_this_test),
            Some(std::process::id())
        );
        assert!(finder.sys.is_some());
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_lookup_does_not_list_threads() {
        let (stop, parked) = std::sync::mpsc::channel::<()>();
        let worker = std::thread::spawn(move || {
            let _ = parked.recv();
        });
        let mut sys = System::new().unwrap();
        refresh(&mut sys, sysinfo::ProcessesToUpdate::All);
        let own = sysinfo::Pid::from_u32(std::process::id());
        assert!(
            sys.process(own).is_some(),
            "the lookup must still list processes"
        );
        let threads = sys
            .processes()
            .values()
            .filter(|process| process.thread_kind() == Some(sysinfo::ThreadKind::Userland))
            .count();
        assert_eq!(threads, 0, "the lookup listed {threads} threads");
        drop(stop);
        worker.join().unwrap();
    }

    #[cfg(target_os = "linux")]
    fn stand_in_dir() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("tnw-game-stand-in-{}", std::process::id()))
    }

    #[cfg(target_os = "linux")]
    fn is_stand_in(process: &sysinfo::Process) -> bool {
        matches_warframe(process)
            && process
                .exe()
                .is_some_and(|exe| exe.starts_with(stand_in_dir()))
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "runs only as the stand-in game process"]
    fn stand_in_game_idles() {
        std::thread::sleep(std::time::Duration::from_secs(30));
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn a_found_game_is_kept_until_it_exits() {
        let dir = stand_in_dir();
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join("Warframe.x64.exe");
        std::fs::copy(std::env::current_exe().unwrap(), &exe).unwrap();
        let mut game = std::process::Command::new(&exe)
            .args(["--ignored", "--exact", "scan::tests::stand_in_game_idles"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .spawn()
            .unwrap();

        let mut sys = System::new().unwrap();
        let mut last = None;
        assert_eq!(locate(&mut sys, &mut last, is_stand_in), Some(game.id()));
        assert_eq!(last, Some(game.id()));
        let mut later = std::process::Command::new("/bin/sleep")
            .arg("30")
            .spawn()
            .unwrap();
        assert_eq!(locate(&mut sys, &mut last, is_stand_in), Some(game.id()));
        let unseen = sys.process(sysinfo::Pid::from_u32(later.id())).is_none();
        later.kill().unwrap();
        later.wait().unwrap();
        assert!(unseen, "the fast path re-read the whole process table");

        game.kill().unwrap();
        game.wait().unwrap();
        assert_eq!(locate(&mut sys, &mut last, is_stand_in), None);
        assert_eq!(last, None);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    const SAMPLE: &[u8] =
        b"GET /x?accountId=0123456789abcdef01234567&nonce=123456 HTTP/1.1 &ct=STM ";

    #[test]
    fn defaults_match_the_live_url_shape() {
        let p = ScanPatterns::default();
        assert_eq!(
            creds_found(&p, SAMPLE),
            vec![("0123456789abcdef01234567".to_string(), "123456".to_string())]
        );
        assert!(p.ct.is_match(SAMPLE));
    }

    #[test]
    fn an_empty_definitions_file_changes_nothing() {
        let (p, rej) = patterns_from_definitions(&ScanDefinitions::default());
        assert!(rej.is_empty());
        assert_eq!(creds_found(&p, SAMPLE).len(), 1);
    }

    #[test]
    fn a_valid_override_is_applied() {
        // DE rotates the parameter names: the scenario the override exists for.
        let (p, rej) = patterns_from_definitions(&defs(
            Some(r"acct=([0-9a-f]{24})&n=([0-9]{6,})"),
            None,
            None,
        ));
        assert!(rej.is_empty(), "{rej:?}");
        assert_eq!(
            creds_found(&p, b"acct=0123456789abcdef01234567&n=999888 "),
            vec![("0123456789abcdef01234567".to_string(), "999888".to_string())]
        );
        assert!(p.ct.is_match(SAMPLE));
    }

    #[test]
    fn a_pattern_that_does_not_compile_falls_back() {
        let (p, rej) = patterns_from_definitions(&defs(Some(r"([unclosed"), None, None));
        assert_eq!(rej.len(), 1);
        assert_eq!(rej[0].field, "cred_pattern");
        assert!(
            rej[0].reason.contains("does not compile"),
            "{}",
            rej[0].reason
        );
        assert_eq!(creds_found(&p, SAMPLE).len(), 1);
    }

    #[test]
    fn too_few_capture_groups_is_refused() {
        let (p, rej) =
            patterns_from_definitions(&defs(Some(r"accountId=([0-9a-f]{24})"), None, None));
        assert_eq!(rej.len(), 1);
        assert!(
            rej[0].reason.contains("needs 2 capture group"),
            "{}",
            rej[0].reason
        );
        assert_eq!(creds_found(&p, SAMPLE).len(), 1);

        let (_, rej_ct) = patterns_from_definitions(&defs(None, None, Some(r"&ct=[A-Z]+")));
        assert_eq!(rej_ct.len(), 1);
        assert!(rej_ct[0].reason.contains("needs 1 capture group"));
    }

    #[test]
    fn an_over_long_pattern_is_refused_without_compiling() {
        let huge = format!("({})", "a|".repeat(400));
        assert!(huge.len() > MAX_PATTERN_LEN);
        let (p, rej) = patterns_from_definitions(&defs(None, Some(&huge), None));
        assert_eq!(rej.len(), 1);
        assert!(rej[0].reason.contains("exceeds"), "{}", rej[0].reason);
        assert!(p.build.is_match(br#""BuildLabel":"38.1.2/ABCdef"#));
    }

    #[test]
    fn one_bad_entry_cannot_disable_the_others() {
        let (p, rej) = patterns_from_definitions(&defs(
            Some(r"([unclosed"),
            Some(r#""BuildLabel":"([0-9.]+)"#),
            Some(r"&ct=([A-Z]{2,4})"),
        ));
        assert_eq!(rej.len(), 1, "only the broken one is refused: {rej:?}");
        assert_eq!(
            creds_found(&p, SAMPLE).len(),
            1,
            "cred fell back and still works"
        );
        assert!(p.ct.is_match(SAMPLE), "the valid overrides applied");
    }

    #[test]
    fn an_empty_string_means_use_the_default_not_match_everything() {
        let (p, rej) = patterns_from_definitions(&defs(Some(""), None, None));
        assert!(rej.is_empty());
        assert_eq!(creds_found(&p, SAMPLE).len(), 1);
    }

    #[test]
    fn installed_patterns_round_trip() {
        let before = current_patterns();
        let (p, _) =
            patterns_from_definitions(&defs(Some(r"z=([0-9a-f]{24})&q=([0-9]{6,})"), None, None));
        install_patterns(p);
        assert_eq!(
            creds_found(&current_patterns(), b"z=0123456789abcdef01234567&q=424242 ").len(),
            1
        );
        install_patterns(ScanPatterns {
            cred: before.cred.clone(),
            build: before.build.clone(),
            ct: before.ct.clone(),
        });
        assert_eq!(creds_found(&current_patterns(), SAMPLE).len(), 1);
    }

    #[test]
    fn definitions_parse_from_the_wire_shape() {
        let d: ScanDefinitions = serde_json::from_str(
            r#"{"version":2,"cred_pattern":"acct=([0-9a-f]{24})&n=([0-9]{6,})"}"#,
        )
        .unwrap();
        assert_eq!(d.version, Some(2));
        assert!(d.build_pattern.is_none(), "absent fields must not error");
        let (_, rej) = patterns_from_definitions(&d);
        assert!(rej.is_empty());
    }

    #[test]
    fn an_alternation_pattern_is_refused_and_cannot_abort_a_scan() {
        let hostile =
            r"accountId=([0-9a-fA-F]{24})&nonce=([0-9]{6,})|acct=([0-9a-fA-F]{24})&n=([0-9]{6,})";

        let (p, rej) = patterns_from_definitions(&defs(Some(hostile), None, None));
        assert_eq!(rej.len(), 1, "the pattern must be refused: {rej:?}");
        assert_eq!(creds_found(&p, SAMPLE).len(), 1, "fell back to the default");

        let hostile_patterns = ScanPatterns {
            cred: Regex::new(hostile).expect("the pattern compiles"),
            build: p.build.clone(),
            ct: p.ct.clone(),
        };
        let mut counts = PatternCounts::default();
        aggregate_match(
            b"acct=0123456789abcdef01234567&n=123456 ",
            &hostile_patterns,
            &mut counts,
            &ScanBudget::default(),
        )
        .expect("within budget");

        assert!(
            counts.creds.is_empty(),
            "a match with absent required groups must not yield a credential: {:?}",
            counts.creds
        );
    }

    #[test]
    fn a_substituted_pattern_that_never_yields_creds_stays_scannable() {
        let (p, _) = patterns_from_definitions(&defs(
            Some(r"(?:z=([0-9a-f]{24}))?(?:&q=([0-9]{6,}))?"),
            None,
            None,
        ));
        let mut counts = PatternCounts::default();
        aggregate_match(
            b"nothing to see here ",
            &p,
            &mut counts,
            &ScanBudget::default(),
        )
        .expect("within budget");
        assert!(counts.creds.is_empty());
        assert!(p.ct.is_match(SAMPLE), "untouched patterns still work");
    }

    #[test]
    fn too_many_matches_fail_the_scan_instead_of_returning_partial_data() {
        let (p, _) = patterns_from_definitions(&ScanDefinitions::default());
        let mut counts = PatternCounts::default();
        let hay = b"&ct=STM ".repeat(64);
        let budget = ScanBudget {
            max_matches: 8,
            ..ScanBudget::default()
        };
        let err = aggregate_match(&hay, &p, &mut counts, &budget)
            .expect_err("the match ceiling must stop the scan");
        assert!(format!("{err:#}").contains("budget"), "{err:#}");
    }

    #[test]
    fn an_overlong_capture_fails_the_scan() {
        let (p, _) = patterns_from_definitions(&ScanDefinitions::default());
        let mut counts = PatternCounts::default();
        let budget = ScanBudget {
            max_capture_len: 4,
            ..ScanBudget::default()
        };
        let err = aggregate_match(SAMPLE, &p, &mut counts, &budget)
            .expect_err("an over-long capture must stop the scan");
        assert!(format!("{err:#}").contains("budget"), "{err:#}");
    }

    #[test]
    fn too_many_distinct_entries_fail_the_scan() {
        let (p, _) = patterns_from_definitions(&ScanDefinitions::default());
        let mut counts = PatternCounts::default();
        let mut hay: Vec<u8> = Vec::new();
        for i in 0..16u32 {
            hay.extend_from_slice(
                format!("accountId={:024x}&nonce={:06} ", i, 100_000 + i).as_bytes(),
            );
        }
        let budget = ScanBudget {
            max_entries: 4,
            ..ScanBudget::default()
        };
        let err = aggregate_match(&hay, &p, &mut counts, &budget)
            .expect_err("the entry ceiling must stop the scan");
        assert!(format!("{err:#}").contains("budget"), "{err:#}");
    }

    #[test]
    fn an_exhausted_time_budget_fails_the_scan() {
        let (p, _) = patterns_from_definitions(&ScanDefinitions::default());
        let mut counts = PatternCounts::default();
        let budget = ScanBudget {
            max_elapsed: Duration::ZERO,
            ..ScanBudget::default()
        };
        let err = aggregate_match(SAMPLE, &p, &mut counts, &budget)
            .expect_err("an exhausted time budget must stop the scan");
        assert!(format!("{err:#}").contains("budget"), "{err:#}");
    }

    #[test]
    fn a_captured_value_that_is_not_an_account_id_is_rejected() {
        let mut counts = PatternCounts::default();
        counts.creds.insert(
            (
                "not-an-account-id\r\nX-Injected: 1".to_string(),
                "123456".to_string(),
            ),
            1,
        );
        let Err(err) = pick_dominant(counts) else {
            panic!("a malformed capture must be refused");
        };
        assert!(format!("{err:#}").contains("accountId"), "{err:#}");
    }

    #[test]
    fn metadata_that_is_not_the_expected_shape_is_dropped() {
        let mut counts = PatternCounts::default();
        counts.creds.insert(
            ("0123456789abcdef01234567".to_string(), "123456".to_string()),
            1,
        );
        counts
            .builds
            .insert("evil\r\nUser-Agent: injected".to_string(), 1);
        counts.cts.insert("toolongtag".to_string(), 1);
        let info = pick_dominant(counts).expect("the credentials themselves are valid");
        assert_eq!(info.build, None, "a build label must look like a version");
        assert_eq!(info.ct, "STM", "an implausible platform tag falls back");
    }

    #[test]
    fn valid_metadata_survives_validation() {
        let mut counts = PatternCounts::default();
        counts.creds.insert(
            ("0123456789abcdef01234567".to_string(), "123456".to_string()),
            3,
        );
        counts.builds.insert("38.1.2".to_string(), 2);
        counts.cts.insert("STM".to_string(), 2);
        let info = pick_dominant(counts).expect("valid input");
        assert_eq!(info.build.as_deref(), Some("38.1.2"));
        assert_eq!(info.ct, "STM");
    }

    #[test]
    fn an_exhausted_time_budget_fails_even_when_nothing_matches() {
        let (p, _) = patterns_from_definitions(&ScanDefinitions::default());
        let mut counts = PatternCounts::default();
        let budget = ScanBudget {
            max_elapsed: Duration::ZERO,
            ..ScanBudget::default()
        };
        let hay = b"nothing here matches the default patterns at all ".repeat(4);
        let err = aggregate_match(&hay, &p, &mut counts, &budget)
            .expect_err("the clock must be checked even with no matches");
        assert!(format!("{err:#}").contains("budget"), "{err:#}");
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn the_ptrace_guidance_never_advises_running_the_app_as_root() {
        // The app is a networked GUI holding WFM credentials: running it under sudo
        // trades one memory-read permission for root over the whole session.
        let err = ptrace_open_error(
            "/proc/4242/mem",
            4242,
            std::io::Error::new(std::io::ErrorKind::PermissionDenied, "denied"),
        );
        let msg = format!("{err:#}");
        let bin = std::env::current_exe()
            .ok()
            .and_then(|p| p.to_str().map(str::to_owned))
            .unwrap_or_else(|| "tennoworth-desktop".to_string());
        assert!(
            !msg.contains(&format!("sudo {bin}")),
            "the guidance must not suggest launching the app itself as root: {msg}"
        );
        assert!(
            msg.contains("sudo setcap cap_sys_ptrace=p "),
            "the per-binary capability route must survive: {msg}"
        );
        assert!(
            msg.contains("ptrace_scope=0"),
            "the same-user ptrace route must be offered too: {msg}"
        );
    }

    #[test]
    fn a_top_level_alternation_is_refused_at_install() {
        let (p, rej) = patterns_from_definitions(&defs(
            Some(
                r"accountId=([0-9a-fA-F]{24})&nonce=([0-9]{6,})|acct=([0-9a-fA-F]{24})&n=([0-9]{6,})",
            ),
            None,
            None,
        ));
        assert_eq!(rej.len(), 1, "the pattern must be refused: {rej:?}");
        assert!(rej[0].reason.contains("guaranteed"), "{}", rej[0].reason);
        assert_eq!(creds_found(&p, SAMPLE).len(), 1, "fell back to the default");
    }

    #[test]
    fn an_optional_group_is_refused_at_install() {
        for raw in [
            r"accountId=([0-9a-fA-F]{24})?&nonce=([0-9]{6,})",
            r"(?:accountId=([0-9a-fA-F]{24}))?&nonce=([0-9]{6,})",
        ] {
            let (_, rej) = patterns_from_definitions(&defs(Some(raw), None, None));
            assert_eq!(rej.len(), 1, "{raw} must be refused: {rej:?}");
        }
    }

    #[test]
    fn patterns_whose_groups_always_participate_are_accepted() {
        for raw in [
            r"acct=([0-9a-f]{24})&n=([0-9]{6,})",
            r"(?:accountId|acct)=([0-9a-fA-F]{24})&(?:nonce|n)=([0-9]{6,})",
            r"acct=([0-9a-f]{0,24})&n=([0-9]{6,})",
        ] {
            let (_, rej) = patterns_from_definitions(&defs(Some(raw), None, None));
            assert!(rej.is_empty(), "{raw} must be accepted: {rej:?}");
        }
    }

    const SENTINEL_AID: &str = "0123456789abcdef01234567";
    const CROSS_SAVE_AID: &str = "89abcdef0123456789abcdef";
    const STRANGER_AID: &str = "fedcba9876543210fedcba98";
    const SENTINEL_NONCE: &str = "918273645";

    fn scanned(hay: &[u8]) -> Result<SessionInfo> {
        let mut counts = PatternCounts::default();
        aggregate_match(
            hay,
            &ScanPatterns::default(),
            &mut counts,
            &ScanBudget::default(),
        )?;
        pick_dominant(counts)
    }

    /// The shape the 2026-12-11 build keeps: the cross-save id beside the
    /// nonce, another object's id in between, and the account's own id after.
    fn login_blob() -> String {
        format!(
            r#"{{"DisplayName":"Tenno","CrossSaveOriginalAccountId":"{CROSS_SAVE_AID}","Nonce":{SENTINEL_NONCE},"ClientType":"EGS","BuildLabel":"2026.12.11.09.19/abcdef","Friends":[{{"id":"{STRANGER_AID}","Name":"a\"}}{{"}}],"Settings":{{"id":"{STRANGER_AID}"}},"id":"{SENTINEL_AID}","TokenTTL":3600}}"#
        )
    }

    #[test]
    fn a_login_blob_alone_yields_its_own_id_and_nonce() {
        let hay = format!("noise {} noise", login_blob());
        let info = scanned(hay.as_bytes()).expect("the login blob holds a session");
        assert_eq!(
            info.account_id, SENTINEL_AID,
            "the blob's own id, not the cross-save one"
        );
        assert_eq!(info.nonce, SENTINEL_NONCE);
        assert_eq!(info.build.as_deref(), Some("2026.12.11.09.19"));
        assert_eq!(
            info.ct, "EGS",
            "no request URL, so the login data's client type"
        );
        assert_eq!(info.source, CredSource::LoginId);
    }

    #[test]
    fn a_login_nonce_that_is_no_nonce_is_never_counted() {
        let hay = format!(
            r#"{{"id":"{STRANGER_AID}","Nonce":0}} {{"CrossSaveOriginalAccountId":"{CROSS_SAVE_AID}","Nonce":{SENTINEL_NONCE}}}"#
        );
        let info = scanned(hay.as_bytes()).expect("the real pair is still found");
        assert_eq!(info.account_id, CROSS_SAVE_AID);
        assert_eq!(info.nonce, SENTINEL_NONCE);
    }

    #[test]
    fn the_cross_save_id_is_used_only_when_its_object_has_no_id() {
        let hay = format!(
            r#"{{"CrossSaveOriginalAccountId":"{CROSS_SAVE_AID}","Nonce":{SENTINEL_NONCE},"Profile":{{"id":"{STRANGER_AID}"}}}}"#
        );
        let info = scanned(hay.as_bytes()).expect("the cross-save id is the sole candidate");
        assert_eq!(info.account_id, CROSS_SAVE_AID);
        assert_eq!(info.source, CredSource::LoginCrossSave);

        let hay = format!("{hay} {}", login_blob());
        let info = scanned(hay.as_bytes()).expect("both objects hold a session");
        assert_eq!(info.account_id, SENTINEL_AID);
        assert_eq!(info.source, CredSource::LoginId);
    }

    #[test]
    fn the_request_url_wins_over_the_login_blob() {
        let hay = format!(
            "{} GET /api/inventory.php?accountId={STRANGER_AID}&nonce=123456&ct=STM ",
            login_blob()
        );
        let info = scanned(hay.as_bytes()).expect("both shapes hold a session");
        assert_eq!(info.account_id, STRANGER_AID);
        assert_eq!(info.nonce, "123456");
        assert_eq!(info.source, CredSource::RequestUrl);
        assert_eq!(info.ct, "STM", "the request's own platform tag");
    }

    #[test]
    fn an_id_inside_another_object_is_never_paired_with_the_nonce() {
        for hay in [
            format!(r#"{{"Nonce":{SENTINEL_NONCE},"Profile":{{"id":"{STRANGER_AID}"}}}}"#),
            format!(r#"{{"Friends":[{{"id":"{STRANGER_AID}"}}],"Nonce":{SENTINEL_NONCE}}}"#),
            format!(r#"{{"id":"{STRANGER_AID}","Login":{{"Nonce":{SENTINEL_NONCE}}}}}"#),
            format!(r#"{{"Nonce":{SENTINEL_NONCE}}},{{"id":"{STRANGER_AID}"}}"#),
        ] {
            let Err(err) = scanned(hay.as_bytes()) else {
                panic!("{hay}: an id from another object was paired");
            };
            assert!(
                format!("{err:#}").contains("No accountId/nonce pair"),
                "{err:#}"
            );
        }
    }

    #[test]
    fn the_id_pairs_with_the_nonce_in_either_order() {
        for hay in [
            format!(
                r#"{{"id":"{SENTINEL_AID}","Friends":[{{"id":"{STRANGER_AID}"}}],"Nonce":{SENTINEL_NONCE}}}"#
            ),
            format!(r#"{{"Nonce": {SENTINEL_NONCE}, "Friends": [], "id": "{SENTINEL_AID}"}}"#),
        ] {
            let info = scanned(hay.as_bytes()).expect(&hay);
            assert_eq!(info.account_id, SENTINEL_AID, "{hay}");
            assert_eq!(info.nonce, SENTINEL_NONCE, "{hay}");
        }
    }
}
