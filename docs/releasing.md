# Desktop release policy

This is the operating policy for releasing the TennoWorth desktop app. The
implementation details and exact command live in
[`release-desktop.yml`](../.github/workflows/release-desktop.yml).

## One rule

A desktop release is an intentional, versioned shipment. It is not a side
effect of pushing a commit to GitHub or promoting `develop` to `main`.

When a release is published, it is available to every supported desktop client
immediately. The app checks for it at launch and every 30 minutes while it is
open. It never installs without the user's confirmation, and applies the
selected update after restart.

## What ships independently

The website, live market-data snapshot, scrape pipeline, deployment
configuration, documentation, and CI-only changes deploy through their own
pipelines. They do not require a desktop version bump or desktop release. The
repository's bootstrap pair is different: it is deliberately refreshed during
desktop release preparation so every build carries the same recent fallback.

## When to cut a desktop release

Cut one immediately for a security issue; a crash; a scan, login, listing, or
updater failure; or another defect that materially prevents people using the
desktop product.

For normal user-visible features and fixes, cut a release when a coherent set
of changes is ready. Small changes may be batched into a short release train;
do not hold a finished, valuable fix just to meet an arbitrary calendar date.

Do not cut a desktop release for a change that has no effect on the shipped
desktop app. If a `main` promotion includes both desktop and non-desktop work,
the desktop release contains the complete, tested `main` commit.

## Release procedure

Release builds embed the box's live-data public key from the repository
variable `TENNOWORTH_ARTIFACT_PUBLIC_KEY`, and `release-desktop` refuses to
publish unless the live `market.json` and `history.json` verify under it. If
that step fails, fix the box's signing (`/etc/tennoworth/artifact-signing.key`,
used by `run-scrape.sh`) rather than unsetting the variable.

Before starting, settle what merged pull requests listed as not checked and
blocking the release: the maintainer checks each one or waives it by name for
this version, and the release's pull request says which.

1. Merge the release's reviewed product work into `develop`.
2. Create a release-preparation branch from the latest `develop`. Wait for the
   production scrape to finish, then copy its locked snapshot pair:

   ```bash
   bun scripts/release.ts snapshot
   ```

   The default SSH host is `wfm`; use `--host <host>` when the production box
   has a different SSH name. The command refuses to overwrite local snapshot
   edits, rejects malformed or older-than-24-hour data, and writes the catalog
   before `market.json` so the latter remains the generation anchor.
3. On the same branch, prepare the next SemVer version and changelog entry:

   ```bash
   bun scripts/release.ts prepare <major|minor|patch|X.Y.Z>
   ```

   Every new release is `X.Y.ZZZ`: a three-digit patch from 100 to 999, so
   0.8.7 is followed by 0.8.100. `patch` steps by one within that range (a
   shorter, earlier patch moves to `.100`), `minor` and `major` start at
   `.100`, and after `.999` the next release must be a `minor`. Earlier
   versions remain valid history and compare numerically. `prepare`, the audit
   PR gate when the version advances, and release preflight all refuse a new
   version outside the range.

   Complete the generated release-note scaffold before committing it. Notes
   use the same compact, user-first structure on every desktop release:

   ```markdown
   # 🐧 TennoWorth Desktop X.Y.Z

   TennoWorth Desktop X.Y.Z is ready.

   One short paragraph explaining who benefits and why the release matters.

   ## Changelog (2)

   ### Linux

   - One user-visible change.
   - Another user-visible change.

   ## Updating

   TennoWorth checks for updates automatically. Downloads are available below.
   ```

   Put exactly one contextual emoji in the release title and nowhere else in
   the entry. Use plain category headings. `🐧` fits Linux/Wayland, `🪟` fits
   Windows, `🔒` fits security, and `🎨` fits appearance; choose the single
   symbol that best describes a mixed release. The number in `Changelog (N)`
   must equal its top-level bullet count. The audit PR gate validates the
   contract when the version advances, and release preflight validates it
   again before either platform builds.

   Commit the resulting snapshot diff, version pins, and completed changelog
   entry together. One file may be byte-identical to the previous copy; the
   command still captured and validated the pair. Open the normal
   release-preparation PR into `develop` from a `release/<version>` branch:
   `release-dry-run` then runs the release's own builds on it (the same
   `release-build` workflow, with no secrets and nothing signed or published),
   so the repack, glibc floor, AppImage permission check, OCR model checks,
   the OCR boot on both platforms and the installed-package probes fail on
   the PR rather than on `main`.
4. Promote. Open a production PR from `develop` to `main` and satisfy its
   required checks and approval; promotion additionally requires explicit
   maintainer authorization naming the candidate commit. For a maintainer's
   own production PR, that authorization substitutes for the approval they
   cannot give themselves. The existing administrator bypass permits only
   this reviewed fast-forward path; it does not waive successful required
   checks, resolved review threads, or history protection.
   **A production PR does not make GitHub's merge
   button safe.** Before opening it, require
   `git merge-base --is-ancestor main develop`. If that fails, an earlier
   promotion was never merged back and the fast-forward promotion is
   impossible: merge `main` into `develop`, verify the sync changes no files
   when it carries promotion commits only
   (`git diff <old-develop> <sync-commit>` must be empty), and only then open
   the PR. Once it passes, advance `main` with an explicit non-forced
   `develop:main` push - that records the PR as merged without adding another
   production merge commit. Never use this path to bypass review without
   explicit authorization; the applied rulesets and their bypass scope are in
   [github-rulesets/](github-rulesets/).

   A hotfix is the one case that does not start from `develop`: branch it from
   `main`, merge to `main`, then merge `main` back into `develop` immediately,
   so the next promotion does not have to repair ancestry first.
5. From `main`, run **Actions → release-desktop** with that version and
   `expected_sha` set to the full approved promotion commit. Preflight rejects
   a dispatch whose captured commit differs, even if its version is unchanged.
   Record the run URL and verify its commit before treating it as release evidence.
   The `desktop-release` environment requires the maintainer's approval: the
   run pauses before `sign` and again before `publish`, and each needs an
   approval under **Review deployments**. Check the live protection rules
   rather than assuming them; the environment's name alone grants no
   authorization. The workflow's
   preflight rejects a repository snapshot older than 24 hours, so skipping the
   explicit refresh is visible before either platform starts compiling. It
   also runs `scripts/check-public-endpoints.ts --only market,history
   --attempts 1` against the box: a build carrying the live-data key refuses
   unsigned data, so the live pair must verify under that key, fit the app's
   size limits, and the market snapshot must be within the host check's age.
   For a hotfix while the box cannot scrape, dispatch with
   `allow_stale_market` checked. That one input waives both age limits - the
   live snapshot's and the committed pair's 24 hours - and nothing else: the
   signatures, size limits, shape and future-timestamp checks still apply. A
   limit that was actually exceeded is recorded as a warning and in the run
   summary; with fresh data the input changes nothing and leaves no record.
   The public release notes never mention it, because the app fetches live
   prices at runtime and the bundled pair is only its offline fallback. It is
   off by default. Release preparation takes the same waiver as
   `--allow-stale-market` on `bun scripts/release.ts snapshot` and
   `prepare`; both print a `stale snapshot:` line when they use it.
6. Let the workflow build and sign both packages. Both builds and the signing
   step run the Tauri CLI pinned as `TAURI_CLI` in the workflow, never whatever
   npm serves that day. `bun scripts/release.ts check`, run by preflight and by
   audit's `version-pins`, refuses a pin whose major.minor differs from the
   `tauri` crate in `rust/Cargo.lock`, so a Tauri bump moves the pin in the
   same pull request. The `sign` job verifies both
   signatures against the updater public key in `tauri.conf.json` and stops if
   they do not match, so a signing secret holding a different key than the one
   installed apps trust cannot publish updates they would reject. The private
   key and its password live only in the `desktop-release` environment and in
   the maintainer's offline backups. The same job assembles `SHA256SUMS` and
   signs it with `CHECKSUMS_SIGNING_KEY`, an unencrypted Ed25519 minisign key
   in that environment (`minisign -G -E -W`; minisign 2 makes SLH-DSA keys
   without `-E`, which the runner's minisign cannot use). It stops unless the
   signature verifies under `CHECKSUMS_PUBLIC_KEY`, the key SECURITY.md
   prints, and publish checks it again. The `attest` job then records a
   GitHub build attestation for every file in that list. Publishing does not
   wait for it; if it fails, re-run it within 7 days, while the signed files
   are kept. Before publication, the workflow silently
   installs and probes the final Windows NSIS package and runs the final repacked
   Linux AppImage under the same native probe contract. The Linux build also
   refuses an AppImage whose directories or files other users cannot read and
   execute, because a root mount - firejail's `--appimage`, an app center that
   loop-mounts - cannot run one. Both builds refuse a package whose OCR model
   is not the pinned one, which the probe does not use, and the Linux build
   starts Tesseract from the AppImage's bundled libraries and model. It then
   publishes the immutable `desktop-vX.Y.Z` release and refreshes the
   `desktop-latest` updater feed. Do not replace these steps with a
   hand-created tag or GitHub Release.

   The last step of `publish` announces the release in the project's Discord
   through the project's Discord bot: one embed with the entry's title,
   introduction and categorized changes, and a link to the release page.
   Preflight renders it from the validated entry with
   `bun scripts/release.ts announce --release X.Y.Z --dry-run`, which prints
   the message and sends nothing. An entry too long for Discord's limits keeps
   only each change's bold lead-in, and is cut with a link to the full notes
   only if that is still too long; the message pings no one. The bot token is
   the `DISCORD_BOT_TOKEN` secret of the `desktop-release` environment and the
   channel is the repository variable `DISCORD_RELEASE_CHANNEL`. The bot
   needs View Channel, Send Messages, Embed Links and Read Message History
   there, and Manage Messages to publish to following servers. The step
   skips a release already among the channel's latest 50 messages, publishes
   the post to following servers when the channel is an announcement
   channel, and never fails the release: a failure is a warning in the run
   and its summary. The post can precede the `desktop-latest` refresh by a
   minute, so an app checking in that minute is not yet offered the update.
   To announce again, or announce an earlier release, run
   **Actions → announce-release** from `main` with the version; it needs the
   same environment approval and refuses a release that is not published.
7. Verify the public release assets, the updater manifest and the
   announcement. For an urgent regression, ship a newer hotfix; never mutate a
   published versioned release.

If promotion already advanced `main`, resume delivery verification from the
recorded candidate and run IDs; do not push again or dispatch a duplicate
release. Inspect any existing release and updater state before retrying the
failed workflow job. A new candidate needs its own authorization.

For website delivery, retain the currently deployed bundle and its commit and
checksum before replacing the rolling artifact. `build-web` deploys the site to
Cloudflare and, once that succeeds, signs and publishes `web-latest` in the
same run. The box keeps a
rollback copy that it refreshes only on request (the dashboard's Pull website
job, or `tennoworth-web-pull.service`), unpacks only a bundle whose collector-key
signature verifies, and serves it only if the site route is removed. Verify the new deployed commit, the main page and its assets, and
market-data loading. On a failed or timed-out deployment, report promotion as
complete and deployment as unverified. Recovery must identify a retained known-good
bundle or a reviewed revert/hotfix through the normal promotion path. Do not
reset `main`, assume the rolling asset retains history, or restore an old bundle
without deployment authorization.

Updater checks keep using `desktop-latest/latest.json`, while each platform's
download URL points to its immutable `desktop-vX.Y.Z` release. Supported older
versions can update directly to the latest version. Publishing a newer release
must not remove or replace downloads referenced by a cached update offer.
`desktop-latest` carries only `latest.json`: the rolling binaries that clients
from before immutable URLs downloaded were removed on 2026-11-28. The same day
the downloads of the unsupported 0.3-0.9 releases were removed; their tags,
release pages and notes stay as the record.

## AppImage build tools

The Linux build packs the AppImage with tools held on an `appimage-tools-*`
pre-release of this repository: the type2 runtime, appimagetool, and the
AppRun, linuxdeploy and linuxdeploy AppImage plugin that Tauri's bundler would
otherwise download. `release-build.yml` names the pre-release in
`APPIMAGE_TOOLS` and checks every file against its SHA-256, so the AppImage's
tools change only through a reviewed commit. To move a tool, upload it to a new
`appimage-tools-*` pre-release and change the URL and hashes in one commit; a
Tauri CLI bump must recheck the cache file names the seeding step writes.
Cleanups of old release downloads leave these pre-releases alone: a deleted or
replaced file fails the next build at the download or hash check.

## Bundled Ubuntu libraries

The AppImage also carries the build host's shared libraries: WebKitGTK,
GStreamer, Tesseract, OpenSSL and the rest. `packaging/linux-libs.json` pins an
Ubuntu archive snapshot and the exact version of every package that supplies
one. The Linux build installs those versions from that snapshot, and stops if
the packed AppImage bundles a library from any other package or version.

`audit`'s daily `linux-libs` job fails when Ubuntu publishes a newer security
release of a pinned package. To move the pins, run
`bun scripts/linux-libs.ts update` and open the change from a `deps/` branch, so
`release-dry-run` builds with it. A new bundled library is reported by the
build with its version; add it to the file.

That job does not see fixes Ubuntu publishes only to Ubuntu Pro subscribers.
Tesseract and Leptonica come from `universe` and have such fixes, so check
their upstream advisories by hand.

If snapshot.ubuntu.com is down, the build falls back to the live archive. It
succeeds while every pin is still current there. Otherwise the pins step fails
with "Version ... was not found": retry later or, for an urgent hotfix, revert
the commit that added the pins on the hotfix branch.

## Channels

`desktop-latest` is the stable updater feed and must contain only tested stable
releases. The repository does not yet have a beta feed. Until it does, do not
publish prerelease builds to the stable endpoint.

When beta testing needs to scale beyond maintainers, add a separate signed beta
endpoint and opt-in beta builds. Promote the exact tested commit from beta to
stable; do not turn every `main` push into a stable update.
