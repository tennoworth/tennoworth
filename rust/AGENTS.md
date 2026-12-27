# rust/ - Rust workspace

## Required design reference

Before changes affecting desktop UI, window layout, or overlay presentation,
read [`../docs/design-system.md`](../docs/design-system.md) completely and
preserve the overlay's transparency, placement and focus on both platforms.
Webview edits also follow the frontend instructions. Verify native behavior in
the native runtime, not from browser tests.

## Crate boundaries

The crate map is [docs/architecture.md](../docs/architecture.md#repository-map);
build and check commands are in ../CONTRIBUTING.md. Crate-specific rules:
[`wfm-scrape/AGENTS.md`](wfm-scrape/AGENTS.md) (DE ingest, host pipeline),
[`wfm-trading/AGENTS.md`](wfm-trading/AGENTS.md) (auth, orders, pending plans),
[`game-acquisition/AGENTS.md`](game-acquisition/AGENTS.md) (memory scan), [`wfm-client/AGENTS.md`](wfm-client/AGENTS.md) (WFM transport).

- `game-acquisition` and `wfm-trading` stay usable without a terminal or
  Tauri: **no interactive terminal I/O** - anything the user supplies arrives
  from the webview over IPC. `game-acquisition` never talks to warframe.market.
- `market-domain::math` stays pure: no I/O, nothing outside `std`, no clock.
- `wfm-client` shares transport primitives only; authed order mutation and its
  reconciliation stay in `wfm-trading`.
- `wfm-scrape` is the ONLY market pipeline and runs only on the host.
- `market-domain` holds the market heuristics, decision contracts and
  computations, free of Tauri and the network; `market-domain-wasm` exposes it to the browser preview and never
  ships. `market-domain-web` ships in every frontend build as the view rules:
  keep it a thin export layer over market-domain (the rules and their
  `WebRequest` contract live in market-domain), and keep it small - every
  surface downloads it before rendering.
- `atomic-file` depends on `std` only, so the diagnostics privacy gate can
  allow it where it forbids every crate that reaches the network.
- `comment-only` is a std-only CI classifier invoked by `classify-changes`;
  keep it dependency-free and fail-closed.
- `tennoworth-publisher` has no Tauri dependency and no player account
  operations; the collectors (`tennoworth-collectors`' four binaries) stay
  separate processes with their own databases.

## Cross-crate invariants

These bind every crate here, including callers:

- **What a row may list has one owner: `market_domain::holdings`.** The
  protection state, Sell's guidance, Trade Session's counts, the tray, the
  evening digest and the send check all read it. The desktop gathers its
  inputs through `MarketData::held_rows` and `protection::holdings_input`;
  never add a second "free copies" count beside it.
- **What an item is worth has one owner: `math::sell_priority::sale_value`**, the
  clearing price, or `None` with no figure at all. Scoring, the Sell filter's
  stack value and price floor, the planners, the set-or-parts verdict, the
  hand-off sample, the overlay's cached and live reward prices, the tray and the
  digest read it. What missing parts cost stays on live asks, because the player
  pays those, and a listing's price is the player's rule.
- **A price is judged against one median: `math::sell_priority::reference_median`.**
  `clearing_price` and the live check's troll skip (`tiers::snapshot_evidence`)
  follow it, and the send's wrong-item refusal compares with the clearing price,
  or the five-ask average when lower in a book of five asks or more. Never read
  `median_now` as today's price: it is the last traded day, however old.
- **Every ranking gets its advice from `sellables::AdviceSource`**: the tray and
  the evening digest directly, Sell, Set picks, Trade Session and Gaming Mode
  through the `sell_advice` command. It pairs the snapshot with the year of
  price history; without the history about one prime verdict in eight differs.
  The page names its snapshot by `updated_at` and sends no prices, so a
  snapshot must be recorded with `MarketCache::hand_over` when it is given to
  the page, and advice for one native does not hold is refused, not answered
  from another. How old the history may be is decided once, in
  `advisor::advise_slugs` (`tests/fixtures/advisor/history-age.json`). Read `history.json` through `market_domain::history`, which names
  the part it wants: the whole file as a JSON value takes 240 MB.
- **Whether a listing exceeds what is owned has one owner: the order verdict**
  (`market_domain::holdings::verdict`, gathered by
  `services::trading::verdicts::Judge`). My orders, Gaming Orders, the trade
  check, the listing review, Trade Session and the Keep status all read it,
  and `apply_quantity_fix` judges it again on fresh orders before it changes
  one; never judge a quantity beside it. How many listings it measured
  (`ListingsChecked`) is counted there too. The one exception is Trade
  Session's planning net (`listing_exclusion`): a listing past what the last
  scan leaves for it is excluded even when no verdict judges it. The cases are
  `tests/fixtures/order-verdict/cases.json`.
- **"Since the scan" has one window: `Db::trades_since_scan`.** Holdings,
  Trade Session, the trade check and My orders (`order_verdicts`) read it; it
  goes by the scan's log position, then the walk start the trade allowance
  row keeps, never by a clock of the reader's own. Never filter its trades by
  time again downstream; the cases are `tests/fixtures/scan-window.json`.
- **Every WFM HTTP attempt, including retries, goes through
  `wfm-client::transport`**, under the policy in
  [../docs/wfm-access.md](../docs/wfm-access.md); the retry layers are listed
  in [wfm-client/AGENTS.md](wfm-client/AGENTS.md). Never blindly retry an
  ambiguous create.
- **The listing caps have one home.** `MAX_PLAN_ITEMS`, `MIN_PLATINUM` and
  `MAX_PLATINUM` are defined once in `market-domain/src/limits.rs` and imported
  by every enforcement point (listing plans and order edits in `wfm-trading`, the
  desktop's `commands/listing.rs`, trade-session selection). Never restate a
  value: the frontend reads them from the generated web bindings, and both
  sides assert `tests/fixtures/limits.json`.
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
- **The app never prints secrets.** `accountId` and `nonce` are session secrets
  while a play session is live; the JWT is a multi-month bearer credential.
  Audit every new log line.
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
- **One TLS provider, installed explicitly.** rustls is built with ring only
  and reqwest with `rustls-no-provider`: tauri-plugin-updater already compiles
  ring into the desktop app, a second provider leaves rustls unable to choose a
  process default (tungstenite's TLS config then panics), and reqwest 0.13 has
  no feature-based fallback - it panics building any client before a provider
  is installed. Start clients from `wfm_client::blocking_client_builder()` /
  `client_builder()`, or the crate's own installer where a crate stays off
  wfm-client (game-acquisition, tennoworth-publisher, the collectors' tests),
  and WebSockets from `wfm_trading::http::connect_websocket`. `clippy.toml`'s
  `disallowed-methods` denies the raw constructors everywhere else, and
  `wfm-trading/tests/websocket_tls.rs` fails if the socket loses its install
  while two providers are compiled in. App HTTP trusts the OS certificate store
  (rustls-platform-verifier); the WebSocket keeps tungstenite's bundled webpki
  roots.
- **Build on the oldest glibc you support.** CI builds on `ubuntu-24.04`
  (glibc 2.39) deliberately; a newer runner silently drops older distributions,
  and an older one ships Tesseract 4, which misreads reward titles over bright
  item art.

## Gotchas

- `setcap` grants are wiped whenever the binary is replaced, so every rebuild
  removes `cap_sys_ptrace`; say so in any run instructions.
- Linux `/proc/<pid>/comm` truncates at 15 chars (`Warframe.x64.ex`); match the
  prefix in `matches_warframe()`.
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
- `regex` with `default-features = false` cannot compile `\d` or `\b`; keep
  default features.

## Rust hygiene

- **Panics are a clippy lint.** `[workspace.lints.clippy]` denies the crash
  family (unwrap/expect/panic/indexing/…); `clippy.toml` re-allows them in
  tests. A site unreachable by construction carries
  `#[allow(<lint>, reason = "...")]` beside it. Tauri's `#[tauri::command]`
  and `generate_context!()` expand to `unreachable!()`/`process::exit`, which
  the command files and the builder in `shell/startup.rs` allow locally. A
  lint `reason` and a `// SAFETY:` note are always kept (root comment rule).
- **Dead code is denied** (`[workspace.lints.rust] dead_code = "deny"`) because
  both platforms compile the desktop crate: a helper with only `#[cfg]`-gated
  callers must carry the cfg itself.
- **New dependencies get `cargo info <crate>` first** (license, `rust-version`,
  features). Prefer rustls stacks so Windows stays OpenSSL-free; put a
  dependency constraint's rationale in the commit message or pull request, and
  guard it with a test where a regression would still compile. Shared versions
  live once in `[workspace.dependencies]`; member crates use
  `{ workspace = true }`. `cargo shear` catches dead ones.
- A file replaced in place goes through `atomic_file::write` (fresh partial
  sibling, flush, rename, flush the directory); a secret, the sign-in or
  pending-plan state passes `Access::Private` (0600 from the first byte).
  `write_restricted()` is left for a file another writer fills, such as the
  backup's `VACUUM INTO` target, which `atomic_file::rename` then moves into
  place. The publisher's feed export passes `Access::Published`: it forces
  0644 past the service's private umask so Caddy can read it, which
  `Access::Default` would not.
- Use focused crate tests while editing, then the applicable native checks.
  Live endpoint tests stay opt-in.
