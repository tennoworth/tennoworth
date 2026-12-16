import { expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { CHECKSUMS_PUBLIC_KEY, CHECKS, LATEST_RELEASE_URL, MANIFEST_URL, MAX_BYTES, MAX_CHECKSUMS_BYTES, PLATFORMS, checkManifest, get, hostLimit, minisign, parseArgs, run, type Context } from './check-public-endpoints';

const read = (path: string) => readFileSync(new URL(`../${path}`, import.meta.url), 'utf8');
const updaterKey: string = JSON.parse(read('rust/tennoworth-desktop/tauri.conf.json')).plugins.updater.pubkey;
const NOW = Date.parse('2026-12-01T12:00:00Z');
const base = 'https://github.com/tennoworth/tennoworth/releases/download/desktop-v1.2.3';
const goodSums = 'hash  a.exe\nhash  b.AppImage\n';

function signature(name: string, key = updaterKey) {
  const id = Buffer.from(Buffer.from(key, 'base64').toString().split('\n')[1], 'base64').subarray(2, 10);
  const line = Buffer.concat([Buffer.from('ED'), id, Buffer.alloc(64)]).toString('base64');
  return Buffer.from(`untrusted comment: x\n${line}\ntrusted comment: timestamp:1\tfile:${name}\nAAAA\n`).toString('base64');
}
function manifest(change: (m: any) => void = () => {}) {
  const entry = (name: string) => ({ url: `${base}/${name}`, signature: signature(name) });
  const m = { version: '1.2.3', platforms: { 'windows-x86_64': entry('a.exe'), 'windows-x86_64-nsis': entry('a.exe'), 'linux-x86_64': entry('b.AppImage') } };
  change(m);
  return JSON.stringify(m);
}

const envelope = (payload: object) => JSON.stringify({ payload: Buffer.from(JSON.stringify(payload)).toString('base64'), signature: 'policy' });
const good: Record<string, string> = {
  [MANIFEST_URL]: manifest(),
  [`${base}/SHA256SUMS`]: goodSums,
  [`${base}/SHA256SUMS.minisig`]: 'tennoworth-checksums desktop-v1.2.3',
  'https://tennoworth.app/market.json': '{"updated_at":"2026-12-01T10:00:00Z"}',
  'https://tennoworth.app/market.json.minisig': 'market.json',
  'https://tennoworth.app/history.json': '{"generated_at":"2025-01-01T00:00:00Z"}',
  'https://tennoworth.app/history.json.minisig': 'history.json',
  'https://tennoworth.app/wfm-policy.json': envelope({ schema: 1, revision: 2 }),
};
/** A healthy service, with some answers replaced. The fake artifact signature
 *  is the name of the file it signs; the checksums one is its trusted comment. */
function service(changes: Record<string, string | (() => Response)> = {}) {
  const requests: { url: string; init?: RequestInit }[] = [];
  const context: Context = {
    fetch: async (url, init) => {
      requests.push({ url, init });
      const answer = changes[url] ?? good[url];
      if (typeof answer === 'function') return answer();
      if (answer !== undefined) return new Response(answer);
      if (url === LATEST_RELEASE_URL) return new Response(null, { status: 302, headers: { location: 'https://github.com/tennoworth/tennoworth/releases/tag/desktop-v1.2.3' } });
      if (url.startsWith(base)) return new Response('x', { status: 206, headers: { 'content-range': 'bytes 0-0/90000000' } });
      return new Response('missing', { status: 404 });
    },
    verify: (body, signature, key) => {
      if (key === 'checksums-key') {
        if (signature === 'invalid-signature') throw new Error('the signature does not match');
        if (signature === 'tennoworth-checksums desktop-v1.2.3' && Buffer.from(body).toString() !== goodSums) throw new Error('the signature does not match');
        return signature;
      }
      if (key === 'policy-key' && signature === 'policy') return 'tennoworth-artifact policy';
      if (key === 'artifact-key') return `tennoworth-artifact ${signature}`;
      throw new Error('the signature does not match');
    },
    now: () => NOW, updaterKey, checksumsKey: 'checksums-key', artifactKey: 'artifact-key', policyKey: 'policy-key',
  };
  return { context, requests };
}
async function failures(changes: Parameters<typeof service>[0]) {
  const lines: string[] = [];
  return { failed: await run(service(changes).context, async () => {}, (line) => lines.push(line)), lines };
}

test('a healthy service passes with GET requests only', async () => {
  const { context, requests } = service();
  const lines: string[] = [];
  expect(await run(context, async () => {}, (line) => lines.push(line))).toEqual([]);
  expect(lines).toContain('ok checksums: desktop-v1.2.3 checksums signed');
  for (const { url, init } of requests) {
    expect(init?.method ?? 'GET').toBe('GET');
    expect(init?.body).toBeUndefined();
    expect(url).not.toContain('/api/');
  }
  // Each bundle once, one byte of it; the 13 requests each run once.
  const bundles = requests.filter(({ url }) => url.startsWith(base) && !url.split('/').pop()!.startsWith('SHA256SUMS'));
  expect(bundles.map(({ url }) => url)).toEqual([`${base}/a.exe`, `${base}/b.AppImage`]);
  expect(bundles.every(({ init }) => (init?.headers as any).range === 'bytes=0-0')).toBe(true);
  expect(requests.map(({ url }) => url)).toEqual([
    MANIFEST_URL, `${base}/a.exe`, `${base}/b.AppImage`,
    MANIFEST_URL, LATEST_RELEASE_URL, `${base}/SHA256SUMS`, `${base}/SHA256SUMS.minisig`,
    'https://tennoworth.app/market.json', 'https://tennoworth.app/market.json.minisig',
    'https://tennoworth.app/history.json', 'https://tennoworth.app/history.json.minisig',
    'https://tennoworth.app/definitions.json',
    'https://tennoworth.app/wfm-policy.json',
  ]);
});

test('each kind of bad answer fails its own check', async () => {
  const site = 'https://tennoworth.app';
  const cases: [string, string, string | (() => Response)][] = [
    ['market', `${site}/market.json`, '{"updated_at":"2026-12-01T03:59:00Z"}'],
    ['market', `${site}/market.json`, '{"updated_at":"2026-12-01T13:01:00Z"}'],
    ['market', `${site}/market.json`, '{"updated_at":"soon"}'],
    ['market', `${site}/market.json`, () => new Response('', { status: 503 })],
    ['market', `${site}/market.json`, () => { throw new Error('offline'); }],
    ['market', `${site}/market.json.minisig`, 'history.json'],
    ['market', `${site}/market.json.minisig`, 'x'.repeat(MAX_BYTES.signature + 1)],
    ['history', `${site}/history.json`, '<!doctype html>'],
    ['policy', `${site}/wfm-policy.json`, () => new Response('', { status: 404 })],
    ['policy', `${site}/wfm-policy.json`, envelope({ schema: 2, revision: 2 })],
    ['policy', `${site}/wfm-policy.json`, '{"payload":""}'],
    ['definitions', `${site}/definitions.json`, () => new Response('', { status: 500 })],
    ['definitions', `${site}/definitions.json`, '<!doctype html>'],
    ['definitions', `${site}/definitions.json`, envelope({ schema: 1, revision: 2 })],
    ['checksums', `${base}/SHA256SUMS`, () => new Response('', { status: 404 })],
    ['checksums', `${base}/SHA256SUMS`, 'x'.repeat(MAX_CHECKSUMS_BYTES + 1)],
    ['checksums', `${base}/SHA256SUMS`, 'hash  a.exe\nhash  b.AppImage\nhash  c.exe\n'],
    ['checksums', `${base}/SHA256SUMS.minisig`, () => new Response('', { status: 404 })],
    ['checksums', `${base}/SHA256SUMS.minisig`, 'invalid-signature'],
    ['checksums', `${base}/SHA256SUMS.minisig`, 'tennoworth-checksums desktop-v1.2.2'],
    ['checksums', `${base}/SHA256SUMS.minisig`, 'x'.repeat(MAX_BYTES.signature + 1)],
    ['checksums', LATEST_RELEASE_URL, () => new Response(null, { status: 302, headers: { location: 'https://github.com/tennoworth/tennoworth/releases/tag/desktop-v1.2.2' } })],
    ['checksums', MANIFEST_URL, manifest((m) => { m.platforms['windows-x86_64'] = { url: `${base}/c.exe`, signature: signature('c.exe') }; })],
    ['update', `${base}/b.AppImage`, () => new Response('', { status: 404 })],
    ['update', `${base}/b.AppImage`, () => new Response('x', { status: 206, headers: { 'content-range': 'bytes 0-0/12' } })],
  ];
  for (const [name, url, answer] of cases) {
    expect({ url, failed: (await failures({ [url]: answer })).failed }).toEqual({ url, failed: [name] });
  }
  // The manifest names the live release, so its failure fails both checks.
  expect((await failures({ [MANIFEST_URL]: () => new Response('', { status: 404 }) })).failed).toEqual(['update', 'checksums']);
  expect((await failures({ [MANIFEST_URL]: 'not json' })).failed).toEqual(['update', 'checksums']);
  expect((await failures({ [`${site}/definitions.json`]: envelope({ purpose: 'scan-definitions' }) })).failed).toEqual([]);
  const wrongKey = service();
  wrongKey.context.checksumsKey = 'wrong-key';
  expect(await run(wrongKey.context, async () => {}, () => {}, { checksums: CHECKS.checksums })).toEqual(['checksums']);
});

test('--allow-stale-market passes an old snapshot and says so, and nothing else', async () => {
  const site = 'https://tennoworth.app';
  const old = { [`${site}/market.json`]: '{"updated_at":"2026-12-01T03:59:00Z"}' };
  const allowed = service(old);
  allowed.context.allowStaleMarket = true;
  const lines: string[] = [];
  expect(await run(allowed.context, async () => {}, (line) => lines.push(line), { market: CHECKS.market })).toEqual([]);
  expect(lines).toEqual(['ok market: 2026-12-01T03:59:00Z, older than 8 h, allowed by --allow-stale-market']);
  expect((await failures(old)).failed).toEqual(['market']);
  // A snapshot from the future, or one signed for another file, still fails.
  for (const changes of [
    { [`${site}/market.json`]: '{"updated_at":"2026-12-01T13:01:00Z"}' },
    { ...old, [`${site}/market.json.minisig`]: 'history.json' },
  ]) {
    const { context } = service(changes);
    context.allowStaleMarket = true;
    expect(await run(context, async () => {}, () => {}, { market: CHECKS.market })).toEqual(['market']);
  }
});

test('the pinned checksum key matches the release workflow', () => {
  const release = Bun.YAML.parse(read('.github/workflows/release-desktop.yml')) as any;
  expect(CHECKSUMS_PUBLIC_KEY).toBe(release.env.CHECKSUMS_PUBLIC_KEY);
});

test('the manifest must offer this version on every platform, signed by our key for that file', () => {
  expect(checkManifest(manifest(), updaterKey)).toHaveLength(2);
  const otherKey = Buffer.from(`x\n${Buffer.alloc(42, 7).toString('base64')}\n`).toString('base64');
  const bad: ((m: any) => void)[] = [
    (m) => { m.version = 'latest'; },
    (m) => { m.version = '1.2.4'; },
    (m) => { m.platforms['linux-x86_64'].url = 'https://example.com/b.AppImage'; },
    (m) => { m.platforms['linux-x86_64'].url = `${base}/../b.AppImage`; },
    (m) => { m.platforms['linux-x86_64'].signature = signature('a.exe'); },
    (m) => { m.platforms['linux-x86_64'].signature = signature('b.AppImage', otherKey); },
    (m) => { m.platforms['linux-x86_64'].signature = ''; },
    ...PLATFORMS.map((platform) => (m: any) => { delete m.platforms[platform]; }),
  ];
  for (const change of bad) expect(() => checkManifest(manifest(change), updaterKey)).toThrow();
});

test('a check fails only after three attempts, and a passing one is not repeated', async () => {
  const calls = { flaky: 0, down: 0, fine: 0 };
  const waits: number[] = [];
  const failed = await run(service().context, async (ms) => waits.push(ms), () => {}, {
    flaky: async () => { if (++calls.flaky < 3) throw new Error('not yet'); return ''; },
    down: async () => { calls.down++; throw new Error('down'); },
    fine: async () => { calls.fine++; return ''; },
  });
  expect(failed).toEqual(['down']);
  expect(calls).toEqual({ flaky: 3, down: 3, fine: 1 });
  expect(waits).toEqual([300_000, 300_000]);
});

test('--only and --attempts narrow a run, and anything else is refused', async () => {
  expect(parseArgs([])).toEqual({ checks: CHECKS, attempts: 3, allowStaleMarket: false });
  expect(parseArgs(['--allow-stale-market', '--only', 'market']).allowStaleMarket).toBe(true);
  const { checks, attempts } = parseArgs(['--only', 'market,history', '--attempts', '1']);
  expect(Object.keys(checks)).toEqual(['market', 'history']);
  expect(checks.market).toBe(CHECKS.market);
  expect(attempts).toBe(1);
  for (const args of [['--only', 'market,nope'], ['--only', ''], ['--attempts', '0'], ['--attempts', '1.5'], ['--attempts'], ['--retries', '1']]) {
    expect(() => parseArgs(args)).toThrow();
  }
  let calls = 0;
  const waits: number[] = [];
  const failed = await run(service().context, async (ms) => waits.push(ms), () => {}, { down: async () => { calls++; throw new Error('down'); } }, 1);
  expect({ failed, calls, waits }).toEqual({ failed: ['down'], calls: 1, waits: [] });
});

test('the release preflight checks the live data with this script, once', () => {
  const preflight = (Bun.YAML.parse(read('.github/workflows/release-desktop.yml')) as any).jobs.preflight;
  const steps: any[] = preflight.steps;
  // release.test.ts runs this step, with and without the market-age override.
  const check = steps.findIndex((step) => step.name === 'Verify signed live data');
  expect(check).toBeGreaterThan(-1);
  expect(steps[check].run).toContain('args=(--only market,history --attempts 1)');
  expect(steps[check].run).toContain('bun scripts/check-public-endpoints.ts "${args[@]}"');
  expect(steps.slice(0, check).some((step) => step.uses === './.github/actions/setup-minisign')).toBe(true);
  // The policy is checked by the Rust verifier the app itself uses.
  expect(steps.some((step) => /-p wfm-client --bin wfm-policy/.test(step.run ?? ''))).toBe(true);
  expect(JSON.stringify(steps)).not.toContain('tennoworth.app/market.json');
});

test('a retry fetches a file and its signature together', async () => {
  let served = 0;
  const { context, requests } = service({
    'https://tennoworth.app/market.json.minisig': () => new Response(++served === 1 ? 'history.json' : 'market.json'),
  });
  expect(await run(context, async () => {}, () => {}, { market: CHECKS.market })).toEqual([]);
  expect(requests.map(({ url }) => url.split('/').pop())).toEqual(['market.json', 'market.json.minisig', 'market.json', 'market.json.minisig']);
});

test('a body over the limit is refused', async () => {
  const answer = async () => new Response('12345');
  expect((await get(answer, 'x', 5)).body).toHaveLength(5);
  await expect(get(answer, 'x', 4)).rejects.toThrow('more than 4 bytes');
});

test('the limits are the ones the host check and the desktop use', () => {
  expect(hostLimit('MAX_SNAPSHOT_AGE_HOURS')).toBe(8);
  expect(hostLimit('FUTURE_SKEW_SECONDS')).toBe(3600);
  expect(() => hostLimit('FUTURE_SKEW_SECONDS', '')).toThrow();
  const limit = (path: string, pattern: RegExp) => {
    const value = read(path).match(pattern)?.[1];
    if (!value) throw new Error(`${path} no longer matches ${pattern}`);
    return value.replaceAll('_', '').split('*').reduce((total, part) => total * Number(part), 1);
  };
  const market = 'rust/tennoworth-desktop/src/services/market';
  const artifact = (name: string) => limit(`${market}/cache.rs`, new RegExp(`const ${name}: ArtifactSpec = [^;]*?max_bytes: ([\\d_* ]+),`));
  expect({
    'market.json': artifact('MARKET'),
    'history.json': artifact('HISTORY'),
    signature: limit(`${market}/cache.rs`, /MAX_SIGNATURE_BYTES: usize = ([\d_* ]+);/),
    'definitions.json': limit(`${market}/definitions.rs`, /MAX_DEFINITION_BYTES: usize = ([\d_* ]+);/),
    'wfm-policy.json': limit('rust/wfm-client/src/policy.rs', /MAX_POLICY_BYTES: u64 = ([\d_* ]+);/),
  }).toEqual(MAX_BYTES);
});

// Both CI jobs that run this file, audit's deploy-validation and
// public-endpoints.yml, install minisign, so there a missing binary fails.
test.skipIf(!process.env.CI && !Bun.which('minisign'))('minisign accepts the shared fixture and refuses changes to it', () => {
  const fixture = JSON.parse(read('tests/fixtures/artifact-signature/cases.json'));
  const body = Buffer.from(fixture.body);
  const signed: string = fixture.signatures.market_json;
  expect(minisign(body, signed, fixture.public_key)).toBe('tennoworth-artifact market.json');
  expect(minisign(body, fixture.signatures.labelled_history_json, fixture.public_key)).toBe('tennoworth-artifact history.json');
  expect(() => minisign(Buffer.from('changed'), signed, fixture.public_key)).toThrow();
  expect(() => minisign(body, signed.replace('market.json', 'other.json'), fixture.public_key)).toThrow();
  expect(() => minisign(body, signed.replace('\nRUT', '\nRWT'), fixture.public_key)).toThrow('prehashed');
  expect(() => minisign(body, '', fixture.public_key)).toThrow();
});

test('the workflow only reads, on its own schedule, outside the audit gate', () => {
  const source = read('.github/workflows/public-endpoints.yml');
  const workflow = Bun.YAML.parse(source) as any;
  expect(Object.keys(workflow.on).sort()).toEqual(['schedule', 'workflow_dispatch']);
  expect(workflow.on.schedule).toEqual([{ cron: '13,43 * * * *' }]);
  expect(workflow.permissions).toEqual({ contents: 'read' });
  expect(workflow.concurrency.group).toBe('public-endpoints');
  expect(source).not.toContain('secrets.');
  const job = workflow.jobs['public-endpoints'];
  expect(job.permissions).toBeUndefined();
  expect(job['continue-on-error']).toBeUndefined();
  // Three attempts of thirteen requests, each up to a minute, and two waits.
  expect(job['timeout-minutes']).toBeGreaterThanOrEqual(3 * 13 + 10);
  expect(job.steps.map((step: any) => step.run)).toContain('bun scripts/check-public-endpoints.ts');
  expect(read('.github/workflows/audit.yml')).not.toContain('run: bun scripts/check-public-endpoints.ts');
});
