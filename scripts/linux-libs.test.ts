import { describe, expect, test } from 'bun:test';
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { gzipSync } from 'node:zlib';
import { aptSource, assertCurrent, behind, bundleProblems, checkBundle, checkSecurity, compareVersions, indexVersions, parseLock, pinned, snapshotAt } from './linux-libs';
import { ROOT } from './lib/repo';

const lock = (packages: Record<string, string>) => ({ snapshot: '20261222T000000Z', packages });
const workflow = (name: string) => Bun.YAML.parse(readFileSync(join(ROOT, '.github/workflows', name), 'utf8')) as any;

describe('dpkg version order', () => {
  test.each([
    ['1.24.2-1ubuntu0.9', '1.24.2-1ubuntu0.10'],
    ['1.0~rc1-1', '1.0-1'],
    ['9.9-1', '1:0.1-1'],
    ['1.2-1', '1.2+git1-1'],
    ['2.1.28+dfsg1-5ubuntu3.1', '2.1.28+dfsg1-5ubuntu3.2'],
    ['1.2.3-1', '1.2.3-1ubuntu1'],
    ['1.2-0ubuntu1~24.04.1', '1.2-0ubuntu1'],
    ['1.a-1', '1.+-1'],
    ['1.9-1', '1.10-1'],
  ])('%s comes before %s', (older, newer) => {
    expect(compareVersions(older, newer)).toBe(-1);
    expect(compareVersions(newer, older)).toBe(1);
    expect(compareVersions(newer, newer)).toBe(0);
  });
  test('an absent revision is revision 0, and leading zeros do not count', () => {
    expect(compareVersions('1.0', '1.0-0')).toBe(0);
    expect(compareVersions('1.01-1', '1.1-1')).toBe(0);
  });
});

describe('library pins', () => {
  test('the newest version wins whichever suite lists it first', () => {
    const versions = indexVersions('Package: a\nVersion: 1-2\n\nPackage: b\nVersion: 3-1\n\nPackage: a\nVersion: 1-1\n');
    expect([...versions]).toEqual([['a', '1-2'], ['b', '3-1']]);
  });
  test('only a newer release counts as behind', () => {
    const versions = new Map([['old', '1-2'], ['same', '1-1'], ['ahead', '1-1']]);
    expect(behind(lock({ old: '1-1', same: '1-1', ahead: '1-9', gone: '1-1' }), versions)).toEqual(['old: 1-1 -> 1-2']);
  });
  test('moving the pins refuses a package Ubuntu dropped', () => {
    expect(pinned(lock({ a: '1-1' }), new Map([['a', '1-2']]))).toEqual({ a: '1-2' });
    expect(() => pinned(lock({ a: '1-1' }), new Map([['b', '1']]))).toThrow('a is not in the Ubuntu archive');
  });
  test('the bundle may hold nothing that is unpinned or at another version', () => {
    expect(bundleProblems(lock({ a: '1-1', unused: '1' }), new Map([['a', '1-1']]))).toEqual([]);
    expect(bundleProblems(lock({ a: '1-1' }), new Map([['a', '1-2'], ['b', '3']])))
      .toEqual(['a: bundled 1-2, pinned 1-1', 'b: bundled 3, not pinned']);
    expect(bundleProblems(lock({ a: '1-1' }), new Map())).not.toEqual([]);
  });
  test('the security check refuses a stale or undated suite', () => {
    const now = new Date('2026-12-22T00:00:00Z');
    expect(() => assertCurrent('Origin: Ubuntu\nDate: Mon, 21 Dec 2026 22:01:00 UTC\n', now)).not.toThrow();
    expect(() => assertCurrent('Date: Tue, 01 Dec 2026 00:00:00 UTC\n', now)).toThrow('stale');
    expect(() => assertCurrent('<html>', now)).toThrow('no date');
  });
  test('a malformed file is refused', () => {
    expect(() => parseLock('{"snapshot":"today","packages":{"a":"1"}}')).toThrow('not a snapshot date');
    expect(() => parseLock('{"snapshot":"20261222T000000Z","packages":{}}')).toThrow('no packages');
  });
});

test('the check of a packed AppImage fails on a library at another version', () => {
  const libs = mkdtempSync(join(tmpdir(), 'linux-libs-'));
  try {
    writeFileSync(join(libs, 'libssl.so.3'), '');
    const owner = (file: string) => (file === 'libssl.so.3' ? 'libssl3t64' : null);
    expect(checkBundle(lock({ libssl3t64: '3-2' }), libs, owner, () => '3-2')).toBe(0);
    expect(checkBundle(lock({ libssl3t64: '3-2' }), libs, owner, () => '3-1')).toBe(1);
    expect(checkBundle(lock({ other: '1' }), libs, owner, () => '3-2')).toBe(1);
  } finally {
    rmSync(libs, { recursive: true, force: true });
  }
});

describe('the daily security check', () => {
  const now = new Date('2026-12-22T10:51:14.123Z');
  const archive = (version: string, date = 'Tue, 22 Dec 2026 10:08:36 UTC') => {
    const urls: string[] = [];
    const get = async (url: string) => {
      urls.push(url);
      return new Response(url.endsWith('InRelease') ? `Suite: noble-security\nDate: ${date}\n` : gzipSync(`Package: a\nVersion: ${version}\n`));
    };
    return { urls, get };
  };
  test('fails when the security suite is ahead of a pin, and passes when it is not', async () => {
    expect(await checkSecurity(lock({ a: '1-1' }), now, archive('1-2').get)).toBe(1);
    expect(await checkSecurity(lock({ a: '1-2' }), now, archive('1-2').get)).toBe(0);
  });
  test('reads the security suite as it is now, over HTTPS', async () => {
    const { urls, get } = archive('1-1');
    await checkSecurity(lock({ a: '1-1' }), now, get);
    expect(urls.length).toBeGreaterThan(1);
    for (const url of urls) expect(url).toStartWith('https://snapshot.ubuntu.com/ubuntu/20261222T105114Z/dists/noble-security/');
  });
  test('stops on a stale suite, a failed download, or a suite without the pinned packages', async () => {
    expect(checkSecurity(lock({ a: '1-1' }), now, archive('1-1', 'Tue, 01 Dec 2026 00:00:00 UTC').get)).rejects.toThrow('stale');
    expect(checkSecurity(lock({ a: '1-1' }), now, async () => new Response('', { status: 503 }))).rejects.toThrow('HTTP 503');
    expect(checkSecurity(lock({ b: '1-1' }), now, archive('1-1').get)).rejects.toThrow('none of the pinned packages');
  });
  test('moving the pins reads the same moment, not midnight', () => {
    expect(snapshotAt(now)).toBe('20261222T105114Z');
  });
});

test('the release build installs the pins, then checks what it packed', () => {
  const { snapshot } = parseLock(readFileSync(join(ROOT, 'packaging/linux-libs.json'), 'utf8'));
  expect(aptSource(snapshot)).toContain(`URIs: https://snapshot.ubuntu.com/ubuntu/${snapshot}/\nSuites: noble noble-updates noble-security\n`);
  const job = workflow('release-build.yml').jobs['build-linux'];
  expect(job['runs-on'], 'the pinned suite is the build host').toBe('ubuntu-24.04');
  const steps = job.steps as any[];
  const at = (match: (step: any) => boolean) => {
    const index = steps.findIndex(match);
    expect(index).toBeGreaterThan(-1);
    return index;
  };
  const source = at((step) => /linux-libs\.ts sources \| sudo tee \/etc\/apt\/sources\.list\.d\/ubuntu\.sources/.test(step.run ?? ''));
  const dev = at((step) => step.uses === './.github/actions/setup-tauri-linux');
  const pins = at((step) => /linux-libs\.ts packages/.test(step.run ?? ''));
  const pack = at((step) => /linux-libs\.ts check squashfs-root\/usr\/lib/.test(step.run ?? ''));
  expect([source, dev, pins, pack]).toEqual([source, dev, pins, pack].toSorted((a, b) => a - b));
  // Without these an image newer than the pins cannot install them.
  expect(steps[source].run).toContain("'Package: *\\nPin: origin snapshot.ubuntu.com\\nPin-Priority: 1001\\n' | sudo tee /etc/apt/preferences.d/");
  expect(steps[source].run).toContain('APT::Get::allow-downgrades "true";');
  expect(steps[pins].run).toContain('--no-remove $packages');
  const packing = steps[pack].run as string;
  expect(packing.indexOf('linux-libs.ts check')).toBeLessThan(packing.indexOf('./appimagetool -n'));
});

test('the security check runs daily and on no pull request', () => {
  const job = workflow('audit.yml').jobs['linux-libs'];
  expect(job.if).toBe("github.event_name == 'schedule' || github.event_name == 'workflow_dispatch'");
  expect(job.steps.at(-1).run).toBe('bun scripts/linux-libs.ts security');
});
