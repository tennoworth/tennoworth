import { expect, test } from 'bun:test';

import { classify, DEFAULT_ROUTES, LOADS, parseArgs, shotName, shots, summary, type Result } from './ui-compare';

test('defaults to the site and the sample desktop, and reads repeated routes', () => {
  expect(parseArgs([])).toEqual({ routes: DEFAULT_ROUTES });
  expect(parseArgs(['--route', '?styleguide', '--route', '/', '--base', 'main', '--pr', '612'])).toEqual({
    routes: ['/?styleguide', '/'], base: 'main', pr: 612,
  });
});

test('refuses a flag without a value, an unknown flag, and a non-numeric PR', () => {
  expect(() => parseArgs(['--route'])).toThrow('needs a value');
  expect(() => parseArgs(['--base', '--route', '/'])).toThrow('needs a value');
  expect(() => parseArgs(['--size', 'wide'])).toThrow('unknown');
  expect(() => parseArgs(['--pr', '#612'])).toThrow('malformed');
});

test('captures every route in both themes at narrow, short and wide', () => {
  const list = shots(['/']);
  expect(list).toHaveLength(6);
  expect(new Set(list.map(s => `${s.size}-${s.theme}`))).toEqual(new Set([
    'narrow-light', 'narrow-dark', 'short-light', 'short-dark', 'wide-light', 'wide-dark',
  ]));
  const names = shots(DEFAULT_ROUTES).map(shotName);
  expect(new Set(names).size).toBe(names.length);
  expect(shotName({ route: '/', size: 'wide', theme: 'dark' })).toBe('home--wide-dark');
  expect(shotName({ route: '/?preview-desktop&sample=empty', size: 'narrow', theme: 'light' })).toBe('preview-desktop-sample-empty--narrow-light');
});

test('shows only changed views and lists the rest', () => {
  const results: Result[] = [
    { route: '/', size: 'wide', theme: 'dark', name: 'home--wide-dark', changed: 20736, total: 1920 * 1080, image: 'home--wide-dark.png' },
    { route: '/', size: 'narrow', theme: 'light', name: 'home--narrow-light', changed: 0, total: 375 * 812 },
  ];
  const text = summary(results, 'a'.repeat(40), 'b'.repeat(40));
  expect(text).toContain('Before `aaaaaaa`, after `bbbbbbb`');
  expect(text).toContain('![/ wide dark](./home--wide-dark.png)');
  expect(text).toContain('1.0% of pixels changed');
  expect(summary([{ ...results[0]!, changed: 207 }], 'a', 'b')).toContain('0.010% of pixels changed');
  expect(text).toContain('Unchanged: `/` narrow light.');
  expect(text).not.toContain('home--narrow-light.png');
  expect(summary([results[1]!], 'a', 'b')).toContain('No captured view changed.');
});

test('a view changed when after produced a rendering before never did', () => {
  expect(classify(['x', 'x'], ['x', 'x'])).toEqual({ changed: false, unstable: undefined, matchesBase: true });
  expect(classify(['x', 'x', 'x', 'x'], ['y', 'y', 'y', 'y'])).toEqual({ changed: true, unstable: undefined, matchesBase: false });
  // The 375px home table: two layouts on both sides, in any order.
  expect(classify(['x', 'x', 'y', 'x'], ['y', 'y', 'x', 'y'])).toEqual({ changed: false, unstable: 'both', matchesBase: true });
  // A flicker the change removed is not reported as a change.
  expect(classify(['x', 'y', 'x', 'y'], ['x', 'x', 'x', 'x'])).toEqual({ changed: false, unstable: 'before', matchesBase: true });
  // A flicker the change introduced is.
  expect(classify(['x', 'x', 'x', 'x', 'x', 'x', 'x', 'x'], ['x', 'y', 'x', 'y'])).toEqual({ changed: true, unstable: 'after', matchesBase: true });
  // A new component that sometimes paints before its data: no load matches the base.
  expect(classify(['x', 'x', 'x', 'x', 'x', 'x'], ['y', 'z', 'y', 'z'])).toEqual({ changed: true, unstable: 'after', matchesBase: false });
  // A change to one of two flickering layouts is still a change.
  expect(classify(['x', 'y', 'x', 'y'], ['x', 'z', 'z', 'x'])).toEqual({ changed: true, unstable: 'both', matchesBase: true });
  expect(LOADS.before).toBeGreaterThan(LOADS.clean);
  expect(LOADS.clean).toBeGreaterThan(LOADS.differing);
});

test('lists views unstable before the change, and shows ones the change made unstable', () => {
  const view = { route: '/', size: 'narrow', theme: 'dark', name: 'home--narrow-dark', changed: 17000, total: 375 * 812 } as const;
  const before = summary([{ ...view, unstable: 'both' }], 'a', 'b');
  expect(before).toContain('Unstable before this change, so not compared: `/` narrow dark.');
  expect(before).toContain('No captured view changed.');
  expect(before).not.toContain('![');
  const after = summary([{ ...view, unstable: 'after', matchesBase: true, image: 'home--narrow-dark.png' }], 'a', 'b');
  expect(after).toContain('uncertain: some loads still match the base and others do not');
  expect(after).toContain('![/ narrow dark](./home--narrow-dark.png)');
  expect(after).not.toContain('Unstable before');
  const certain = summary([{ ...view, unstable: 'after', matchesBase: false, image: 'home--narrow-dark.png' }], 'a', 'b');
  expect(certain).toContain('it also renders differently from load to load since this change');
  expect(certain).not.toContain('uncertain');
  const both = summary([{ ...view, unstable: 'both', image: 'home--narrow-dark.png' }], 'a', 'b');
  expect(both).toContain('some red may be that rather than this change');
  expect(both).not.toContain('Unstable before');
});
