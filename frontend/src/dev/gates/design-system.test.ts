import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const files = import.meta.glob<string>('../../**/*.svelte', { query: '?raw', import: 'default', eager: true });

const styleOf = (source: string) => (source.match(/<style[^>]*>([\s\S]*?)<\/style>/)?.[1] ?? '').replace(/\/\*[\s\S]*?\*\//g, '');

// Vitest serves CSS imports empty, so the shared sheets are read from disk.
const sharedSheets = Object.fromEntries(['src/app.css', 'src/shell.css'].map((path) => [path, readFileSync(path, 'utf8')]));

// app.css defines the tokens, so it is the one sheet that may hold their values.
const scaleSheets: [string, string][] = [
  ...Object.entries(files).map(([file, source]) => [file.replace(/^(\.\.\/)+/, 'src/'), styleOf(source)] as [string, string]),
  ['src/shell.css', sharedSheets['src/shell.css'].replace(/\/\*[\s\S]*?\*\//g, '')],
];

// Declarations that keep a literal on purpose. Each names its file, the exact
// declaration, and why no token fits. A stale entry fails the suite.
const scaleExceptions: { file: string; decl: string; why: string }[] = [
  {
    file: 'src/features/calendar/CalendarMonth.svelte',
    decl: 'font: 500 2.5rem/0.9 var(--font-ui)',
    why: 'The chosen day is one wall-calendar numeral, read as a picture of the date; no reading role is that large.',
  },
  {
    file: 'src/shell.css',
    decl: 'padding-left: calc(var(--inset) - 3px)',
    why: 'Takes back the 3px meaning edge so the banner text stays on the panel inset.',
  },
];

const withoutVars = (value: string) => {
  let out = value;
  for (let prev = ''; prev !== out; ) { prev = out; out = out.replace(/var\([^()]*\)/g, 'V'); }
  return out;
};

// `font-size: 0` hides a label that stays in the accessibility tree; it is not a size.
function scaleLiterals(css: string): string[] {
  const found: string[] = [];
  for (const [, prop, raw] of css.matchAll(/(?:^|[;{\s])(font-size|font|padding(?:-[a-z]+)*|margin(?:-[a-z]+)*|gap|row-gap|column-gap)\s*:\s*([^;{}]+)/g)) {
    const value = withoutVars(raw.trim());
    const literal =
      prop === 'font-size' ? /\d/.test(value) && value !== '0'
      : prop === 'font' ? /(^|\s)[\d.]+(px|r?em|%|vw|vh)(?=[\s/]|$)/.test(value)
      : [...value.matchAll(/([\d.]+)px\b/g)].some(([, n]) => Number(n) > 2);
    if (literal) found.push(`${prop}: ${raw.trim()}`);
  }
  return found;
}

describe('component design contract', () => {
  for (const [file, source] of Object.entries(files)) {
    it(`${file.split('/').at(-1)} uses shared color, type, and shape tokens`, () => {
      const css = styleOf(source);
      expect(css.match(/#[\da-f]{3,8}\b|\brgba?\(/gi), 'literal component colors belong in app.css').toBeNull();
      expect(css.match(/border-radius:\s*[1-9][\d.]*px\b/g), 'control and panel shapes use tokens; circular status marks may use percentages').toBeNull();
      const tagRules = [...css.matchAll(/([^{}]*\.tag\b[^{}]*)\{([^}]*)\}/g)].filter(([, , body]) => /(^|[;\s])(color|border(-color)?)\s*:/.test(body));
      expect(tagRules.map(([, selector]) => selector.trim()), 'tag colours live in the shared .tag vocabulary in app.css').toEqual([]);
    });
  }
});

describe('type and spacing scale', () => {
  for (const [file, css] of scaleSheets) {
    it(`${file.split('/').at(-1)} takes text sizes and spacing over 2px from tokens`, () => {
      const allowed = new Set(scaleExceptions.filter((e) => e.file === file).map((e) => e.decl));
      const literals = scaleLiterals(css).filter((decl) => !allowed.has(decl));
      expect(literals, 'use --text-* for font sizes and --s1..--s6, --inset, --stack or --cell for spacing').toEqual([]);
    });
  }

  it('every recorded exception still matches a declaration', () => {
    const sheets = new Map(scaleSheets);
    const stale = scaleExceptions.filter((e) => !scaleLiterals(sheets.get(e.file) ?? '').includes(e.decl));
    expect(stale.map((e) => `${e.file}: ${e.decl}`)).toEqual([]);
  });
});

describe('table.tw row rules', () => {
  // yorha draws the table.tw row rule as a cell background image, so a fill
  // written with the background shorthand silently erases that row's rule.
  const sheets = [
    ...Object.entries(sharedSheets),
    ...Object.entries(files)
      .filter(([, source]) => /<table[^>]*class="[^"]*\btw\b/.test(source))
      .map(([file, source]) => [file, source.match(/<style[^>]*>([\s\S]*?)<\/style>/)?.[1] ?? ''] as const),
  ];
  for (const [file, source] of sheets) {
    it(`${file.split('/').at(-1)} fills table cells with background-color`, () => {
      const css = source.replace(/\/\*[\s\S]*?\*\//g, '');
      const shorthand = [...css.matchAll(/([^{}]+)\{([^{}]*)\}/g)]
        .filter(([, selector, body]) => selector.split(',').some((part) => /(^|[\s>+~])td\b[^\s>+~]*$/.test(part.trim())) && /(^|[;\s])background\s*:/.test(body))
        .map(([, selector]) => selector.trim());
      expect(shorthand, 'use background-color so the row rule survives').toEqual([]);
    });
  }
});
