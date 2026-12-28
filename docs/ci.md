# CI and the Rust toolkit

This document owns the workflow inventory, the cache policy, and which Rust
toolkit practices were adopted or measured and rejected. Required checks and
when they apply are in [CONTRIBUTING.md](../CONTRIBUTING.md); the applied
repository rulesets are in [github-rulesets/](github-rulesets/).

## Workflows

`.github/workflows/` holds the release and verification workflows:
`pr-metadata` (on every pull request event that changes its metadata or
description, for the metadata, tool attribution and the images a visible change
needs; not a required check; see
[CONTRIBUTING.md](../CONTRIBUTING.md#submit-a-pull-request)),
`release-desktop` (manual dispatch bound to an approved commit; its two builds
are the reusable `release-build`, which `release-dry-run` also runs, unsigned
and unpublished, on pull requests from `release/`, `deps/` and Dependabot's
Cargo and Actions branches; creates the
immutable `desktop-v*` tag during publication, then announces the release in
the project's Discord), the manual `announce-release` (re-announces a published
release, for a backfill or after a failed announcement), `build-web`,
`build-usage`, `build-reports`, `build-feedback` and `build-diagnostics` (thin callers of the shared
`collector-build`), the manual `build-publisher`, `audit` (which also runs only `cargo-audit`,
`bun-audit` and `linux-libs` on a daily schedule, so a new advisory shows on `develop` before it
reaches a pull request), `ui-smoke` (the Windows and Linux desktop probes,
and `windows-rust`: Clippy with `-D warnings` and the unit tests of
`atomic-file`, `game-acquisition`, `wfm-trading` and `tennoworth-desktop` on
Windows, the only run of their `cfg(windows)` code; its `windows_rust` filter
lists the crates it compiles and the files their tests read, and it builds
with line tables only, which a failing test's file:line needs, instead of full
debug info, which nothing in the job reads; the intent is a smaller cache, an
effect not yet measured), the weekly
`republish-rolling` (which re-dispatches `build-web`, `build-usage`,
`build-reports`, `build-feedback` and `build-diagnostics`), the hourly `refresh-web` (which dispatches `build-web` on
`main` when the box serves a newer market snapshot than the published pages
were prerendered from), the weekly `de-endpoints` (the live Digital Extremes
export check, kept out of `audit` so an outage is visible without reddening
the run that seeds the default-branch caches), `public-endpoints` (every half
hour, a read-only check from outside of the update manifest, its downloads,
the live release's signed checksum list and the signed data; GitHub can delay
or stop scheduled runs, so it is not a guaranteed uptime monitor), and the on-demand
`ocr-windows-test` and `publish-wfm-policy`. Shared composite actions live in
`.github/actions/`, which the workflows above call into: `setup-rust`,
`setup-windows-ocr`, `stage-tessdata`, `setup-tauri-linux` (the Tauri Linux
`-dev` packages, plus a job's `extras` and, on `ubuntu-26.04`, the `llvm`
switch that points bindgen at one LLVM release), `setup-minisign` (these
two install through `apt-install`, which retries the update and install
together up to three times, 15 s then 30 s apart, because `apt-get update`
exits 0 when an index fails to download, and writes the Ubuntu archive source
with a warning when a VM boots without one, which no retry can fix), `sign-with-collector-key` (the box's
collector key, for the collector binaries and the web rollback bundle),
`publish-rolling-release`, `announce-release` (posts the Discord message the
release script rendered, once, with the runner's Node, since the job that runs
it may install nothing) and `classify-changes`. The last runs in the `changes` job of `audit`,
`ui-smoke`, `build-web` and `collector-build`: it reports which path filters apply as one
JSON object. In `audit` and `ui-smoke` (`unlisted: run-all`) a changed path
no filter lists, or an empty diff, makes every filter apply, because their
required gates count skipped jobs as passing; the publishers compare the
pushed range (`pushed-range: 'true'`) and publish when there is no previous
tree. In `audit` and `ui-smoke`, `comment-only: 'true'` also builds and runs the
`comment-only` binary from `rust/comment-only` against the pull request's or
merge group's base and head; when every modified file is comment-only it stands
every filter down,
leaving the always-on `instruction-check` (instruction files, public surface,
command callers and readers of reported prices) and `attribution-check`, and the
required gates. The detector is fail-closed: added, deleted, renamed or mode-changed
files, binaries, unsupported file types, changes inside raw strings or
heredocs (which are data), and changes to Rust doc comments (which the compiler
and the generated TypeScript bindings read), tool directive lines or licence
notices keep the normal filters. So does a tree that fails
`cargo fmt --all --check`, which reads comment layout. It is syntactic: a test
that searches raw source, comments included, is skipped, so a comment that
such a test would match still needs the normal run. A job installs
minisign, Caddy or the Tauri packages only through these (`deploy-validation`
installs Caddy with `apt-install` itself); `ci-filters.test.ts` fails on a
direct `apt` or `apt-get install` of any of them. The host-only scrape pipeline has no workflow: it is
deployed directly by
[`deploy/install-pipeline.sh`](../deploy/install-pipeline.sh), which is
its only installer.

`audit` and `ui-smoke` also run on `merge_group`, the `develop` merge queue's
test of a group of pull requests on the current tip
([github-rulesets/](github-rulesets/README.md)). There the pinned paths-filter
diffs the group's base and head itself, so the same filters apply, and
`rust/comment-only` compares the group's base and head trees the same way; no build cache (Rust, vcpkg, Playwright) is saved: like a pull request's,
a queue run's caches are scoped to a temporary ref no other run can read.
setup-bun's own small binary cache still saves on a miss in any event.

Dependabot (`.github/dependabot.yml`) opens weekly version updates for Cargo,
Bun and the pinned actions, a week after a version is published: minor and
patch updates grouped, the Tauri set together, other majors one by one. Its
security updates come from the repository's Dependabot alerts, skip that wait,
and do not cover Bun, which the daily `bun-audit` watches. Four pins are moved
by hand. `windows` and `webview2-com` follow the versions Tauri requires,
because Tauri hands over their types; the newest breaks the Windows build.
`windows-sys` follows the version most of the tree accepts: raising ours alone
makes Cargo resolve the others down to releases as old as 0.52. Dependabot
opens no security updates for these three either; `cargo-audit` still reports
them. The fourth is `dtolnay/rust-toolchain`, whose `stable` branch is
rewritten upstream.

A newer push to a pull request cancels its running `audit` and `ui-smoke`.
Every other run has its own concurrency group, because the merge queue and the
cache seeds must finish.

A job that compiles anything holds a read-only token. Workflows that publish
build in a `contents: read` job, pass the result on as an artifact, and
publish from a separate job that checks out only `.github/actions` and
compiles nothing. `deploy-layout.test.ts` checks every workflow for this,
counting a called workflow's job without its own permissions as able to write.
`build-web` deploys the same way: only its `deploy` job, which unpacks the
built bundle and installs Wrangler, can read the Cloudflare token.

## Toolkit decisions

Recommendations from
[My 2026 Rust Toolkit](https://www.namtao.com/rust-toolkit-2026/), adopted or
measured and rejected.

### Adopted

| Lesson | Where it landed |
|---|---|
| Deny-panics Clippy policy | `rust/Cargo.toml` `[workspace.lints.clippy]`, `rust/clippy.toml`, and the `cargo-clippy` job feeding `audit-gate` |
| Deny-dead-code policy | `rust/Cargo.toml` `[workspace.lints.rust]`; the platform boundary is declared at each definition rather than left as a warning on the other platform |
| Local, reasoned lint exceptions | Sites unreachable by construction carry `#[allow(<lint>, reason = "...")]` beside the invariant |
| `cargo shear` | Local dead-dependency sweep; the Rust counterpart to `knip` |
| `cargo nextest` | Faster local test runner; `cargo test` remains the CI command |
| `cargo info` before `cargo add` | Dependency review checks license, Rust floor, and feature surface before adoption |
| Bacon | Optional local Clippy loop; fix the first compiler diagnostic first |

## Local verification

Run one ordinary workspace test pass from `rust/`:

```sh
cargo nextest run --workspace
cargo test --workspace --doc
```

Nextest does not run doctests; the second command is required. When nextest
is unavailable, use `cargo test --workspace` instead of both commands.
CI continues to use Cargo's test runner. Keep Clippy, `cargo shear`,
`cargo audit --deny warnings`, the selected ignored OCR regression and real
application probes as separate checks. The ordinary workspace pass includes
the scraper's fixtures against Cargo's freshly built binary.

For the selected capture regression:

```sh
cargo test -p tennoworth-desktop real_three_reward_capture_survives_common_display_shapes -- --ignored
```

Use one absolute, task-specific `CARGO_TARGET_DIR` and `TMPDIR` on the home
filesystem throughout an isolated task, including subsequent revisions.
Never share writable build directories between concurrent tasks. `/tmp` may
be a small tmpfs; linker outputs and test temporary files can exhaust it.
Build `frontend/dist-desktop` before plain Cargo desktop builds. The Linux
probe script rebuilds it and honors `CARGO_TARGET_DIR` directly; no target
symlink is needed. After the final check, clean that exact Cargo target,
remove that task's temporary directory, and verify `du`, `df` and `git status`.
Do not run another build after cleanup.

## Desktop CI caches

Windows release, smoke and OCR installer jobs use `setup-windows-ocr` with
`x64-windows-static-md`. Its files cache is keyed on the hosted vcpkg
revision, the MSVC toolset and the Windows SDK, and falls back to an archive
from the same revision and then any revision; `vcpkg install` validates every
restored package's ABI hash and rebuilds what no longer matches, and the
archive is pruned to the installed packages before it is saved. The action's
`compatibility-key` output, which the Windows Rust groups below are keyed on,
is the toolset, the SDK and a digest of the installed packages' ABI hashes,
with no fallback. Model downloads retain their checksums in each workflow, as
do the AppImage build tools (see releasing.md).

Rust caches retain compiler, manifest, lockfile and environment hashing and
exclude workspace crates. The pinned rust-cache action ignores `key` when
`shared-key` is set, so compatibility identities are part of `shared-key` itself.
Windows release and smoke share a release-profile
group keyed by the native compatibility identity; `windows-rust` has its own
debug group under the same identity, seeded by `ui-smoke`'s daily cron. No
full-debug archive has been measured under the same keys, so the size effect of
its line tables is unknown. OCR
installers have their own groups. Linux Ubuntu 24.04 release and smoke debug groups
are separate, with runner image identity included. Preflight and audit jobs
keep their existing job-specific caches, except `cargo-audit` and
`cargo-shear`, which install checksum-verified prebuilt binaries through a
pinned `taiki-e/install-action` and keep no Rust cache.

The default branch (`develop`) is the only scope a pull request can restore from
beyond its own merge ref, so it must be seeded by a non-PR run. Two triggers do
that: the daily smoke and weekly audit crons, and a `push` trigger on `develop` filtered to
the files that rotate a cached key (Cargo manifests and lockfiles,
`frontend/bun.lock`, and the setup actions themselves). The weekly cron alone
proved insufficient - see "Cache scope fix" below. Because that push trigger
leaves out crate source, a develop push that changes only Rust code runs
neither `probe-smoke` nor `windows-rust`: two pull requests that each passed
on Windows can combine into a Windows failure that only the next daily run
reports. A cache a pull request writes
goes to its merge ref and cannot seed anything else, which is also why pull
requests are now restore-only. Feature-branch benchmarks prove restoration
within that branch; after integration, confirm a scheduled, pushed or manually
dispatched run on `develop` saves the shared cache. Production timing is
confirmed at the next authorized release.

For cold/warm measurements, manually dispatch `ui-smoke` or
`ocr-windows-test` twice on the same revision with the same unique
`cache-namespace`, then change the namespace for an invalidation run. The
namespace prefixes both the native archive identity and the downstream
Windows Rust compatibility key. Omit it for ordinary runs. Do not delete
shared caches or dispatch a production release for benchmarking. The OCR
installer workflow no longer has a `pull_request` trigger - its job-level
branch guard had gone dead once that branch merged - so use manual dispatch for
these benchmarks.

Record runner image, Rust version, resolved cache keys, archive sizes,
restore/save durations, vcpkg restored-package counts, build time and total
job time. Check cache retention during ordinary CI activity as well as
consecutive warm runs. A GitHub cache hit alone does not establish package
reuse or current-source compilation.

### Windows cache identity (November 29)

The vcpkg archive and the Windows Rust groups were keyed on the runner image
version, so every image roll rotated both, whatever had changed. Evidence from
the `probe-smoke` logs on the two images either side of the last roll:

| | 20261116.315.1 | 20261123.321.1 |
|---|---|---|
| MSVC toolset (vcpkg's "Compiler found") | 14.52.37025 | 14.52.37025 |
| Windows SDK | unchanged (absent from the image release notes' diff) | |
| Visual Studio | 18.12.12405.243 | 18.12.12412.261 |
| Hosted vcpkg revision | 0df93a05 | 0bd8ac74 |
| Package ABIs | | all 16 differ, `zlib` 1.4 included |

The toolset and SDK did not move, but the vcpkg revision did, and with it
every package ABI vcpkg computes, so no cache key could have avoided that
rebuild. What made it expensive was the wait for a seed: all 19 pull-request
runs from 2026-11-28 12:12 to 2026-11-29 01:09 rebuilt tesseract, 11-18
minutes each, until a `develop` push at 01:45 saved the new archive; the next
nine restored 19 packages in 2-6 s.

So the keys now name what the packages are built from (revision, toolset,
SDK), the restore falls back across revisions because vcpkg's ABI check
decides what is reusable, the Rust groups follow the installed ABIs rather
than the revision, and `ui-smoke`'s cron runs daily instead of weekly, which
caps a cold window at about a day. The action prints all three inputs, so the
next roll's log shows which one moved. Measure it there: the restored and
matched keys, vcpkg's restored-package count and the step times.

### Audit cache experiment (September 9)

Three warm runs with identical application source compared shared test/Clippy
caches against the prior job-specific caches. Combined job seconds were:

| Sample | Separate caches | Shared cache |
|---|---:|---:|
| 1 | 248 | 317 |
| 2 | 251 | 318 |
| 3 | 214 | 189 |
| Mean | 238 | 275 |

Sharing regressed mean combined runner time by 15.6%, exceeding the 10%
rollback threshold. Audit jobs therefore retain their separate keys. In the
first two shared samples, Clippy restored the test job's roughly 1 GB archive
and still compiled its own outputs. Hosted runner image versions were rolling
between `20260831.293.1` and `20260907.300.1`; the experiment kept those keys
separate. The third sample was faster, so the mean does not imply every run
regresses.

Controls: [audit run 34290649818, attempts 2–4](https://github.com/tennoworth/tennoworth/actions/runs/34290649818).
Shared samples: [1](https://github.com/tennoworth/tennoworth/actions/runs/34294765431),
[2](https://github.com/tennoworth/tennoworth/actions/runs/34295140317),
[3](https://github.com/tennoworth/tennoworth/actions/runs/34295564135).

### Cache scope fix (September 13)

Every pull request was compiling cold. `gh cache list` showed no entries on
`refs/heads/develop` at all, while 9.46 GiB of the repository's 11.29 GiB sat on
ephemeral `refs/pull/*/merge` refs that no other run may read. The logs named the
mechanism directly: run 34728226930 logged `No cache found.` in `cargo-test`,
`cargo-clippy`, `cargo-shear` and `cargo-audit`, and run 34603856882's Windows
probe logged `Cache not found for input keys:
vcpkg-Windows-x64-windows-static-md-...-20260907.229.1`, then `Restored 0
package(s)` and `Total install time: 18 min`. The key matched exactly and the
entry existed - on refs a pull request is not allowed to restore from.

The cause was cadence, not configuration. `rust-cache` hashes the Cargo
manifests into its key, `rust/Cargo.lock` changed on September 8, 9 and 11, and
the only writer to develop's scope was a Monday cron. Each dependency merge
rotated every Rust key and left the rest of the week cold: `cargo-test` at 5m54s
against a 2m49s warm run, `cargo-audit` at 3m11s against 0m10s, and the Windows
probe at a 31m31s median against a 9m30s best case. The cron's cache had not so
much been evicted as outrun.

Three changes follow. `setup-rust` now passes `save-if` so pull requests restore
without saving, which stops merge-ref archives from consuming the 10 GB
repository budget and evicting the seeds. `setup-windows-ocr` splits
`actions/cache/restore` from `actions/cache/save` for the same reason, and both
save steps carry `continue-on-error` so losing a save race cannot fail a build.
`audit` and `ui-smoke` now also trigger on pushes to `develop`, restricted to the
files that rotate a cached key, so a new key is seeded within minutes of the
merge that created it rather than the following Monday. On one unchanged commit
the Rust job time went from 12m10s cold to 4m32s warm once the seed existed.

Sharing audit's Rust caches was deliberately not revisited; the September 9
experiment above measured that separately, and this was a different fault.
Publishing the vcpkg archive as a release asset was considered and dropped: the
key already matched, so only the ref was wrong, and the scoping fix addresses
that without new machinery.

### Probe watchdog (September 13)

Two `ui-smoke` failures on September 11 were read as flaky five-minute hangs.
The artifacts said otherwise: the probe had finished, written a `CHECKPOINT`
report carrying `"fatal":"ERR:Installed notes did not open from Settings"`, and
then never printed `PROBE_EXIT`. The product fault was real and `3a8f759` fixed
it, along with the harness fault behind the timeout - the scenario chain's
`.catch` called `probe_report` but never `probe_exit`, so a failing run could
only ever end by being killed.

That left one gap: the chain has no overall deadline. The mount check is the
only timer, so a promise that never settles - the close-to-tray/show round trip,
or a request the harness never answers - keeps the process alive until the
step's five-minute backstop. `run()` now arms a 90 s watchdog that reports and
exits. The value is chosen from evidence rather than taste: the last 18
successful runs finished the probe step in 13-27 s, so 90 s is 3.3x the slowest
observed run and still well inside the backstop. `scripts/probe-readiness.test.ts`
covers it with an unsettled fetch, and that test was confirmed to fail with the
watchdog removed.

`ui-smoke.yml` also now prints the report and the stdout tail when the probe
step fails, and asserts the report whenever the probe ran at all. Previously a
timeout skipped the assertion entirely, so the run's own diagnosis never reached
the log.

### Playwright workers (November 22)

The responsive browser suite was the longest step of `audit`, and `audit`
had become the gate a pull request waits on: `frontend-check` took 15-25
minutes against roughly 10 for `ui-smoke`. Playwright defaults to half the
runner's cores, so GitHub's 4-core Linux runners ran the 426 tests on 2
workers. `playwright.config.ts` now sets 4 in CI.

| | Responsive step | `frontend-check` |
|---|---:|---:|
| 2 workers, last 16 successful PR runs | 690-1062 s, median 843 s | median about 1300 s |
| 4 workers, [run 45028742919](https://github.com/tennoworth/tennoworth/actions/runs/45028742919) attempt 1 | 683 s | 965 s |
| 4 workers, same run, attempt 2 | 607 s | 842 s |

Both samples beat the fastest two-worker run, every test passed, and runner
time fell rather than rose. Two alternatives were measured first and
dropped. Serving the suite a bundled development build instead of the Vite dev
server made page loads 2-3x faster (Chromium 0.14 s against 0.44 s, 54
requests against 324), but most tests failed or timed out against it. Caching
the admin gate's cold publisher build (43 s per run) was not added because the
repository's Actions cache already held 9.86 of its 10 GB.

### Browser suite split (November 29)

The Playwright workers change kept one job, `frontend-check`, and by late
November it was again the gate a pull request waited on once the Windows
probe was warm: 927-1443 s, median 1385 s, over 12 successful pull-request
runs, of which the responsive suite (448 tests, 224 per browser, 4 workers)
took 651-1046 s, median 980 s. The sharding entry this replaces had rejected
a matrix because audit was not the critical path; that premise no longer held.

The job is now `frontend-unit` (install, Vitest, type-check, knip, the public
page and dashboard gates, artifact boundaries) beside `responsive`, a matrix of
one Playwright project per job (`chromium`, `webkit`) with 4 workers each.
The same tests run, and both jobs report into `audit-gate`. Each extra job
repeats about 1.5 minutes of setup and restores the 357 MB browser cache,
which `frontend-unit` alone saves. Expected: about 7-10.5 minutes per
`responsive` job and 6-8 for `frontend-unit`, so audit falls from a median of
about 23 minutes to about 10 and warm `ui-smoke` decides the wait again.
Compare medians over the next six pull-request runs; runner speed varies by
about 1.45x between runs.

## Measured and rejected

- `arithmetic_side_effects`: roughly 31 distinct sites, dominated by index
  counters and deliberate date arithmetic; no useful finding.
- `as_conversions`: roughly 15 sites, mostly date math and bounded conversions.
- Pedantic and nursery groups: too much unrelated churn for the defects they
  exposed here.
- A repository `rust-toolchain.toml`: `channel = "stable"` made rustup sync on
  every Cargo invocation, harming offline and sandboxed builds. CI already
  selects stable explicitly.
- Nightly, criterion, and rayon: no measured product bottleneck justifies them.
- A Nix/devenv-only workflow: it would not serve Windows contributors or the
  native CI runners equally.

## Findings that justified the policy

- `Duration - elapsed` appeared in four pacing paths. Duration subtraction
  panics whenever a request outlives its interval; checked or saturating
  arithmetic now makes that state harmless.
- Error previews sliced UTF-8 strings at arbitrary byte counts. A non-ASCII WFM
  response could therefore turn an HTTP error into a process crash.
- Several collection indexes were only safe because of nearby loop bounds.
  Those now use checked access or carry a narrow invariant where rewriting the
  hot buffer loop would make it less clear.

The retired source-text gate could only count `unwrap()` and `expect()` tokens.
Clippy sees macro expansion, indexing, string boundaries, explicit panics, and
unchecked time arithmetic, so it guards the failure family rather than two
spellings of it.

## Tauri macro exceptions

- `#[tauri::command]` injects `unreachable!()` into async wrappers. Command
  modules allow that lint file-locally with the macro expansion as the reason.
- `generate_context!()` expands to `process::exit` for invalid build context.
  The builder statement in `shell::run` (`shell/startup.rs`) carries the
  narrow exception.
