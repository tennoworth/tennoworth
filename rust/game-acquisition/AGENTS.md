# game-acquisition/ - process detection, memory scan, DE inventory

Parent rules: [`../AGENTS.md`](../AGENTS.md). This crate never talks to
warframe.market; the DE inventory request is its only network call and is
classified in `wfm-client/tests/send_sites.rs`.

## Cross-platform memory access

`scan_session(pid)` is implemented twice, gated by
`#[cfg(target_os = …)]`:

- **Linux**: parse `/proc/<pid>/maps` → seek+read `/proc/<pid>/mem` in
  chunks with a small overlap so cross-chunk pattern matches don't escape.
  AppImage runs cannot retain file capabilities on their temporary nosuid
  mount, so `ptrace_open_error()` directs them to adjust Yama's ptrace scope.
  A local binary is offered both `setcap cap_sys_ptrace=p` and
  `ptrace_scope=0`, because neither is narrower: the capability is held by one
  binary but can trace any process, root's included, while scope 0 reaches only
  the user's own processes but opens all of them to each other. Scope 3
  disables ptrace even for a capable binary.
- **The grant is permitted-only (`=p`), not `=eip`.** The file's effective
  flag would make the capability effective from `exec`, through the dynamic
  loader and every library constructor, before `main` can lower it. The scan
  raises it itself, so only the permitted flag is needed. A binary still
  carrying an older `=eip` grant keeps working; the startup drop covers it.
- **`CAP_SYS_PTRACE` is effective only around the two opens.** `capability.rs`
  clears it from the effective set (keeping it permitted) first thing in the
  desktop's `main`, before any thread exists, and `PtraceRaised` raises it on
  the scanning thread for the `/proc/<pid>/maps` and `/proc/<pid>/mem` opens
  only; the kernel checks access at open. Capability sets are per thread, so a
  new early thread or a scan moved across threads breaks this. It stops code
  running in the app from using the capability by accident, not code injected
  into it, which can raise a permitted capability again - and GTK still loads
  modules named in the user's own `settings.ini` under a file capability. In
  secure-execution mode startup also removes the module-loading variables
  listed in `MODULE_LOADING_VARS`, each checked against its library's source.
  Without a permitted capability all of this is a silent no-op.
- **Windows**: `VirtualQueryEx` to walk regions, `ReadProcessMemory`
  to read, filtering on `MEM_COMMIT` and excluding `PAGE_NOACCESS` /
  `PAGE_GUARD`. No elevation needed if running as the user that
  launched WF.

`check_access(pid)` makes the same opens without a walk (the two `/proc`
files on Linux, `OpenProcess` on Windows). The desktop's automatic scan uses
it to show a refused grant while it waits for the game to load the inventory,
since a walk before that finds no credentials.

- `setcap` grants are wiped whenever the binary is replaced, so every rebuild
  removes `cap_sys_ptrace`; say so in any run instructions.
- Linux `/proc/<pid>/comm` truncates at 15 chars (`Warframe.x64.ex`); match the
  prefix in `matches_warframe()`.

## DE inventory request

`inventory.rs` sends `User-Agent: Warframe/<build>` to
`api.warframe.com/api/inventory.php`. This is a deliberate exception to the
project's descriptive user agent, which `wfm-client` owns and applies to
warframe.market: the request imitates the game's own. It has been this way
since the first tracked revision, and neither the code nor the history records
why, so whether it should stay is an open policy question for the maintainer,
not a settled rule. Do not change it without a running game to verify the scan.

Patterns scanned (`regex::bytes::Regex`):
- `accountId=([0-9a-fA-F]{24})&nonce=([0-9]{6,})` - session creds from a
  request URL; preferred when present
- `"BuildLabel":"([0-9.]+)/[A-Za-z0-9]+` - game build → appVersion
- `&ct=([A-Z]{2,4})\b` - platform tag

Since build 2026.12.11.09.19 the request URL is in memory only around the
game's own inventory request, so the scan falls back to the login data the
game keeps all session: each `"Nonce"` is paired with the `"id"` of the same
JSON object (it comes after the nonce there), found by walking that object
both ways and skipping nested ones, so another object's `"id"` is never
paired. `"CrossSaveOriginalAccountId"` is used only when that object has no
`"id"`: it differs from `id` on a cross-save account, and the inventory
request then refuses it with a message naming the login data. `"ClientType"`
stands in for a missing `ct`. These are built in; the definitions override
replaces only the three patterns above, and the chunk overlap must cover the walk
window on both sides of a nonce.

The scanned values are session secrets: see "The app never prints secrets" in
[`../AGENTS.md`](../AGENTS.md).
