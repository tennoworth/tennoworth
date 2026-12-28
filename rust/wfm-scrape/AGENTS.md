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

`art` (`src/art.rs`) keeps the item pictures and texts the site and the desktop
show; its tests hold how a file is chosen, scaled and retried. The wiki is
someone else's site, and the art Digital Extremes': keep the request pattern
polite (`/images/` paths only, one request a second, one per-run budget, a 429
or server error ends the run) and credit the source once, in the app's and
site's footers. It describes every catalogue slug, not only the priced `items`,
because `items` changes with each sweep's volume. Shipped desktops read `items`
in the published picture index, so its shape stays, and every other key of the text
and sources files is optional. A guess never beats a recorded file, and a slug
takes one recorded file at most: sources sharing a name are different items (the
Flawed mods). It runs from its own daily `tennoworth-art.timer`, never the sweep,
and waits up to 30 minutes for a sweep that holds the output directory.

`--stats-cache <FILE> --stats-interval <6h>` (`src/scrape/stats_cache.rs`) reuses
an item's statistics between sweeps while its book is still read every sweep; its
tests hold the refresh policy. Never key youth on row count alone: about a third
of the catalogue has no trades at all. A figure added to `StatsStage` takes
`#[serde(default)]`, and one whose meaning changes takes a new serde key, rather
than bumping `FORMAT`, which refetches every item. WFM omits days without trades,
so count a window by date (`StatsDay::day`), never by rows. Production runs with a
24-hour interval (`deploy/bin/run-scrape.sh`); an empty `STATS_INTERVAL` restores
fetching everything every sweep.

`deploy/bin/host-check.sh` runs hourly on the host. The pipeline is installed only
by hand, so it also fails when pipeline changes on `main` have waited past 24
hours for a deploy. It never ends without a report: an absent field is reported
as absent and failed.

## Open wrong-number issues

`tennoworth-pipeline open-reports` publishes only the number and the day of each
open `wrong-number` issue whose Item field ends in `(slug)`: anyone can open one,
so its title is never shown. It reads the label first, because a missing label
makes the issues query answer an empty list. A failed read keeps the last file and
exits 0 until that file is six hours old. A test reads
`.github/ISSUE_TEMPLATE/wrong-number.yml` for the label and field the job needs.
