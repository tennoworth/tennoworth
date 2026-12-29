# orders/ - the account's orders

Parent rules: [`../../../AGENTS.md`](../../../AGENTS.md).

## One controller

`controller.svelte.ts` is owned by the shell. My orders, Gaming Mode's Orders,
Sell's receipts and the fix counts read it; no view fetches orders of its own.

- Every completed holdings read carries the account's orders, and
  `ProtectionController` hands them to `orders.adopt`. Whatever can change a
  listing (a send, a trade, an edit, a new `sessionEpoch`) asks for holdings, not
  for orders, and never adds a refresh of its own.
- `fetch_orders` is only for opening My orders, for Refresh, and for a holdings
  read that could not answer at all.
- `adopt` and a quiet load keep the rows on failure, never call `onchanged`, which
  would start another holdings read, and never open a sign-in. The one exception:
  a view waiting for `adopt` after a session change asks as a load would.
- An answer older than a change made here is never committed.
- Orders the app cannot decode arrive as `unread`; never treat one as "not
  listed".
- A failed read is retried after `PROTECTION_RETRY_MS`, the time native lets a
  failed read stand. Do not add a faster retry.

## Hidden listings

`hidden-listings.svelte.ts` reads the same orders.

- Hiding a listing for the player reports `onhidden` before the request: one that
  timed out may still have hidden it.
- The line trusts only a verdict for the listing as it now stands (`judged`), and
  `recheck` settles both reads before it shows anything. Native answers even
  without evidence, with a null kind, so read `evidence` first.
- Only a failed change is followed by another read, never a failed check.

## Sign-in

- A surface that fetches on mount routes `needs_login` (opens the sign-in dialog)
  and `needs_unlock` (opens the saved sign-in) through `onauthrequired`. The
  controller asks again through `onsession` when `sessionEpoch` changes; the
  surface adds no refetch. Never show `humanError(e)` for those codes.
- It asks once per session. After that it shows the state inline with its own
  Unlock and Sign in: a keyring that never answers would reopen the dialog on
  every visit.
- Gaming Mode's Orders never opens a dialog, which would trap the pad. It tries
  `tryUnlock` quietly once per session, then shows the inline buttons.
