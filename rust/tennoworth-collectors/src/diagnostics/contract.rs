//! What a report may contain, as docs/diagnostics-counts.md states it. Every
//! value comes from a closed list, so a report has nowhere to put text.

use serde::Deserialize;
use std::collections::BTreeSet;

pub const CONTRACT_VERSION: u32 = 1;

/// Every problem code the desktop app has shipped, with the part of the app it
/// belongs to. A new code is added here, and running on the host, before a
/// release can send it.
pub const CODES: &[(&str, &str)] = &[
    ("scan", "game_not_running"),
    ("scan", "scan_busy"),
    ("scan", "credentials_not_found"),
    ("scan", "permission_denied"),
    ("scan", "endpoint_rejected"),
    ("definitions", "unsigned"),
    ("definitions", "pattern_rejected"),
    ("definitions", "reward_marker_rejected"),
    ("market", "http_error"),
    ("market", "signature_invalid"),
    ("market", "body_invalid"),
    ("market", "cache_write_failed"),
    ("update", "rejected"),
    ("update", "invalid_manifest"),
    ("update", "unavailable"),
    ("update", "install_failed"),
    ("overlay", "capture_failed"),
    ("overlay", "ocr_failed"),
    ("overlay", "layout_not_found"),
    ("overlay", "presentation_failed"),
    ("trades", "ledger_blocked"),
    ("trades", "log_unreadable"),
    ("storage", "newer_schema"),
    ("storage", "backup_failed"),
    ("storage", "open_failed"),
    ("storage", "diagnostics_reset"),
    ("wfm", "auth_rejected"),
    ("wfm", "keyring_unavailable"),
    ("wfm", "presence_failed"),
    ("wfm", "stream_failed"),
    ("wfm", "listing_unknown_outcome"),
    ("crash", "panic"),
    ("crash", "abnormal_exit"),
    ("frontend", "startup_failed"),
    ("frontend", "render_failed"),
    ("frontend", "unhandled_error"),
    ("frontend", "unhandled_rejection"),
    ("webview", "page_crashed"),
    ("webview", "page_memory_limit"),
    ("webview", "page_failed"),
    ("webview", "renderer_exited"),
    ("webview", "browser_exited"),
    ("webview", "gpu_exited"),
];

pub fn known(code: &str) -> Option<(&'static str, &'static str)> {
    CODES.iter().copied().find(|(_, name)| *name == code)
}

#[derive(Debug, PartialEq, Eq)]
pub struct Invalid(pub &'static str);

/// How often a problem happened, too coarse to tell two players apart by.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Count {
    One,
    /// 2 to 9 times.
    Few,
    /// 10 times or more.
    Many,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Os {
    Windows,
    Linux,
}

impl Os {
    pub fn as_str(self) -> &'static str {
        match self {
            Os::Windows => "windows",
            Os::Linux => "linux",
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Problem {
    pub code: String,
    pub count: Count,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Report {
    pub v: u32,
    /// Random and used for one report, so a retry is not counted twice.
    pub token: String,
    pub version: String,
    pub os: Os,
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidReport {
    pub token: String,
    pub version: String,
    pub os: Os,
    pub problems: Vec<(&'static str, Count)>,
}

pub fn validate(report: Report) -> Result<ValidReport, Invalid> {
    if report.v != CONTRACT_VERSION {
        return Err(Invalid("contract version"));
    }
    if report.token.len() != 64
        || !report
            .token
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c))
    {
        return Err(Invalid("token"));
    }
    if !is_release(&report.version) {
        return Err(Invalid("app version"));
    }
    let mut seen = BTreeSet::new();
    let mut problems = Vec::new();
    for problem in &report.problems {
        let (_, code) = known(&problem.code).ok_or(Invalid("code"))?;
        if !seen.insert(code) {
            return Err(Invalid("repeated code"));
        }
        problems.push((code, problem.count));
    }
    if problems.is_empty() {
        return Err(Invalid("no problem"));
    }
    Ok(ValidReport {
        token: report.token,
        version: report.version,
        os: report.os,
        problems,
    })
}

/// Three plain numbers. Which releases exist is not known here, so a made-up
/// version of the right shape is taken.
pub fn is_release(version: &str) -> bool {
    let parts: Vec<&str> = version.split('.').collect();
    parts.len() == 3
        && parts
            .iter()
            .all(|part| part.parse::<u16>().is_ok_and(|n| n.to_string() == *part))
}
