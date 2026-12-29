# Architecture and ownership

TennoWorth has three runtime surfaces: a public hosted site, an installed
Windows/Linux desktop app, and its reward overlay. The desktop owns account
operations. A separate host pipeline publishes static market data. There is
no user-account backend and the site never receives inventory.

## Repository map

```text
frontend/
  src/
    main.ts                  runtime selection and dynamic entry loading
    shell.css                layout shared by both shells
    desktop/                 needs the desktop's capabilities: shell/ (composition,
                             status strip, desktop context), inventory, selling,
                             orders, watches, ledger, presence, relics, rivens,
                             routines, baro, settings, account (WFM sign-in),
                             notifications, updates, prompts, community,
                             notice (the in-game notice card), gaming (the
                             controller layout and its views)
    site/                    the hosted surface: shell/, pages/ (prerendered
                             public pages), showcase/
    features/                feature UI either surface mounts: market, calendar,
                             announcements, feedback, faq
    domain/                  deterministic calculations and resolution
    contracts/               wire shapes, capabilities, errors, state interfaces
    adapters/                Tauri IPC, same-origin loading, persistence
    ui/                      visual primitives only
    i18n/                    t() and language loading, the English source
                             (en/<area>.ts merged by en.ts), translation catalogs
                             (locales/*.po) and the game-term glossary
    dev/                     gates/, preview/ (sample transport, wasm planners),
                             styleguide/, testing/
  admin.html                 separate private dashboard entry (dist-admin)
  src/admin/                 box status, scheduled-job requests, announcements
  src/fonts/                 fonts cut from IBM Plex (scripts/build-fonts.py)
  public/                    published market/catalog data and static assets
  tests/browser/             styled runtime and visual regression checks
rust/
  tennoworth-desktop/src/
    shell/                   startup, tray, updates, probes
    commands/                IPC entry points and input validation
    contracts/               command errors, notification and trading view shapes
    services/                capability owners, one folder per capability:
      inventory/             scan, shared scanner, automatic scan, encrypted export envelope
      game_log/              EE.log tailer, trade recording, trade allowance, log signals and the reactions to them
      trading/               trade ledger, listing outcomes, order edits, protection
      wfm/                   signed-in session, sign-in window, presence
      watches/               order-book poll, live order stream, ready whisper offer
      market/                snapshot cache, scan definitions, sellable ranking
      telemetry/             sharing level; opt-in check-in, price reports, riven ratings and problem codes
      diagnostics/           local problem history and crash records: fixed codes, no network code
      notifications/         notification delivery and clock-driven reminders
      clipboard.rs           the process-lifetime clipboard owner
      report.rs              a report's window picture, the private send, its clipboard copy and saved files, the open-reports list
      announcements.rs       the curated feed and its notifications
      browser.rs             opening links in the host browser (outside an AppImage's libraries)
    persistence/             schema, record types, table operations, key storage
    game_events.rs           EE.log lines published to whoever subscribes, chat lines removed
    gamescope.rs             detecting Steam Gaming Mode's gamescope session
    vision/
      capture/               platform frame acquisition
      focus/                 is the game the focused window (Windows, X11)
      frame.rs, ocr.rs       crop and encode, Tesseract worker, TSV lines
    overlay/                 in-game reward feature and in-game notices
      recognition/           reward layout, matching, result assembly
      presentation/          native windows and Wayland presentation
      lifecycle.rs           capture exclusion and current-result identity
      notice.rs              notification cards over the focused game
  game-acquisition/          process scan, memory read, DE inventory fetch
  wfm-trading/src/
    auth.rs                  sign-in and the encrypted JWT envelope
    orders/                  order decoding, listing plans, pending journal, outcomes
    presence/                presence and the live order stream
    market/                  catalog, live order-book top, riven auctions
  wfm-scrape/src/
    ingest/                  upstream transport and source adapters; de/ is the DE ingest
    scrape/                  the WFM sweep: transport and retry, orders, statistics, stats cache
    pipeline/                build: CSV input, render, reconcile, history, publication
    art.rs                   item pictures fetched from the wiki and served from the host
  market-domain/             market heuristics (math), inventory, scoring, advisor, planners,
                             riven rules and the riven roll guide data; `holdings` is the
                             one owner of what each owned row may list, read by Sell, the
                             Keep editor, Trade Session, the tray and the send check, and
                             its `verdict` judges each live order for My orders and the
                             trade check
  market-domain-wasm/        market-domain for the browser desktop preview (wasm32)
  market-domain-web/         the view rules every surface loads before rendering (wasm32)
  wfm-client/                shared request policy and transport primitives
  announcement-feed/         pure curated announcement feed contract
  atomic-file/               the one way a file is replaced in place
  comment-only/              CI-only comment-diff classifier for the changes job
  tennoworth-publisher/      private publisher API, SQLite history and feed export
  tennoworth-collectors/     opt-in usage, price-report and problem-code services, the
                             private feedback inbox, shared quota gate
scripts/                     release, CSP, probe and deployment checks
tests/fixtures/             shared parity and pipeline inputs/expectations
deploy/                      the host: setup-container.sh provisions it, install-pipeline.sh
                             deploys the pipeline to it, install-services.sh installs
                             the collectors, publisher, backup and player-count units
  bin/                       scripts the box runs (installed to /srv/wfm)
  systemd/                   units, templates and tmpfiles rules
  caddy/                     the box's site and private dashboard config
  cloudflare-web/            the public site's Worker
```

## Public page generation

`frontend/scripts/prerender.ts` runs after the hosted Vite build. It renders
shared Svelte public content into the homepage and physical guide, tool,
desktop and selected item directories, with route-specific metadata and a
generated sitemap. `src/features/market/pages.ts` owns the route/pilot selection;
`src/site/pages/model.ts` projects bounded snapshot data for initial HTML.
Generation uses a production SSR build so server and client markup and style
hashes agree. Hosted builds emit a Vite manifest to collect dedicated pages’
shared component styles, then remove the manifest from the public artifact. Public item history remains an on-demand same-origin enhancement;
initial HTML carries the dated snapshot comparison and explanation.
The homepage then mounts the interactive hosted shell; dedicated pages hydrate
`PublicPage.svelte` and refresh estimates from the existing same-origin market
adapter. Build examples retain their explicit snapshot timestamp until a valid,
newer snapshot replaces them. Unknown paths remain static-server 404s.
Desktop and private dashboard builds do not run public-page generation.

## Runtime shape

Three runtime surfaces share one codebase: a public hosted site, an installed
Windows/Linux desktop app, and the in-game reward overlay. Host inventory is
acquired by scanning the running game process; the hosted surface never sees it.

```
┌─ Warframe game ──────────────────────────────────┐
│   /proc/<pid>/mem  or  ReadProcessMemory         │
└────────────────────────┬─────────────────────────┘
                         │ scrape accountId+nonce
                         ▼
        ┌── desktop app (tennoworth-desktop, Tauri) ──┐
        │  same-origin webview (the SPA)              │
        │  scan_inventory → game-acquisition → IPC    │
        │  wfm_login → wfm-jwt.enc (AES, Rust-side)   │
        │  listing / orders → wfm-trading → WFM       │
        └────────────────────────┬────────────────────┘
                                 │
                 ┌───────────────┴──────────────────┐
                 ▼                                 ▼
       ┌── informational site (frontend/) ──┐    market.json
       │  market browse + desktop showcase    │    (published by the host
       │  no accounts, no files, no scan      │     pipeline on a schedule)
       └──────────────────────────────────────┘
                            ▲
                            │ GET market.json
              ┌─────────────┴────────────────────────────┐
              │  tennoworth-pipeline scrape  (Rust)      │
              │  → CSV → tennoworth-pipeline build       │
              └──────────────────────────────────────────┘
```

The desktop app is the only interactive product. The standalone companion CLI
(`wfm-fetch-inventory` with `fetch`/`login`/`serve`) was removed on 2026-08-02,
and the dormant advisor command and implementation were removed after it. The
hosted site is informational only - no accounts, no file access, no scan - and
its homepage reads `market-home.json`, the snapshot without desktop-only
fields, and its prerendered pages refresh from `market-public.json`, a slimmer
copy. Both are written beside `market.json` and fall back to it while absent.

The site's pages and assets are a Cloudflare Worker (`deploy/cloudflare-web`,
deployed by `build-web`). Files are served without running code; its script
answers only a path no file does, so that a browser never keeps the 404 it can
meet while a deploy spreads. Every path the box answers
itself - the live data files, `wfm-policy.json`, `announcements.json`, the
`/api/*` collectors and the removed package tombstones - is a Cloudflare route
with no Worker, so it reaches the box through its tunnel unchanged.
`deploy/cloudflare-web/routes.json` records that routing; it is changed
through the Cloudflare API, never by a deploy. The box keeps a rollback copy
of the `web-latest` bundle, refreshed only on request; refresh it, then remove
the site route, and the box serves the site again.

## Stored and host identifiers

These names predate the project name or are read by software already installed,
so they are frozen. Never rename one in a refactor; a deliberate change needs
its own migration for data already on users' machines or the host.

| Identifier | Where it lives |
|---|---|
| `wfminv` | `~/.config/wfminv/` (JWT envelope `wfm-jwt.enc` with its formats `wfminv-jwt-v1`/`-v2`, the key file `wfm-jwt.key` used where no keyring answers, pending-plan journal) on both platforms; the browser storage namespace `wfminv:<key>-vN` and IndexedDB `wfminv`; the encrypted export format `wfminv-encrypted-v1`. New keys use the same namespace. |
| `app.tennoworth.desktop` | Tauri identifier, which names the app data directory holding the SQLite database |
| `crash.json`, `session.marker` | the last panic, imported and deleted at the next start, and the sign that a run has not ended (both schema 1), in the app data directory |
| `diagnostics.json`, `diagnostics-enabled` | the problem history (schema 1, with its area and code names) and its on/off choice, in the app data directory; a missing choice means on, so renaming that file would turn the history back on for people who turned it off |
| `usage.consent-v1`, `reports.sales-consent-v1`, `reports.riven-sales-consent-v1`, `diagnostics.sharing-consent-v1`, `sharing.chosen-v1` | each sharing consent and whether the player has picked a level, in the SQLite settings table; renaming a consent would silently stop that sharing |
| `sharing-lowered.json` | a lower sharing level the settings would not store, in the app data directory; it caps every consent at startup until it is stored, so renaming it could turn sharing back on |
| `sharing-closed` | an empty file in the app data directory that a run leaves when it closes properly; without it, sales not yet sent are left out |
| `reserve-copies`, `reserve-ranked-copies`, `protected-selling-plan-v1` | what the player keeps, in the database's settings: copies of every item, whether as many ranked copies of each mod and arcane are kept too (`true` or `false`), and the item rules and crafting goal. A missing `reserve-ranked-copies` means off, so renaming it would offer ranked copies the player chose to keep |
| IPC command and event names | `tauri::generate_handler!` registrations and the generated event constants |
| `desktop-v*`, `*-latest` | release tags and rolling artifacts the updater and host pullers fetch |
| `/srv/wfm`, user `wfm` | host layout and service account; live data under `/srv/wfm/data/{scrape,public}` |
| `/etc/wfm-alert.env`, journal tag `wfm-alert` | the failure alert's credentials on the host, and what its readers grep for |

Host units and binaries are not frozen: they are `tennoworth-<role>`, and a
dashboard job `<id>` is the instance `tennoworth-job@<id>.path` starting
`tennoworth-<id>.service`. Renaming one means its installer retires the old
name in the same change, and keeps doing so until every box has moved past it.

## Dependency direction

```mermaid
flowchart TD
  Shells[Frontend shells] --> Features[Feature views and controllers]
  Shells --> Adapters[Runtime adapters]
  Features --> Contracts[Capability and data contracts]
  Features --> Domain[Pure domain rules]
  Features --> UI[Shared UI]
  UI --> Contracts
  Adapters --> Contracts
  Adapters --> Domain
  Domain --> Contracts
  Adapters -->|desktop IPC| Desktop[tennoworth-desktop]
  Desktop --> Acq[game-acquisition]
  Desktop --> Core[wfm-trading]
  Desktop --> Client[wfm-client]
  Desktop --> Market[market-domain]
  Desktop --> Feed[announcement-feed]
  Desktop --> Atomic[atomic-file]
  Desktop -.->|tests only| Collectors[tennoworth-collectors]
  Core --> Client
  Core --> Market
  Core --> Atomic
  Client --> Atomic
  Wasm[market-domain-wasm] --> Market
  Web[market-domain-web] --> Market
  Scrape[wfm-scrape] --> Market
  Scrape --> Client
  Scrape --> Atomic
  Publisher[tennoworth-publisher] --> Feed
  Publisher -.->|tests only| Market
  Publisher --> Atomic
```

Shells choose implementations and provide desktop services through Svelte
context. Features consume typed capabilities; they do not import concrete
adapters. Pure domain rules receive their inputs, including timestamps, instead
of reading storage, clocks, the network, or UI state. Contracts can reference
shared domain types without creating runtime dependencies.

The hosted adapter exposes public market/history loading only. It does not
pretend to support scanning, authentication, or orders through no-op methods.
Desktop services and the standalone overlay are dynamically loaded. Overlay
document styles are surface-scoped so they cannot disable hosted-page scrolling.

`frontend/src/dev/gates/architecture.test.ts` checks static imports and re-exports in
both component script blocks. Its rules are the folders, with no feature lists:
- `features/`, `site/` and `ui/` never import `desktop/` or the desktop adapters
- `features/` and `ui/` never import `site/`
- `domain/` imports only `domain/` and `contracts/`, plus shared JSON in
  `tests/fixtures/` that a Rust test reads too: no package, no other JSON,
  and no fixture only TypeScript reads
- only `main.ts`, the two shells and `admin/` import adapters
- nothing reachable from a hosted root reaches desktop code; the hosted roots
  are what `main.ts` loads from `site/`, plus the prerender entry

It also bans component type-check suppression. Type-only edges constrain ownership but do not create runtime
cycles. Svelte diagnostics run separately. This bounded gate does not establish
runtime lifecycle correctness or inspect arbitrary dynamic imports; behavior
and browser tests cover those concerns.

The native module gate parses absolute `crate::` imports, grouped re-exports,
calls and type paths. Services cannot depend on shell or command adapters or
on an in-game feature, persistence cannot depend on those adapters or services,
and shell code calls services directly. In-game features such as `overlay/` sit
beside the adapters: they may use services, persistence and `game_events`, but
not commands or shell. They hear the game through `game_events`, which the
EE.log tailer publishes to and startup subscribes them on, and see it through
`vision/`, which captures the window and recognizes text. Neither imports a
feature. Test-only modules are excluded without hiding production
items later in the file. Relative `super::` paths and macro-generated paths
remain outside this source gate; it is not a compiler dependency graph. Startup
registers command paths inside `tauri::generate_handler!`; that composition is
permitted and does not call command adapters from shell behavior.

## Feature state and composition

The desktop shell composes views and navigation. Inventory acquisition/loading,
listing authentication and interrupted-plan recovery, and persisted filter
preferences live in their respective feature controllers. Dependencies are
injected so failures and overlapping operations can be exercised without
native IPC. Other feature panels retain local state close to their views;
there is no new all-purpose application store.

Shared UI belongs in `ui/` only when multiple features need the same visual
contract. Domain calculations do not belong in a component or generic utility
bag. Transport helpers belong in adapters, even when several features use them.
`data-shell` preserves the ownership of extracted shell styles; do not add it
to feature internals to work around styling boundaries. The
[design system](design-system.md) specifies tokens and composition patterns.

Desktop text is translated through `frontend/src/i18n/`. `main.ts` loads the
saved language before it mounts the desktop shell, so `t()` stays synchronous
and nothing renders in English first; a catalog that fails to load leaves the
app in English. The relic overlay window has no settings permission and reads
the language the main window mirrored to local storage. The hosted site does
not load a language and stays English. `domain/` stays text-free: it returns
codes and data that views word. [Translating](translating.md) covers catalogs
and the rules for code.

## Native responsibilities

The executable entry delegates to `shell/`. Commands remain the IPC boundary;
services coordinate background work and shared state. Sign-in handlers and the
access-status publisher live in `commands/auth.rs`; `main.rs` supplies that
publisher to startup. The shared `command_error` contract is independent of
both adapters and services. Persistence owns the
SQLite connection, migration SQL, record formats, and operations grouped by
table family. Moving an operation does not change its transaction semantics.
Opening the store refuses a schema newer than the build knows without writing
to it, and copies an older on-disk store beside itself before migrating it;
startup reports either failure on stderr and as a desktop notification.

Overlay capture selects a Windows, X11, or unsupported backend at compile time.
Recognition owns Tesseract and item matching. Presentation owns window behavior,
including Wayland-specific rendering. Lifecycle state keeps capture exclusion
separate from the identity of the currently displayed result: finishing a
capture must not implicitly clear or replace that identity.

In-game notices reach the overlay the same way the game's log does: startup
installs `overlay::notice::deliver` into the notifications service's
`InGameDelivery`, so the service never names the overlay. A notification is
stored first and delivered second; the card is shown only while the game is the
focused window, and anything that stops it (another window in front, a desktop
that cannot tell, a reward card up, the hourly cap) falls back to the popup.
Focus is read from `GetForegroundWindow` on Windows and `_NET_ACTIVE_WINDOW` on
X11. A native Wayland window in front reads as "not the game"; Warframe under
Proton is an XWayland window, so it is still seen when focused. The notice has
its own window or layer surface, never the reward card's, and a reward card
always hides it. A price watch's whisper costs no extra warframe.market
traffic: the stream and the poll already carry the player's name, and the one
recheck runs only when the player opens the app while the offer is fresh.

`game-acquisition` and `wfm-trading` stay usable without terminal prompts or a
Tauri dependency, and acquisition never talks to warframe.market. `wfm-client` shares transport primitives, not an abstraction that
combines anonymous scraping with authenticated order mutation. `market-domain`'s
`math` module has no I/O or clock dependency, and the crate isolates decision contracts and computations from both Tauri and the network
core, so shared fixtures and contract generation can run without the GUI stack.

That is why `wfm-trading` depends on `market-domain` rather than the reverse, and
only where a transport response has to become a typed contract. The
market's own-orders response is decoded once, in `wfm_trading::orders::decode`,
into the vendor-neutral `market-domain::orders` types; a response it cannot read
whole is refused as a whole rather than partly reconciled. Listing reconciliation refuses any undecodable row. Trade auto-close uses the
same decoder per row, logs refused rows, and leaves them untouched while
adjusting independently decoded sell orders. Both paths use the catalogue
identity and never invent a quantity.

## Data and failure boundaries

The pipeline ingests upstream data, validates and builds the snapshot, then
publishes the resolver catalog before the market file. CSV is intermediate
input; `market.json` and `wfstat-catalog.json` are the consumer artifacts. On
the host none of it lives in the checkout: the sweep's own state (CSV,
statistics cache, WFM cooldown and policy copy) is in `/srv/wfm/data/scrape`,
what the site serves is in `/srv/wfm/data/public`, and the checkout is
root-owned and only fast-forwards. The tracked `frontend/public/market.json` is
the bootstrap copy local runs and releases start from.
Item pictures are fetched from the Warframe wiki by a separate daily step
(`tennoworth-pipeline art`) into `/srv/wfm/data/public/item-art/` with an
`item-art.json` index (`items` for the list size, `large` for the picture
viewer); the site loads them same-origin, and the desktop through its `art`
protocol (`<slug>` or `large/<slug>`), which caches them from tennoworth.app.
Neither client asks the wiki. The same step writes `item-text.json` (per
slug: `description`, max-rank `stats`, every rank's lines as `ranks` when
there are two or more, and the mod's rank-0 capacity `drain`, from
warframestat; a part names the item it builds and a relic lists its rewards
from `relic_rewards`); the desktop reads it through the `item_text` command,
which caches it like the picture index.
Every 15 minutes `tennoworth-pipeline open-reports` writes
`/srv/wfm/data/public/open-reports.json`: the open GitHub issues labelled
`wrong-number`, by the item slug the Price looks wrong form carries
(`{generated, items: {slug: [{number, opened}]}}`, newest first, five at most;
never titles, which anyone can write). The report flows read it for "Already
reported?"; no client asks GitHub.
Send in the report flows posts to `/api/feedback/report`: the desktop from
Rust (`send_report`), the site to its own origin without a picture. One random
reference per report is kept across resends, so 409 (already kept) counts as
sent. 422 means a valid report whose picture cannot be kept: the desktop sends
the same reference once more without it. Nothing else is resent without the
player. Development builds send only to `TENNOWORTH_FEEDBACK_URL`, when set.
Freshness is attached to the evidence actually fetched. Unavailable, malformed,
unchanged, and authoritative-empty inputs are distinct outcomes.

Hosted data comes from the same origin. Desktop network access stays in Rust;
the webview uses capabilities. JWTs and game session secrets remain on the
native side and must not enter logs. Listing plans persist before the first
mutation and after each item so interrupted batches remain recoverable.

This reorganization preserves IPC command names, database migrations, stored
keys, encrypted envelopes, and published data shapes. Tests must consume the
current implementation, including freshly built binaries where applicable.
Shared cross-language behavior uses fixtures under `tests/fixtures/`.

Reviewed listing batches write an uncertain marker to the pending-plan file
before each market mutation, then the account's order for that item as read
immediately before the send, then the observed result. The desktop holds
the account mutation guard through journal cleanup. A failed result write
leaves the journal for recovery; finished records can retry cleanup without
contacting the market. Only an absent journal permits a new batch or a logout,
and only an explicit discard removes a saved record.

A validation refusal that will not pass on a retry (a newer scan, protected
copies, a spent allowance) records every unsent item as an error, so a batch
refused before or during sending does not hold a journal open; a transient
market or governor refusal keeps unsent items pending for Resume. Resume checks
unknown outcomes against current orders before it sends anything, and moves an
item only on unambiguous evidence: the recorded pre-send order tells a send
that never landed, which is sent again, from one that did, which is confirmed.
The rules are documented on `reconcile_pending` in
`wfm-trading/src/orders/plan.rs`.

Only after that cleanup does the desktop record the batch's confirmed sell
listings in `listing_outcome`, and a failure there is logged, never reported as
a batch failure, so this record cannot hold a journal open. The Ledger derives
what sold by joining it with the trade ledger when it reads the summary;
nothing about the sale is copied. Rows that share a warframe.market order id are
one order: an update sets what is still offered rather than adding copies. Sales
are allocated across the whole retained record before the 30-day summary is
taken, so an older order keeps its own sales. Writes prune rows older than 180 days, and
turning the record off deletes it.

The Ledger's totals, weekly chart and top sellers come from `ledger_summary`,
which runs `market_domain::ledger::summary` over every stored trade, never over
the rows the page happens to hold. The page sends its local week boundaries,
since only it knows the time zone, and the prime sets of the snapshot it shows,
so top sellers and the history name a sale the same way; it asks again when
that snapshot changes. The preview answers it from
`market-domain-wasm`.

Each trade row keeps, beside the items the game logged, what became of the sell
listing for every line it gave (`line_outcomes`): adjusted at a rank, waiting
for the scan after the sale, needing review, or not adjusted, with the rank the
copy left at when the log or the scans before the trade tell. The sale decides
its lines as it is recorded and adjusted; a scan settles only the lines left
waiting for it; the trade check reads the recorded rank instead of deriving it
again from later scans. The Ledger's "listing updated" means one line was
adjusted.

## Structural choices and remaining limits

The old single application component mixed runtime selection, feature state,
and presentation. Separate shells and feature controllers make those decisions
explicit. Generic `lib/` and native utility buckets hid ownership; named domain,
adapter, service, and persistence modules replace them. The dormant advisor
command and its unused implementation were removed instead of carrying an
unreachable integration surface.

A folder split alone cannot prevent coordination bugs. Preserve tests for
concurrent scans, failed authentication, interrupted listing recovery, stale
results, and error states whenever ownership changes. Browser previews cannot
certify native capture; Windows and Linux runtime checks remain separate.

See [CONTRIBUTING.md](../CONTRIBUTING.md) for contribution tiers and executable
setup/check commands.

## Native decision boundary

Desktop inventory normalization, sell-row facts, Trade Session selection,
calendar advice, Baro stock value and relic/set/ducat/build plans run through `evaluate_domain`.
The registry in `rust/market-domain/src/dispatch.rs` defines a tagged request and
matching response together. The command computes on a blocking worker and never
executes orders; existing listing validation, account state and recovery remain
the authority for mutations.
Command rejections use the typed `CmdError` shape; the optional `category`
(fixed `ErrorCategory`, generated into `src/contracts/generated/desktop.ts`) and
`http_status` are set at the error boundary, so diagnostics and feedback never
classify an error by its message text. `ProblemCode` remains the stored problem
history's own add-only vocabulary.

Frontend adapters serialize Maps and optional fields explicitly. Feature
controllers guard response generations, clear obsolete evidence, expose pending
or failed calculations, and preserve local editing state. UI filtering stays
synchronous over native facts. There is no TypeScript sell score: the Sell
table shows score_inventory's facts, and the homepage's hand-off sample is
scored by the pipeline (`handoff_sample`). The homepage's advice is the
pipeline's too (`sell_board`, from `market_domain::board`): it needs the year
of history, which the site downloads only when a visitor asks for a year.

Snapshot tier selection has one native owner in `market_domain::tiers`: which
ranked tier or priced subtype an owned row reads, legacy bulk-book
normalisation, and the price-rule evidence a row's rank produces. The page
resolves owned rows in batches through the `desktop-views` `market_tiers` op,
and the listing, review, health, drift and trade-session operations resolve
their own raw entries; there is no TypeScript copy of those rules.

Rules the views apply synchronously, per row inside `$derived`, run from
`market-domain-web`: market-domain compiled to wasm32 and instantiated before
any surface mounts. `main.ts` fetches the module beside each surface's own
startup work; the prerender and the unit suite pass its bytes to
`installNative` in `frontend/src/domain/native.ts`, the page side. Rules over
plain numbers are wasm functions of numbers (`web_crowd_ask`, `web_delta_pct`);
rules over objects take one JSON request in wasm memory, typed by
`WebRequest` in `rust/market-domain/src/web.rs` and its generated
`contracts/generated/web.ts` (`selectPicks`). A list is one request over
the rows it reads, answered with positions into them, so the market browser's
search, movers, Meta Drift and bargains each cost one call however many rows
the snapshot holds, and the rendered rows stay the snapshot's own objects. A
TypeScript file in `domain/` that wraps a native rule keeps only the call,
how the page reads its fields, and the thresholds the views print. Ties
that the page broke with `localeCompare` are broken by `math::collate`,
pinned to the engines by `tests/fixtures/collation/ascii.json`. The module is
built from the current tree by the frontend's dev, test and build scripts and
is never committed, in two builds: the hosted site and its prerender load
one without the ops gated on `desktop-views` (orders, rivens, the Sell
workspace, ledger, Baro planning), and the desktop, overlay and unit suite
load every op. Measured 2026-12-14 from `bun run build:web-domain` (rustc
1.100.1, release profile `opt-level = "z"`, fat LTO, `strip = true`, no
wasm-opt): the site module is 353,350 B raw, 120,544 B gzip (-9), 99,487 B
brotli (-q 11); the full module is 1,242,199 B raw, 321,424 B gzip, 248,393 B
brotli. The `desktop-views` ops account for 888,849 B of the raw difference
(200,880 B gzip). Most of either is serde: each op's request reader and
response writer, plus the number formatting and allocator they share. `WebRequest` reads its input after its op
so each reader is compiled once. A rule over snapshot surfaces reads them as JSON, field by
field (`market_domain::calendar`): derived deserialization of the calendar's
surfaces alone cost the module over 200 KB more. The announcement feed's
reader (`domain/announcements.ts`) stays TypeScript beside its Rust twin,
`announcement-feed`, both held to `tests/fixtures/announcements/`: it guards
a fetched input on every surface including the private dashboard, and sharing
the crate would add its URL and date parsers to the module, about 400 KB. The
site and the desktop policy grant `'wasm-unsafe-eval'` for it, which allows
WebAssembly compilation only; script sources stay `'self'`, and the private
dashboard, which loads no wasm, does not grant it.

Market-only browsing's one-year columns are native too (`yearViews`). The
`?preview-desktop` development host has no Tauri runtime, so its `evaluate_domain` runs `market-domain-wasm`: the same
`DomainRequest::execute`, compiled to wasm32 by `scripts/build-domain-wasm.ts`
and loaded by `frontend/src/dev/preview/domain-wasm.ts`. The preview therefore shows
native results and there is no TypeScript copy of the planners to keep in step.

`frontend/src/contracts/generated/` contains Rust-derived declarations. The
ordinary Rust tests compare them against current types. To update intentionally:

```sh
cd rust
TENNOWORTH_UPDATE_BINDINGS=1 cargo test -p market-domain domain_bindings_match_rust
TENNOWORTH_UPDATE_BINDINGS=1 cargo test -p tennoworth-desktop desktop_bindings_match_rust
```

The desktop binding pilot covers command errors, WFM access status, watch
notification payloads, watch offers and in-game notices, automatic-scan settings, trade presence settings and
status, account orders, the app icon colours and outcome, item text, and event names. Existing commands outside that pilot keep
their current adapters; all newly migrated calculations use the generated
request/response registry. Generation preserves serialized optionality and field
names; it does not replace input validation. IPC uses JSON numbers, so large
integer inputs are bounded rather than represented as JavaScript bigint.

The real desktop smoke probe exercises all domain operations against shared
fixtures before completing its existing persistence/authentication checks. A
successful browser preview proves rendering and interaction behavior; it does
not establish that native IPC registration or serialization works.

## Private announcement publishing

The private dashboard is independently built from `frontend/admin.html` into
`dist-admin`; hosted and desktop bundles exclude it. It shares presentation
patterns and feed validation, with a same-origin HTTP capability for publishing.
Its host-only publisher does not depend on the desktop shell. Cloudflare Access
protects the dashboard hostname; the API verifies RS256 identity tokens against
the configured issuer, audience and publisher identities. Mutation requests also
require the configured dashboard Origin. User clients only read the public feed.

SQLite stores saved drafts, published content, revision history and idempotency
keys. A seed feed creates that state on first start and is not read again.
Saves never change the public feed. Publish and withdraw validate a complete
new feed with a strictly advancing timestamp, then export atomically. Pending
exports survive restart; failures leave the previous file available and are
visible in dashboard state. The database and export directory are independent
of web build output. A daily timer writes a consistent `VACUUM INTO` snapshot
beside the state and keeps the newest 30, so host backups never copy a database
mid-write. Caddy's optional feed-root setting switches the existing
`/announcements.json` route to that directory once the publisher has written
its first export there; a missing
configured export returns an error instead of falling back to bundled content.
Because a written export does not prove visitors receive it, the dashboard asks
the publisher to fetch the public feed (`TENNOWORTH_PUBLIC_FEED_URL`, default
`https://tennoworth.app/announcements.json`) and compare its `updated_at` with
the newest publication; after a publish it rechecks until the two match. The
fetch runs server-side because the dashboard's CSP allows only its own origin.

Official DE dates that worldState lacks (devstreams, updates, Prime Access)
travel in the same feed as an optional `events` list, validated by the shared
crate and the TypeScript reader from one fixture. The dashboard publishes or
removes each one after a review, as a feed revision with history; there is no
draft stage. Readers that predate the field ignore it.

The dashboard proposes drafts from the Baro visit and Prime Resurgence dates in
the live `market.json`, which its own Caddy listener serves from the same
directory as the public site. A suggestion only fills the editor; saving,
review and publication are unchanged.

The dashboard opens on a read-only box status page. The publisher assembles it
on request from `systemctl show`, the loopback health probes, the host-check
report, the alert log and the snapshot directory; a source it cannot read is
listed as a problem instead of failing the page. The host-check report directory
belongs to group `tennoworth-publisher`; the scraper deploy, which recreates
that directory, sets it (tmpfiles cannot manage it below the `wfm`-owned
`/srv/wfm/data`). The same page can start a
fixed list of scheduled jobs early (`ops::JOBS`). The publisher never runs
them: it writes a request file into that job's own directory under
`/srv/wfm/jobs`, and a root-owned `tennoworth-job@<id>.path` unit watching only
that directory starts the job's existing service, which systemd does not start
twice. Requests carry only the job name, need the dashboard Origin, are refused
while the job runs or within its pacing window, and are recorded with the
signed-in identity. Deploys, releases and restores are not jobs.

A separately named debug-only publisher supports local browser verification.
The production binary always requires Access configuration, and release builds
reject the development feature. Deployment templates are source examples;
activating the authenticated hostname, service and public-feed route requires
reviewed host configuration.
