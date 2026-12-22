#!/usr/bin/env bun
// Pins the Ubuntu libraries the AppImage bundles. packaging/linux-libs.json
// names one Ubuntu archive snapshot and the version of every package that
// supplies a bundled library.
//
//   bun scripts/linux-libs.ts sources            print the apt source for the pinned snapshot
//   bun scripts/linux-libs.ts packages           print the pins as apt arguments
//   bun scripts/linux-libs.ts check <usr/lib>    fail if the AppImage bundles anything else
//   bun scripts/linux-libs.ts security           fail if Ubuntu has a newer security release
//   bun scripts/linux-libs.ts update [snapshot]  move the pins to a snapshot, by default now

import { readFileSync, writeFileSync } from 'node:fs';
import { basename, join } from 'node:path';
import { gunzipSync } from 'node:zlib';
import { ROOT } from './lib/repo';
import { debianOwner, sharedObjects } from './third-party-notices';

const LOCK = join(ROOT, 'packaging/linux-libs.json');
const SUITE = 'noble';
const SNAPSHOT = /^\d{8}T\d{6}Z$/;

export interface Lock { snapshot: string; packages: Record<string, string> }
type Versions = Map<string, string>;

export function parseLock(text: string): Lock {
  const lock = JSON.parse(text) as Lock;
  if (!SNAPSHOT.test(lock.snapshot)) throw new Error(`not a snapshot date: ${lock.snapshot}`);
  if (Object.keys(lock.packages ?? {}).length === 0) throw new Error('no packages are pinned');
  return lock;
}

export const archive = (snapshot: string) => `https://snapshot.ubuntu.com/ubuntu/${snapshot}/`;

export const aptSource = (snapshot: string) => `Types: deb
URIs: ${archive(snapshot)}
Suites: ${SUITE} ${SUITE}-updates ${SUITE}-security
Components: main universe
Signed-By: /usr/share/keyrings/ubuntu-archive-keyring.gpg
`;

function order(char: string | undefined): number {
  if (char === undefined) return 0;
  if (char === '~') return -1;
  return /[a-z]/i.test(char) ? char.charCodeAt(0) : char.charCodeAt(0) + 256;
}

function comparePart(a: string, b: string): number {
  const split = (s: string) => s.match(/\D+|\d+/g) ?? [];
  const [x, y] = [split(a), split(b)].map((parts) => (/^\d/.test(parts[0] ?? '') ? ['', ...parts] : parts)) as [string[], string[]];
  for (let i = 0; i < Math.max(x.length, y.length); i++) {
    const [p, q] = [x[i] ?? '', y[i] ?? ''];
    if (i % 2) {
      const diff = BigInt(p || '0') - BigInt(q || '0');
      if (diff !== 0n) return diff < 0n ? -1 : 1;
      continue;
    }
    for (let j = 0; j < Math.max(p.length, q.length); j++) {
      const diff = order(p[j]) - order(q[j]);
      if (diff) return Math.sign(diff);
    }
  }
  return 0;
}

/** dpkg's version order: epoch, upstream version, then Debian revision. */
export function compareVersions(a: string, b: string): number {
  const split = (v: string) => {
    const colon = v.indexOf(':');
    const rest = v.slice(colon + 1);
    const dash = rest.lastIndexOf('-');
    return {
      epoch: colon < 0 ? 0 : Number(v.slice(0, colon)),
      upstream: dash < 0 ? rest : rest.slice(0, dash),
      revision: dash < 0 ? '0' : rest.slice(dash + 1),
    };
  };
  const [x, y] = [split(a), split(b)];
  return Math.sign(x.epoch - y.epoch) || comparePart(x.upstream, y.upstream) || comparePart(x.revision, y.revision);
}

/** The newest version of each package a `Packages` index lists. */
export function indexVersions(index: string, into: Versions = new Map()): Versions {
  for (const record of index.split('\n\n')) {
    const name = /^Package: (\S+)$/m.exec(record)?.[1];
    const version = /^Version: (\S+)$/m.exec(record)?.[1];
    if (!name || !version) continue;
    const known = into.get(name);
    if (known === undefined || compareVersions(known, version) < 0) into.set(name, version);
  }
  return into;
}

type Fetch = (url: string) => Promise<Response>;

async function fetchVersions(base: string, suites: string[], get: Fetch = fetch): Promise<Versions> {
  const versions: Versions = new Map();
  for (const suite of suites) {
    for (const component of ['main', 'universe']) {
      const url = `${base}dists/${suite}/${component}/binary-amd64/Packages.gz`;
      const response = await get(url);
      if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
      indexVersions(gunzipSync(Buffer.from(await response.arrayBuffer())).toString(), versions);
    }
  }
  if (versions.size === 0) throw new Error(`${base}: the package index is empty`);
  return versions;
}

export function pinned(lock: Lock, versions: Versions): Lock['packages'] {
  return Object.fromEntries(Object.keys(lock.packages).sort().map((name) => {
    const version = versions.get(name);
    if (!version) throw new Error(`${name} is not in the Ubuntu archive any more; remove it, or pin its replacement`);
    return [name, version];
  }));
}

/** Pins behind `versions`, as `name: pinned -> newer`. */
export function behind(lock: Lock, versions: Versions): string[] {
  return Object.entries(lock.packages).flatMap(([name, version]) => {
    const newest = versions.get(name);
    return newest && compareVersions(version, newest) < 0 ? [`${name}: ${version} -> ${newest}`] : [];
  });
}

/** What the AppImage bundles that the pins do not describe. */
export function bundleProblems(lock: Lock, bundled: Versions): string[] {
  if (bundled.size === 0) return ['no bundled library belongs to an Ubuntu package'];
  return [...bundled].sort().flatMap(([name, version]) => {
    const pin = lock.packages[name];
    if (pin === version) return [];
    return [pin ? `${name}: bundled ${version}, pinned ${pin}` : `${name}: bundled ${version}, not pinned`];
  });
}

const DAY = 86_400_000;

/** Ubuntu republishes the security suite almost daily, so an old one means the
 *  check would miss fixes. */
export function assertCurrent(release: string, now: Date): void {
  const date = Date.parse(/^Date: (.+)$/m.exec(release)?.[1] ?? '');
  if (Number.isNaN(date)) throw new Error('the security suite has no date');
  if (now.getTime() - date > 14 * DAY) throw new Error(`the security suite is stale: ${new Date(date).toISOString()}`);
}

export const snapshotAt = (now: Date) => now.toISOString().replace(/[-:]|\.\d+/g, '');

/** What Ubuntu's security suite holds now, over HTTPS. */
async function securityVersions(lock: Lock, now: Date, get: Fetch): Promise<Versions> {
  const base = archive(snapshotAt(now));
  const url = `${base}dists/${SUITE}-security/InRelease`;
  const response = await get(url);
  if (!response.ok) throw new Error(`${url}: HTTP ${response.status}`);
  assertCurrent(await response.text(), now);
  const versions = await fetchVersions(base, [`${SUITE}-security`], get);
  if (!Object.keys(lock.packages).some((name) => versions.has(name))) throw new Error('the security suite lists none of the pinned packages');
  return versions;
}

function installedVersion(name: string): string {
  const found = Bun.spawnSync(['dpkg-query', '-W', '-f=${Version}\n', name], { stderr: 'inherit' });
  if (found.exitCode !== 0) throw new Error(`dpkg-query failed for ${name}`);
  return found.stdout.toString().split('\n')[0]!.trim();
}

function fail(title: string, problems: string[], advice: string): number {
  for (const problem of problems) console.log(`::error title=${title}::${problem}`);
  console.error(advice);
  return 1;
}

/** The exit code for a packed AppImage's `usr/lib`. */
export function checkBundle(lock: Lock, libs: string, owner = debianOwner, installed = installedVersion): number {
  const owners = new Set(sharedObjects(libs).map((path) => owner(basename(path))).filter((name) => name !== null));
  const problems = bundleProblems(lock, new Map([...owners].map((name) => [name, installed(name)])));
  if (problems.length) return fail('AppImage libraries differ from the pins', problems, 'Correct packaging/linux-libs.json, or run `bun scripts/linux-libs.ts update`.');
  for (const name of Object.keys(lock.packages)) if (!owners.has(name)) console.log(`::notice title=Unused library pin::${name} is no longer bundled`);
  console.log(`linux-libs: ${owners.size} bundled packages match the pins`);
  return 0;
}

/** The exit code for the daily check. */
export async function checkSecurity(lock: Lock, now = new Date(), get: Fetch = fetch): Promise<number> {
  const stale = behind(lock, await securityVersions(lock, now, get));
  if (stale.length) return fail('Ubuntu has a security release', stale, 'Run `bun scripts/linux-libs.ts update` and open a deps/ pull request.');
  console.log(`linux-libs: no newer security release for ${Object.keys(lock.packages).length} packages`);
  return 0;
}

async function main([command, argument]: string[]): Promise<number> {
  const lock = parseLock(readFileSync(LOCK, 'utf8'));
  switch (command) {
    case 'sources':
      process.stdout.write(aptSource(lock.snapshot));
      return 0;
    case 'packages':
      console.log(Object.entries(lock.packages).map(([name, version]) => `${name}=${version}`).join('\n'));
      return 0;
    case 'check':
      if (!argument) break;
      return checkBundle(lock, argument);
    case 'security':
      return checkSecurity(lock);
    case 'update': {
      const snapshot = argument ?? snapshotAt(new Date());
      if (!SNAPSHOT.test(snapshot)) throw new Error(`not a snapshot date: ${snapshot}`);
      const packages = pinned(lock, await fetchVersions(archive(snapshot), [SUITE, `${SUITE}-updates`, `${SUITE}-security`]));
      for (const line of behind(lock, new Map(Object.entries(packages)))) console.log(line);
      writeFileSync(LOCK, `${JSON.stringify({ snapshot, packages }, null, 2)}\n`);
      return 0;
    }
  }
  console.error('Usage: bun scripts/linux-libs.ts sources | packages | check <usr/lib> | security | update [snapshot]');
  return 2;
}

if (import.meta.main) process.exit(await main(process.argv.slice(2)));
