//! The maintainer's side of the inbox: the only way anything in it is read.

use super::contract::{label, slug, text, Kind};
use super::store::{Entry, ManualReport, Store, Unannounced};
use anyhow::{bail, ensure, Context as _};
use jiff::Timestamp;
use std::io::{Read, Write};

pub const USAGE: &str = "\
usage: tennoworth-feedback [command]
  (no command)                        run the service
  list [--all]                        open reports, newest first
  show <number|code>                  one report in full
  picture <number|code> > file.png    its picture
  set <number|code> <status> [--issue <n>]
                                      new, planned, fixed or declined
  add <type> [--item <slug>] [--contact <name>] < text
                                      file one by hand, from Discord
                                      type: wrong, broke, confusing, idea
  delete <number|code>...             remove for good
  pending | announced <number>        used by the notification timer";

pub fn run(
    args: &[String],
    store: &mut Store,
    now: Timestamp,
    input: &mut dyn Read,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let (command, rest) = args.split_first().context(USAGE)?;
    let rest: Vec<&str> = rest.iter().map(String::as_str).collect();
    match (command.as_str(), rest.as_slice()) {
        ("list", []) => list(store, false, out),
        ("list", ["--all"]) => list(store, true, out),
        ("show", [which]) => show(&store.find(which)?, out),
        ("picture", [which]) => {
            let picture = store
                .picture(store.find(which)?.id)?
                .context("this report has no picture")?;
            Ok(out.write_all(&picture)?)
        }
        ("set", [which, status, options @ ..]) => {
            let issue = match options {
                [] => None,
                ["--issue", n] => Some(n.trim_start_matches('#').parse::<u32>()?.into()),
                _ => bail!(USAGE),
            };
            let id = store.find(which)?.id;
            store.set_status(id, status, issue)?;
            Ok(writeln!(out, "#{id} is {status}")?)
        }
        ("add", [kind, options @ ..]) => add(store, kind, options, now, input, out),
        ("delete", [_, ..]) => {
            let ids = rest
                .iter()
                .map(|which| Ok(store.find(which)?.id))
                .collect::<anyhow::Result<Vec<_>>>()?;
            for id in ids {
                store.delete(id)?;
                writeln!(out, "#{id} deleted")?;
            }
            Ok(())
        }
        ("pending", []) => pending(store, out),
        ("announced", [up_to]) => store.mark_announced(up_to.parse()?),
        _ => bail!(USAGE),
    }
}

fn add(
    store: &mut Store,
    kind: &str,
    options: &[&str],
    now: Timestamp,
    input: &mut dyn Read,
    out: &mut dyn Write,
) -> anyhow::Result<()> {
    let refused = |e: super::contract::Invalid| anyhow::anyhow!("refused: {}", e.0);
    let kind = Kind::parse(kind).context(USAGE)?;
    let (mut item, mut contact) = (None, None);
    let (pairs, left) = options.as_chunks::<2>();
    ensure!(left.is_empty(), USAGE);
    for [name, value] in pairs {
        match *name {
            "--item" => item = Some(slug((*value).to_string()).map_err(refused)?),
            "--contact" => contact = label(value).map_err(refused)?,
            _ => bail!(USAGE),
        }
    }
    let mut words = String::new();
    input.read_to_string(&mut words)?;
    let report = ManualReport {
        kind,
        item,
        contact,
        text: text(&words).map_err(refused)?,
    };
    let id = store.add(&report, now)?;
    Ok(writeln!(out, "#{id} added")?)
}

fn pending(store: &Store, out: &mut dyn Write) -> anyhow::Result<()> {
    let Some(Unannounced { newest, counts }) = store.unannounced()? else {
        return Ok(());
    };
    let total: i64 = counts.iter().map(|(_, n)| n).sum();
    let parts: Vec<String> = counts
        .iter()
        .map(|(kind, n)| format!("{n} {}", kind.label()))
        .collect();
    let noun = if total == 1 { "report" } else { "reports" };
    let message = serde_json::json!({
        "content": format!("{total} new feedback {noun}: {}", parts.join(", ")),
        "allowed_mentions": { "parse": [] },
    });
    Ok(writeln!(out, "{newest}\n{message}")?)
}

fn day(entry: &Entry) -> String {
    Timestamp::from_second(entry.received_at)
        .map(|at| crate::utc_date(at).to_string())
        .unwrap_or_default()
}

fn status(entry: &Entry) -> String {
    match entry.issue {
        Some(issue) => format!("{} (issue {issue})", entry.status),
        None => entry.status.clone(),
    }
}

fn list(store: &Store, all: bool, out: &mut dyn Write) -> anyhow::Result<()> {
    let entries = store.list(all)?;
    if entries.is_empty() {
        return Ok(writeln!(out, "No reports.")?);
    }
    for e in entries {
        let first: String = e
            .text
            .lines()
            .next()
            .unwrap_or("")
            .chars()
            .take(80)
            .collect();
        let picture = if e.picture_bytes > 0 {
            " [picture]"
        } else {
            ""
        };
        writeln!(
            out,
            "#{}  {}  {}  {}  {}{picture}\n    {first}",
            e.id,
            day(&e),
            status(&e),
            e.kind,
            e.surface
        )?;
    }
    Ok(())
}

fn show(e: &Entry, out: &mut dyn Write) -> anyhow::Result<()> {
    let or_none = |value: &Option<String>| value.clone().unwrap_or_else(|| "-".into());
    writeln!(out, "Report   #{}  (code {})", e.id, or_none(&e.code))?;
    writeln!(out, "Received {}", day(e))?;
    writeln!(out, "Status   {}", status(e))?;
    writeln!(out, "Type     {}", e.kind)?;
    writeln!(
        out,
        "From     {} {} on {}",
        e.surface,
        or_none(&e.version),
        or_none(&e.os)
    )?;
    writeln!(out, "Item     {}", or_none(&e.item))?;
    writeln!(out, "Contact  {}", or_none(&e.contact))?;
    writeln!(out, "Picture  {} bytes", e.picture_bytes)?;
    for line in e.text.lines() {
        writeln!(out, "  | {line}")?;
    }
    Ok(())
}
