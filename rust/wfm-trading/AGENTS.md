# wfm-trading/ - auth, orders, presence and recovery

Parent rules: [`../AGENTS.md`](../AGENTS.md). Transport - headers, user agent,
budgets, retry - is [`../wfm-client/AGENTS.md`](../wfm-client/AGENTS.md)'s;
this file covers what the core does with it.

## Caps and pending plans

- The listing caps are imported from `market_domain::limits` (see "The listing
  caps have one home" in
  [`../market-domain/AGENTS.md`](../market-domain/AGENTS.md)). `MAX_PLATINUM` is the WFM UI cap because maxed
  arcanes legitimately trade at 1500-2500p; an earlier 999 cap silently blocked
  them. The slug-mismatch guard refuses a sell priced more than 3× below the
  item's reference (`reference_low_sell` on the wire: the clearing price, or the
  five-ask average when lower in a book of five asks or more), and a buy priced
  more than 3× above it.
- Reviewed batches are journaled to `~/.config/wfminv/pending_plan.json`
  before the first POST, through `orders/pending.rs`; the recovery semantics
  (uncertain marker per item, journal cleanup order, refusals, reconciling
  unknown outcomes on resume, discard) are owned by
  [docs/architecture.md](../../docs/architecture.md#data-and-failure-boundaries).
  The plan validator receives the orders the executor read for the item; it
  must not read its own then, so each send costs one orders read; given
  none, it reads them itself if it needs them.
  The desktop exposes them as `get_pending_plan` / `resume_pending_plan` /
  `discard_pending_plan`. Change the journal format only with a migration for
  files already on disk.

## WFM API quirks

Auth: every `warframe.market` page sits behind a
Cloudflare interactive challenge (`cf-mitigated: challenge`, for any user
agent), so the old flow - GET `/auth/signin` for its `csrf-token` meta tag,
then `POST /v1/auth/signin` - dies at the GET, and the POST refuses to run
without that page-minted token. `api.warframe.market` is not challenged. The
desktop opens WFM's sign-in page in an incognito webview window
(`tennoworth-desktop/src/services/wfm/signin.rs`), reads the site's `JWT`
cookie, and `jwt_is_signed_in` (`/v2/me`: 401 = still the anonymous cookie
every visitor gets) decides when it is a real session. v2 endpoints require
this cookie-style JWT - header-style is rejected.

Every `api.warframe.market` call carries the headers and descriptive user agent
from `wfm-client` (WFM's ToS §11 requires the UA); see its AGENTS.md.

| Action | Method + path | Body / notes |
|---|---|---|
| Sign in | (webview) `https://warframe.market/auth/signin` | user-driven; keep the `JWT` cookie once `/v2/me` accepts it |
| Item catalog | `GET /v2/items` | flat `data: [{id, slug, i18n.en.name, …}]` |
| Current user | `GET /v2/me` | needs JWT cookie; `data.slug` = username, `data.ingameName` = the in-game name (the desktop matches the game login against it) |
| Create listing | `POST /v2/order` | see body schema below |
| Update listing | `PATCH /v2/order/<id>` | any subset of `{platinum, quantity, visible, rank}` |
| Delete listing | `DELETE /v2/order/<id>` | - |
| List my orders | `GET /v2/orders/user/<username>` | response carries `itemId` only - we enrich with `item.name` via the catalog |
| Own status | WS `@wfm\|cmd/auth/signIn`, then `@wfm\|cmd/status/set` | socket only, no HTTP route; the JWT cookie value is the sign-in `token`; see `src/presence/mod.rs` |

If `/v2/orders/user/<username>` starts returning `item` metadata on
its own, `catalog::attach_item_meta()` already no-clobbers - but check for
shape drift in the agent that watches WFM endpoints.

### `POST /v2/order` body schema (verified May 2026)

Every 400 response of the form `{"inputs":{"<field>":"<rule>"}}` we've
hit is captured here. The body assembly lives in `build_order_body()`
in `wfm-trading/src/orders/plan.rs`; treat that function as the single
source of truth and these notes as the *why*.

| Field | Rule | Notes |
|---|---|---|
| `itemId` | required | NOT `item`. From `/v2/items[].id`. |
| `type` | required, `"sell"` / `"buy"` | NOT `order_type`. |
| `platinum` | required, > 0 | The price of one lot: the per-unit price times `perTrade` (1 when the item is not bulk-tradable). We cap the per-unit price at 5 ≤ p ≤ 3000 and the lot total at 3000 client-side. |
| `quantity` | required, > 0 | The stack size you're listing. |
| `visible` | required, bool | We default to `false` and let the user toggle later. |
| `perTrade` | conditional | **Required for `bulkTradable` items, forbidden otherwise.** Must divide `quantity` EVENLY and be ≤ 6 (in-game trade slots). The reviewed lot is used; without one, `market_domain::trade_session::listing_lot(quantity, unit_price)` - the largest divisor of quantity that's ≤ 6 and keeps the lot within `MAX_PLATINUM`. qty=27 → 3, qty=10 → 5, qty=7 → 1. Rejected with `app.field.tooBig` if > 6; `app.field.orders.perTradeMustDivideQuantity` if not a divisor. |
| `rank` | conditional | **Required for items with `maxRank` in the catalog** (mods, arcanes); **`app.field.notAllowed` for items without it** (relics, sets, parts). Default 0. |
| `subtype` | conditional | **Required for items with `subtypes[]` in the catalog** (relics: `intact/exceptional/flawless/radiant`; veiled rivens: `unrevealed/revealed`). `app.field.required` if missing. Never defaulted: the entries' order means nothing (Cinta parts list `crafted` first, Ambassador parts `blueprint`), so `plan_subtype` refuses an item that lists several and names none. The exception is a mod listed as `regular/atragraph`, which goes out as `regular` by name: the scan cannot see the card. |

When the WFM frontend evolves, add a column here and update
`build_order_body()` + its tests in one go. Don't paper over a new 400
in calling code.
