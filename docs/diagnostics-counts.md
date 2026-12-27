# Diagnostics counts

Which parts of the app fail, on which version and system, counted from players
who chose to share it.

**Only the desktop app sends to it**, and only for a player who chose the
+ Diagnostics level of the sharing scale in Settings → Privacy & sharing. That
level is off by default. The website sends nothing here. [SECURITY.md](../SECURITY.md)
says what the app sends and when it stops. Until this service answers, the app
keeps a report and drops it after 7 days.

The service is `rust/tennoworth-collectors/src/diagnostics`: its own process,
system account and database, beside the [usage counter](usage-counting.md),
[price reports](price-reports.md) and the [feedback inbox](feedback-inbox.md).

## What a report contains

`POST /api/diagnostics/report` takes one JSON object:

```json
{ "v": 1, "token": "<64 hex>", "version": "0.10.118", "os": "windows",
  "problems": [{ "code": "permission_denied", "count": "few" }] }
```

| Field | Rule |
|---|---|
| `v` | `1` |
| `token` | 64 lowercase hex characters, random, used for one report and its retries |
| `version` | The app version, three plain numbers |
| `os` | `windows` or `linux` |
| `problems` | One or more, each code at most once |
| `code` | One of the app's own problem codes |
| `count` | `one`, `few` (2 to 9) or `many` (10 or more) |

There is no field for text, a code location, an HTTP status, the time a problem
happened, the problem history, an install id or a contact, and **anything not in
the table refuses the whole report**.
[`tests/fixtures/diagnostics-report.json`](../tests/fixtures/diagnostics-report.json)
holds every code, accepted and refused examples, and which answers are final.

The service cannot know which versions were released, so it checks only the
shape of a version.

| Answer | Meaning |
|---|---|
| 204 | Counted, now or by an earlier copy with the same `token` |
| 400, 413 | Not a valid report; sending it again will not help |
| 429 | Too many requests right now, or the day already has 1,000 reports; try again later |
| 408, 503 | Not available; try again later |

## What is kept

A report is added to the totals and no copy is kept.

- **Daily totals, 14 days:** per UTC day of arrival, version, system and code,
  how many reports said `one`, `few` or `many`.
- **Monthly totals, at most 365 days:** older days are added to their month, per
  version and code, with the reports from each system and the busiest day's
  number. A month is deleted once its first day is 365 days old.
- **The token and its day, 14 days:** only to recognise a retry. It leads to no
  other data.
- **Days that were full, 365 days:** the date only.

**With few people sharing, a day's totals can be one player's whole report.** If
one player is alone on a version, the maintainer could follow that version from
day to day for two weeks, then from month to month, and could match it to a
feedback report that names the same version and system. Nothing stored names a
player or links reports, so one player's share cannot be removed later either.

HTTPS ends at Cloudflare and the request passes through Caddy, with client
headers stripped and access logging off for this route. The service stores no
IP address or request header. Cloudflare sees both, as it does for the other
collectors. Backups of the host may hold copies of the totals and tokens for as
long as the backup is kept.

## What the numbers cannot show

- **How many players.** The app sends at most one report a day for each version,
  so the busiest day is the fewest installs that met a problem, if nobody forged
  any. Reports from different days may be the same install.
- **How often something fails.** Successes are not reported, so there is no
  failure rate.
- **Everyone else.** Only players who chose to share are here.
- **When something failed.** A report covers what went wrong since that install's
  last one, which can be a week or more, and is counted on the day it arrives.
  `many` can be ten times in a week.
- **The truth of a report.** There is no account, so reports can be made up. Use
  the numbers to decide where to look, never to trigger anything automatically.

## Limits

- 10 requests a second for the whole service and 4 KiB a report.
- 1,000 reports per UTC day. A retry does not count again.
- 64 versions per UTC day. A report for any later version is counted under
  `other`, so invented versions cost the version of later reports, not the
  reports. `counts` says when that happened, also when it is asked for one
  version. Real use should not reach 64, so such a day probably had forged
  reports.
- 512 MiB for the database. A year at these limits fits inside it.

The service sees no address, so someone determined can use up a day's reports and
block the rest until midnight UTC; `counts` lists the days that refused reports.
Ten junk requests a second, or 16 that stall, also block every report while they
last. They store nothing and `/health` keeps answering, so neither `counts` nor
the monitor shows it. Limits per sender belong at Cloudflare.

The service trusts the host's clock. If the clock runs far ahead, even for a
minute, tokens and totals that would have expired by then are deleted for good,
and reports taken meanwhile stay in every range until that day passes. The
service does not guard against this: after a quiet spell the newest report is
old anyway, so it cannot tell a wrong clock from few people sharing.

## Running it

`build-diagnostics` publishes the signed binary to the `diagnostics-latest`
rolling release from `main`. On the host, `deploy/install-services.sh` installs
the units, `deploy/bin/pull-collector.sh diagnostics` installs verified builds,
rolls back one that is not healthy and starts the monitor once the first one is.
`deploy/bin/monitor-collector.sh diagnostics` alerts when `/health` stops
answering. That path is not public. The service listens on loopback port 8087 (`TENNOWORTH_DIAGNOSTICS_PORT`) and keeps
its database at `/var/lib/tennoworth-diagnostics/diagnostics.db`
(`TENNOWORTH_DIAGNOSTICS_DB`).

The host must be running it before an app that sends to it is released. The same
holds for every later problem code: a report with a code the service does not
know is refused whole.

No route returns a total. Read them as the service account, so files stay its
own:

```sh
runuser -u tennoworth-diagnostics -- /srv/wfm/bin/tennoworth-diagnostics counts
```

| Option | Does |
|---|---|
| `--days <n>` | The last `n` UTC days, today included; 30 unless given, up to 365. Past 14 days it takes in whole months, and says from which. The longest ranges reach back to the oldest month still kept |
| `--code <code>` | One problem |
| `--version <x.y.z>` | One app version, or `other` |
