# AGENTS.md - project overview

Warframe market tool for **Windows + Linux**, equal first-class targets. It
exists to be **measurably the best answer to "what to sell right now"**; a
feature that does not sharpen that answer needs a strong reason. The hosted
site is informational and takes no inventory. The desktop app reads the
inventory locally (PC-only by nature), and its longer-term direction is a
quiet, read-only in-game helper: it observes game events and suggests, and
never injects input.

Detailed rules live in per-domain files. Read the one for the area you are about
to edit **before** you edit it, and update it in the same change that
invalidates it:

- [`rust/AGENTS.md`](rust/AGENTS.md) - Rust workspace: crate boundaries,
  cross-crate invariants, Rust hygiene.
- [`rust/wfm-scrape/AGENTS.md`](rust/wfm-scrape/AGENTS.md) - DE ingest and the
  host market pipeline.
- [`rust/wfm-trading/AGENTS.md`](rust/wfm-trading/AGENTS.md) - authentication,
  order semantics, pending-plan files.
- [`rust/game-acquisition/AGENTS.md`](rust/game-acquisition/AGENTS.md) - process
  detection and the memory scan.
- [`rust/wfm-client/AGENTS.md`](rust/wfm-client/AGENTS.md) - WFM transport:
  headers, user agent, request budgets, retry and backoff.
- [`frontend/AGENTS.md`](frontend/AGENTS.md) - Svelte 5 + Vite frontend
  (desktop, overlay, and informational site).
- [`scripts/AGENTS.md`](scripts/AGENTS.md) - release, CSP, probe and
  deployment tools, and how these instruction files are maintained.

`AGENTS.local.md` is a gitignored, machine-local overlay (host names, paths,
environment quirks). Read it explicitly after the applicable instruction files
when it exists; a worktree reads the main checkout's copy. Never put that kind
of detail in a tracked file.

Maintainer material - knowledge, procedures, plans - lives in the **maintainer
home**: the `.planning/` directory of the main checkout, a local Git repository
of its own that this repository ignores. Its path is `.planning/` under the
first entry of `git worktree list`. Read `knowledge/INDEX.md` there before
maintainer work. When you learn a durable maintainer fact, record it in
`.planning/knowledge/` following `.planning/README.md` (one fact per file,
listed in the index, with a line in `.planning/knowledge/log.md`). Procedures are
`skills/<task>/SKILL.md`; if a requested skill is missing, say so rather than
substituting another. A contributor checkout has no maintainer home, and
nothing here depends on it.

## Required design reference for UI work

Before changing UI markup, styles, layout, or interaction states, read
[`docs/design-system.md`](docs/design-system.md) completely. It governs the
desktop app, hosted site, shared components, and in-game overlay variant; its
rules take precedence over generic design suggestions. Verify affected surfaces
in both themes at narrow, short, and wide sizes, and update the reference and
living styleguide together when extending a pattern. `rust/AGENTS.md` and
`frontend/AGENTS.md` repeat this gate on purpose.

## Repository is the public surface

The GitHub repo carries source, user documentation, packaging recipes and CI -
nothing else. Research, audits, plans, and maintainer or host operations
runbooks live in the maintainer home, never in `docs/` or another tracked path.
A procedure CONTRIBUTING tells a contributor to follow belongs here; a note only
the maintainer needs does not. `bun scripts/check-public-surface.ts` is the
gate: it fails when ignored internal material is tracked, when a `docs/`
document is linked from nowhere outside `docs/`, and when an image under
`docs/` is referenced by no tracked file. If maintainer material reaches
a commit, remove the commits and rebuild the branch - a removal commit leaves
the text in history.

## Where things live

[`docs/architecture.md`](docs/architecture.md) owns the repository map, runtime
shape, dependency direction, native responsibilities, and stored identifiers.
[`docs/ci.md`](docs/ci.md) owns the workflow inventory and cache policy.

## Delivery and integration

[CONTRIBUTING.md](CONTRIBUTING.md) owns the workflow, contribution tiers,
required evidence and check commands. Use focused checks while editing and the
complete applicable set before pushing.

`develop` is the integration branch; `github` is the authoritative remote for
maintainer checkouts and the only one to push from them. Branch off `develop`,
open the PR against `develop`, and fetch before branching or pushing. `main` is
production and auto-deploys: promotion requires explicit authorization and the
path in [docs/releasing.md](docs/releasing.md). Hotfixes branch from `main`,
merge to `main`, then `main` merges back into `develop` immediately. Fetching is
not verification: confirm divergence with
`git rev-list --left-right --count develop...github/develop`. Pull requests
enter `develop` through its merge queue (`gh pr merge <n>`, never `--admin`), so
each lands only after its gates pass on the current tip. A red `develop` stops the line: the maintainer
moves its fix to the front of the queue (or removes the entries ahead of it),
since every group behind a red tip fails. Live ruleset IDs
are in [docs/github-rulesets/](docs/github-rulesets/); check live settings when
a task depends on them.

## Multi-agent / delegation rules

- **Repo-mutating agents run in isolated worktrees** under `.worktrees/`, one
  branch each, scratch files included. The session coordinating them stays in
  the main checkout and changes nothing there. If an agent dies mid-task, launch
  a fresh one: resuming can drop it into the primary checkout. Verify
  `git rev-parse --show-toplevel` before the first git write.
- **One session owns a run.** Before working a plan, check that no other
  session, local or remote, is on it, and record that you are. Agents commit and
  push early, so a long run resumes from what finished.
- **Hand agents absolute paths**: isolated sessions refuse compound commands such
  as `$(git rev-parse …)`.
- **Never merge into `develop` locally.** Bringing `develop` into a feature
  branch, or `main` back after a hotfix (as a PR), happens in that branch's own
  worktree. Never background a git command that assumes HEAD.
- **Clean up as you go**, following CONTRIBUTING's integration cleanup. Confirm
  with `git merge-base --is-ancestor <branch> develop` before deleting a branch,
  because `git branch -d` checks HEAD. Preserve uncommitted work and any checkout
  still in use.
- **Keep large Rust gates off small temporary filesystems.** A workspace target
  takes 4-9 GiB; a full tmpfs fails anywhere from ENOSPC to linker SIGBUS. Set
  `CARGO_TARGET_DIR` and `TMPDIR` to task-specific directories on a large disk and
  remove them afterwards.
- **Heavy commands queue on one machine-wide lock.** The frontend's browser
  suites take it on their own; run Cargo test/clippy/build, `build:desktop`
  and the probe through `bun scripts/gate-lock.ts -- <command>` (`--status`
  names who holds it). Unit tests and type checks run unlocked.
- **Classify sandbox failures before changing code.** Mock HTTP servers need
  localhost binds, which a sandbox rejects with `PermissionDenied`. Rerun with
  loopback permission; do not weaken tests.

## Cross-cutting hygiene rules (apply everywhere)

- **Cross-language logic duplication needs a parity fixture, not a comment.**
  When the same heuristic or constant must exist in Rust and TypeScript, put
  the cases and expected output in `tests/fixtures/` and have a test on **each**
  side read them (`sell-priority/pick-floor.json` is the reference; a value that only
  has to match can be one JSON file, like `pacing.json`). Prefer one
  implementation: the desktop preview runs the native planners as WebAssembly.
- **A gate must be able to fail.** Remove the behaviour it protects, watch it
  fail, then restore. It must build the artifact it checks, not find an old one,
  and a constant inside the stubbed part of a test is unguarded.
- **Tests take time from an injected clock**, never the wall clock.
- **Walk the failure paths**: empty input, network error, malformed JSON,
  missing key, permission denied. Test the public contract, not the internals.
- **Check the current tree before ranking work.** Logs and audits show
  symptoms; read the source to see whether the cause is still there.
- **Confirm a pinned action SHA declares every input you pass**; an undeclared
  one is silently ignored.
- **Comments explain business logic, and nothing else.** Every kind counts:
  line, block, Rust doc, TSDoc, Svelte markup and `#` comments. A comment
  belongs only where it explains Warframe game rules and data, market and
  trading rules (WFM order semantics, pricing rationale, why a threshold has
  its value, what the player sees), or a constraint a WFM, DE or game-side
  contract imposes. Technical rationale - concurrency, platform quirks,
  toolchain, test seams - goes in the commit message or pull request, into a
  test that fails when it is broken, or, when no test can reach it, into the
  domain `AGENTS.md` beside the code (`docs/ci.md` for
  `.github/`); a comment that restates the code, explains mechanics or records
  history does not stay. These are kept regardless: directives, lint
  `reason`s, `// SAFETY:` notes, license headers, version labels beside pinned
  SHAs, and comments a script or test reads.
- **No backwards-compat shims** for code that hasn't shipped. Shipped stored
  data is different: see "Stored and host identifiers" in architecture.md.
- **Verify in the actual runtime.** Browser changes → the dev server or
  Playwright; native changes → run the app. Type checks and test suites verify
  code, not features.
- **Automated assistance is invisible in project artifacts.** Never mention
  an LLM, coding agent, assistant, model, vendor, or automated generation in
  commit messages, authorship or co-author trailers, pull requests, issues,
  reviews, changelogs, release notes, code comments, generated files, or any
  other repository or collaboration artifact. Write every artifact solely in
  terms of the change and its rationale, with ordinary human authorship. This
  forbids provenance and self-attribution, not discussion of AI where AI is the
  subject. `scripts/check-attribution.ts` gates commit messages and pull
  request bodies.
