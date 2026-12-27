import { describe, expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const CLASSIFY = './.github/actions/classify-changes';
const classifyAction = Bun.YAML.parse(readFileSync(new URL('../.github/actions/classify-changes/action.yml', import.meta.url), 'utf8')) as any;

function load(name: string) {
  const workflow = Bun.YAML.parse(readFileSync(new URL(`../.github/workflows/${name}`, import.meta.url), 'utf8')) as any;
  const classify = workflow.jobs.changes.steps.find((step: any) => step.id === 'classify');
  expect(classify.uses).toBe(CLASSIFY);
  return { workflow, classify, filters: Bun.YAML.parse(classify.with.filters) as Record<string, string[]> };
}

// paths-filter's `some-with-excludes`: any positive pattern matches and no `!` pattern does.
function matches(patterns: string[], path: string) {
  const glob = (pattern: string) => new Bun.Glob(pattern).match(path);
  return patterns.filter(p => !p.startsWith('!')).some(glob)
    && !patterns.filter(p => p.startsWith('!')).some(p => glob(p.slice(1)));
}

/** Runs classify-changes' decision step on what paths-filter would report for
 *  `paths`, and returns its `applies` object, or null when the step fails. */
function classify(filters: Record<string, string[]>, paths: string[], inputs: { unlisted?: string; pushedRange?: boolean; before?: string; omit?: string } = {}) {
  const results: Record<string, string> = {};
  const matched: string[] = [];
  for (const [name, patterns] of Object.entries(filters)) {
    if (name === inputs.omit) continue;
    const files = paths.filter(path => matches(patterns, path));
    if (files.length) matched.push(name);
    results[name] = String(files.length > 0);
    results[`${name}_count`] = String(files.length);
    results[`${name}_files`] = JSON.stringify(files);
  }
  results.changes = JSON.stringify(matched);
  const step = classifyAction.runs.steps.find((s: any) => s.id === 'decide');
  const dir = mkdtempSync(join(tmpdir(), 'classify-'));
  try {
    const output = join(dir, 'output');
    const run = spawnSync('bash', ['-c', step.run], {
      env: {
        ...process.env,
        RESULTS: JSON.stringify(results),
        PUSHED_RANGE: String(inputs.pushedRange ?? false),
        UNLISTED: inputs.unlisted ?? 'ignore',
        BEFORE: inputs.before ?? '',
        GITHUB_OUTPUT: output,
      },
      encoding: 'utf8',
    });
    if (run.status !== 0) return null;
    const line = readFileSync(output, 'utf8').split('\n').find(l => l.startsWith('applies='))!;
    return JSON.parse(line.slice('applies='.length)) as Record<string, boolean>;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

test('the required gates run everything for a path no filter lists, and nothing extra for documentation', () => {
  for (const name of ['audit.yml', 'ui-smoke.yml']) {
    const { classify: step, filters } = load(name);
    expect({ name, unlisted: step.with.unlisted }).toEqual({ name, unlisted: 'run-all' });
    expect(filters.changed).toEqual(['**']);
    const gates = Object.keys(filters).filter(f => !['docs_only', 'changed'].includes(f));
    const every = (applies: Record<string, boolean> | null) => gates.every(f => applies?.[f] === true);
    // An unlisted file, alone or beside a listed one, and an empty diff.
    expect({ name, every: every(classify(filters, ['.gitignore'], { unlisted: 'run-all' })) }).toEqual({ name, every: true });
    expect({ name, every: every(classify(filters, ['frontend/src/App.svelte', 'scripts/new-tool.ts'], { unlisted: 'run-all' })) }).toEqual({ name, every: true });
    expect({ name, every: every(classify(filters, [], { unlisted: 'run-all' })) }).toEqual({ name, every: true });
    // Documentation alone runs no build or probe.
    const docs = classify(filters, ['docs/ci.md', 'rust/wfm-trading/AGENTS.md'], { unlisted: 'run-all' })!;
    for (const gate of ['rust_code', 'frontend_runtime', 'desktop', 'windows_rust']) if (gate in docs) expect({ name, gate, applies: docs[gate] }).toEqual({ name, gate, applies: false });
    // Without the catch-all the unlisted check cannot see the diff, so it fails rather than pass.
    expect(classify(filters, ['README.md'], { unlisted: 'run-all', omit: 'changed' })).toBeNull();
  }
  const { filters } = load('audit.yml');
  const rust = classify(filters, ['rust/wfm-trading/src/lib.rs'], { unlisted: 'run-all' })!;
  expect(rust.rust_code).toBe(true);
  expect(rust.frontend_runtime).toBe(false);
});

test('the publishers decide from the pushed range and publish when there is none', () => {
  for (const name of ['build-web.yml', 'collector-build.yml']) {
    const { classify: step, filters } = load(name);
    expect({ name, pushed: step.with['pushed-range'], unlisted: step.with.unlisted }).toEqual({ name, pushed: 'true', unlisted: undefined });
    const before = '1'.repeat(40);
    expect(classify(filters, ['README.md'], { pushedRange: true, before })).toEqual({ build: false });
    expect(classify(filters, ['README.md'], { pushedRange: true, before: '0'.repeat(40) })).toEqual({ build: true });
    expect(classify(filters, ['README.md'], { pushedRange: true, before: '' })).toEqual({ build: true });
    expect(classify(filters, ['.github/workflows/collector-build.yml', '.github/workflows/build-web.yml'], { pushedRange: true, before })).toEqual({ build: true });
  }
});

test('every changes output names a filter the classification reports', () => {
  // A misspelt filter name reads as an empty string, which skips its jobs.
  for (const name of ['audit.yml', 'ui-smoke.yml', 'build-web.yml', 'collector-build.yml']) {
    const { workflow, filters } = load(name);
    for (const [output, value] of Object.entries<string>(workflow.jobs.changes.outputs)) {
      const filter = /^\$\{\{ fromJSON\(steps\.classify\.outputs\.applies\)\.([a-z_]+) \}\}$/.exec(value)?.[1];
      expect({ name, output, filter }).toEqual({ name, output, filter: output });
      // The action drops paths-filter's `changes` and `_files`/`_count` keys,
      // so a filter named like one is in `filters` but never reported.
      const reported = Object.keys(classify(filters, ['x']) ?? {});
      expect({ name, output, reported: reported.includes(output) }).toEqual({ name, output, reported: true });
    }
  }
});

test('classify-changes reads the inputs it declares, and wires them where the decision runs', () => {
  // A renamed input left behind somewhere reads as '', and an empty `base`
  // makes paths-filter diff a push against develop: a main promotion would
  // then see no change and publish nothing. The decision step's tests feed its
  // env directly, so they cannot see this wiring.
  const text = readFileSync(new URL('../.github/actions/classify-changes/action.yml', import.meta.url), 'utf8');
  const declared = Object.keys(classifyAction.inputs).sort();
  const read = [...new Set([...text.matchAll(/\binputs\.([a-z][a-z0-9-]*)/g)].map(m => m[1]))].sort();
  expect(read).toEqual(declared);
  const filter = classifyAction.runs.steps.find((s: any) => s.id === 'filter');
  expect(filter.with.base).toBe("${{ inputs.pushed-range == 'true' && github.event.before || '' }}");
  expect(filter.with.ref).toBe("${{ inputs.pushed-range == 'true' && github.sha || '' }}");
  expect(filter.with.filters).toBe('${{ inputs.filters }}');
  const decide = classifyAction.runs.steps.find((s: any) => s.id === 'decide');
  expect(decide.env).toEqual({
    RESULTS: '${{ toJson(steps.filter.outputs) }}',
    PUSHED_RANGE: '${{ inputs.pushed-range }}',
    UNLISTED: '${{ inputs.unlisted }}',
    BEFORE: '${{ github.event.before }}',
  });
  const commentOnly = classifyAction.runs.steps.find((s: any) => s.id === 'comment_only');
  expect(commentOnly.env).toEqual({
    APPLIES: '${{ steps.decide.outputs.applies }}',
    COMMENT_ONLY: '${{ inputs.comment-only }}',
    EVENT_NAME: '${{ github.event_name }}',
    PR_BASE: '${{ github.event.pull_request.base.sha }}',
    PR_HEAD: '${{ github.event.pull_request.head.sha }}',
    QUEUE_BASE: '${{ github.event.merge_group.base_sha }}',
    QUEUE_HEAD: '${{ github.event.merge_group.head_sha }}',
    PR_NUMBER: '${{ github.event.pull_request.number }}',
    BASE_REF: '${{ github.event.pull_request.base.ref }}',
  });
  expect(classifyAction.outputs.applies.value).toBe('${{ steps.comment_only.outputs.applies }}');
});

test('comment-only classification stands every filter down only for pull requests and merge groups', () => {
  for (const name of ['audit.yml', 'ui-smoke.yml']) {
    const { workflow, classify: step } = load(name);
    expect({ name, value: step.with['comment-only'] }).toEqual({ name, value: 'true' });
    const steps: any[] = workflow.jobs.changes.steps;
    const setupRust = steps.findIndex(s => s.uses === './.github/actions/setup-rust');
    const build = steps.findIndex(s => s.name === 'Build the comment-only classifier');
    const classifier = steps.findIndex(s => s.id === 'classify');
    expect({ name, before: setupRust >= 0 && build > setupRust && classifier > build })
      .toEqual({ name, before: true });
    expect({ name, cache: steps[setupRust]?.with?.cache }).toEqual({ name, cache: 'false' });
    expect({ name, run: steps[build].run, dir: steps[build]['working-directory'] })
      .toEqual({ name, run: 'cargo build --locked -p comment-only', dir: 'rust' });
  }
  for (const name of ['build-web.yml', 'collector-build.yml']) {
    const { classify: step } = load(name);
    expect({ name, value: step.with['comment-only'] }).toEqual({ name, value: undefined });
  }
  const step = classifyAction.runs.steps.find((s: any) => s.id === 'comment_only');
  const unchanged = { rust_code: true, desktop: true };
  const run = (env: Record<string, string>, result: string, code = 0, fmt = 0) => {
    const dir = mkdtempSync(join(tmpdir(), 'comment-only-action-'));
    try {
      const bin = join(dir, 'rust', 'target', 'debug');
      mkdirSync(bin, { recursive: true });
      const argsFile = join(dir, 'args');
      writeFileSync(
        join(bin, 'comment-only'),
        `#!/bin/sh\nprintf '%s\\n' "$@" > '${argsFile}'\necho ${JSON.stringify(result)}\nexit ${code}\n`,
      );
      chmodSync(join(bin, 'comment-only'), 0o755);
      writeFileSync(join(bin, 'cargo'), `#!/bin/sh\n[ "$*" = 'fmt --all --check' ] || exit 2\nexit ${fmt}\n`);
      chmodSync(join(bin, 'cargo'), 0o755);
      const output = join(dir, 'output');
      const done = spawnSync('bash', ['-c', step.run], {
        cwd: dir,
        encoding: 'utf8',
        env: {
          ...process.env,
          PATH: `${bin}:${process.env.PATH}`,
          GITHUB_OUTPUT: output,
          APPLIES: JSON.stringify(unchanged),
          COMMENT_ONLY: 'true',
          EVENT_NAME: 'pull_request',
          PR_BASE: 'base-sha',
          PR_HEAD: 'head-sha',
          QUEUE_BASE: 'queue-base',
          QUEUE_HEAD: 'queue-head',
          ...env,
        },
      });
      expect(done.status).toBe(0);
      const line = readFileSync(output, 'utf8').split('\n').find(l => l.startsWith('applies='))!;
      return {
        applies: JSON.parse(line.slice('applies='.length)) as Record<string, boolean>,
        args: existsSync(argsFile) ? readFileSync(argsFile, 'utf8').trim().split('\n') : [],
      };
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  };
  expect(run({}, 'true').applies).toEqual({ rust_code: false, desktop: false });
  expect(run({}, 'true').args).toEqual(['base-sha', 'head-sha']);
  expect(run({}, 'false').applies).toEqual(unchanged);
  expect(run({}, 'true', 1).applies).toEqual(unchanged);
  expect(run({}, 'true', 0, 1).applies).toEqual(unchanged);
  expect(run({ COMMENT_ONLY: 'false' }, 'true').applies).toEqual(unchanged);
  expect(run({ EVENT_NAME: 'push' }, 'true').applies).toEqual(unchanged);
  expect(run({ EVENT_NAME: 'merge_group' }, 'true').args)
    .toEqual(['queue-base', 'queue-head']);
});

test('classify-changes passes paths-filter only inputs its pinned commit declares', () => {
  const step = classifyAction.runs.steps.find((s: any) => String(s.uses).startsWith('dorny/paths-filter@'));
  // action.yml at ceb8a2b8 (v4.0.3) declares these.
  expect(step.uses).toStartWith('dorny/paths-filter@ceb8a2b8f2d89434be7ff52d3de7ec3738c5cc9d');
  const declared = ['token', 'working-directory', 'ref', 'base', 'filters', 'list-files', 'initial-fetch-depth', 'predicate-quantifier'];
  for (const input of Object.keys(step.with)) expect({ input, declared: declared.includes(input) }).toEqual({ input, declared: true });
  expect(step.with['predicate-quantifier']).toBe('some-with-excludes');
  expect(step.with['list-files']).toBe('json');
});

test('an instruction file under a code path does not start native jobs', () => {
  const native = [['audit.yml', 'rust_code'], ['ui-smoke.yml', 'desktop'], ['ui-smoke.yml', 'windows_rust']];
  for (const [name, filter] of native) {
    const { filters } = load(name);
    for (const path of ['rust/AGENTS.md', 'rust/wfm-trading/AGENTS.md', 'rust/game-acquisition/AGENTS.md', 'rust/wfm-client/AGENTS.md', 'frontend/AGENTS.md']) {
      expect({ name, path, native: matches(filters[filter], path) }).toEqual({ name, path, native: false });
      expect({ name, path, docs: matches(filters.docs_only, path) }).toEqual({ name, path, docs: true });
    }
    expect(matches(filters[filter], 'rust/wfm-trading/src/lib.rs')).toBe(true);
    expect(matches(filters[filter], 'rust/game-acquisition/src/scan.rs')).toBe(true);
  }
});

test('the Windows Rust job runs for the native code it compiles and not for the frontend', () => {
  const { workflow, filters } = load('ui-smoke.yml');
  expect(workflow.jobs['ui-gate'].needs).toContain('windows-rust');
  expect(workflow.jobs['windows-rust']['runs-on']).toStartWith('windows-');
  // Line tables are all a failing test's file:line needs; full debug info only grows the cache.
  expect(workflow.jobs['windows-rust'].env).toEqual({ CARGO_PROFILE_DEV_DEBUG: 'line-tables-only', CARGO_PROFILE_TEST_DEBUG: 'line-tables-only' });
  const applies = (path: string) => classify(filters, [path], { unlisted: 'run-all' })!.windows_rust;
  for (const path of [
    'rust/game-acquisition/src/scan.rs',
    'rust/tennoworth-desktop/src/vision/capture/windows.rs',
    'rust/atomic-file/src/lib.rs',
    'rust/wfm-client/src/policy.rs',
    'rust/wfm-trading/src/platform.rs',
    'rust/Cargo.lock',
    'rust/clippy.toml',
    'tests/fixtures/reports.json',
    '.github/actions/setup-windows-ocr/action.yml',
  ]) expect({ path, applies: applies(path) }).toEqual({ path, applies: true });
  // Paths the desktop filter lists; an unlisted one runs everything.
  for (const path of ['frontend/src/App.svelte', 'frontend/src/lib/i18n/en.ts', 'scripts/probe-smoke-linux.sh'])
    expect({ path, applies: applies(path) }).toEqual({ path, applies: false });
});

test("the Windows Rust filter covers every crate the job builds and the crates' path dependencies", () => {
  const { workflow, filters } = load('ui-smoke.yml');
  // The roots are the crates the job lints; the closure follows each
  // Cargo.toml's `path = "../crate"` dependencies, so a dependency added to
  // a crate's manifest must reach the filter too.
  const clippy = workflow.jobs['windows-rust'].steps.find((step: any) => step.name === 'cargo clippy');
  const roots = [...String(clippy.run).matchAll(/-p (\S+)/g)].map(match => match[1]);
  expect(roots).toContain('tennoworth-desktop');
  const crates = new Set<string>();
  const visit = (crate: string) => {
    if (crates.has(crate)) return;
    crates.add(crate);
    const manifest = readFileSync(new URL(`../rust/${crate}/Cargo.toml`, import.meta.url), 'utf8');
    for (const [, dep] of manifest.matchAll(/\bpath\s*=\s*"\.\.\/([\w-]+)"/g)) visit(dep);
  };
  roots.forEach(visit);
  expect(crates.size).toBeGreaterThan(roots.length);
  for (const crate of crates) {
    const src = fileURLToPath(new URL(`../rust/${crate}/src/`, import.meta.url));
    const file = readdirSync(src).find(name => name.endsWith('.rs'))!;
    const path = `rust/${crate}/src/${file}`;
    // The filter itself, not classify: the desktop filter lists most of these
    // too, so a path dropped from windows_rust would not fall to run-all.
    expect({ path, listed: matches(filters.windows_rust, path) }).toEqual({ path, listed: true });
  }
});

test('a README-only diff runs instruction and public-surface checks', () => {
  const { workflow, filters } = load('audit.yml');
  expect(filters.instructions.some(pattern => new Bun.Glob(pattern).match('README.md'))).toBe(true);
  expect(filters.instructions.some(pattern => new Bun.Glob(pattern).match('scripts/ci-filters.test.ts'))).toBe(true);
  expect(filters.docs_only.some(pattern => new Bun.Glob(pattern).match('README.md'))).toBe(true);
  const job = workflow.jobs['instruction-check'];
  expect(job.steps.map((step: any) => step.run)).toContain('bun test scripts/ci-filters.test.ts');
  expect(job.if).toBeUndefined();
  expect(job.steps.map((step: any) => step.run)).toContain('bun scripts/check-agent-instructions.ts');
  expect(job.steps.map((step: any) => step.run)).toContain('bun scripts/check-public-surface.ts');
  expect(workflow.jobs['audit-gate'].needs).toContain('instruction-check');
});

test('README-only changes run the release parity test, and frontend changes run the site test', () => {
  const { filters } = load('audit.yml');
  expect(filters.market_data.some(pattern => new Bun.Glob(pattern).match('README.md'))).toBe(true);
  expect(filters.frontend_runtime.some(pattern => new Bun.Glob(pattern).match('frontend/src/site/showcase/install-command.ts'))).toBe(true);
});

test('the command-caller and reported-price checks run on every change, and cargo shear on every Rust code change', () => {
  const { workflow, filters } = load('audit.yml');
  // The callers are in frontend/src and the commands in rust/: a diff to
  // either side alone must reach the check, so it lives in the job with no condition.
  const always = workflow.jobs['instruction-check'];
  expect(always.if).toBeUndefined();
  expect(always.steps.map((step: any) => step.run)).toContain('bun test scripts/check-command-callers.test.ts');
  expect(always.steps.map((step: any) => step.run)).toContain('bun test scripts/check-report-prices.test.ts');
  expect(workflow.jobs['audit-gate'].needs).toContain('instruction-check');
  // A code change can drop the last use of a dependency without touching a manifest.
  const code = classify(filters, ['rust/wfm-trading/src/lib.rs'], { unlisted: 'run-all' })!;
  expect(code.rust_deps).toBe(false);
  expect(workflow.jobs['cargo-shear'].if).toContain("needs.changes.outputs.rust_code == 'true'");
  expect(workflow.jobs['audit-gate'].needs).toContain('cargo-shear');
});

test('deploy-validation installs minisign for the signing tests it runs', () => {
  const { workflow } = load('audit.yml');
  const steps: any[] = workflow.jobs['deploy-validation'].steps;
  const setup = steps.findIndex(step => step.uses === './.github/actions/setup-minisign');
  const tests = steps.findIndex(step => step.run === 'bun test scripts/deploy-layout.test.ts');
  expect(setup).toBeGreaterThanOrEqual(0);
  expect(setup).toBeLessThan(tests);
});

test('live DE availability is checked on its own schedule, outside the audit gate', () => {
  const live = Bun.YAML.parse(readFileSync(new URL('../.github/workflows/de-endpoints.yml', import.meta.url), 'utf8')) as any;
  expect(Object.keys(live.on).sort()).toEqual(['schedule', 'workflow_dispatch']);
  const job = live.jobs['de-endpoints'];
  const command = 'cargo test -p wfm-scrape --test surfaces_gate -- --ignored de_endpoints_are_still_alive';
  expect(job.steps.some((step: any) => step.run === command)).toBe(true);
  expect(job['continue-on-error']).not.toBe(true);
  const { workflow } = load('audit.yml');
  expect(workflow.jobs['de-endpoints']).toBeUndefined();
  expect(JSON.stringify(workflow.jobs)).not.toContain('de_endpoints_are_still_alive');
  expect(workflow.jobs['audit-gate'].needs).not.toContain('de-endpoints');
});

test('every setup-bun use installs the Bun in .bun-version', () => {
  // setup-bun falls back to the newest Bun, with only a warning, when the
  // version file is missing, so the checkout before it must include the file.
  expect(readFileSync(new URL('../.bun-version', import.meta.url), 'utf8')).toMatch(/^\d+\.\d+\.\d+\n$/);
  const dir = new URL('../.github/workflows/', import.meta.url);
  let uses = 0;
  for (const name of readdirSync(dir).filter(name => name.endsWith('.yml'))) {
    const workflow = Bun.YAML.parse(readFileSync(new URL(name, dir), 'utf8')) as any;
    for (const [job, body] of Object.entries<any>(workflow.jobs ?? {})) {
      const steps: any[] = body.steps ?? [];
      steps.forEach((step, index) => {
        if (!String(step.uses ?? '').startsWith('oven-sh/setup-bun@')) return;
        uses++;
        expect({ name, job, file: step.with?.['bun-version-file'] }).toEqual({ name, job, file: '.bun-version' });
        expect({ name, job, version: step.with?.['bun-version'] }).toEqual({ name, job, version: undefined });
        const checkout = steps.slice(0, index).findLast(s => String(s.uses ?? '').startsWith('actions/checkout@'));
        expect({ name, job, checkout: Boolean(checkout) }).toEqual({ name, job, checkout: true });
        const sparse = checkout.with?.['sparse-checkout'];
        if (sparse !== undefined && checkout.with?.['sparse-checkout-cone-mode'] === false) {
          expect({ name, job, sparse: String(sparse).split('\n').map(s => s.trim()).includes('.bun-version') })
            .toEqual({ name, job, sparse: true });
        }
      });
    }
  }
  expect(uses).toBeGreaterThan(0);
});

test('the daily audit schedule runs the advisory audits and nothing else', () => {
  const { workflow } = load('audit.yml');
  const crons: string[] = workflow.on.schedule.map((entry: any) => entry.cron);
  const weekly = crons.find(cron => cron.endsWith(' 1'));
  const daily = crons.find(cron => cron.endsWith('* * *'));
  expect(crons).toHaveLength(2);
  expect(weekly).toBeDefined();
  expect(daily).toBeDefined();
  // A condition that names the event alone runs on every cron; one that names a
  // cron string runs on that cron only, so that string must be a real one.
  const onEverySchedule: string[] = [];
  for (const [name, job] of Object.entries<any>(workflow.jobs)) {
    if (name === 'changes' || name === 'audit-gate') continue;
    const condition = String(job.if ?? '');
    for (const named of condition.matchAll(/github\.event\.schedule == '([^']+)'/g)) {
      expect({ name, cron: named[1] }).toEqual({ name, cron: weekly! });
    }
    if (condition.includes("github.event_name == 'schedule'")) onEverySchedule.push(name);
  }
  expect(onEverySchedule.sort()).toEqual(['bun-audit', 'cargo-audit', 'linux-libs']);
  for (const name of ['cargo-test', 'cargo-clippy', 'frontend-unit', 'responsive', 'cargo-shear']) {
    expect(workflow.jobs[name].if).toContain(`github.event.schedule == '${weekly}'`);
  }
});

test('minisign, Caddy and the Tauri Linux packages install only through the apt retry loop', () => {
  // Each job used to carry its own apt list, and the copies drifted apart;
  // a bare install fails the job on one transient mirror error.
  const dir = new URL('../.github/workflows/', import.meta.url);
  const direct: string[] = [];
  let tauri = 0;
  for (const name of readdirSync(dir).filter(name => name.endsWith('.yml'))) {
    const workflow = Bun.YAML.parse(readFileSync(new URL(name, dir), 'utf8')) as any;
    for (const [job, body] of Object.entries<any>(workflow.jobs ?? {})) {
      for (const step of body.steps ?? []) {
        if (installsDirectly(step.run ?? '')) direct.push(`${name} ${job}`);
        if (step.uses === './.github/actions/setup-tauri-linux') tauri++;
      }
    }
  }
  expect(direct).toEqual([]);
  expect(tauri).toBeGreaterThanOrEqual(4);
});

// A `\`-continued command is one line to the shell, and `apt` installs as well as `apt-get`.
// The match stops at `&&`, `;` and `|`, where a later command may name the package.
function installsDirectly(run: string) {
  return /\bapt(-get)?\b[^\n;&|]*\binstall\b[^\n;&|]*\b(minisign|libwebkit2gtk|caddy)/.test(run.replace(/\\\n/g, ' '));
}

test('the direct-install check sees continued lines and apt', () => {
  expect(installsDirectly('sudo apt-get install -y \\\n  libwebkit2gtk-4.1-dev')).toBe(true);
  expect(installsDirectly('sudo apt install minisign')).toBe(true);
  expect(installsDirectly('sudo apt-get install -y --no-install-recommends caddy')).toBe(true);
  expect(installsDirectly('sudo apt-get install -y jq')).toBe(false);
  expect(installsDirectly('sudo apt-get install -y jq && caddy validate --config deploy/caddy/Caddyfile')).toBe(false);
  expect(installsDirectly('apt-get install -y curl; cp deploy/caddy/Caddyfile /tmp')).toBe(false);
  expect(installsDirectly('sudo apt-get update && sudo apt-get install -y caddy')).toBe(true);
});

const actionsDir = new URL('../.github/actions/', import.meta.url);
const actionSteps = (uses: string): any[] =>
  (Bun.YAML.parse(readFileSync(new URL(`${uses.replace('./.github/actions/', '')}/action.yml`, actionsDir), 'utf8')) as any).runs?.steps ?? [];

test('both setup actions install through the one apt retry loop', () => {
  for (const action of ['./.github/actions/setup-tauri-linux', './.github/actions/setup-minisign']) {
    const steps = actionSteps(action);
    expect({ action, apt: steps.some(step => step.uses === './.github/actions/apt-install') }).toEqual({ action, apt: true });
    expect({ action, direct: steps.filter(step => /\bapt(-get)?\b/.test(step.run ?? '')).length }).toEqual({ action, direct: 0 });
  }
});

describe('apt-install.sh', () => {
  const script = fileURLToPath(new URL('apt-install/apt-install.sh', actionsDir));
  // sudo, apt-get, apt-cache and sleep are stubbed on PATH; apt-get fails its
  // install until the attempt named by succeedOn, and every call is logged.
  // apt-cache reports the Ubuntu archive when the VM booted with it
  // (`archive`) or once the script has written ubuntu.sources.
  const run = (succeedOn: number, { archive = true } = {}) => {
    const bin = mkdtempSync(join(tmpdir(), 'apt-install-'));
    try {
      const log = join(bin, 'log');
      const sources = join(bin, 'sources.list.d');
      mkdirSync(sources);
      const osRelease = join(bin, 'os-release');
      writeFileSync(osRelease, 'NAME="Ubuntu"\nVERSION_CODENAME=resolute\n');
      const stub = (name: string, body: string) => {
        writeFileSync(join(bin, name), `#!/bin/sh\n${body}\n`);
        chmodSync(join(bin, name), 0o755);
      };
      stub('sudo', 'exec "$@"');
      stub('sleep', `echo "sleep $1" >> '${log}'`);
      stub('apt-get', [
        `echo "apt-get $*" >> '${log}'`,
        'case "$*" in *" install "*) ;; *) exit 0 ;; esac',
        `n=$(grep -c ' install ' '${log}')`,
        `[ "$n" -ge ${succeedOn} ]`,
      ].join('\n'));
      stub('apt-cache', [
        `echo "apt-cache $*" >> '${log}'`,
        "echo ' 500 https://packages.microsoft.com/ubuntu/26.04/prod resolute/main amd64 Packages'",
        "echo '     release o=microsoft-ubuntu-resolute-prod resolute,a=resolute,c=main,b=amd64'",
        `if [ ${archive ? 1 : 0} = 1 ] || [ -f '${sources}/ubuntu.sources' ]; then`,
        "  echo '     release v=26.04,o=Ubuntu,a=resolute,n=resolute,l=Ubuntu,c=main,b=amd64'",
        'fi',
      ].join('\n'));
      const result = spawnSync('bash', [script, 'minisign', 'xvfb'], {
        env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, APT_SOURCES_DIR: sources, OS_RELEASE_FILE: osRelease },
        encoding: 'utf8',
      });
      const written = join(sources, 'ubuntu.sources');
      return {
        status: result.status,
        stdout: result.stdout,
        stderr: result.stderr,
        log: existsSync(log) ? readFileSync(log, 'utf8').trim().split('\n') : [],
        sources: existsSync(written) ? readFileSync(written, 'utf8') : null,
      };
    } finally {
      rmSync(bin, { recursive: true, force: true });
    }
  };

  test('one attempt when the install succeeds', () => {
    const { status, log, sources } = run(1);
    expect(status).toBe(0);
    expect(log).toEqual([
      'apt-get -o Acquire::Retries=5 update',
      'apt-cache policy',
      'apt-get -o Acquire::Retries=5 install -y -qq --no-install-recommends minisign xvfb',
    ]);
    expect(sources).toBeNull();
  });

  test('updates again before each retry, 15 s then 30 s apart', () => {
    const { status, log } = run(3);
    expect(status).toBe(0);
    expect(log.filter(line => line.startsWith('sleep'))).toEqual(['sleep 15', 'sleep 30']);
    expect(log.filter(line => line.includes(' update'))).toHaveLength(3);
  });

  test('fails after the third attempt', () => {
    const { status, stderr, log } = run(4);
    expect(status).toBe(1);
    expect(stderr).toContain('after 3 attempts');
    expect(log.filter(line => line.includes(' install '))).toHaveLength(3);
  });

  test('a VM without the Ubuntu archive gets it written and installs on the first attempt', () => {
    const { status, stdout, log, sources } = run(1, { archive: false });
    expect(status).toBe(0);
    expect(sources).toBe([
      'Types: deb',
      'URIs: http://archive.ubuntu.com/ubuntu/',
      'Suites: resolute resolute-updates resolute-security',
      'Components: main universe',
      'Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg',
      '',
    ].join('\n'));
    // The warning carries the policy and the directory listing on one line.
    const warning = stdout.split('\n').find(line => line.startsWith('::warning::No Ubuntu archive'));
    expect(warning).toContain('packages.microsoft.com');
    expect(warning).toContain('sources.list.d:');
    expect(log.filter(line => line.includes(' update'))).toHaveLength(2);
    expect(log.filter(line => line.startsWith('sleep'))).toEqual([]);
  });
});

test('a sparse checkout holds every local action its job uses', () => {
  // A local action missing from the checkout fails with "Can't find
  // action.yml" at the step that uses it, which on a release can be after the
  // draft went public. Nested local actions count too.
  const used = (steps: any[]): string[] => steps.flatMap(step => {
    const uses = String(step.uses ?? '');
    return uses.startsWith('./.github/actions/') ? [uses.slice(2), ...used(actionSteps(uses))] : [];
  });
  const dir = new URL('../.github/workflows/', import.meta.url);
  let sparse = 0;
  for (const name of readdirSync(dir).filter(name => name.endsWith('.yml'))) {
    const workflow = Bun.YAML.parse(readFileSync(new URL(name, dir), 'utf8')) as any;
    for (const [job, body] of Object.entries<any>(workflow.jobs ?? {})) {
      const steps: any[] = body.steps ?? [];
      const checkout = steps.find(step => String(step.uses ?? '').startsWith('actions/checkout@'));
      const paths = checkout?.with?.['sparse-checkout'];
      if (paths === undefined) continue;
      sparse++;
      const listed = String(paths).split('\n').map(path => path.trim().replace(/\/$/, '')).filter(Boolean);
      const missing = [...new Set(used(steps))].filter(action => !listed.some(path => action === path || action.startsWith(`${path}/`)));
      expect({ name, job, missing }).toEqual({ name, job, missing: [] });
    }
  }
  expect(sparse).toBeGreaterThan(0);
});

test('every filter that follows the shared script helpers takes all of scripts/lib', () => {
  // A helper added next to repo.ts and imported by a script these filters
  // name changes that script's behaviour as much as repo.ts does.
  const dir = new URL('../.github/workflows/', import.meta.url);
  let seen = 0;
  for (const name of readdirSync(dir).filter(name => name.endsWith('.yml'))) {
    const text = readFileSync(new URL(name, dir), 'utf8');
    for (const pattern of text.matchAll(/^\s*- '(scripts\/lib\/[^']*)'$/gm)) {
      seen++;
      expect({ name, pattern: pattern[1] }).toEqual({ name, pattern: 'scripts/lib/**' });
    }
  }
  expect(seen).toBeGreaterThan(0);
});

test('every check develop requires also runs on the merge queue', () => {
  // A required check that never reports on a merge group leaves the queue
  // waiting until it times out, so no pull request merges at all.
  const ruleset = JSON.parse(readFileSync(new URL('../docs/github-rulesets/develop-integration.json', import.meta.url), 'utf8'));
  const required: string[] = ruleset.rules
    .find((rule: any) => rule.type === 'required_status_checks')
    .parameters.required_status_checks.map((check: any) => check.context);
  const dir = new URL('../.github/workflows/', import.meta.url);
  const found: string[] = [];
  for (const file of readdirSync(dir).filter(f => f.endsWith('.yml'))) {
    const workflow = Bun.YAML.parse(readFileSync(new URL(file, dir), 'utf8')) as any;
    for (const job of Object.keys(workflow.jobs ?? {}).filter(job => required.includes(job))) {
      expect({ file, job, merge_group: 'merge_group' in (workflow.on ?? {}) }).toEqual({ file, job, merge_group: true });
      found.push(job);
    }
  }
  expect(found.sort()).toEqual([...required].sort());
});

test('build caches are saved only by runs whose caches a pull request can read', () => {
  // pull_request and merge_group runs are scoped to a temporary ref; what they
  // save is unreadable elsewhere and evicts the default-branch entries
  // (setup-rust explains the 2026-09-13 measurement).
  const files = [
    ...readdirSync(new URL('../.github/workflows/', import.meta.url)).filter(f => f.endsWith('.yml')).map(f => `../.github/workflows/${f}`),
    ...readdirSync(new URL('../.github/actions/', import.meta.url))
      .filter(dir => existsSync(new URL(`../.github/actions/${dir}/action.yml`, import.meta.url)))
      .map(dir => `../.github/actions/${dir}/action.yml`),
  ];
  let saves = 0;
  for (const file of files) {
    const parsed = Bun.YAML.parse(readFileSync(new URL(file, import.meta.url), 'utf8')) as any;
    const steps = [
      ...(parsed.runs?.steps ?? []),
      ...Object.values<any>(parsed.jobs ?? {}).flatMap(job => job.steps ?? []),
    ];
    for (const step of steps) {
      const uses = String(step.uses ?? '');
      const condition = uses.startsWith('actions/cache/save@') ? String(step.if ?? '')
        : step.with?.['save-if'] !== undefined ? String(step.with['save-if'])
        : null;
      if (condition === null) continue;
      saves++;
      for (const event of ['pull_request', 'merge_group']) {
        expect({ file, step: step.name ?? uses, excludes: condition.includes(`github.event_name != '${event}'`) })
          .toEqual({ file, step: step.name ?? uses, excludes: true });
      }
    }
  }
  expect(saves).toBeGreaterThanOrEqual(3);
});
