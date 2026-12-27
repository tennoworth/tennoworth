# wfm-scrape/ - DE ingest and the host market pipeline

Parent rules: [`../AGENTS.md`](../AGENTS.md). This file covers
`wfm-scrape/src/ingest/de/` (`mod.rs` and `extract.rs`) - the Digital Extremes ingest - and
the observation-state contracts the pipeline enforces.

## Digital Extremes ingest

DE publishes no documented API, no keys and no rate limit. These are the
endpoints the game and the official Companion app run on; a decade of community
use has been tolerated, not licensed. Fetch them from the host pipeline once per
cycle, with the descriptive UA, and never from a visitor's browser.

- **Every DE URL lives in `ingest/de/mod.rs`.** Five of the paths the community wiki
  documents are already dead - including the worldState URL most guides still
  quote. When the next one moves, one file changes.
- **The index is LZMA-*alone*, not xz.** `lzma_rs::lzma_decompress`, not
  `xz_decompress`. And the content hash is **part of the manifest path** -
  the bare filename 404s.
- **Manifests are not single-key.** `ExportWeapons_en.json` carries both
  `ExportWeapons` (837) and `ExportRailjackWeapons` (143). Use
  `manifest_rows_for(doc, basename)`; "the first array" silently reads the
  railjack rows (it did, until the live test caught it).
- **`primeSellingPrice` keys on the RECIPE**, not its `resultType` - Nova
  Prime Blueprint is 45 ducats; the frame it builds has no ducat value.
- **Relic refinement odds are ours, not DE's.** The export ships four variants
  per relic (Bronze/Silver/Gold/Platinum) whose reward lists are identical;
  refinement changes the odds and DE does not publish them. The table lives in
  `de_extract::REFINEMENT_CHANCE` - re-check it on major updates. It describes
  the standard 3/2/1 layout; a relic whose rewards all share one rarity
  (Requiem Eterna) splits its odds evenly at every refinement instead.
- **Never resolve a `/Lotus/...` path by guessing.** `resolve_path` walks the
  `/Lotus/StoreItems` alias and then `ExportRecipes.resultType`, and returns
  `None` otherwise. ~87% of relic reward refs resolve; the rest (Forma, Kuva,
  Exilus adapters) are genuinely untradeable and *should* stay unresolved. A
  wrong price is worse than no price.
- **A trader's relic has one lookup, `StoreCatalog`.** `path_to_info` holds no
  relics, so Varzia's and Baro's are named through warframestat's item list.
  What stays unmatched is published by path: `resurgence_current.unmatched`
  (left out, never cut, past 64 paths) and Baro's rows with a `unique` but no
  `slug`.
- **New items reach `path_to_info` through warframe.market's `gameRef`.**
  warframestat lags each content update by days; WFM lists the item with its
  exact DE path from day one. `add_game_ref_paths` adds every path
  warframestat's parent walk lacks - a lookup, not a guess - because the DE
  joins read only `path_to_info`. Resolvers check that map before
  warframestat's item catalogue, so a path the catalogue already knows keeps
  the catalogue's category. `sets_from_recipes` derives a missing prime set
  from `ExportRecipes`, published only when its parts' ducats sum to the
  set's, never re-derives a set carried through a partial parent fetch, and
  names parts as warframestat does. A snapshot built from the prior-catalog
  fallback has no gameRefs, so both surfaces are then partial and reconcile
  keeps the prior entries.
- **`ExportRelicArcane` is always fetched.** Relic rewards resolve through
  `path_to_info`, which changes without DE's hash moving; see `ALWAYS_FETCH`.
- **The live contract test is opt-in**, and is the thing that tells us when an
  endpoint moves:
  `cargo test -p wfm-scrape -- --ignored de_endpoints_are_still_alive`

## Observation-state contracts

- **Observation state comes from evidence, not output size.** DE surfaces use
  distinct unavailable, unchanged, invalid, usable, and authoritative-empty
  outcomes. Only a literal, schema-valid empty container may clear prior data;
  a missing key, malformed sibling, truncated join, or failed request carries
  the prior child and its prior data timestamp. Stamp independently fetched
  world-state/riven children independently - one fresh sibling must not make a
  carried sibling look fresh.
- **A shared child timestamp forbids partial truth.** Event Goals are either a
  wholly valid child or invalid/preserved; merging valid rows beside malformed
  siblings and then stamping the map fresh makes carried rows lie about age.
  Reward containers preserve item rewards and credits separately, distinguish
  unsupported-but-dated rewards as `unknown`, accept an explicit supported
  zero (`credits: 0`, empty supported arrays), and reject an unrecognized `{}`.
- **Partially fetchable item maps age by key.** `path_to_info`,
  `set_to_parts` and `vault_status` merge a partial fetch over the prior map
  through `reconcile_keyed`, which records each carried key's own stamp in
  `surface_key_fetched_at`. The surface is as old as its oldest carried key,
  and a key carried past the stale window, or of unknown age, is dropped with
  the stale warning. One surface stamp pinned to the prior run let rotating
  endpoint failures hold a surface at its oldest age indefinitely.
- **Shape changes and partial reads must not shrink a surface published as
  fresh.** WFCD names no component any more, and warframestat will follow:
  a nameless component is named from its path (`path_guess_candidates`), and
  a component of a listed set that nothing names marks the parent maps
  partial. The calendar's prime rows come from the bulk item payload, so a
  cycle with Resurgence alone merges over the prior calendar; and while the
  WFCD read is partial, a prime the prior calendar had vaulted stays vaulted
  (`carry_prior_vaults`), as it does in `vault_status`.
- **Annual usage has two contracts.** `usage_history` stores compact immutable
  year maps; current `usage` stores the newest rich MR curve used by scoring.
  Validate them separately. A valid compact latest year must still be
  selectively refetched when rich usage is missing, older, has an invalid
  `peak_mr`, or has an empty/non-finite `by_mr`; preserve compact history during
  repair and prove the following warm run skips the fetch. Missing years remain
  absent and retry - never zero-fill them or infer publication from the current
  calendar year.

The snapshot *shape* that desktop cache loading depends on is a cross-crate
contract, so it lives in [`../AGENTS.md`](../AGENTS.md) rather than here.

## Pipeline output

`scrape` runs the full WFM scrape to CSV. It keeps an item that traded in the
last 48 hours (`--min-volume`) or, with `--min-volume-28d`, one that averaged
that many trades a day over the four weeks before and has a 90-day median: a
relic that trades a few times a month is still something a player owns and
wants priced. Such a row has `vol` 0 and `avg` at its 90-day median
(`weighted_avg_48h`'s fallback); without a median it would publish `avg` 0,
which Sell reads as worthless, so it is dropped. Its `median_now` is its last
traded day's, so `scoring::price_timing` gives it no Sell now or Wait, and its
empty book is not the `empty_book` contradiction that refetches statistics.
Statistics go first and decide the gate, so a dropped item never costs its
orders request. `build` renders `market.json` and `wfstat-catalog.json` and is
the complete snapshot/catalog generator. It also writes `market-public.json`
just before `market.json`: the fields listed in
`tests/fixtures/public-market/fields.json`, which the site's prerendered pages
refresh from (the frontend checks they give the same page data), and
`market-home.json`, the snapshot without the desktop-only fields in
`tests/fixtures/public-market/home.json`, which the hosted homepage reads.
The snapshot also carries `handoff_sample`, the homepage's three hand-off
rows with sample owned counts, picked and scored with `market-domain`'s sell
score (`pipeline/handoff.rs`) so the site has no copy of the formula; the
sample inventory is left out when the field is absent.
`sell_board` is the desktop's Sell now or Wait answer for every item and the
homepage's two lists (`market_domain::board`). It reads the `history.json` the
previous `history` run left beside the output; a missing or unreadable one
costs the year-high reason and a few answers, never the build.
An item's figures describe its busiest variant. An unranked item, other than
a relic, with two or more variants (fish sizes) also carries `by_subtype`:
each variant's figures from the orders and statistics already fetched, so
the sweep makes no extra requests. Sell prices each owned size from it, and
a size with no figures of its own has no price rather than another size's.
Vault status comes from WFCD, which lags DE: a prime DE returns to the drop
tables for good goes in `src/ingest/permanent-unvaults.json` with its date and
source. From that date its set, blueprint and parts read `available` (a value
every installed app already knows) and its calendar row reads `vaulted: false`
plus `unvaulted: <date>`, whatever WFCD says later. A Resurgence reprint is not
a permanent unvault.
The fixture regression gates in `tests/` (`build_gate`, `scrape_gate`,
`surfaces_gate`) shell the freshly built binary
(`env!("CARGO_BIN_EXE_tennoworth-pipeline")`) against the frozen fixtures in
`tests/fixtures/{scrape,build}` - cargo rebuilds the binary first, so a stale
one cannot green them.

`art` (`src/art.rs`) keeps the item pictures the site and the desktop show. It
reads `market.json` and `item-art-sources.json` (which a live `build` saves
beside the CSV from the warframestat list it already fetched) and describes
every catalogue slug, not only the priced `items`: `items` changes with each
sweep's volume, and a picture keyed on it went unlisted on an item's quiet
day. It asks the
Warframe wiki for 64px thumbnails (the lists) and the original uploads (the
picture viewer), stores them content-named under `<publish>/item-art/`, and
writes `<publish>/item-art.json`: `items` (slug → 64px path, which shipped
desktops read), `large` (slug → large path) and the credit line. An original
(up to 16 MiB) is decoded, scaled with Lanczos3 to fit 1024px square (never
up), and stored as lossy WebP (quality 82, alpha kept; the `webp` crate, whose
libwebp is vendored C built through cc); one that does not decode counts as
missing. The state file keeps `files` (64px) in its shipped shape beside
`large`. The wiki is someone else's site, and the art Digital Extremes': keep
the request pattern polite - `/images/` paths only, one request a second, one
per-run budget shared by both sizes (64px work first), conditional rechecks
after a month, misses retried after a month, and a 429 or server error ends
the run. The same step writes `<publish>/item-text.json` (slug → cleaned
`description`, max-rank `stats`, `ranks` - every `levelStats` entry's
lines, rank 0 first, only when there are two or more - and `drain`,
warframestat's `baseDrain`: the cost at rank r is drain + r, and a negative
drain (auras, stances) adds |drain| + r capacity; matched by game path, then
name) from the sources file. A set with none of its own reads as its base item,
ranks and drain included. A part without text gets `Part of <Item>.` and the
item's description, never its stats or ranks: a chassis is not the frame. A
relic's description gains a `Rewards: …` paragraph from `market.json`'s
`relic_rewards`, common first, then uncommon, then rare. Every key but
`items` is optional, so an older sources file or text file still reads; `clean_text` turns DE's `<DT_…>` and other markup into
plain text. It makes no request. The resolver
guesses the wiki's file names where warframestat records none (`<Name>.png`,
`<Name>Mod.png` for mods) and pictures a part or set by the item its name
starts with, dropping only the words in `COMPONENT_WORDS`. A guess never beats
a file reached through a recorded one, so the parts pass runs before the name
guess and prefers a recorded base. An item warframestat does not list yet is
guessed from the name and category `path_to_info` carries for its WFM
`gameRef`, and a new prime set by its `set_to_parts` name. Each slug gets an
ordered list of candidates (`candidates`); `resolve` takes the first the
state does not remember as a 404, so a wrong guess costs one request and the
item moves to its next candidate on the following run, while a file already
found keeps its place. When every candidate is a remembered 404, it takes the
one asked longest ago, so the monthly retry walks them in turn. A slug takes
one recorded file at most: sources sharing a name are different items (the
Flawed mods), never a fallback, and a Flawed mod (a `Beginner` path segment)
never pictures or describes the real one by name. A part only `path_to_info` names tries its
base item before its own name. A name with `&` or `'` tries the bare
spelling, then the one that keeps them, which is the wiki's usual form. It runs from
its own daily `tennoworth-art.timer`, never the sweep. The timer fires within
a random hour, so a run is skipped only when the last one was under 20 hours
ago; and when a sweep holds the output directory, `art` waits up to 30 minutes
for it, then leaves the day to the next run rather than failing. Credit the source once,
in the app's and site's footers, not on each picture.

`--stats-cache <FILE> --stats-interval <6h>` (`src/scrape/stats_cache.rs`) reuses an
item's statistics between sweeps while its book is still read every sweep. It
refreshes on the policy that replay validated: first sight, an unusable cached
entry, a reappearance after an absence, an empty book last time, or age at the
interval. It also refreshes a young item every sweep: a series whose first
trade is under a week old with fewer than seven traded days, or an untraded
item that arrived in an already-cached catalogue under a week ago
(`Entry::first_seen`; a bootstrap records no arrival, so a lost cache does not
make every quiet item young). Never key youth on row count alone: about a
third of the catalogue has no trades at all. The saved cache keeps an absent
item's entry for 90 days, so an item missing from one sweep returns as a
reappearance, not as a new arrival. Young refetches are capped at
`YOUNG_REFETCH_CAP` (300) a sweep, stalest first (`StatsCacheConfig::young_cap`);
the rest wait for the normal schedule and are counted as `young_deferred` on the
metrics line. The run's summary and `sweep metrics:` line (`statistics_due[...]`)
count statistics fetches by reason. It caches the derived figures (`StatsStage`), not the daily rows,
writes the file only after a completed sweep, and treats a missing or foreign
file as a full refresh, never a failure. A figure added to `StatsStage` takes
`#[serde(default)]` so older entries read it as unknown until their next
refresh; a figure whose meaning changes takes a new serde key the same way
(`vol_28d_days`), rather than bumping `FORMAT`, which refetches every item.
Statistics rows keep their UTC day (`StatsDay::day`) because WFM omits days
without trades: count a window by date, never by rows. Production runs with a 24-hour
interval (`deploy/bin/run-scrape.sh`); an empty `STATS_INTERVAL` restores fetching
everything every sweep.

The host check is host-only, next to the pipeline: `deploy/bin/host-check.sh`
(with `tennoworth-host-check.service`/`.timer`, installed by
`deploy/install-pipeline.sh`) runs hourly and fails when the sweep timer is
not scheduled, the sweep unit failed, the sweep output is missing, the published
snapshot's `updated_at` is over 8 hours old, ahead of the clock or unreadable
(read through `tennoworth-pipeline stamp`, which applies the market contract),
disk is under its floor, the installed binary is not the recorded revision's, or pipeline
changes in the box's checkout of `main` have waited past a 24-hour grace for a
deploy - the pipeline is installed only by hand. It never ends without a
report: an absent field is reported as absent and failed.

## Open wrong-number issues

`tennoworth-pipeline open-reports --publish-dir <DIR>` writes
`<DIR>/open-reports.json` from GitHub's issues API (unauthenticated, the
pipeline's user agent, every page up to ten). An issue counts when it is
open, labelled `wrong-number`, not a pull request, and its Item field ends
in `(slug)` - the shape the desktop's Price looks wrong link writes; a
hand-written item without a slug is left out. Only the number and the
day it was opened are published: anyone can open such an issue, so its
title is never shown. The run reads the label first, because a missing
label makes the issues query answer an empty list. A failed read keeps the
last file and exits 0 until that file is six hours old, so a short GitHub
outage raises no alert but a broken job does. The form lives in
`.github/ISSUE_TEMPLATE/wrong-number.yml`; a test reads it for the label and
the Item field the job depends on.
