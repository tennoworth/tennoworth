// Checks, from outside, what the installed apps fetch: the update manifest, its
// downloads, the live release's signed checksum list and the signed data.
// `public-endpoints.yml` runs it on a schedule.
//
// It only sends GET requests, never to a collector, and runs nothing it
// downloads. A reachable download does not prove that an update works.
//
// Needs `minisign` and, as release builds do, TENNOWORTH_ARTIFACT_PUBLIC_KEY
// and TENNOWORTH_WFM_POLICY_PUBLIC_KEY.
//
// `--only market,history` runs those checks alone and `--attempts 1` fails on
// the first miss: the release preflight uses both, to refuse a release while
// the box serves live data the new build would reject. `--allow-stale-market`
// passes a market snapshot older than the host check's limit, saying so in its
// line; the signature, size and future-skew checks still apply. The preflight
// passes it only when the release was dispatched with `allow_stale_market`.
//
// Exit status: 0 healthy, 1 something failed every attempt, 2 it could not run.
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { read } from './lib/repo';

export const MANIFEST_URL: string = JSON.parse(read('rust/tennoworth-desktop/tauri.conf.json')).plugins.updater.endpoints[0];
export const LATEST_RELEASE_URL = 'https://github.com/tennoworth/tennoworth/releases/latest';
const RELEASES = 'https://github.com/tennoworth/tennoworth/releases/download';
const SITE = 'https://tennoworth.app';
export const PLATFORMS = ['windows-x86_64', 'windows-x86_64-nsis', 'linux-x86_64'];
// The release checksum key; the workflow, README.md and SECURITY.md must carry
// the same one.
export const CHECKSUMS_PUBLIC_KEY = 'RWSvRj+QXxibYKqhmmiFYFGeA4UjC8Cxy11bjNHob09jd5lkyokpDKT5';

// The desktop's own limits; the test reads them from its source.
export const MAX_BYTES = {
  'market.json': 32 * 1024 * 1024,
  'history.json': 64 * 1024 * 1024,
  signature: 4096,
  'definitions.json': 64 * 1024,
  'wfm-policy.json': 65_536,
};
const MAX_MANIFEST_BYTES = 256 * 1024;
// A checksum list has a handful of lines; an error page is not.
export const MAX_CHECKSUMS_BYTES = 16 * 1024;
// Every real bundle is far larger; an error page is not.
const MIN_BUNDLE_BYTES = 1024 * 1024;
const ATTEMPTS = 3;
const BETWEEN_ATTEMPTS_MS = 5 * 60 * 1000;
const REQUEST_MS = 60_000;

export type Fetch = (url: string, init?: RequestInit) => Promise<Response>;
/** Returns the trusted comment, and throws when the signature is not valid. */
export type Verify = (body: Uint8Array, signature: string, key: string) => string;

export interface Context {
  fetch: Fetch;
  verify: Verify;
  now: () => number;
  updaterKey: string;
  checksumsKey: string;
  artifactKey: string;
  policyKey: string;
  allowStaleMarket?: boolean;
}

/** The age limits belong to the host check, so they are read from it. */
export function hostLimit(name: 'MAX_SNAPSHOT_AGE_HOURS' | 'FUTURE_SKEW_SECONDS', script = read('deploy/bin/host-check.sh')): number {
  const value = script.match(new RegExp(`^${name}=(\\d+)$`, 'm'))?.[1];
  if (!value) throw new Error(`host-check.sh does not set ${name}`);
  return Number(value);
}

/** Reads at most `max` bytes, whatever the length header says. */
export async function get(fetch: Fetch, url: string, max: number): Promise<{ status: number; body: Uint8Array }> {
  const response = await fetch(url, { headers: { 'cache-control': 'no-cache' }, signal: AbortSignal.timeout(REQUEST_MS) });
  const chunks: Uint8Array[] = [];
  let size = 0;
  const reader = response.body?.getReader();
  for (let part = await reader?.read(); part && !part.done; part = await reader?.read()) {
    size += part.value.length;
    if (size > max) {
      await reader?.cancel();
      throw new Error(`more than ${max} bytes`);
    }
    chunks.push(part.value);
  }
  return { status: response.status, body: Buffer.concat(chunks) };
}

async function getOk(fetch: Fetch, url: string, max: number): Promise<Uint8Array> {
  const { status, body } = await get(fetch, url, max);
  if (status !== 200) throw new Error(`HTTP ${status}`);
  return body;
}

const text = (body: Uint8Array) => new TextDecoder('utf-8', { fatal: true }).decode(body);

/** The base64 on a Minisign signature's or public key's second line. */
function minisignLine(file: string): Buffer {
  return Buffer.from(file.split('\n')[1] ?? '', 'base64');
}

export const minisign: Verify = (body, signature, key) => {
  // The apps refuse the older format, which minisign still accepts.
  if (minisignLine(signature).subarray(0, 2).toString() !== 'ED') throw new Error('not a prehashed signature');
  const dir = mkdtempSync(join(tmpdir(), 'endpoints-'));
  try {
    writeFileSync(join(dir, 'key.pub'), `untrusted comment: key\n${key.trim()}\n`);
    writeFileSync(join(dir, 'body'), body);
    writeFileSync(join(dir, 'sig'), signature);
    const run = Bun.spawnSync(['minisign', '-V', '-p', join(dir, 'key.pub'), '-m', join(dir, 'body'), '-x', join(dir, 'sig')]);
    const comment = run.stdout.toString().match(/^Trusted comment: (.*)$/m)?.[1];
    if (run.exitCode !== 0 || comment === undefined) throw new Error('the signature does not match');
    return comment;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
};

/** Checks everything but the bundles' contents, and returns their addresses. */
export function checkManifest(raw: string, updaterKey: string): string[] {
  const manifest = JSON.parse(raw);
  if (!/^\d+\.\d+\.\d+$/.test(manifest.version)) throw new Error('the version is not X.Y.Z');
  const keyId = minisignLine(Buffer.from(updaterKey, 'base64').toString()).subarray(2, 10);
  if (keyId.length !== 8) throw new Error('the updater public key cannot be read');
  const urls = PLATFORMS.map((platform) => {
    const entry = manifest.platforms?.[platform];
    if (typeof entry?.url !== 'string' || typeof entry.signature !== 'string') throw new Error(`${platform} has no download`);
    const base = `${RELEASES}/desktop-v${manifest.version}/`;
    const name = entry.url.slice(base.length);
    if (!entry.url.startsWith(base) || !/^[\w.-]+$/.test(name)) throw new Error(`${platform} is not a download of ${manifest.version}`);
    const signature = Buffer.from(entry.signature, 'base64').toString();
    if (!minisignLine(signature).subarray(2, 10).equals(keyId)) throw new Error(`${platform} is signed by another key`);
    if (!new RegExp(`^trusted comment: .*\\bfile:${name.replaceAll('.', '\\.')}$`, 'm').test(signature)) throw new Error(`${platform} has another file's signature`);
    return entry.url;
  });
  return [...new Set(urls)];
}

/** Asks for one byte, and drops the body of a server that sends more. */
async function probeDownload(fetch: Fetch, url: string): Promise<void> {
  const response = await fetch(url, { headers: { range: 'bytes=0-0' }, signal: AbortSignal.timeout(REQUEST_MS) });
  await response.body?.cancel();
  const size = response.status === 206
    ? Number(response.headers.get('content-range')?.split('/')[1])
    : response.status === 200 ? Number(response.headers.get('content-length')) : NaN;
  if (!(size >= MIN_BUNDLE_BYTES)) throw new Error(`${url.split('/').pop()}: HTTP ${response.status}, size ${size}`);
}

async function checkUpdate({ fetch, updaterKey }: Context): Promise<string> {
  const manifest = text(await getOk(fetch, MANIFEST_URL, MAX_MANIFEST_BYTES));
  const urls = checkManifest(manifest, updaterKey);
  for (const url of urls) await probeDownload(fetch, url);
  return `version ${JSON.parse(manifest).version}, ${urls.length} downloads`;
}

async function latestReleaseTag(fetch: Fetch): Promise<string> {
  const response = await fetch(LATEST_RELEASE_URL, {
    headers: { 'cache-control': 'no-cache' },
    redirect: 'manual',
    signal: AbortSignal.timeout(REQUEST_MS),
  });
  await response.body?.cancel();
  const location = response.headers.get('location') ?? '';
  const tag = location.match(/\/releases\/tag\/(desktop-v\d+\.\d+\.\d+)\/?$/)?.[1];
  if (!tag) throw new Error('the latest release is not a desktop tag');
  return tag;
}

/** The live release's signed checksum list must name the manifest's downloads. */
async function checkChecksums({ fetch, verify, updaterKey, checksumsKey }: Context): Promise<string> {
  const manifest = text(await getOk(fetch, MANIFEST_URL, MAX_MANIFEST_BYTES));
  const version = JSON.parse(manifest).version;
  if (typeof version !== 'string' || !/^\d+\.\d+\.\d+$/.test(version)) throw new Error('the version is not X.Y.Z');
  const urls = checkManifest(manifest, updaterKey);
  const tag = `desktop-v${version}`;
  const latest = await latestReleaseTag(fetch);
  if (latest !== tag) throw new Error(`releases/latest is ${latest}, the updater manifest is ${tag}`);
  const base = `${RELEASES}/${tag}/`;
  const sums = await getOk(fetch, `${base}SHA256SUMS`, MAX_CHECKSUMS_BYTES);
  const signature = text(await getOk(fetch, `${base}SHA256SUMS.minisig`, MAX_BYTES.signature));
  if (verify(sums, signature, checksumsKey) !== `tennoworth-checksums ${tag}`) throw new Error('the checksum signature is for another release');
  const listed = new Set(
    text(sums)
      .split('\n')
      .map((line) => (line.trim().split(/\s+/).pop() ?? '').replace(/^\*/, ''))
      .filter(Boolean),
  );
  for (const url of urls) {
    const name = url.split('/').pop() ?? '';
    if (!listed.has(name)) throw new Error(`${name} is not in SHA256SUMS`);
  }
  return `${tag} checksums signed`;
}

/** A file and its signature are replaced one after the other, so both are
 *  fetched again on every attempt. */
async function checkArtifact({ fetch, verify, artifactKey }: Context, name: 'market.json' | 'history.json', stampKey: string): Promise<string> {
  const body = await getOk(fetch, `${SITE}/${name}`, MAX_BYTES[name]);
  const signature = text(await getOk(fetch, `${SITE}/${name}.minisig`, MAX_BYTES.signature));
  const comment = verify(body, signature, artifactKey).split(/\s+/);
  if (comment[0] !== 'tennoworth-artifact' || comment[1] !== name) throw new Error('the signature is for another file');
  const stamp = JSON.parse(text(body))[stampKey];
  if (typeof stamp !== 'string' || Number.isNaN(Date.parse(stamp))) throw new Error(`${stampKey} is not a date`);
  return stamp;
}

async function checkMarket(context: Context): Promise<string> {
  const stamp = await checkArtifact(context, 'market.json', 'updated_at');
  const age = context.now() - Date.parse(stamp);
  const hours = hostLimit('MAX_SNAPSHOT_AGE_HOURS');
  if (-age > hostLimit('FUTURE_SKEW_SECONDS') * 1000) throw new Error(`prices are from the future: ${stamp}`);
  if (age > hours * 3_600_000) {
    if (!context.allowStaleMarket) throw new Error(`prices are from ${stamp}`);
    return `${stamp}, older than ${hours} h, allowed by --allow-stale-market`;
  }
  return stamp;
}

async function checkEnvelope({ verify, policyKey }: Context, body: Uint8Array): Promise<Record<string, unknown>> {
  const envelope = JSON.parse(text(body));
  if (Object.keys(envelope).sort().join() !== 'payload,signature') throw new Error('not a signed envelope');
  const payload = Buffer.from(envelope.payload, 'base64');
  verify(payload, envelope.signature, policyKey);
  return JSON.parse(text(payload));
}

async function checkPolicy(context: Context): Promise<string> {
  const policy = await checkEnvelope(context, await getOk(context.fetch, `${SITE}/wfm-policy.json`, MAX_BYTES['wfm-policy.json']));
  if (policy.schema !== 1 || !Number.isSafeInteger(policy.revision) || Number(policy.revision) < 1) throw new Error('not a policy the apps accept');
  return `revision ${policy.revision}`;
}

/** A 404 is normal: this file is published only when a scan fix needs it. So
 *  this cannot notice one that was published and then lost. */
async function checkDefinitions(context: Context): Promise<string> {
  const { status, body } = await get(context.fetch, `${SITE}/definitions.json`, MAX_BYTES['definitions.json']);
  if (status === 404) return 'not published';
  if (status !== 200) throw new Error(`HTTP ${status}`);
  const definitions = await checkEnvelope(context, body);
  if (definitions.purpose !== 'scan-definitions') throw new Error('signed for another purpose');
  return 'published';
}

export const CHECKS: Record<string, (context: Context) => Promise<string>> = {
  update: checkUpdate,
  checksums: checkChecksums,
  market: checkMarket,
  // No age limit: nothing defines how old it may get.
  history: (context) => checkArtifact(context, 'history.json', 'generated_at'),
  definitions: checkDefinitions,
  policy: checkPolicy,
};

/** Runs each check until it passes once. Returns the ones that never did. */
export async function run(context: Context, sleep: (ms: number) => Promise<unknown>, log: (line: string) => void, checks = CHECKS, attempts = ATTEMPTS): Promise<string[]> {
  let left = Object.keys(checks);
  for (let attempt = 1; left.length && attempt <= attempts; attempt++) {
    if (attempt > 1) await sleep(BETWEEN_ATTEMPTS_MS);
    const failed: string[] = [];
    for (const name of left) {
      try {
        log(`ok ${name}: ${await checks[name](context)}`);
      } catch (error) {
        failed.push(name);
        log(`attempt ${attempt} of ${attempts}, ${name}: ${error instanceof Error ? error.message : String(error)}`);
      }
    }
    left = failed;
  }
  return left;
}

/** `--only a,b`, `--attempts n` and `--allow-stale-market`; throws on anything else. */
export function parseArgs(args: string[]): { checks: typeof CHECKS; attempts: number; allowStaleMarket: boolean } {
  let checks = CHECKS;
  let attempts = ATTEMPTS;
  let allowStaleMarket = false;
  for (let i = 0; i < args.length; i++) {
    const flag = args[i];
    if (flag === '--allow-stale-market') {
      allowStaleMarket = true;
      continue;
    }
    const value = args[++i];
    if (value === undefined) throw new Error(`${flag} needs a value`);
    if (flag === '--only') {
      const names = value.split(',');
      const unknown = names.filter((name) => !Object.hasOwn(CHECKS, name));
      if (unknown.length || !value) throw new Error(`unknown check: ${unknown.join(', ') || '(none)'}; known: ${Object.keys(CHECKS).join(', ')}`);
      checks = Object.fromEntries(names.map((name) => [name, CHECKS[name]]));
    } else if (flag === '--attempts') {
      attempts = Number(value);
      if (!Number.isInteger(attempts) || attempts < 1) throw new Error(`--attempts must be a positive integer, not ${value}`);
    } else {
      throw new Error(`unknown argument: ${flag}`);
    }
  }
  return { checks, attempts, allowStaleMarket };
}

if (import.meta.main) {
  let options: ReturnType<typeof parseArgs>;
  try {
    options = parseArgs(process.argv.slice(2));
  } catch (error) {
    console.error(`check-public-endpoints: ${error instanceof Error ? error.message : String(error)}`);
    process.exit(2);
  }
  const artifactKey = process.env.TENNOWORTH_ARTIFACT_PUBLIC_KEY;
  const policyKey = process.env.TENNOWORTH_WFM_POLICY_PUBLIC_KEY;
  if (!artifactKey || !policyKey || !Bun.which('minisign')) {
    console.error('check-public-endpoints: needs minisign and both public keys.');
    process.exit(2);
  }
  const updaterKey: string = JSON.parse(read('rust/tennoworth-desktop/tauri.conf.json')).plugins.updater.pubkey;
  const context: Context = { fetch, verify: minisign, now: Date.now, updaterKey, checksumsKey: CHECKSUMS_PUBLIC_KEY, artifactKey, policyKey, allowStaleMarket: options.allowStaleMarket };
  const failed = await run(context, Bun.sleep, console.log, options.checks, options.attempts);
  for (const name of failed) console.log(`::error title=Public endpoint::${name} failed all ${options.attempts} attempts`);
  process.exit(failed.length ? 1 : 0);
}
