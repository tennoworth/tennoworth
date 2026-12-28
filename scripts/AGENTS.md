# scripts/ - release, CSP, probe, and deployment tools

Run TypeScript tools with Bun from the repository root. Script tests are
`scripts/*.test.ts`, run with `bun test`; `tests/` holds only the shared
fixtures. Use ../CONTRIBUTING.md for required checks and ../docs/releasing.md
for release preparation.

A script's header says what it does and how to run it. What the headers do not
say:

- `deploy-layout.test.ts` covers ../deploy/, whose scripts must preserve live
  data. On the host it lives under `/srv/wfm/data`, never in the checkout
  (../docs/architecture.md, "Data and failure boundaries").
- `sync-csp.ts` writes every Content-Security-Policy copy; read "CSP & headers" in
  ../frontend/AGENTS.md before changing it.
- `build-icons.ts --raster`: CI cannot rasterise, so commit the PNG/ICO/ICNS files
  with their SVGs.
- `lib/repo.ts` holds the repository root, `read`, `fail` and the git-index
  reader. Import them; a test that copies a script into a scratch tree copies
  `lib/` with it.
- `devctl.ts` talks to `tennoworth-desktop/src/shell/devctl.rs` (feature
  `dev-harness`). No CI job builds with that feature, so the `start` call in
  `startup.rs` and the release refusal in `tennoworth-desktop/src/main.rs` are
  checked only by running the dev script.
- `third-party-notices.ts`: a bundled library without a notice or a source to
  offer fails the release. Accept a new crate licence in `../rust/about.toml` only
  after reading it.
- `check-public-endpoints.ts` reads its age limits from
  `../deploy/bin/host-check.sh`, and its test compares its size limits and
  checksum key with the app's and the release workflow's: change them there.
- `check-command-callers.ts` and `check-report-prices.ts` run in
  `instruction-check`, on every change, because a frontend-only diff never starts
  the Rust jobs and a Rust-only one may skip the frontend's.
- `check-attribution.ts` and `check-ui-evidence.ts` read the pull request from
  GitHub through `lib/pull-request.ts`, because a re-run job keeps the event it
  started with. A comment starts no run, so `check-ui-evidence` is re-run after
  images are posted. Locally:
  `bun scripts/check-attribution.ts github/develop..HEAD`.
- `githooks/pre-push`: keep it to checks that take seconds and need nothing the
  checkout may lack.
- `ci-filters.test.ts` holds the workflows' shape. A new workflow step that needs
  minisign or the Tauri Linux packages uses the composite actions ../docs/ci.md
  lists, not `apt-get`.

## Maintaining the instruction files

The `AGENTS.md` files are tracked project policy with one owner per rule: a
file links to the owner instead of restating it. Keep a line only if someone
would get it wrong without it. A rule a test or script enforces, or a
description of what the code does, does not belong here: delete the prose when
the check lands. `check-agent-instructions.ts` verifies links, reachability and
named source paths (data files no checkout has are listed in its
`RUNTIME_NAMES`). It reads the git index, so stage a new file before checking it.

Machine-specific detail goes in the gitignored `AGENTS.local.md`, copied from
../AGENTS.local.md.example; each clone, including the Windows build host, keeps
its own. Keep any tool's provider configuration a thin adapter that points at
these files: no project rules in a tool's private memory, no unused provider
directories, and no reliance on automatic discovery. After changing skills in
the maintainer home or a local adapter, run
`bun scripts/check-agent-instructions.ts --local`, which also lints
`knowledge/`.
