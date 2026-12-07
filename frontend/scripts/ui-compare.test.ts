import { expect, test } from 'bun:test';

import { DEFAULT_ROUTES, parseArgs, shotName, shots, summary, type Result } from './ui-compare';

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

test('reports a view that renders differently on two loads as unstable, not as a change', () => {
  const text = summary([
    { route: '/', size: 'narrow', theme: 'dark', name: 'home--narrow-dark', changed: 17000, total: 375 * 812, unstable: true },
  ], 'a', 'b');
  expect(text).toContain('Unstable, so not compared: `/` narrow dark.');
  expect(text).toContain('No captured view changed.');
  expect(text).not.toContain('![');
});
