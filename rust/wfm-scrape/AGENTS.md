# wfm-scrape/ - the host market pipeline

Parent rules: [`../AGENTS.md`](../AGENTS.md). Read
[`src/ingest/AGENTS.md`](src/ingest/AGENTS.md) before touching the Digital Extremes
ingest or how a surface's age is recorded. The snapshot shape the desktop loads is
in [`../tennoworth-desktop/AGENTS.md`](../tennoworth-desktop/AGENTS.md).

## Pipeline output

- `scrape` keeps an item that traded in the last 48 hours or, with
  `--min-volume-28d`, one that averaged that many trades a day over four weeks and
  has a 90-day median: a relic that trades a few times a month is still something
  a player wants priced. Such a row has `vol` 0 and `avg` at its 90-day median;
  without a median Sell would read it as worthless, so it is dropped. Its
  `median_now` can be weeks old, so it gets no Sell now or Wait.
- Statistics are read first and decide whether an item stays, so a dropped item
  never costs its orders request.
- `build` is the complete snapshot and catalog generator. The site's smaller
  copies carry the fields listed in `tests/fixtures/public-market/`:
  `market-public.json` for prerendered pages, `market-home.json` for the homepage.
- `handoff_sample` and `sell_board` are computed with `market-domain`, so the site
  has no copy of either formula. A missing or unreadable `history.json` costs a few
  answers, never the build.
- An item's figures describe its busiest variant. An unranked item with several
  variants (fish sizes), relics aside, also carries `by_subtype`; a size with no
  figures of its own has no price, never another size's.
- WFCD's vault status lags DE. A prime DE returns to the drop tables for good goes
  in `src/ingest/permanent-unvaults.json` with its date and source, and wins over
  WFCD from that date. A Resurgence reprint is not a permanent unvault.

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
