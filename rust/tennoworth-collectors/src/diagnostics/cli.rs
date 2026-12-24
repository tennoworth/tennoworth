//! The maintainer's side: the only way the totals are read.

use super::contract::{is_release, known};
use super::store::{date_of, Store, KEEP_DAILY_DAYS, KEEP_TOTALS_DAYS, OTHER};
use anyhow::{bail, ensure, Context as _};
use jiff::Timestamp;
use std::io::Write;

pub const USAGE: &str = "\
usage: tennoworth-diagnostics [command]
  (no command)          run the service
  counts [options]      reports by problem and app version
    --days <n>          the last n UTC days, today included (30; up to 365)
    --code <code>       one problem
    --version <x.y.z>   one app version, or 'other'";

const LIMITS: &str = "\
A report is one install's problems with that version since its last report, which
can be a week or more, dated by the day it arrived. 'Busiest day' is the fewest
installs that met the problem, if nobody forged any. Reports from different days
may be the same install, so they are not players. Only players who chose
Diagnostics are here, and there is no failure rate. When few share, a day can be
one player's whole report.";

pub fn run(
    args: &[String],
    store: &Store,
    now: Timestamp,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let (command, options) = args.split_first().context(USAGE)?;
    ensure!(command == "counts", USAGE);
    let (mut days, mut code, mut version) = (30, None, None);
    let (pairs, left) = options.as_chunks::<2>();
    ensure!(left.is_empty(), USAGE);
    for [name, value] in pairs {
        match name.as_str() {
            "--days" => days = value.parse::<i64>()?,
            "--code" => code = Some(known(value).context("no app has that code")?.1),
            "--version" => {
                ensure!(
                    value == OTHER || is_release(value),
                    "a version looks like 0.10.118"
                );
                version = Some(value.as_str());
            }
            _ => bail!(USAGE),
        }
    }
    ensure!((1..=KEEP_TOTALS_DAYS).contains(&days), USAGE);
    let mut totals = store.totals(days, now)?;
    totals.retain(|t| code.is_none_or(|c| t.code == c));
    let has_other = totals.iter().any(|t| t.version == OTHER);
    totals.retain(|t| version.is_none_or(|v| t.version == v));
    let mut notes = String::new();
    if let Some(first) = Store::months_from(days, now)? {
        let first = date_of(first)?;
        notes += &format!(
            "Days older than {KEEP_DAILY_DAYS} are kept by month, so whole months from {}-{:02} are included.\n",
            first.year(),
            first.month()
        );
    }
    let full = store.full_days(days, now)?;
    if !full.is_empty() {
        let full: Vec<_> = full.iter().map(ToString::to_string).collect();
        notes += &format!(
            "Full days, which refused later reports: {}.\n",
            full.join(", ")
        );
    }
    if has_other {
        notes += "\
'other' is every version past the first 64 in a day. Reports from any version,
the one asked for included, may be in it, and its busiest day may count one
install twice. A day with that many versions probably had forged reports.
";
    }
    if totals.is_empty() {
        writeln!(
            out,
            "No reports in the last {days} days.\n{notes}\n{LIMITS}"
        )?;
        return Ok(());
    }
    writeln!(
        out,
        "{:<36} {:<11} {:>7} {:>7} {:>5} {:>11}   {:>5} {:>5} {:>5}",
        "problem", "version", "reports", "windows", "linux", "busiest day", "1x", "2-9x", "10+x"
    )?;
    for t in &totals {
        let area = known(&t.code).map_or("unknown", |(area, _)| area);
        writeln!(
            out,
            "{:<36} {:<11} {:>7} {:>7} {:>5} {:>11}   {:>5} {:>5} {:>5}",
            format!("{area}.{}", t.code),
            t.version,
            t.reports(),
            t.windows,
            t.linux,
            t.busiest_day,
            t.one,
            t.few,
            t.many
        )?;
    }
    writeln!(out, "\nThe last {days} days.\n{notes}\n{LIMITS}")?;
    Ok(())
}
