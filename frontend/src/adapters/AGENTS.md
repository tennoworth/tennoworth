# adapters/ - network, storage and IPC

Parent rules: [`../../AGENTS.md`](../../AGENTS.md). Features use typed
capabilities from `src/contracts/`; shells choose the implementation here.

## Network

- **The browser fetches nothing from a third party.** warframe.market sends no
  CORS header, and an upstream has dropped one before. Market data, the item
  catalog, relic rewards, vault status and Baro's schedule come from same-origin
  snapshots the host builds.
- Desktop network access stays in Rust. The webview never receives the WFM JWT
  (../../../SECURITY.md); the sign-in dialog's paste-token fallback sends a token
  to Rust once and clears the field.
- Hosted capabilities give public market and history access only, not fake
  interactive methods. Keep cache-first startup, and replace a snapshot only with
  a strictly newer one.

## Storage

- Go through `state-store.ts`, never raw `localStorage`, which does nothing useful
  on the desktop, where the same calls reach SQLite. Large structured caches go to
  IndexedDB.
- A new setting extends `SettingKey`, `LOCAL_SETTING_KEYS`,
  `tests/fixtures/setting-keys.json` and `WEBVIEW_SETTINGS` in
  `rust/tennoworth-desktop/src/commands/settings.rs`. A value native code
  validates or a listing relies on gets a typed command instead.
- When the IndexedDB catalog's shape changes, bump the version suffix in its key
  and add the old key to `RETIRED_KEYS` in `catalog-cache.ts` in the same edit;
  nothing else ever deletes the old rows.
- A setting's `-vN` suffix does not reach the desktop, which stores it under the
  bare `SettingKey`: its reader must accept the old shape.
- Encrypted snapshots: the webview builds the payload and Rust encrypts it
  (`services/inventory/export.rs`). Shipped `wfminv-encrypted-v1` files are data,
  pinned by `tests/fixtures/encrypted-export/old-export.json`. No TypeScript crypto,
  not even in the preview, and native error codes map to `t()` keys.

## IPC

- Contracts are generated into `src/contracts/generated/`; follow
  ../../../docs/architecture.md to change one. Browser previews do not verify
  native registration.
- Never type an event name as a literal: they are generated from Rust. Listen
  through `listenForTauriEvent`.
- Listing and order commands reject with `{ code, message }` as `DesktopCmdError`.
  Branch on `code`, never on message text. The optional `category` and
  `http_status` are set where the error is produced, for diagnostics and feedback.
