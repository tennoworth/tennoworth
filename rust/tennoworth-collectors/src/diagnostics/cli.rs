//! The maintainer's side: the only way the totals are read.

use super::contract::{is_release, known};
use super::store::{Store, KEEP_TOTALS_DAYS};
use anyhow::{bail, ensure, Context as _};
use jiff::Timestamp;
use std::io::Write;

pub const USAGE: &str = "\
usage: tennoworth-diagnostics [command]
  (no command)          run the service
  counts [options]      reports by problem and app version
    --days <n>          the last n UTC days, today included (30; up to 365)
    --code <code>       one problem
    --version <x.y.z>   one app version";

const LIMITS: &str = "\
A report is one install, on one day, with that version. 'Busiest day' is the
fewest installs that met the problem, if nobody forged any. Reports from
different days may be the same install, so they are not players. Only players
who chose Diagnostics are here, and there is no failure rate.";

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
                ensure!(is_release(value), "a version looks like 0.10.118");
                version = Some(value.as_str());
            }
            _ => bail!(USAGE),
        }
    }
    ensure!((1..=KEEP_TOTALS_DAYS).contains(&days), USAGE);
    let totals: Vec<_> = store
        .totals(days, now)?
        .into_iter()
        .filter(|t| code.is_none_or(|c| t.code == c) && version.is_none_or(|v| t.version == v))
        .collect();
    if totals.is_empty() {
        writeln!(out, "No reports in the last {days} days.\n\n{LIMITS}")?;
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
    writeln!(out, "\nThe last {days} days. {LIMITS}")?;
    Ok(())
}
