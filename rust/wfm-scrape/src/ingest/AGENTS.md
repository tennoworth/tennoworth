# ingest/ - Digital Extremes data and observation state

Parent rules: [`../../AGENTS.md`](../../AGENTS.md).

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
