import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { aptSource, assertCurrent, behind, bundleProblems, compareVersions, indexVersions, parseLock, pinned } from './linux-libs';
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
  test('every index is fetched over HTTPS', () => {
    expect(readFileSync(join(ROOT, 'scripts/linux-libs.ts'), 'utf8')).not.toContain('http://');
  });
  test('a malformed file is refused', () => {
    expect(() => parseLock('{"snapshot":"today","packages":{"a":"1"}}')).toThrow('not a snapshot date');
    expect(() => parseLock('{"snapshot":"20261222T000000Z","packages":{}}')).toThrow('no packages');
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
  const packing = steps[pack].run as string;
  expect(packing.indexOf('linux-libs.ts check')).toBeLessThan(packing.indexOf('./appimagetool -n'));
});

test('the security check runs daily and on no pull request', () => {
  const job = workflow('audit.yml').jobs['linux-libs'];
  expect(job.if).toBe("github.event_name == 'schedule' || github.event_name == 'workflow_dispatch'");
  expect(job.steps.at(-1).run).toBe('bun scripts/linux-libs.ts security');
});
