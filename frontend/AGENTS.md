# frontend/ - Svelte 5 + Vite web app

## Required design reference

Before any UI markup, style, layout, or interaction-state change, read
[`../docs/design-system.md`](../docs/design-system.md) completely. Reuse its
tokens and patterns, preserve behavior and edits during resizing, and verify
both themes and narrow/short/wide layouts in the actual styled app.

Shared frontend for the desktop app, overlay, and static informational site.
Hosted builds also prerender physical public pages through `scripts/prerender.ts`;
the route manifest owns their sitemap and pilot item links. In CI the prerender
reads the box's live `market.json` when it is newer than the committed copy
(`bun scripts/release.ts snapshot-live`), so local builds show older prices. Keep generated
examples timestamped and preserve unknown-path 404s.

The private announcement dashboard has its own `admin.html` entry and
`vite.admin.config.ts` build; never import it from a player-facing entry.
The hosted surface has no accounts or inventory input; the desktop app owns
interactive operations. Read ../docs/architecture.md for capability boundaries.

Use ../CONTRIBUTING.md for development URLs, setup, and required checks.
Use the committed bun.lock with `bun install --frozen-lockfile`.

---

## Architectural rules

### No third-party fetches from the browser. None.
WFM serves no `Access-Control-Allow-Origin` header. Direct browser
fetches will fail CORS. All WFM data must come from the static
`market.json` snapshot under `public/`, produced by the box's Rust
`wfm-scrape`; desktop release preparation refreshes the repo copy from the
box's locked pair.

All vendor data - the resolver catalog (`tennoworth-pipeline build` writes
`public/wfstat-catalog.json` with forced English names, because localized names
fail the WFM name join), relic rewards, vault status and the Baro schedule - is
baked at build time and served same-origin, so the hosted CSP `connect-src` is
`self` only. A runtime warframestat fetch once broke inventory uploads when
upstream dropped its CORS headers; don't reintroduce one.

Desktop network access stays in Rust. Frontend features consume typed
capabilities from `src/contracts/`; shells choose implementations from
`src/adapters/`. Hosted capabilities provide public market/history access only,
not fake interactive methods. Preserve cache-first startup and strictly newer
snapshot replacement. The webview never receives the WFM JWT (trust boundaries:
../SECURITY.md); the login dialog's paste-token fallback only sends a pasted
token to Rust once and clears the field.

### One source of truth for owned-item resolution
Native inventory normalization (`market_domain::inventory` in Rust) is the only
place that maps a `/Lotus/...` path to a `{name, slug, category}`, reading the
baked `/wfstat-catalog.json` the webview hands it. All UI code joins through
`market.items[slug]` (stats) and `market.catalog[name_lower]` (slug
lookup).

### View rules are native
A calculation a view applies synchronously belongs in Rust: expose it from
`rust/market-domain-web` (a function of numbers, or a `WebRequest` op in
`market-domain/src/web.rs`) and call it through `src/domain/native.ts`, not as
a TypeScript copy. The module is instantiated before any surface mounts, so a
call from `$derived` or a component is plain and synchronous; a new entry
point must await it the way `main.ts` does, and `admin.html` does not load it
yet. The unit suite installs it in `src/dev/testing/native-setup.ts`. The hosted
site loads `market-domain-site.wasm`, built without the `desktop-views` ops: an
op the site calls must not carry that gate in `market-domain/src/web.rs`; the
prerender and `tests/public/` run against that build, so a missing op fails them. A
script or Playwright spec that imports a `domain/` module directly holds its
own copy of `native.ts` and installs the module itself, as
`scripts/prerender.ts` and `tests/public/pages.spec.ts` do.

### The desktop preview runs native calculations
`?preview-desktop` answers `evaluate_domain` from `rust/market-domain-wasm`
compiled to wasm32 (`bun run build:domain-wasm`; loader in
`src/dev/preview/domain-wasm.ts`), so do not add TypeScript copies of native planners
for the preview's sake. The browser suite builds it fresh in CI.

### Market intelligence must preserve unknowns

Do not turn a failed/missing join into a plausible number. Meta Drift and
calendar rows render absent price/volume/reward reach as `-` or `unknown`, not
`0p`, zero volume, or "none you hold". Annual usage comparisons use the latest
two actually available years, compare only the same slug in the same category,
and label one-year-only rows `Only in <year> data` - never "new", "removed", or
a zero-filled change. A non-consecutive pair names the real gap and is not
called YoY. Annual immutable data also does not use the generic seven-day stale
warning; its freshness is the source year.

Percentage-point deltas must never render a real nonzero change as `+0.00` or
`−0.00`. Shares are rounded to four percentage-point decimals, so display four
decimals below `abs(delta) < 0.01` and two at/above that boundary. This is a
display-resolution rule, not a significance cutoff; do not filter tiny valid
movements.

---

## Svelte 5 rules - the non-obvious ones we've already hit

### `$effect` cannot read and write the same state
`$effect` tracks every reactive read inside its body as a dependency.
If the effect then writes to that state, the write re-triggers the
effect → infinite loop. We hit this concretely (Maximum update depth
exceeded) when an init effect wrote `resolved` and then called
`recomputeResults()` which read `resolved.owned`.

**Rule:** for one-time initialization, use `onMount` (no reactivity
tracking). Use `$effect` only when you genuinely want re-runs on
state change - and even then, never write to anything the effect
reads.

### `$derived` must be pure
No side effects, no writes, no mutations. If it computes a value, it
goes in `$derived`. If it performs an action (including saving to
localStorage), it goes in an event handler or `$effect`.

### Attachments take a getter, not a value
An attachment body tracks what it reads, so `{@attach helper(value)}` tears the
helper down and installs it again whenever `value` changes, losing its focus,
observers and canvas. The helpers in `src/ui` take a function instead
(`{@attach busy(() => saving)}`) and wrap `fromAction` from
`svelte/attachments`, which installs once and passes later values to `update`.
Write a new helper the same way, and test it across a change with `attachTo`
and `reactiveBox` from `src/dev/testing/controller-test-root.svelte.ts`.
`roving` and `holdPlace` take a fixed selector, and `tableNavigation` reads
its label once.

### Conditional surfaces do not isolate global component CSS
A component's `<style>` is bundled when the component is statically imported,
not when it is mounted. A conditional `mount()` therefore does not stop
`:global(html)`, `:global(body)`, or `:global(#app)` rules from affecting the
normal app. The relic overlay once shipped `overflow: hidden` to the hosted
landing this way and disabled scrolling at every viewport width.

Standalone surfaces with document-level CSS must be dynamically imported and
must gate those global selectors behind a surface-specific root class. Browser-
check both the normal URL and the surface URL; a component test cannot observe
whether Vite leaked its extracted CSS into another entry path.

---

## Translated text

Desktop UI text goes through `t()` from `src/i18n/`, with its English in
`src/i18n/en/<area>.ts`; [`../docs/translating.md`](../docs/translating.md)
owns the message syntax, rich tags and catalog workflow. The invariants:

- Call `t()` at render time (markup, `$derived`, a function), never in a
  module-level constant - that freezes the English before the language loads.
  Do not shadow `t` with a local.
- Dates and numbers use `toLocale*(formatLocale())`. A plain `{x}` given a
  number is grouped for the locale, so pass years and ids as strings.
- Tagged messages render through `ui/Rich.svelte`, never `{@html}`; style its
  elements from the parent with `:global(...)`.
- `domain/` does not import `i18n`: return codes and data and word them in the
  view. Never branch on displayed text; branch on a kind or code.
- After changing English, run `bun scripts/i18n.ts --write` so every catalog
  follows; `bun run test` fails on a catalog out of step. A new message ships
  with a fuzzy draft in every catalog: only keys in `src/i18n/backlog.json`
  may stay empty, and that list only shrinks.
- The desktop loads its language before mount; the relic overlay window reads
  it from local storage because it has no settings permission. The hosted site
  stays English. Check layouts with the preview's `&lang=pseudo`.

---

## Browser storage - when to use which

| Need | Pick |
|---|---|
| Small key/value, sync, ≤5 MB | `localStorage` |
| Multi-MB structured cache (item catalogs) | IndexedDB |
| HTTP request/response cache | Cache API (not used yet) |

The key mapping, snapshot keys included, lives in
[`src/adapters/state-store.ts`](src/adapters/state-store.ts); its `SettingKey`
contract lives in [`src/contracts/state-store.ts`](src/contracts/state-store.ts).
Keep key inventories in code and its tests rather than maintaining another list
here.

**Don't read/write these via raw `localStorage` calls.** Go through
`src/adapters/state-store.ts`'s `store.getSetting`/`setSetting` (`SettingKey`
contract) - it's the one seam that also backs the desktop build (Tauri/SQLite)
with the same calls; a raw `localStorage.setItem` silently no-ops there.
New setting → extend `SettingKey` and `LOCAL_SETTING_KEYS` together, and add it
to `tests/fixtures/setting-keys.json` and `WEBVIEW_SETTINGS` in
`rust/tennoworth-desktop/src/commands/settings.rs`: the desktop's generic
setting commands refuse any other key. A value native code validates or a
listing relies on (the keep-copies count, protection, outcomes, sale
auto-close) gets a typed command instead.
`hydrate()` derives its key list from `LOCAL_SETTING_KEYS` (no separate
literal), and `state-store.test.ts` pins the full set with a set-equality
gate - add a key without its fixture and the suite fails, so the "extend
the seam" rule can't drift.

IndexedDB DB:
- `wfminv` / store `catalogs` / key `wfstat-items-v3` - slim
  `[uniqueName, {name, category}]` pairs from the baked
  `/wfstat-catalog.json` (v2 caches could hold localized names).

**Always bump the version suffix in the key when the stored shape
changes** so old data is silently invalidated. **And add the outgoing key to
`RETIRED_KEYS` in `catalog-cache.ts` in the same edit** - bumping invalidates
the old row but cannot delete it, because nothing reads a key it no longer
knows. The v2→v3 bump shipped without this and left a dead multi-hundred-KB
row in every existing user's IndexedDB, reachable by no code path until
`purgeRetiredCaches()` was added. Invalidation is not reclamation.

---

## Desktop transport (Tauri IPC)

`src/contracts/desktop.ts` and the other capability contracts describe runtime
operations; `src/adapters/desktop.ts` binds native IPC. Features receive services
through composition rather than importing concrete adapters. Generated contracts
live in `src/contracts/generated/`; follow ../docs/architecture.md when changing
native request/response shapes. Browser previews do not verify native registration.

Listing/order commands reject with a typed `{ code, message }` CmdError that
surfaces as `DesktopCmdError` - `needs_login` opens the sign-in dialog and
`needs_unlock` opens the saved sign-in (`unlock_jwt`, no input asked). A command
error also carries optional `category` (the fixed `ErrorCategory` generated
from Rust) and `http_status`; both are set where the error is produced and read
by diagnostics/feedback, never recovered by matching message text. Controllers
that show a display string keep the typed detail beside it (`errorDetail`).

The shell owns the one orders controller (`desktop/orders/controller.svelte.ts`);
My orders, Gaming Mode's Orders, Sell's receipts and the fix counts all read
it, so a view never fetches orders of its own. Every completed holdings read
(`protection_state`) carries the account's orders as `account`, and
`ProtectionController` hands them to `orders.adopt`; whatever can change a
listing (a send, a trade, an edit) therefore asks for holdings, not for orders.
A new session (`sessionEpoch`: an unlock, a sign-out, a resumed batch) asks for
holdings too, through `onsession`, and `adopt` ends the load of a view waiting
for it, asking for the sign-in as a load would; never pair the epoch with a
refresh of your own. `fetch_orders` is for the player's own view (opening My
orders, Refresh) and a holdings read that could not answer at all. Otherwise
`adopt` and a
quiet load never open a sign-in, never report to `onchanged` (that would start
another holdings read) and keep the rows on failure. An answer older than a
change made here is never committed. Orders the app cannot decode arrive as
`unread`: nothing may treat one as "not listed". A failed orders read is asked
for again after `PROTECTION_RETRY_MS`, the time native lets a failed read
stand; do not add a faster retry above the transport's own.

Sell's hidden listings line (`orders/hidden-listings.svelte.ts`) reads the same
orders. Anything that hides a listing because the player asked reports it
through the controller's `onhidden` before the request, since one that timed
out may still have hidden it, or the line would bring it up as an oversight.
The line trusts only a verdict asked for the listing as it now stands
(`judged`), and `recheck` settles both reads before it shows anything. Native
answers for every order even with no evidence, with a null kind, so read
`evidence` before taking a null kind as nothing wrong. A failed check is not
followed by another read; only a failed change is.

An auth-gated surface that fetches on mount (My orders) must route a
`needs_login` / `needs_unlock` rejection to the auth dialogs via an
`onauthrequired` prop and refetch when the session unlocks (`sessionEpoch`)
- never render `humanError(e)` for those codes. That routing is what opens
the saved sign-in for the surface; without it an unlock that should "just
work" becomes an error banner. It asks once per session (`sessionEpoch`): a
keyring that never answers fails the same way on every visit and Refresh, so
after the first ask the surface shows the state inline with its own Unlock /
Sign in buttons instead of reopening the dialog. Gaming Mode's Orders never
opens a dialog, because a modal would hold the pad on a section the player
is stepping through: it tries the saved sign-in quietly (`tryUnlock`) once
per session and, if that fails, shows its own Unlock and Sign in again.

Rust→SPA push events (the tray hint, the update check) go through the
shared no-op-safe `listenForTauriEvent` in `desktop-update.ts` - not a
per-event file. Every event name the webview listens for is generated from
its Rust const into `src/contracts/generated/desktop.ts` and re-exported from
`src/contracts/`; `desktop_bindings_match_rust` fails when the two differ, so
never type an event name as a string literal.

---

## Encrypted snapshots

Encrypted snapshot import/export builds its payload in the webview
(`domain/snapshot.ts::buildSnapshotPayload`) and encrypts/decrypts in Rust
(`services/inventory/export.rs`; Tauri commands `encrypt_snapshot` /
`decrypt_snapshot`). Preserve the `wfminv-encrypted-v1` envelope:
PBKDF2-HMAC-SHA256 (600,000 iterations) and AES-256-GCM, fresh 16-byte salt and
12-byte IV per export, ciphertext with its 16-byte tag appended. Shipped files
are data: `tests/fixtures/encrypted-export/old-export.json` pins both
decryption of a WebCrypto-produced file and the exact writer. The webview keeps
only the synchronous passphrase-floor check and format pre-screen, and maps
native error codes to `t()` keys - never render Rust prose. No TS crypto copy,
not even in the preview (its stub returns fixed plaintext). WFM JWT encryption
and credentials remain Rust-side; snapshot encryption does not permit exposing
those secrets. Follow ../SECURITY.md for trust boundaries.

---

## CSP & headers

Production serves the site's static files from **Cloudflare**
(`deploy/cloudflare-web`), which applies the full header set (HSTS,
`frame-ancestors` / X-Frame-Options, the CSP) from `public/_headers`; the
box's **Caddy** serves the live data and collector paths with the same set
from `deploy/caddy/Caddyfile`. `scripts/cloudflare-web.test.ts` keeps the two header
sets equal, and `scripts/sync-csp.ts` keeps every CSP copy in step. The `<meta http-equiv="Content-Security-Policy">`
in `index.html` still ships script/connect/style protection as a
belt-and-suspenders fallback.

Allowed `connect-src` (hosted): `self`. The hosted site makes no
loopback or third-party calls - the loopback entries were for the removed
companion CLI. The policy also has private-dashboard copies in `admin.html` and
`deploy/caddy/Caddyfile-admin`. All copies are
**edited in ONE**: `scripts/sync-csp.ts`. Change the directives there,
run `bun run csp` to rewrite all copies; `bun run build` fails via its
prebuild `--check` if any copy drifted. (The meta copies deliberately
omits `frame-ancestors` - browsers ignore it in meta tags.) `script-src`
carries `'wasm-unsafe-eval'` on the site and desktop for the view rules
module (WebAssembly compilation only, not `eval`); the dashboard copies keep
plain `'self'`.

**Desktop (Tauri) policy is a committed copy in
`rust/tennoworth-desktop/tauri.conf.json`** (`app.security.csp`), generated
by the same script with
`connect-src 'self' ipc://localhost http://ipc.localhost`
(the Tauri IPC scheme added so `invoke` uses the fast path with no CSP
violations). Tauri sends it as a response header, so `frame-ancestors`
applies too, and adds hashes for its own scripts. `style-src` is excluded
from that rewriting (`dangerousDisableAssetCspModification`): a hash or nonce
there would switch off `'unsafe-inline'`, which Svelte's inline styles need.
`bun run build:desktop` builds to `dist-desktop/` (gitignored) and runs
`sync-csp.ts --desktop dist-desktop/index.html`, which removes that built
file's meta CSP so the webview enforces one policy rather than the
intersection of two. Remote data, including everything from tennoworth.app,
is fetched in Rust, so the desktop policy names no remote origin. The hosted
copies stay byte-identical.
`rust/tennoworth-desktop`'s `frontendDist` points at `dist-desktop`. The desktop
build leaves out the website-only `public/` files (`SITE_ONLY_PUBLIC` in
`vite.config.ts`). `scripts/check-admin-build.ts` requires the app to ship
exactly the tracked `public/` entries minus those, plus `index.html` and
`assets`.

---

## Hygiene

The shared hygiene rules - comments explain business logic only, no
backwards-compat shims, edit existing files, match the scope of the request -
are in the root instruction file. These are frontend-specific:

- **No native `alert()` / `confirm()` in the SPA** - use the
  `Toast.svelte` corner stack and inline row-confirms. Browser-native
  dialogs read as "the app broke".
- **Listing-visibility copy says "hidden", never "invisible"**. The WFM field/API name stays `visible`; only user-facing copy
  uses "hidden". The rule is about listings: the user's own warframe.market
  status keeps the website's word, Invisible, beside Online and Online in game.
- **The unlock failure dialog always offers "Sign in again"** - a saved
  sign-in the keyring will not give up is otherwise a dead end; signing in
  again replaces it, so the escape hatch must never be removed.
- **Verify in the browser, and A/B the fix**: revert it, rerun the same
  script, watch it fail, restore.
  The app stays on the onboarding view until an inventory is loaded, so anything gated on a desktop session (the bulk
  List CTA, the orders panel) is invisible before that; the review modal is a
  `div[role="dialog"]`, not a `<dialog>`; use the fictional preview samples documented in CONTRIBUTING.md.
- **Runtime evidence must be the real styled surface.** A component harness
  without the app stylesheet can prove text exists but cannot prove responsive
  behavior. Capture the actual hosted/desktop route at wide and narrow widths;
  for horizontally scrolling tables, scroll far enough that the changed
  columns are visible. Rails that wrap on mobile must override any global
  fixed height with an auto/min height and padding - the Meta Drift year-gap
  label once existed in the DOM but was clipped beneath a one-line rail.
- **Show the change before and after.** `scripts/ui-compare.ts` (usage in
  ../CONTRIBUTING.md, "Submit a pull request") serves the merge base and the
  working tree side by side and captures the same views with the clock held,
  so its changed-pixel panel shows only the change. It loads each view more
  than once per side: a view counts as changed when the change produced a
  rendering the base never did. A view whose base already varies between loads
  is listed as unstable - a page bug worth its own fix - and a flicker seen only
  after the change is marked uncertain. Run it on the URLs a UI
  change touches, including the sample state that reaches the change, and
  attach it with `--pr`; `scripts/check-ui-evidence.ts` asks for the images on a
  ready pull request. They show the change; the responsive suite still proves
  the behavior.
