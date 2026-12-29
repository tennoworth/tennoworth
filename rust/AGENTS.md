# rust/ - Rust workspace

## Required design reference

Before changes affecting desktop UI, window layout, or overlay presentation,
read [`../docs/design-system.md`](../docs/design-system.md) completely and
preserve the overlay's transparency, placement and focus on both platforms.
Webview edits also follow the frontend instructions. Verify native behavior in
the native runtime, not from browser tests.

## Crate boundaries

The crate map is [docs/architecture.md](../docs/architecture.md#repository-map);
build and check commands are in ../CONTRIBUTING.md. Read the crate's own file too:

- [`market-domain/AGENTS.md`](market-domain/AGENTS.md) - the one owner of each
  price, count and verdict. Read it before computing any of them in any crate.
- [`tennoworth-desktop/AGENTS.md`](tennoworth-desktop/AGENTS.md) - the app: scans,
  snapshot cache, exit, build and version.
- [`wfm-scrape/AGENTS.md`](wfm-scrape/AGENTS.md) - host pipeline and DE ingest.
- [`wfm-trading/AGENTS.md`](wfm-trading/AGENTS.md) - auth, orders, pending plans.
- [`game-acquisition/AGENTS.md`](game-acquisition/AGENTS.md) - memory scan.
- [`wfm-client/AGENTS.md`](wfm-client/AGENTS.md) - WFM transport.

Boundaries:

- `game-acquisition` and `wfm-trading` stay usable without a terminal or
  Tauri: **no interactive terminal I/O** - anything the user supplies arrives
  from the webview over IPC. `game-acquisition` never talks to warframe.market.
- `market-domain::math` stays pure: no I/O, nothing outside `std`, no clock.
- `wfm-client` shares transport primitives only; authed order mutation and its
  reconciliation stay in `wfm-trading`.
- `wfm-scrape` is the ONLY market pipeline and runs only on the host.
- `market-domain` holds the market heuristics, decision contracts and
  computations, free of Tauri and the network; `market-domain-wasm` exposes it to
  the browser preview and never ships. `market-domain-web` ships in every frontend build as the view rules:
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

- **Every WFM HTTP attempt, including retries, goes through
  `wfm-client::transport`**, under the policy in
  [../docs/wfm-access.md](../docs/wfm-access.md); the retry layers are listed
  in [wfm-client/AGENTS.md](wfm-client/AGENTS.md). Never blindly retry an
  ambiguous create.
- **The app never prints secrets.** `accountId` and `nonce` are session secrets
  while a play session is live; the JWT is a multi-month bearer credential.
  Audit every new log line.
- **One TLS provider, installed explicitly.** rustls uses ring only and reqwest
  `rustls-no-provider`: a second provider makes rustls panic, and reqwest panics
  building any client before one is installed. Start clients from
  `wfm_client::blocking_client_builder()` / `client_builder()`, or the crate's own
  installer where it stays off wfm-client, and WebSockets from
  `wfm_trading::http::connect_websocket`; clippy denies the raw constructors. App
  HTTP trusts the OS certificate store, the WebSocket the bundled webpki roots.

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
- `regex` with `default-features = false` cannot compile `\d` or `\b`; keep
  default features.
