# scripts/ - release, CSP, probe, and deployment tools

Run TypeScript tools with Bun from the repository root. Script tests are
`scripts/*.test.ts`, run with `bun test`; `tests/` holds only the shared
fixtures. Use ../CONTRIBUTING.md for required checks and ../docs/releasing.md
for release preparation.

- `release.ts` (+ `release/`) - release preparation, snapshot validation,
  bundled app notes, the Tauri CLI pin (`release/tauri-cli.ts`) and the
  Discord release announcement (`release/announce.ts` renders it,
  `.github/actions/announce-release/deliver.mjs` posts it); keep its
  contracts covered by `release.test.ts`.
- `deploy-layout.test.ts` covers ../deploy/: `install-pipeline.sh`,
  `setup-container.sh`, `install-services.sh`, the box scripts in `bin/`, the units in `systemd/` and
  the Caddy config in `caddy/`. Those must preserve live data. On the host it
  lives under `/srv/wfm/data`, never in the checkout (../docs/architecture.md,
  "Data and failure boundaries").
- `sync-csp.ts` - generates every Content-Security-Policy copy. The copies, the
  directives and the desktop variant are documented once, in
  ../frontend/AGENTS.md; read that before changing anything here.
- `build-icons.ts` - generates the favicon, desktop icon SVGs and App icon
  colour variants from one drawing of the mark; `--check` runs in the frontend
  prebuild. `--raster` (`bun run icons` from `frontend/`) also rewrites the
  PNG/ICO/ICNS set and needs `rsvg-convert` and ImageMagick 7; CI cannot
  rasterise, so commit those files with their SVGs.
- `flaky-tests.ts` - lists the browser tests that passed only on Playwright's
  CI retry, as warnings and in the `responsive` job summary.
- `lib/repo.ts` - the repository root, `read`, `fail` and the git-index reader
  the scripts share. Import them rather than working out the root again; a test
  that copies a script into a scratch tree copies `lib/` with it.
- `build-domain-wasm.ts` - compiles market-domain to wasm for the frontend
  (`bun run build:web-domain`); the frontend's dev, build, test and desktop
  build run it first.
- `check-announcements.ts` - validates `frontend/public/announcements.json`
  against the shared limits fixture in the frontend prebuild.
- `check-admin-build.ts` - after a build, refuses the publisher UI in `dist`
  or `dist-desktop` and a website-only public file in the desktop build.
- `dev-desktop.ts` - runs the desktop app as the separate `app.tennoworth.dev`
  identity with its webview on the Vite dev server (CONTRIBUTING, "Native
  desktop development"). Vite's `desktop-dev-policy` plugin gives that page
  the desktop CSP from `tauri.conf.json`; `dev-desktop.test.ts` keeps the
  identity apart from every shipped one.
- `devctl.ts` - drives a running dev build through the control socket in
  `tennoworth-desktop/src/shell/devctl.rs` (feature `dev-harness`, refused in
  release builds by `tennoworth-desktop/src/main.rs`), as a CLI or, with `mcp`, as stdio tools.
  `devctl.test.ts` covers the client and the tool protocol. The socket
  module also compiles under `cfg(test)`, so the ordinary Rust tests and lints
  check its request handling; no CI job builds with the feature, so the
  `start` call in `startup.rs` and the release refusal are checked only by
  running the dev script.
- `probe-smoke-linux.sh` - builds and runs the desktop probe (or a packaged
  AppImage with `--artifact`) under its own X display and D-Bus session;
  `probe-readiness.test.ts` runs the probe's page script against fixtures.
- `cloudflare-web.test.ts` - holds ../deploy/cloudflare-web and the Caddy site
  to the same headers and routes.
- `third-party-notices.ts` - writes the licence notices the desktop installers
  ship (crates through cargo-about and `../rust/about.toml`, the native
  libraries each platform bundles with a source offer for the Debian ones, and
  the AppImage runtime). A bundled library without a notice or a source to
  offer fails the release. A new crate licence is accepted in `about.toml`
  after reading it; `cargo-audit` in `audit.yml` fails until then.
- `linux-libs.ts` - pins the Ubuntu libraries the AppImage bundles
  (`../packaging/linux-libs.json`), checks the packed AppImage against the
  pins, and reports newer Ubuntu security releases daily from `audit.yml`.
- `check-probe-report.ts` - the gate for the TENNOWORTH_PROBE smoke run
  (ui-smoke.yml) in the real system webview; the assertions are the script.
- `check-public-endpoints.ts` - checks the live update path, the live
  release's signed `SHA256SUMS` and `.minisig`, and signed data
  (`public-endpoints.yml`; the release preflight runs its `market` and
  `history` checks once). It sends only GET requests, never to a collector,
  and runs nothing it downloads. Its checksum key is pinned to the release
  workflow's public key; its test keeps them equal. Its age limits are read
  from `../deploy/bin/host-check.sh`, and its test compares its size limits
  with the desktop's source, so change them there.
- `check-public-surface.ts` - the publication gate stated in ../AGENTS.md. It
  reads the git index only, so it needs no install and runs on docs-only changes.
- `check-command-callers.ts` - fails when a command the desktop registers in
  `generate_handler!` has no caller in `frontend/src` (outside the dev preview
  and tests) or the probe. Its test runs in `instruction-check`, on every
  change, because a frontend-only diff never starts the Rust jobs. The
  handler, `tennoworth-desktop/build.rs` and capability lists stay in
  `tennoworth-desktop/tests/command_acl.rs`.
- `check-report-prices.ts` - fails when a client file outside its list reads
  the prices players reported (docs/price-reports.md). Its test runs in
  `instruction-check`, on every change, because a frontend-only diff never
  starts the Rust jobs and a Rust-only one may skip the frontend's.
- `check-attribution.ts` - refuses tool co-author trailers, generated-with
  lines and assistant links in a pull request's commit messages and body
  (`attribution-check` in audit.yml). `pr-metadata.yml` runs it again with
  `--body` when the description is edited. Both read the body from GitHub,
  because a re-run job keeps the event it started with. Locally:
  `bun scripts/check-attribution.ts github/develop..HEAD`.
- `gate-lock.ts` - runs a command once it holds a slot of the machine-wide
  lock in the user's cache directory (rule in ../AGENTS.md); the frontend's
  Playwright scripts call it themselves. A slot is an atomic directory with an
  owner file; a waiter takes over one whose owner on this host has died, never
  one held from another host, and `--clear <n>` frees one by hand. Commands
  run without a shell and inherit `TENNOWORTH_GATE_HELD`, so nested gated steps
  do not deadlock. `TENNOWORTH_GATE_SLOTS` raises the limit on a large machine.
- `check-pr-metadata.ts` - refuses a maintainer pull request without an
  assignee, exactly one type label, an area label (documentation may have
  none) and a `Desktop X.Y.Z` milestone (`pr-metadata.yml`). Pull requests
  from forks pass, and Dependabot's pass without the milestone; the labels are
  listed in ../CONTRIBUTING.md.
- `check-ui-evidence.ts` - refuses a ready pull request into `develop` that
  changes a component or stylesheet players see without images in its body or
  comments, or a `No images: <reason>` line (`pr-metadata.yml`). A comment starts
  no run, so it is re-run after the images are posted. It and `--body` above read
  GitHub through `lib/pull-request.ts`.
- `githooks/pre-push` - the opt-in hook ../CONTRIBUTING.md describes; keep
  it to checks that take seconds and need nothing the checkout may lack.
- `ci-filters.test.ts` - holds the workflows' shape: the path filters, which
  it runs through `classify-changes`' decision step for sample diffs, the
  schedules, the Bun pin, and that minisign and the Tauri Linux packages are
  installed only through the composite actions ../docs/ci.md lists. A new
  workflow step that needs either uses those actions instead of `apt-get`. It
  also holds that every check `develop` requires runs on the merge queue, and
  that no pull-request or queue run saves a build cache.

## Maintaining the instruction files

The `AGENTS.md` files are tracked project policy with one owner per rule: a
file links to the owner instead of restating it. `check-agent-instructions.ts`
verifies their relative links resolve and that every tracked `*/AGENTS.md` is
reachable from the root router, and that a backticked source path (`<crate>/src/<file>.rs`)
still names a tracked file - a shorthand suffix counts, a bare name shared by
several files must have one under the naming file's directory, each word of a
command span is checked, and data files no checkout has are listed in its
`RUNTIME_NAMES`. It reads the git index, so stage a new file before checking
it. CI runs it as `instruction-check` on every event, because renaming code
alone can break it.

Machine-specific detail goes in the gitignored `AGENTS.local.md`, copied from
../AGENTS.local.md.example; each clone, including the Windows build host, keeps
its own. Keep any tool's provider configuration a thin adapter that points at
these files: no project rules in a tool's private memory, no unused provider
directories, and no reliance on automatic discovery. After changing skills in
the maintainer home or a local adapter, run
`bun scripts/check-agent-instructions.ts --local`, which checks skill
frontmatter and links, adapter targets on disk, and - when the maintainer home
has it - the semantics of `knowledge/` through
`.planning/tools/knowledge-lint.ts` (missing or unlisted notes, dead links,
frontmatter, unresolved `[[slugs]]` fail; orphans and stale markers warn).
