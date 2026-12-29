# Feedback inbox

A private place for reports that a player reviewed and chose to send, for
players who would rather not post on GitHub. GitHub issues stay the public
route.

Two places send to it, only when the player presses Send: the review in the
desktop app and the report sheet on the website, which never includes a
picture. [SECURITY.md](../SECURITY.md) says what a report holds.

The service is `rust/tennoworth-collectors/src/feedback`: its own process,
system account and database, beside the [usage counter](usage-counting.md) and
[price reports](price-reports.md). There are no TennoWorth accounts.

## What a report contains

`POST /api/feedback/report` takes one JSON object:

```json
{ "v": 1, "ref": "<64 hex>", "kind": "wrong", "surface": "desktop",
  "version": "0.10.118 (build 1a2b3c4)", "os": "Windows",
  "item": "arcane_energize", "text": "It sells for 7p, not 62p.",
  "contact": "tenno", "picture": "<base64 PNG>" }
```

| Field | Rule |
|---|---|
| `v` | `1` |
| `ref` | 64 lowercase hex characters, random, made once per report |
| `kind` | `wrong`, `broke`, `confusing` or `idea` |
| `surface` | `desktop` or `website` |
| `version` | App version or site build, up to 64 characters |
| `os` | Optional, up to 64 characters |
| `item` | Optional warframe.market id |
| `text` | The note and the figures, up to 64 KiB |
| `contact` | Optional Discord name, up to 64 characters, only for a reply |
| `picture` | Optional PNG, up to 1.5 MiB and 8192 pixels a side |

An optional field may be left out or `null`. A field that is not listed refuses
the report. [`tests/fixtures/feedback.json`](../tests/fixtures/feedback.json)
holds accepted and refused examples, the types, the limits and the answers
below. The tests of the service, the app and the website all read it.

| Answer | Meaning |
|---|---|
| 204 | Kept |
| 400 | Not a valid report; sending it again will not help |
| 409 | This `ref` was kept earlier and can no longer change; treat it as sent, or, if the report has changed since, send it under a new `ref` |
| 413 | Too large |
| 422 | A valid report whose picture cannot be kept now; nothing was stored. Send the same `ref` again without the picture |
| 429 | Too many requests right now, or the day's room for reports or text is used up; try again later |
| 408, 503 | Not available, or the upload took over 30 seconds; try again later |

Sending the same `ref` again replaces the report, so a client that never heard
an answer can safely repeat it. That works for a day and only while the report
is still new. A resend that is refused leaves the report as it was. The first
eight characters of `ref` are a code the player can quote to ask about a report
or have it deleted.

## Who can read it

No route returns a report, a list or a count. The maintainer reads the inbox on
the host with the commands below, or has DeepSeek, an outside AI service,
summarize a report. That sends DeepSeek the report's `kind`, `text` and
`picture`, never its `contact`; a name typed in the note goes with the note.
DeepSeek keeps its copy under its own terms: the times below, or deleting the
report here, do not remove it. Other AI tools the maintainer uses may work from
the summary, never from the player's words or picture.

Text loses control characters and the marks that reorder a line before it is
stored, because it is read in a terminal. Pictures are checked by their header
and end marker and never decoded on the host, so open one as you would any file
from a stranger.

**A player's words or picture are never copied into a public issue without
asking them.** An issue that comes out of a report is written in the
maintainer's own words. Without a Discord name there is nobody to ask, so the
words and the picture stay in the inbox.

A timer may post to a private webhook that reports arrived. That message holds
the number of reports of each type and nothing a player wrote.

## How long it is kept

- Pictures and Discord names: 90 days.
- Everything else about a report: 365 days.
- Any report can be deleted sooner on request.

A Discord name or anything else personal that a player types into the note
itself stays with the note.

These limits apply to the live database. **Backups of the host may hold copies
for as long as the backup is kept**, including a report deleted since.

HTTPS ends at Cloudflare and the request passes through Caddy, with client
headers stripped and access logging off for this route. The service stores no
IP address or request header. Cloudflare sees both, as it does for the other
collectors.

## Limits

- 5 requests a second and 8 at once for the whole service; an upload may take
  30 seconds.
- 100 new reports, 2 MiB of text and 10 MiB of pictures per UTC day. A resend
  counts toward the day its report first arrived.
- 2 GiB for the database. Every day at those limits, for as long as text and
  pictures are kept, fits inside it.
- From 1.75 GiB used, pictures get 422 and text is still kept.
- From 1.5 GiB used, the monitor alerts once a day, shortly after 12:00 UTC.
  Deleting reports makes room again.

The service sees no address, so it cannot tell one sender from another: someone
determined can use up a day's limit and block other players until midnight UTC.
Eight stalled uploads do the same for as long as they are repeated, 30 seconds
at a time. That stores nothing, so neither the monitor nor a notification shows
it. Limits per sender belong at Cloudflare. Players keep GitHub and Discord
either way.

## Running it

`build-feedback` publishes the signed binary to the `feedback-latest` rolling
release from `main`. On the host, `deploy/install-services.sh` installs the
units, `deploy/bin/pull-collector.sh feedback` installs verified builds, rolls
back one that is not healthy and starts the monitor once the first one is.
`deploy/bin/monitor-collector.sh feedback` alerts when `/health` stops answering
or, once a day, when `/room` says the database is nearly full. Neither path is
public. The service listens on loopback port 8086 (`TENNOWORTH_FEEDBACK_PORT`)
and keeps its database at
`/var/lib/tennoworth-feedback/feedback.db` (`TENNOWORTH_FEEDBACK_DB`). The host
must be running it before anything that sends to it is released.

Notifications are off until `/etc/tennoworth/feedback-notify.env`, owned by root
with mode 0600, holds `FEEDBACK_WEBHOOK_URL=<Discord webhook address>`.

Run the commands as the service account, so files stay its own:

```sh
runuser -u tennoworth-feedback -- /srv/wfm/bin/tennoworth-feedback list
```

| Command | Does |
|---|---|
| `list [--all]` | New and planned reports, newest first; `--all` adds closed ones |
| `show <number or code>` | One report in full |
| `picture <number or code> > report.png` | Its picture |
| `set <number or code> <status> [--issue <n>]` | `new`, `planned`, `fixed` or `declined`; `--issue` notes the issue's number and copies nothing |
| `add <type> [--item <id>] [--contact <name>]` | Files one from standard input, for something said on Discord |
| `delete <number or code>...` | Removes reports for good |
