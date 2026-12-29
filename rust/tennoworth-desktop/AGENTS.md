# tennoworth-desktop/ - the app

Parent rules: [`../AGENTS.md`](../AGENTS.md). Prices, counts and verdicts come
from their owners in [`../market-domain/AGENTS.md`](../market-domain/AGENTS.md).

- **Nullable auxiliary market maps are not a broken snapshot.** Desktop cache
  loading (`tennoworth-desktop/src/services/market/sellables/`) treats explicit
  `null` for optional `catalog`, `path_to_info`, `usage`, `set_to_parts`,
  `relic_rewards` and `reward_names` as
  empty while keeping `items` strict; otherwise one optional surface discards
  current rows and silently falls back to the bundled snapshot. Keep a
  load-level test with a current-only item. Every runtime reader (cache write,
  cache read, webview) accepts exactly the contract in
  `tests/fixtures/market-contract`: an RFC 3339 `updated_at` and non-empty
  `items`. The local clock never rejects a snapshot; it only stops a stamp far
  in the future from blocking a newer one. `history.json` has its own reader
  contract in `tests/fixtures/history`, which `market_domain::history` (the
  desktop cache's gate, also run over the producer's output in
  `wfm-scrape/src/pipeline/history.rs`) and the webview's `historyProblem`
  both read, so the desktop never caches a body the webview would refuse.
- **A background scan must not run during an interactive listing flow.** A scan
  that changes the inventory records a new snapshot, and
  `services::trading::protection::validate_snapshot` and `Db::session_allowance` require
  a submitted listing's snapshot to be the latest, so a scan landing mid-review
  throws the user's review away. The webview holds `services/inventory/auto_scan.rs` while
  `listing.listingOpen` or the Trade Session view is active, and the SPA defers
  adoption. Keep that hold, and route any new background scan path through it.
- **The desktop build embeds `frontend/dist-desktop`.** Run
  `bun run build:desktop` first and Cargo after, never in parallel, or the app
  embeds a stale SPA.
- **The desktop version lives in two places.** `tennoworth-desktop/Cargo.toml`
  is authoritative, `rust/Cargo.lock` is derived, and both must equal the
  `desktop-v*` tag; commit the lock with the bump (`cargo fetch --locked`
  gates it in audit.yml and release-desktop.yml).
- **Build on the oldest glibc you support.** CI builds on `ubuntu-24.04`
  (glibc 2.39) deliberately; a newer runner silently drops older distributions,
  and an older one ships Tesseract 4, which misreads reward titles over bright
  item art.
- On Linux without a Secret Service daemon the sign-in key goes to
  `wfm-jwt.key` beside the sign-in file and logs `keyring unavailable, keeping
  the sign-in key in a file` - the designed fallback, not a bug.
- Every exit path calls `sharing::end` before `diagnostics::end_session`:
  storing a refused sharing choice can resume the problem history, which marks
  the session as open again. The Linux signal handler waits for it only
  `END_LIMIT`, because it needs the database and a stuck one must not make the
  app ignore the signal.
- `Db` commits without an fsync, but `set_settings` flushes: it stores the
  sharing choices, and a power cut must not undo a lower one.
