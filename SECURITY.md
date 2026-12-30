# Security

This document is the honest threat model. It distinguishes what we
actually commit to from what we can't promise.

## Trust boundaries

The product crosses the following trust boundaries:

1. **The web app** (`frontend/`, deployed as static files).
   Client-side informational site; a separate service publishes aggregate desktop usage counts. We see no inventory
   data, no credentials, no visitor analytics. Compromising the static host gives an
   attacker the ability to serve malicious JS to visitors.

2. **The desktop app** (`rust/tennoworth-desktop`, Rust + Tauri,
   distributed via GitHub releases). Runs on the
   user's machine. Reads the game's process memory (Linux: ptrace access to
   the game - the AppImage relies on Yama's `ptrace_scope`, a locally built
   binary can use a `cap_sys_ptrace` file capability instead, see
   README.md#linux; Windows: same-user process access). Neither Linux route
   is strictly narrower: the capability is held by one binary but can trace
   any process, root's included, while `ptrace_scope=0` reaches only the
   user's own processes but lets each of them trace the others. The
   documented grant is permitted-only (`cap_sys_ptrace=p`), and a capable
   binary keeps `CAP_SYS_PTRACE` out of its effective set except while a scan
   opens the game's memory. That stops code running in the app from using it
   by accident; it does not stop code injected into the app, which can raise
   it again, and GTK still loads modules the user's own settings name. Scans are
   performed in-process over Tauri IPC - there is no loopback HTTP server,
   no session token, and the app's webview never receives the WFM JWT, which
   stays in the Rust process and is encrypted at rest (AES-256-GCM under a
   random key kept in the OS keyring, or in a user-only file where no keyring
   answers). Sign-in happens on warframe.market's own page in
   a separate window with no IPC access, so the WFM password never reaches
   the app. The one path that passes a JWT through the webview is the
   paste-token fallback, which sends a token the user copied from their own
   browser to Rust once and clears the field. Each app window may call only
   the commands its capability grants: the reward overlay can read its own
   result and nothing else. Remote scan definitions are installed only when
   signed with the offline WFM policy key. The core logic it drives lives in
   `rust/game-acquisition` and `rust/wfm-trading`.

   Scanning is manual by default. An opt-in **Automatic scan** setting
   (Settings) has the app check, on a user-chosen cadence, whether the game
   process is running and - only then - perform the same read-only scan a
   manual scan performs. Nothing is scanned while the game is closed, the
   cadence is the user's (15/30/60 minutes), and the setting can be switched
   off again at any time. No new data leaves the machine: the automatic scan
   requests the same account inventory from Digital Extremes that the manual
   scan does.

3. **Opt-in collectors** (`rust/tennoworth-collectors`). Separate loopback
   services receive daily usage tokens and anonymous trade-price reports, riven
   sales by weapon and verdict, and roll guide ratings through the public
   proxy. They receive no inventory or account credentials. Their
   unauthenticated inputs are untrusted: random contributor ids do not
   establish independent people. Reported prices remain separate from
   sell-priority scoring. Retention and infrastructure visibility are described
   below.

   A third service of the same crate is a **private feedback inbox**: a
   write-only public route that takes the reports a player reviewed and sent
   from the app or the website. A report can show items the player owns; "A
   report leaves only when you send, post or paste it" below says what it
   holds. Its input is untrusted text and pictures. Nothing on the host decodes
   a picture, the text loses control characters before it is stored, and no
   route reads either back. See [the feedback inbox](docs/feedback-inbox.md)
   for limits, retention and what backups may hold.

   A fourth service is a write-only **problem-code counter**. The desktop app
   sends to it only on the + Diagnostics level, as "Desktop diagnostics" below
   says. It takes closed problem codes, a coarse count, the app version and Windows or Linux,
   and refuses a report with anything else in it. It keeps no report: only
   totals, by day for 14 days and by month for at most 365, and each report's
   one-use token with its day for 14 days. With few people sharing, a day's
   totals can be one player's whole report, and the maintainer could follow a
   version only one player uses over time. See [diagnostics counts](docs/diagnostics-counts.md).

4. **Private announcement publisher** (`rust/tennoworth-publisher`). Its
   separately built dashboard is protected by Cloudflare Access. The API
   verifies signed identity tokens against its configured issuer, audience and
   allowed identities; mutations also require the dashboard Origin. It can
   publish public announcements and request a fixed list of scheduled host
   jobs. It has no player inventory or WFM account access. Compromising an
   authorized publisher identity can change public feed content or request
   those jobs; public feed readers still validate the feed contract.

5. **Our build + release pipeline** (GitHub Actions):
   - `build-web.yml` - on a push to `main` that touches `frontend/` or
     another input of the site, builds the
     static web bundle and publishes it as a rolling `web-latest`
     prerelease asset, signed in a separate job (see below).
   - `audit.yml` - on pull requests and the `develop` merge queue, weekly
     (advisories alone daily), on demand, and on `develop` pushes that
     rotate a CI cache key, routes changes
     through proportional dependency, frontend, Rust, generated-data, and
     deployment checks while keeping one stable required gate.

   The `release-desktop.yml` workflow builds the desktop app (the Windows
   installer and the Linux AppImage) and publishes the versioned release
   and the updater manifest. It is triggered manually from `main` with a version,
   never by a tag: the build jobs publish nothing, and a single job
   verifies the complete artifact set before flipping one draft release
   public. The `desktop-v*` tag is created **by** that workflow at the
   commit it built, so a release tag can only ever name a verified build
   of a `main` commit.

   GitHub does not scrape market data on a schedule. The production box owns
   the three-hour cadence. Before a desktop release, the maintainer copies its
   idle, locked `market.json` + `wfstat-catalog.json` pair into the release
   preparation commit; CI validates the shape and refuses a stale release.

   Production serving is **not** GitHub-hosted: a self-hosted box (an
   unprivileged LXC, reached only through a Cloudflare Tunnel, fronted
   by Caddy) pulls the CI-built web bundle and runs its own scrape
   timer, whose binary and units are installed directly from a reviewed
   revision by `deploy/install-pipeline.sh`. That box is a trust
   boundary the repo's public CI does not cover - compromising it would
   let an attacker serve malicious JS or a stale snapshot to visitors.

   Three Minisign keys narrow what sits between our builds, the box and
   users. Each verifier also checks which artifact a signature was made for
   (a trusted comment, or a payload that must name its purpose), so one
   artifact's signature cannot pass as another's:
   - The offline WFM policy key, which never reaches CI or the box, signs
     the WFM access policy and the remote scan definitions. The public key
     is compiled into release desktops and into the box's `wfm-policy`
     verifier; see [WFM access](docs/wfm-access.md).
   - The collector key, held in the `main`-only `collector-release`
     environment, signs the opt-in collector binaries and the `web-latest`
     bundle in jobs that build nothing. The box installs a collector as root,
     or unpacks the bundle as its rollback copy of the site, only when the
     signature verifies under the public key placed on the box and names that
     artifact; otherwise it keeps what it has and the unit fails. A token that
     can edit release assets cannot produce one, but it can republish an
     older signed build: the signature carries the commit, and the box does
     not refuse an older one.
   - The box signs `market.json` and `history.json` after every scrape with
     its own key. Release desktop builds accept those files only when the
     signature verifies, and keep their cached copy otherwise, so the Worker,
     tunnel or CDN cannot feed the app prices. Release CI refuses to ship a
     build carrying the key while the live pair does not verify under it.
     These files are not signed away from the box, because they are made
     there every three hours, so a compromised box can sign whatever it likes.
     Their prices drive the app's price suggestions and the reference price
     the listing plan checks a slug against, so a compromised box can mislead
     both; it cannot list anything, which happens only from a plan the user
     reviews and starts. Development builds, which carry no key, check
     nothing.

   Everything else the box serves - the site's rollback copy once unpacked,
   `announcements.json`, the other derived data files - rests on the box
   and the delivery path. The scrape binary and the box's `wfm-policy`
   verifier are not downloaded: `deploy/install-pipeline.sh` builds them
   from a reviewed revision and copies them to the box.

## What we commit to

- **Your inventory stays on your machine.** The hosted site has no
  inventory input at all; the desktop app processes inventory locally.
  The site's CSP has **zero third-party origins**. The data network calls include `GET /api/usage/daily`, `GET /market.json`, and
  `GET /wfstat-catalog.json` from our own origin (usage aggregates and static files; the
  item-name catalog used to come from warframestat.us directly, but
  it's baked at build time since 2026-06).
- **The desktop app does not transmit your accountId or nonce.** They
  are scraped from game memory and used as URL parameters in a single
  HTTPS request to `api.warframe.com/api/inventory.php`, then
  discarded.
- **Rust never returns the WFM JWT to the application webview.** The
  sign-in window holds WFM's cookie separately from the application page.
  The paste-token fallback temporarily accepts a user-supplied JWT in the
  application webview, sends it to Rust and clears the input. The persisted
  token is encrypted; listing and order operations return results without it.
- **Relic reward screenshots stay local and ephemeral.** The overlay is off by
  default. After the user enables it, a reward log marker or retry shortcut
  captures the Warframe window (in Steam Gaming Mode through gamescope's
  temporary file, deleted once read or when it arrives too late to use), crops the reward band, and runs
  Tesseract OCR in-process: the bundled English model, or for another game
  language a `tessdata_fast` 4.1.0 model downloaded once from Tesseract's
  release and loaded only when its pinned size and SHA-256 match. That download
  reveals only which language model is fetched. Frames are not saved by default and
  are never uploaded. Explicit local diagnostics retain at most ten runs in the
  app cache after warning that captures may contain player/game information.
  Optional live pricing sends only resolved public item slugs to
  warframe.market; cached prices work offline.
- **A report leaves only when you send, post or paste it.** Send feedback
  takes a picture of TennoWorth's own window, never the desktop or the game,
  only when you start a report. Other players' names (trade partners, buyers,
  sellers, riven owners) are blacked out by default and left out of the
  report's text, and the review shows the exact picture. Items, counts, prices
  and trades are not hidden: they identify no one, and they are what a report
  is about. **Send** makes one HTTPS request from Rust to
  `tennoworth.app/api/feedback/report`, with no cookies, credentials or
  automatic retry, and follows no redirect. It holds what the review showed:
  the type, your note, the ticked facts and app state, the picture, the item,
  a random reference made for that report, and a Discord name if you typed
  one. The app version and system are facts you can untick; the app state that
  goes with Something broke holds them too, unless you untick it. Nothing goes
  before the review has shown it. A picture over the inbox's limit is made
  smaller first. If the inbox still cannot keep it, the report is sent once
  more without the picture, and the app says so. A sent report has no public
  page. The maintainer reads it on the host, or has DeepSeek, an outside AI
  service, summarize it. DeepSeek then receives the type, the picture and all of
  the report's text: your note, the item, the facts and any app state. It does
  not receive a Discord name typed in its own field. DeepSeek keeps its copy
  under its own terms: the deletion times below, or deleting the report here, do
  not remove it. Other AI tools the maintainer uses may work from the summary,
  never from your words or picture. The maintainer never copies your words or
  picture into a public issue without asking you.
  Cloudflare carries the report and ends its encryption, so it could technically
  read the content and it sees your IP address, which the inbox does not store.
  Pictures and Discord names are deleted after 90 days and the rest after 365
  days; a name typed in the note stays as long as the note, and host backups
  can hold copies longer. Quote the report code on Discord to have a report
  deleted. When a send fails, its picture is not kept, or TennoWorth closes
  before the answer, the report is saved under Documents/TennoWorth/reports.
  **Post on GitHub** is public: it opens a prefilled issue in your browser and
  puts the picture on the clipboard for you to paste (adding to an open issue
  puts the report's text there first), and both are also saved in that folder.
  The website's report sheet has the same two choices and never includes a
  picture. To list reports already open about an item, the app reads
  `open-reports.json` from tennoworth.app, sending nothing about you or the
  report.
- **Release binaries are built in public, auditable CI - never on a
  maintainer's machine.** You can read the workflow file, the source
  commit at the tag, and the full build logs for the run that produced
  every asset. What that is *not* is a **reproducible** build: the Rust
  toolchain floats on `stable` and nothing verifies that a rebuild
  produces byte-identical output, so you cannot independently recreate
  an installer and diff it. Auditable, not reproducible - this used to
  say "reproducibly built", which was a stronger promise than the
  pipeline keeps. In-app updater artifacts are signed, and the desktop app
  verifies them against its compiled-in public key.
- **Sharing is one choice, and nothing is shared until you make it.** Settings →
  Privacy & sharing has four levels: Nothing (the default), Daily count,
  + Prices and + Diagnostics. Each includes the ones before it, and each kind
  is described below. The app asks above its views until you answer, at
  most three times, two weeks apart, and once at most if you had already let the
  older price-sharing invitation run out; ignoring the question shares nothing.
  Lowering the level stops what it leaves out before the choice is saved,
  requests in flight included. If the settings refuse the lower level, the app
  keeps it in a file, `sharing-lowered.json`, so a restart stays lowered. If
  that fails too, Settings says that sharing would start again with the app, and
  nothing from the time it was stopped is sent: the app notes no problems
  meanwhile, and after a run that did not close properly it leaves out every
  sale not sent yet or made before the next start. That also happens after a
  crash, a forced shutdown or, on Linux, sometimes signing out of the computer.
  Installs that shared something before the levels existed
  keep exactly that until they pick one. If a level later covers something new,
  the app asks before sending it.
- **The desktop problem history is a file on your machine.** It is on by default.
  When part of the app fails, the app adds an entry to `diagnostics.json` in
  its data directory: the part of the app, a fixed code, the HTTP status if there was
  one, the UTC hour, the app version and a count. If the app crashes, `crash.json` holds
  its schema, the app version, the UTC hour and the source file and line in our own code (or
  `dependency`), never the crash message. The next start moves it into the history. While
  the history is on, `session.marker` holds its schema and the app version until the app closes
  normally. Turning the history off deletes both files; clearing it deletes `crash.json`.
  The operating system can keep crash dumps of its own, and the crash message still goes
  to the app's error output. The app's page reports only which kind of failure
  it had. Entries cannot hold free text, so no error message,
  path, URL, item, player, account or sign-in data is written. The code that
  keeps it has no network access, and the app never sends the file. On the
  Diagnostics level a separate part of the app reads the codes from it and sends
  those, as described under Desktop diagnostics. The diagnostics
  report shows recent entries with a checkbox; they leave the app only in a report that you
  send, open on GitHub, copy or download. Reporting Something broke shows the same
  report and checkbox in place; posting or saving it, or a send that fails, also writes the reviewed
  copy under Documents/TennoWorth/reports, which stays until you delete it. The history keeps at
  most 200 entries. Entries older than 7 days are removed while the history is
  on, or when the app next starts. Settings → Privacy & sharing shows
  the history, clears it, or turns it off, which also deletes it; if deleting
  fails, Settings says so and the app tries again at its next start while the
  saved choice is off.
- **The desktop daily count is opt-in and off by default.** Only after you
  choose a level does Rust send a random token to our first-party
  collector. It records at most one accepted check-in a day; a check-in that
  fails is retried with the same token, up to ten attempts that day. It counts
  installations running that UTC day (including in the tray), not people. No account details, inventory, screenshots, hardware IDs,
  app version, or activity events are included. There are no TennoWorth accounts
  or website visitor analytics. Reading the chart never increments the count.
- **Usage retention is limited.** Tokens contain a date and 256 random bits,
  change daily, and have no permanent installation identifier. The collector
  stores only current-day token hashes, purges them at rollover (or before
  accepting traffic after restart), and retains daily aggregate counts. Backups
  contain aggregates only. A damaged record of the day skips that day's count. Local daily state survives restarts and same-day
  opt-out/opt-in to avoid duplicate counts. Withdrawal stops future requests;
  already-delivered requests and aggregate contributions cannot be recalled.
- **Delivery infrastructure sees IP addresses.** Caddy excludes usage routes
  from access logging and strips identifying headers before proxying. The
  collector does not log bodies, tokens, IP addresses, or request headers.
  Cloudflare terminates HTTPS and may retain operational/security metadata
  under its own policies. This is not a promise of network-level anonymity or
  zero provider retention. Deployment must review the actual Cloudflare and
  tunnel logging settings before enabling collection.

- **Data downloads carry the app version.** Whether or not any sharing is on,
  the desktop app downloads market data, history, announcements, definitions,
  item pictures and item text from tennoworth.app. Those requests name
  TennoWorth and the installed app version in `User-Agent`, with no token or
  installation identifier, and the delivery infrastructure sees that version
  beside the IP address. The daily count and price reports send no app
  version; diagnostics do.

- **Desktop price sharing is opt-in and off by default.** From the + Prices level, Rust
  sends the item, quantity, price, side and UTC day of trades for platinum
  recorded after that moment, under an id that changes every ISO week. Never
  the trading partner, time of day, inventory, game or warframe.market account,
  app version or platform. The service retains raw reports for the current
  and previous ISO week, then folds older weeks into aggregates and deletes
  their raw rows during maintenance. It publishes an item only once five ids reported it that week.
  A riven sale carries the weapon and roll verdict instead of an item, never
  the riven's stats or name, and only for installs whose consent covers riven
  sales. A roll guide rating is sent only when the player clicks, and a
  correction names one stat. See
  [price reports](docs/price-reports.md).

- **Desktop diagnostics are opt-in and off by default.** On the + Diagnostics
  level, Rust sends at most one report per UTC day for each app version, and
  none when nothing went wrong. It holds a contract version, a random token used
  for that report only, the app version, Windows or Linux, and the fixed code of
  each problem with "one", "few" (2 to 9) or "many" (10 or more). It never holds
  an error message, the crash location, the HTTP status, the hour, the part of
  the app, an installation identifier or anything you own. Reports start with
  the first full UTC hour after you choose the level, so earlier history is
  never sent. One that cannot be delivered is kept and dropped after 7 days. Lowering the
  level, clearing the problem history or turning it off discards what is waiting
  and cancels a request in flight. The service adds a report to totals, by day
  for 14 days and by month for at most 365, and keeps no copy, only the token
  for 14 days so that a repeat is not counted twice. With few people sharing, a
  day's totals can be one player's whole report, and the maintainer could follow
  a version only one player uses over time. A delivered report cannot be
  withdrawn, and the totals cannot say how many people had a problem. See
  [diagnostics counts](docs/diagnostics-counts.md).

See [daily installation counts](docs/usage-counting.md) for the data flow,
recovery behaviour, testing exclusions, and known counting limitations.

## What we cannot promise

- **We cannot promise this is ban-safe.** The desktop app reads game
  process memory. Other read-only inventory tools have run for years without
  documented bans, but Digital Extremes has never formally blessed the
  category.
- **We cannot promise warframe.market won't change.** The scraping
  workflow and the listing endpoints depend on undocumented
  community-API behavior.
- **We cannot promise that a malicious clone of our site doesn't
  exist.** Always verify the URL. Don't enter your WFM credentials
  into anything that isn't the published desktop app.

## How to verify a release

Every desktop release with downloads (`desktop-v0.10.100` and later) carries
one `SHA256SUMS` file listing the installer, the AppImage and their updater
signatures. Every release from `desktop-v0.10.112` on carries
`SHA256SUMS.minisig`; a later release without one is not ours. Releases from
`desktop-v0.10.100` through `desktop-v0.10.111` carry only the plain
`SHA256SUMS` list, without a signature; downloads for the unsupported 0.3–0.9
releases were removed, so their pages keep only the notes. Verify the
signature first, then check the download against the authenticated list.

### Checking that the checksums are ours

A checksum only proves the download matches the list next to it. To know
the list itself came from our release workflow, install
[minisign](https://jedisct1.github.io/minisign/) (packages for common systems
and standalone binaries are on its site), then check `SHA256SUMS.minisig`
before the checksums. Download `SHA256SUMS` and `SHA256SUMS.minisig` from the
`desktop-v*` release into the same directory:

```bash
minisign -Vm SHA256SUMS -P RWSvRj+QXxibYKqhmmiFYFGeA4UjC8Cxy11bjNHob09jd5lkyokpDKT5
```

It must print `Signature and comment signature verified` and a trusted
comment naming the release you downloaded, for example
`Trusted comment: tennoworth-checksums desktop-v0.10.112`. A different
key, a different release, or any error means the list is not ours: don't
use it.

The key above is the release checksum key. It is separate from the
updater key compiled into the app, and it is printed here, in the
repository, so that changing it takes a reviewed commit. Take the key
only from this repository (this file or `README.md`, or their history for an
older release), never from a release page: whoever could replace the files
there could replace a key printed beside them.

### Checking where a download was built

From `desktop-v0.10.117` on, GitHub also holds a build attestation for the
installer, the AppImage and their updater signatures: a public record that
this repository's release workflow, running on `main`, produced exactly those
bytes. It can appear shortly after the release does. Check a download with the
[GitHub CLI](https://cli.github.com/) 2.68 or newer, signed in with
`gh auth login`:

```bash
gh attestation verify TennoWorth-x86_64.AppImage \
  --repo tennoworth/tennoworth \
  --signer-workflow tennoworth/tennoworth/.github/workflows/release-desktop.yml \
  --source-ref refs/heads/main
```

Use the installer's file name on Windows. The check does not tell you which
version the file is; the signed list above names it. It uses a different key
from that list, but both cover the output of the same build, so neither can
detect a compromised build.

### Windows

There is one installer, `TennoWorth_<version>_x64-setup.exe`, built in public
CI from the tagged commit. Download it together with `SHA256SUMS` and
`SHA256SUMS.minisig` from the `desktop-v*` release, verify the signed list
above, then check the installer against it. Because `SHA256SUMS` names files
you probably did not download, use `--ignore-missing`, which skips the ones
you do not have instead of reporting them as failures:

```bash
sha256sum --ignore-missing -c SHA256SUMS
```

`SHA256SUMS` is plain `sha256sum` output - the hash, then the filename it
belongs to (a `*` before the name is `sha256sum`'s binary-mode marker, and
`-c` understands it) - so the check works wherever you have `sha256sum` (Git
Bash, WSL, or any Linux shell). In PowerShell with no `sha256sum` available,
compare by eye instead (`Get-FileHash` prints the hash in upper case;
`SHA256SUMS` is lower case - only the hex digits matter):

```powershell
Get-FileHash .\TennoWorth_0.6.1_x64-setup.exe -Algorithm SHA256
Select-String -Path .\SHA256SUMS -Pattern 'x64-setup\.exe'
```

`sha256sum -c` prints `OK` when the file matches. Anything else - a
`FAILED` line, or two hashes that differ - means the file is corrupt or
tampered: delete it and re-download. Don't run a binary that fails this
check.

### Linux

There is one artifact, `TennoWorth-x86_64.AppImage`, built in the same public
CI from the same tagged commit. Download it with `SHA256SUMS` and
`SHA256SUMS.minisig` from the `desktop-v*` release, verify the signed list
above, then check the AppImage against it:

```bash
sha256sum --ignore-missing -c SHA256SUMS
chmod +x TennoWorth-x86_64.AppImage
./TennoWorth-x86_64.AppImage
```

`TennoWorth-x86_64.AppImage.sha256` is still published as a convenience
sidecar for checking the AppImage on its own (`sha256sum -c
TennoWorth-x86_64.AppImage.sha256`). It is plain `sha256sum` output, like
`SHA256SUMS`; it proves only that the AppImage matches that sidecar, not
that the checksum list came from us, so prefer the signed list above when it
is available.

From then on the app updates itself: it fetches the manifest, verifies the new
AppImage's minisign `.sig` against the public key compiled into the running
binary, and replaces itself in place. A download that fails that signature
check is never installed.

(The `.sig` files next to the installers are a different thing: minisign
signatures used by the in-app updater, verified against the public key
compiled into the app. They are not something you check by hand -
`SHA256SUMS` is.)

## How to verify the web app

The production bundle on the deployment is the unmodified output of
`vite build` against the source at the corresponding git commit. To
verify locally:

```bash
git checkout <tag>
cd frontend && bun install --frozen-lockfile && bun run build
diff -r dist/ <deployed dist contents>
```

(`bun.lock` is the source-of-truth lockfile - there is no
`package-lock.json`, so `npm ci` will not work, and an npm-resolved
tree wouldn't reproduce the bun-built `dist/` anyway.)

The web app does not load any third-party scripts. Inspect the
`<head>` of the deployed HTML - the CSP only permits scripts from
the same origin. If you see a `<script src=…>` pointing somewhere
else, the site is compromised.

## Cryptography

The encrypted export feature (**Export…** in the scan menu) uses:

- **PBKDF2-HMAC-SHA256** with **600,000 iterations** (OWASP 2023
  recommendation) for key derivation.
- **AES-256-GCM** for encryption, with a fresh 12-byte IV and 16-byte
  salt per export.
- The envelope is encrypted and decrypted in Rust using the RustCrypto
  `pbkdf2` and `aes-gcm` crates; the same `aes-gcm` crate encrypts the WFM
  sign-in file at rest. The webview only builds the snapshot payload JSON,
  pre-screens the format and shows the result.

Source: `rust/tennoworth-desktop/src/services/inventory/export.rs` (Tauri
commands `encrypt_snapshot` / `decrypt_snapshot`). Passphrases are held in
zeroizing buffers while native code runs; zeroization is best effort - copies
remain in the webview string, the IPC JSON and the serde buffer.

**The desktop app's saved warframe.market sign-in (`wfm-jwt.enc`)** is
encrypted with AES-256-GCM under a random key created for each sign-in.
There is no passphrase. The key is stored in the OS keyring (Secret Service
/ KWallet / GNOME Keyring on Linux, Credential Manager on Windows), where your
login session protects it. Where no keyring answers - Steam Deck Gaming Mode
starts none - the key is kept in `wfm-jwt.key` beside the sign-in file,
readable by your user account only: the protection a browser without a
keyring gives its cookies. Trade-off stated plainly: anything running as your
user can read that file, or ask your unlocked keyring, and use the sign-in to
manage your warframe.market listings - the same reach it has over the
warframe.market cookie in your browser. Logging out removes the sign-in file
and its key. Sign-ins saved by earlier versions under a passphrase open with
the key "remember on this device" kept and are re-encrypted under a fresh
key; without that key they ask you to sign in again.

Source: `rust/wfm-trading/src/auth.rs`,
`rust/tennoworth-desktop/src/services/wfm/session.rs` and
`rust/tennoworth-desktop/src/persistence/keyring_store.rs`.

## Reporting a vulnerability

Report website and desktop vulnerabilities through
[GitHub private vulnerability reporting](https://github.com/tennoworth/tennoworth/security/advisories/new).
Sign in with a GitHub account to use the form. This route keeps reports private
while we investigate and prepare a fix.
The published `/.well-known/security.txt` points to the same reporting form and
policy; review its contact details and renew its `Expires` date before it
expires.

## Out of scope

- **Cheats / botting / automation that affects gameplay.** This tool
  reads inventory data and posts marketplace orders. It does not
  modify the game, automate gameplay, or interact with anti-cheat
  systems. If that's what you're looking for, this is the wrong
  project.
- **Recovering a forgotten passphrase.** An encrypted export uses a
  passphrase you choose; if you forget it, that export is unrecoverable,
  by design - we have no way to assist.
