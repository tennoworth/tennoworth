# frontend/ - Svelte 5 + Vite web app

One frontend for the desktop app, the overlay and the informational site.
Development URLs, setup and checks are in ../CONTRIBUTING.md; capability
boundaries are in ../docs/architecture.md. Read the file for the area as well:

- [`src/adapters/AGENTS.md`](src/adapters/AGENTS.md) - network, browser storage,
  settings keys and Tauri IPC.
- [`src/desktop/orders/AGENTS.md`](src/desktop/orders/AGENTS.md) - who reads the
  account's orders, and when a sign-in may open.
- [`src/i18n/AGENTS.md`](src/i18n/AGENTS.md) - translated text.
- Content-Security-Policy: "CSP" in [`../scripts/AGENTS.md`](../scripts/AGENTS.md).

## Required design reference

Before any UI markup, style, layout, or interaction-state change, read
[`../docs/design-system.md`](../docs/design-system.md) completely. Reuse its
tokens and patterns, preserve behavior and edits during resizing, and verify
both themes and narrow/short/wide layouts in the actual styled app.

## Surfaces

- The hosted site has no accounts and no inventory input. `scripts/prerender.ts`
  also writes its physical public pages; the route manifest owns their sitemap
  and item links. Keep generated examples timestamped and unknown paths a 404.
- The private announcement dashboard (`admin.html`, `vite.admin.config.ts`) is
  never imported from a player-facing entry.
- A component's `<style>` is bundled when the component is statically imported,
  not when it is mounted, so its `:global(html)` or `:global(body)` rules reach
  the normal app. Import a standalone surface dynamically and gate those rules
  behind a class of its own; check both URLs in the browser, because a component
  test cannot see the leak.

## Calculations are native

- A calculation a view applies synchronously belongs in Rust: expose it from
  `rust/market-domain-web` (a function of numbers, or a `WebRequest` op in
  `market-domain/src/web.rs`) and call it through `src/domain/native.ts`. The
  desktop preview runs the native planners too, so it is no reason for a
  TypeScript copy.
- The module is loaded before any player-facing surface mounts. A new entry point
  awaits it the way `main.ts` does; `admin.html` does not load it, and its CSP does
  not allow it. A script or Playwright spec that imports a `domain/` module
  directly installs it itself, as `scripts/prerender.ts` does.
- The hosted site's build leaves out the `desktop-views` ops: an op the site
  calls must not carry that gate.
- Only `market_domain::inventory` in Rust maps a `/Lotus/...` path to an item. UI
  code joins through `market.items[slug]` and `market.catalog[name_lower]`.

## Unknown stays unknown

Never turn a failed or missing join into a plausible number: show `-` or
`unknown`, not `0p`, zero volume or "none you hold". Meta Drift compares the
latest two years that exist, for the same slug in the same category, and names a
gap between them. A one-year row reads `Only in <year> data`, never "new",
"removed" or a zero-filled change. A real nonzero change never renders as `+0.00`:
use four decimals below 0.01 points and two from there up, and do not filter small
movements.

## Svelte 5

- `$effect` never writes to anything it reads. For one-time initialization use
  `onMount`; keep `$derived` free of side effects.
- Attachments take a getter, not a value: `{@attach busy(() => saving)}`. With a
  value, each change tears the helper down and loses its focus and observers.
  Write a new one like those in `src/ui`, over `fromAction`, and test it across a
  change with `attachTo` and `reactiveBox`.

## Copy and dialogs

- No native `alert()` / `confirm()`: use the `Toast.svelte` stack and inline
  row-confirms.
- A listing is "hidden", never "invisible"; the API name stays `visible`. The
  player's own warframe.market status keeps the website's word, Invisible.
- The unlock failure dialog always offers "Sign in again": a saved sign-in the
  keyring will not give up is otherwise a dead end.

## Evidence

- Use the real styled route, not a component harness, at wide and narrow widths,
  and scroll a horizontal table to the changed columns. The app stays on the
  first-run page until an inventory loads; the preview samples in CONTRIBUTING
  get past it.
- Show the change with `scripts/ui-compare.ts` (../CONTRIBUTING.md, "Submit a
  pull request"). A view it lists as unstable already varied before the change: a
  page bug worth its own fix.
