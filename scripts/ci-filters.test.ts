import { expect, test } from 'bun:test';
import { readdirSync, readFileSync } from 'node:fs';

function load(name: string) {
  const workflow = Bun.YAML.parse(readFileSync(new URL(`../.github/workflows/${name}`, import.meta.url), 'utf8')) as any;
  const filterStep = workflow.jobs.changes.steps.find((step: any) => step.id === 'filter');
  expect(filterStep.with['predicate-quantifier']).toBe('some-with-excludes');
  return { workflow, filters: Bun.YAML.parse(filterStep.with.filters) as Record<string, string[]> };
}

// paths-filter's `some-with-excludes`: any positive pattern matches and no `!` pattern does.
function matches(patterns: string[], path: string) {
  const glob = (pattern: string) => new Bun.Glob(pattern).match(path);
  return patterns.filter(p => !p.startsWith('!')).some(glob)
    && !patterns.filter(p => p.startsWith('!')).some(p => glob(p.slice(1)));
}

test('an instruction file under a code path does not start native jobs', () => {
  const native = { 'audit.yml': 'rust_code', 'ui-smoke.yml': 'desktop' };
  for (const [name, filter] of Object.entries(native)) {
    const { filters } = load(name);
    for (const path of ['rust/AGENTS.md', 'rust/wfm-trading/AGENTS.md', 'rust/game-acquisition/AGENTS.md', 'rust/wfm-client/AGENTS.md', 'frontend/AGENTS.md']) {
      expect({ name, path, native: matches(filters[filter], path) }).toEqual({ name, path, native: false });
      expect({ name, path, docs: matches(filters.docs_only, path) }).toEqual({ name, path, docs: true });
    }
    expect(matches(filters[filter], 'rust/wfm-trading/src/lib.rs')).toBe(true);
    expect(matches(filters[filter], 'rust/game-acquisition/src/scan.rs')).toBe(true);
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
  expect(onEverySchedule.sort()).toEqual(['bun-audit', 'cargo-audit']);
  for (const name of ['cargo-test', 'cargo-clippy', 'frontend-unit', 'responsive', 'cargo-shear']) {
    expect(workflow.jobs[name].if).toContain(`github.event.schedule == '${weekly}'`);
  }
});

test('minisign and the Tauri Linux packages are installed only by their setup actions', () => {
  // Each job used to carry its own apt list, and the copies drifted apart.
  const dir = new URL('../.github/workflows/', import.meta.url);
  const direct: string[] = [];
  let tauri = 0;
  for (const name of readdirSync(dir).filter(name => name.endsWith('.yml'))) {
    const workflow = Bun.YAML.parse(readFileSync(new URL(name, dir), 'utf8')) as any;
    for (const [job, body] of Object.entries<any>(workflow.jobs ?? {})) {
      for (const step of body.steps ?? []) {
        if (/apt-get[^\n]*install[^\n]*\b(minisign|libwebkit2gtk)/.test(step.run ?? '')) direct.push(`${name} ${job}`);
        if (step.uses === './.github/actions/setup-tauri-linux') tauri++;
      }
    }
  }
  expect(direct).toEqual([]);
  expect(tauri).toBeGreaterThanOrEqual(4);
});
