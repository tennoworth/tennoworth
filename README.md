# TennoWorth

**A Warframe inventory dashboard for Windows, Linux and Steam Deck, built around one decision: what is worth selling now?**

TennoWorth joins the inventory for your current Warframe session with
warframe.market prices, Digital Extremes drop tables, vault rotations, usage
history, and world-state data. It then turns that data into sell priorities,
set-completion plays, relic expected value, Riven context, and listing health.

- **Use the market browser:** [tennoworth.app](https://tennoworth.app) - search,
  prices, volume, trends, vault status, Baro, and market context in a static web
  app. No account or install.
- **Use your own inventory:** install the desktop app from the
  [latest release](https://github.com/tennoworth/tennoworth/releases/latest).
  The inventory scan and account-specific tools are desktop-only.
- **Ask, report and talk prices:** join the
  [TennoWorth Discord](https://discord.gg/rTEsjdk8hy). Bugs still go to
  [GitHub issues](https://github.com/tennoworth/tennoworth/issues/new/choose).

> [!WARNING]
> TennoWorth reads the running game's memory. It never writes to the game,
> injects code, or automates gameplay, but Digital Extremes has not formally
> approved this category of third-party tool. Ban safety cannot be guaranteed.
> Read [Security and trust](#security-and-trust) before using the scan.

## What it does

### Decide what to sell

- Ranks owned items by priority, based on price, likely sell-through, and a
  bounded DE usage signal. The displayed stack value is what the sellable
  copies would likely sell for, the same value every page uses, without that
  weighting.
- Separates low asks, top buys, 48-hour volume, 7- and 90-day movement, vault
  state, ducat value, owned count, and reserved copies instead of collapsing
  them into one unexplained number.
- Provides focused views for spare mods and Arcanes, ducat fodder, movers,
  sets, sell-or-wait timing, and vaulted or soon-to-vault items.
- Compares scans so newly acquired and recently removed sellables are visible.
- Protects per-item quantities and the components of a pinned set goal across
  selling recommendations and ducat planning, alongside the global keep-copy
  setting. Existing listings remain unchanged until reviewed.

### Find the better play

- **Set picks:** identifies complete and nearly complete Prime sets, prices the
  missing parts, compares the assembled set with its individual parts, and can
  compare building a missing component with buying it.
- **Relic planner:** ranks owned relics by expected platinum per solo crack,
  compares intact sale value, and shows the value added by each refinement.
- **Rivens:** shows scanned stats, rank, rerolls, current disposition and its
  movement, DE's weekly price band, the splices each riven qualifies for, live
  buyout comparables for rolls with the same positive stats, and offer math
  that accounts for a locked trait.
- **Market timing:** combines Prime release/vault/Resurgence history, annual
  usage changes, current events, Baro's schedule and inventory, and trader
  rotations. Advice remains advice; TennoWorth does not trade automatically.

### Manage the sale

- Plans a **Trade Session** for Fast Cash, Plat per Trade, Clear Inventory, or
  Max Value within a trade budget and optional platinum target. Complete owned
  sets compete with individual parts without allocating their components twice.
- Compares visible buyers' whole-lot quantity coverage and bid value with your
  listing reference. This uses a top-five sample, not the full order book or a
  guarantee of a sale.
- Reviews existing and proposed warframe.market listings together, with quantity,
  trade-allowance, and changed-order checks before submission. Failed or
  interrupted batches are persisted and can be resumed.
- Shows live orders, quantity mismatches, and listings that have fallen behind
  the current top of book; supports repricing, visibility changes, and removal.
- Watches target prices in the background and sends desktop notifications. A
  live order stream supplies the fast path, with a periodic check as fallback.
- Reads confirmed trades from `EE.log` into a local platinum ledger and, when
  enabled, shrinks or closes the matching listing after a sale. The Ledger also
  shows how listings sent from TennoWorth did over the last 30 days: copies
  sold, how soon, and at what share of the listed price.
- Sets your warframe.market status (Online, Online in game, or Invisible) from
  the status strip, Settings, or the tray, and can keep it for a while or let
  it follow the game. The app goes invisible when you quit or sign out.
- Keeps a persistent notification inbox for completed trades, price watches,
  Baro reminders, relevant events, and daily sell opportunities, with category
  controls and optional desktop popups.
- Offers an opt-in relic reward overlay. A bounded local capture is OCR'd after
  a reward event or the default `Ctrl+Shift+O` shortcut, recognizes reward names
  in the game's language (read from `EE.log`, or chosen in Settings; every game
  language except Thai), and adds platinum, ducats, owned count, and recognition confidence. It does
  not click or choose a reward.

The hosted site exposes the public-data tools and a guided product preview. It
cannot scan inventory, sign in to warframe.market, create listings, watch
prices in the background, or read `EE.log`.

## Install

### Windows

Download `TennoWorth_<version>_x64-setup.exe` from the
[latest GitHub release](https://github.com/tennoworth/tennoworth/releases/latest).
The installer is not code-signed, so Windows SmartScreen may require
**More info → Run anyway** on first launch.

### Linux

Linux is distributed as one self-updating AppImage. It needs glibc 2.39 or
newer: Ubuntu 24.04, Debian 13, Fedora 40, Linux Mint 22 or a later release.
Older systems cannot start it; Settings → Updates shows the glibc your system
has.

Install [`minisign`](https://jedisct1.github.io/minisign/) first if it is
missing (for example `sudo apt install minisign` on Debian/Ubuntu or
`sudo dnf install minisign` on Fedora). On an immutable distro where packages
are not practical, the project publishes standalone binaries, and
[SECURITY.md](SECURITY.md#checking-that-the-checksums-are-ours) explains what
a plain checksum check does and does not prove:

```bash
(
  set -euo pipefail
  command -v minisign >/dev/null || { echo "install minisign first" >&2; exit 1; }
  tag=$(curl -fsSLI -o /dev/null -w '%{url_effective}' https://github.com/tennoworth/tennoworth/releases/latest)
  tag=${tag##*/}
  base="https://github.com/tennoworth/tennoworth/releases/download/$tag"
  curl -fLO "$base/TennoWorth-x86_64.AppImage"
  curl -fLO "$base/SHA256SUMS"
  curl -fLO "$base/SHA256SUMS.minisig"
  minisign -Vm SHA256SUMS -P RWSvRj+QXxibYKqhmmiFYFGeA4UjC8Cxy11bjNHob09jd5lkyokpDKT5 | grep -qxF "Trusted comment: tennoworth-checksums $tag"
  sha256sum --ignore-missing -c SHA256SUMS
  chmod +x TennoWorth-x86_64.AppImage
  ./TennoWorth-x86_64.AppImage
)
```

The `minisign` line verifies the signature and requires its trusted comment to
name the same release tag the downloads came from, proving the checksum list
came from our release workflow (see
[SECURITY.md](SECURITY.md#checking-that-the-checksums-are-ours)). Without that
signature, a `sha256sum` match only catches a corrupt download; it does not
prove the list is ours.

Both builds update themselves. The app checks at launch and every 30 minutes
while it is open, and **Settings → Check for updates** installs a new version
on demand.

The desktop app keeps its data in `tennoworth.db`, in
`~/.local/share/app.tennoworth.desktop/` on Linux and
`%APPDATA%\app.tennoworth.desktop\` on Windows. Before an update changes that
database's format, the app writes a copy beside it named
`tennoworth.db.schema-v<N>.bak`, where `<N>` is the format it had before, and
keeps the three most recent copies. If it cannot write the copy, it leaves the
database unchanged and does not start. To restore a copy, quit TennoWorth from
the tray, move `tennoworth.db`, `tennoworth.db-wal` and `tennoworth.db-shm`
out of the folder, and rename the copy to `tennoworth.db`. Moving the copy
rather than duplicating it lets the next update take a fresh one. TennoWorth
does not open data that a newer version has already changed; it says so and
asks you to update instead.

Linux kernels commonly restrict reading another process even when both belong
to the same user. If the app reports a ptrace permission error, it will include
the detected policy and an actionable command. For a temporary, reboot-scoped
change:

```bash
sudo sysctl kernel.yama.ptrace_scope=0
```

That relaxes same-user ptrace protection system-wide until reboot; do not apply
it without understanding the trade-off. A locally built binary can instead carry
the `cap_sys_ptrace` file capability, which does not work on the AppImage's
`nosuid` mount. It is not the narrower choice: it is held by that one binary,
but it can read any process on the machine, including root's, and code that
gets into the app as you - a GTK module named in your own settings, for
example - can use it. The app keeps the capability inactive except while it
opens the game's memory, which prevents accidental use but not deliberate use.

### Steam Deck

The Steam Deck uses the same Linux AppImage and the same glibc floor.

1. In Desktop Mode, download `TennoWorth-x86_64.AppImage` as shown above and
   make it executable.
2. In Steam, choose **Games → Add a Non-Steam Game to My Library** and pick the
   AppImage. Steam names the shortcut after the file, so rename it to TennoWorth
   in the shortcut's **Properties**.
3. Return to Gaming Mode and start TennoWorth from your library, alongside
   Warframe.

To give the shortcut its library artwork, save these images in Desktop Mode:
the [grid capsule](https://tennoworth.app/steam/library-capsule-600x900.png),
[background](https://tennoworth.app/steam/library-hero-3840x1240.png),
[logo](https://tennoworth.app/steam/library-logo-1280x720.png) and
[icon](https://tennoworth.app/steam/icon-256.png). In Steam, right-click
TennoWorth and choose **Manage → Set custom artwork** for the capsule; on its
library page, right-click the banner at the top to set the background and the
logo. The icon is set in the shortcut's **Properties**.

In Gaming Mode TennoWorth opens a controller layout sized for the Deck's
screen: **Sell now**, **Rewards**, **Orders**, **Watches**, **Ledger** and
**Setup**, with LB and RB moving between them. The View button opens the
selected item's picture and text, with buttons to copy its name. Signing in to warframe.market uses Steam's on-screen
keyboard, and the sign-in window fills the screen. Gaming Mode has no system
keyring, so the saved sign-in is encrypted with a key kept in a file only your
user can read. Gaming Mode shows one app at a time: switch between Warframe and
TennoWorth from the Steam menu. The full desktop layout stays one choice away
in **Setup**, and Desktop Mode behaves like any Linux desktop.

If the scan reports a ptrace permission error, follow the Linux steps above.

### Reward overlay

The optional reward overlay works with Borderless Fullscreen or Windowed mode
on both platforms. Windows and X11 use direct window capture. Wayland capture
currently requires Warframe to run through XWayland; it does not use a capture
portal yet. On supported Wayland compositors, a native layer-shell overlay
displays results above the game, with a desktop-window fallback. Settings
reports capture and presentation backends separately, along with OCR readiness.

## First run

**In the browser:** open [tennoworth.app](https://tennoworth.app/) to browse
market prices and public-data tools. No login or installation is needed.

**In the desktop app:**

1. Start Warframe and continue past its login screen.
2. Open TennoWorth and select **Scan inventory**. No warframe.market login is
   needed to scan your account.
3. Optional: in **Settings → Automatic scan**, switch on scanning on a cadence
   (15, 30 or 60 minutes) and TennoWorth rescans by itself whenever Warframe is
   running - off by default, and never while the game is closed. You choose
   whether a finished scan updates the open app on its own or waits behind
   **Load new scan**.
4. Explore **Estimated opportunities** without signing in. Estimates honor
   your keep-copy and protection rules. Set picks, Relics, Rivens, Baro, and
   market-timing views provide further context for your inventory.
5. Optional: choose **Connect WFM** in the **What I’m keeping** strip to log in or unlock
   warframe.market. This adds current-listing-aware selling quantities, buyer
   comparisons, and listing management. You can then use Trade Session to plan
   a batch and **List on WFM** to review it before submission.

Scan-only estimates use the displayed inventory, including restored backups, and
exclude protected copies. Restored backups require a game scan before listing.
Estimates do not account for current WFM listings. **Check WFM listings** connects or rechecks your session before
listing review becomes available. Listing quantities remain unknown until that
check succeeds; scanning and estimated guidance need no WFM login.

Closing the main window hides the desktop app to the system tray so price
watches and trade detection can continue. Quit it from the tray to stop the
process.

## Security and trust

```text
Warframe process ── read-only memory scan ──► desktop app ──► DE inventory API
Warframe EE.log  ── read-only tail ─────────►      │
reward screen    ── opt-in local capture ───►      │
                                                   ├── local SQLite state
warframe.market ── public market data ───────►      ├── sell/relic/set decisions
DE public data  ── drop tables + world state ►      └── optional WFM orders
                         │
                         └──► static market snapshot ──► tennoworth.app
```

- TennoWorth has no user-account backend or inventory upload service. The
  hosted site is static and never receives inventory. What the desktop app
  shares on its own belongs to one sharing scale, off by default, where each
  level includes the ones before it: a daily
  [installation count](docs/usage-counting.md), anonymous
  [price reports](docs/price-reports.md) of your platinum trades, and
  [codes for what broke](docs/diagnostics-counts.md) in the app. A private
  [feedback inbox](docs/feedback-inbox.md) takes the reports you choose to
  send from the app or the site.
- The desktop scan extracts the session values needed to request inventory
  from Digital Extremes. The resulting inventory, snapshots, settings, watches,
  ledger, protected selling plan, notification history, and pending listing
  plans remain in local application storage. So does the record of listings
  sent from TennoWorth (item, price, quantity and time), which the Ledger reads
  to show how they did. Rows older than 180 days are deleted when another
  listing is recorded; turning the record off in the Ledger deletes it.
- Scanning and public market browsing do not require a warframe.market login.
  Verified selling availability and buyer comparisons do. The bearer token is
  encrypted at rest
  with AES-256-GCM under a random key kept in the operating system keyring, or
  in a file readable only by your user where no keyring is available.
- Reward captures stay in memory unless the user explicitly enables local
  diagnostics, which writes recent captures under the app cache directory.
  Nothing is uploaded automatically. Optional live overlay pricing sends
  resolved item identifiers to warframe.market, not captured frames.
- Market and Digital Extremes data is fetched by the project pipeline and
  published as static JSON; visitors do not scrape upstream services.

The complete threat model, release-checksum instructions, cryptographic
details, and explicit non-promises live in [`SECURITY.md`](SECURITY.md).

## How the repository is organized

`frontend/` is the Svelte app behind the website, the desktop app's window and
its overlay; `rust/` holds the desktop app, the market pipeline and the host
services; `tests/fixtures/` holds the cases both languages are checked against.
The [architecture guide](docs/architecture.md#repository-map) maps every folder
and crate.

## Contributing

Start with [CONTRIBUTING.md](CONTRIBUTING.md) for a working local setup,
contribution tiers, checks, and the pull-request workflow. You can work on the
hosted site and a populated desktop preview without Warframe or credentials.
Speak a language Warframe supports? [Translating](docs/translating.md) shows how
to review the app's text in it, no developer tools needed.

TennoWorth is free, with no ads and no paid features. If you want to help cover
its costs, see [tennoworth.app/support](https://tennoworth.app/support/).

The [architecture guide](docs/architecture.md) explains feature ownership and
allowed dependencies. UI changes follow the [design system](docs/design-system.md)
and its development-only `?styleguide` reference.

## Branches and releases

`develop` is the integration branch. `main` is production and deploys the web
app; production promotion is fast-forward only. Desktop releases are built
from `main` and tagged `desktop-v<version>`. The site, usage collector, price-report
service, feedback inbox, problem-code counter and signed policy use rolling release tags and are not
desktop versions; the host-only scrape pipeline is deployed directly from a reviewed revision.

See [`CHANGELOG.md`](CHANGELOG.md) for desktop release history and
[`docs/releasing.md`](docs/releasing.md) for the release policy and procedure.

Feature-branch Windows OCR installers are tested with the
[`docs/windows-native-testing.md`](docs/windows-native-testing.md); they
use a separate app identity and do not replace production TennoWorth.

## License

[MIT](LICENSE). TennoWorth is a fan project and is not affiliated with Digital
Extremes or warframe.market. [ATTRIBUTIONS.md](ATTRIBUTIONS.md) credits the work
it builds on, including the riven roll guide 44bananas started.
