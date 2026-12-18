import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';

const files = import.meta.glob<string>('../../**/*.svelte', { query: '?raw', import: 'default', eager: true });

const styleOf = (source: string) => (source.match(/<style[^>]*>([\s\S]*?)<\/style>/)?.[1] ?? '').replace(/\/\*[\s\S]*?\*\//g, '');

// Vitest serves CSS imports empty, so the shared sheets are read from disk.
const sharedSheets = Object.fromEntries(['src/app.css', 'src/shell.css'].map((path) => [path, readFileSync(path, 'utf8')]));

const withoutComments = (css: string) => css.replace(/\/\*[\s\S]*?\*\//g, '');

// app.css defines the tokens, so it is the one sheet that may hold colours;
// its spacing and text sizes take the same scale as every other sheet.
const componentSheets: [string, string][] = [
  ...Object.entries(files).map(([file, source]) => [file.replace(/^(\.\.\/)+/, 'src/'), styleOf(source)] as [string, string]),
  ['src/shell.css', withoutComments(sharedSheets['src/shell.css'])],
];
const scaleSheets: [string, string][] = [...componentSheets, ['src/app.css', withoutComments(sharedSheets['src/app.css'])]];

// Declarations that keep a literal on purpose. Each names its file, the rule's
// selector, the exact declaration, and why no token fits. A stale entry fails
// the suite.
const scaleExceptions: { file: string; selector: string; decl: string; why: string }[] = [
  {
    file: 'src/shell.css',
    selector: '.card.pending-banner[data-shell]',
    decl: 'padding-left: calc(var(--inset) - 3px)',
    why: 'Takes back the 3px meaning edge so the banner text stays on the panel inset.',
  },
  ...[['html', '16px'], ['html', '17px'], ['html', '18px'], ['html[data-layout="gaming"]', '18px']].map(([selector, size]) => ({
    file: 'src/app.css',
    selector,
    decl: `font-size: ${size}`,
    why: 'The root size every rem token is measured from.',
  })),
  {
    file: 'src/app.css',
    selector: 'html[data-look="yorha"] :is(.wrap.tw > .rail :is(h2, h3), .picks-head h3, .view-header h2, .faq > h2, .public-prose h2:not(.decision-title))::before',
    decl: 'margin-right: 0.6em',
    why: 'The title marker is 0.55em square, so its gap scales with the heading it leads, from a caption rail to the view title.',
  },
  {
    file: 'src/app.css',
    selector: 'code, kbd, samp, pre',
    decl: 'font-size: 1em',
    why: 'Code takes the size of the words around it, overriding the smaller browser default for monospace.',
  },
];

// A var() with a fallback is tested as its fallback, so a literal cannot hide there.
const withoutVars = (value: string) => {
  let out = value;
  for (let prev = ''; prev !== out; ) {
    prev = out;
    out = out.replace(/var\(\s*--[\w-]+\s*(?:,\s*([^()]*))?\)/g, (_, fallback?: string) => (fallback?.trim() ? ` ${fallback.trim()} ` : 'V'));
  }
  return out;
};

const sizeKeyword = /^(?:xx?x?-)?(?:small|large)$|^(?:medium|smaller|larger)$/;
const fontPrefix = /^(?:normal|italic|oblique|small-caps|bold|bolder|lighter|(?:semi-|extra-|ultra-)?(?:condensed|expanded)|\d{3})$/;

// Splits on spaces and `/` outside parentheses, so `calc(1rem * 0.7)` is one token.
function fontTokens(value: string): string[] {
  const out: string[] = [];
  let depth = 0;
  let token = '';
  for (const ch of value) {
    if (ch === '(') depth++;
    if (ch === ')') depth--;
    if (depth === 0 && (ch === '/' || /\s/.test(ch))) { if (token) out.push(token); token = ''; } else token += ch;
  }
  if (token) out.push(token);
  return out;
}

// The size slot of the `font` shorthand is the first token after style, weight
// and stretch; anything there but a variable is a literal size.
function fontSizeLiteral(value: string): boolean {
  const tokens = fontTokens(value);
  if (tokens.length === 1) return /\d/.test(tokens[0]) || sizeKeyword.test(tokens[0]);
  const size = tokens.find((t) => !fontPrefix.test(t));
  return size !== undefined && size !== 'V';
}

// Spacing over 2px in px, or in rem/em at the 16px root.
const spacingLiteral = (value: string) =>
  [...value.matchAll(/([\d.]+)(px|r?em)\b/g)].some(([, n, unit]) => Number(n) * (unit === 'px' ? 1 : 16) > 2);

// `font-size: 0` hides a label that stays in the accessibility tree; it is not a size.
function scaleLiterals(css: string): { selector: string; decl: string }[] {
  const found: { selector: string; decl: string }[] = [];
  for (const [, rawSelector, body] of css.matchAll(/([^{}]*)\{([^{}]*)\}/g)) {
    const selector = rawSelector.trim().replace(/\s+/g, ' ');
    for (const [, prop, raw] of body.matchAll(/(?:^|[;\s])(font-size|font|padding(?:-[a-z]+)*|margin(?:-[a-z]+)*|(?:grid-)?(?:row-|column-)?gap)\s*:\s*([^;]+)/g)) {
      const value = withoutVars(raw.trim()).trim();
      const literal =
        prop === 'font-size' ? (/\d/.test(value) && value !== '0') || sizeKeyword.test(value)
        : prop === 'font' ? fontSizeLiteral(value)
        : spacingLiteral(value);
      if (literal) found.push({ selector, decl: `${prop}: ${raw.trim()}` });
    }
  }
  return found;
}

describe('component design contract', () => {
  for (const [file, css] of componentSheets) {
    it(`${file.split('/').at(-1)} uses shared color, type, and shape tokens`, () => {
      expect(css.match(/#[\da-f]{3,8}\b|\brgba?\(/gi), 'literal component colors belong in app.css').toBeNull();
      expect(css.match(/border-radius:\s*[1-9][\d.]*px\b/g), 'control and panel shapes use tokens; circular status marks may use percentages').toBeNull();
      const tagRules = [...css.matchAll(/([^{}]*\.tag\b[^{}]*)\{([^}]*)\}/g)].filter(([, , body]) => /(^|[;\s])(color|border(-color)?)\s*:/.test(body));
      expect(tagRules.map(([, selector]) => selector.trim()), 'tag colours live in the shared .tag vocabulary in app.css').toEqual([]);
    });
  }
});

const isException = (file: string, { selector, decl }: { selector: string; decl: string }) =>
  scaleExceptions.some((e) => e.file === file && e.selector === selector && e.decl === decl);

describe('type and spacing scale', () => {
  for (const [file, css] of scaleSheets) {
    it(`${file.split('/').at(-1)} takes text sizes and spacing over 2px from tokens`, () => {
      const literals = scaleLiterals(css).filter((found) => !isException(file, found)).map(({ selector, decl }) => `${selector} { ${decl} }`);
      expect(literals, 'use --text-* for font sizes and --s1..--s6, --inset, --stack or --cell for spacing').toEqual([]);
    });
  }

  it('every recorded exception still matches a declaration', () => {
    const sheets = new Map(scaleSheets);
    const stale = scaleExceptions.filter((e) => !scaleLiterals(sheets.get(e.file) ?? '').some((f) => f.selector === e.selector && f.decl === e.decl));
    expect(stale.map((e) => `${e.file}: ${e.selector} { ${e.decl} }`)).toEqual([]);
  });

  it('flags the literal shapes a token rule has to see', () => {
    const flagged = (decl: string) => scaleLiterals(`.x { ${decl}; }`).length > 0;
    for (const decl of [
      'padding: 14px', 'padding: 0.875rem', 'margin-left: .5em', 'gap: 0.75rem', 'grid-gap: 14px', 'grid-row-gap: 1rem',
      'padding: var(--x, 14px)', 'margin: calc(-1 * 14px)', 'font-size: 11px', 'font-size: smaller', 'font-size: x-small',
      'font: 600 small var(--font-ui)', 'font: 600 calc(1rem*0.7)/1 var(--font-ui)', 'font: 500 min(11px, 1rem) var(--font-ui)',
      'font: 500 2.5rem/0.9 var(--font-ui)', 'font: var(--text-caption, 11px)/1 var(--font-ui)',
    ]) expect(flagged(decl), decl).toBe(true);
    for (const decl of [
      'padding: 2px 0', 'margin: 0.125rem', 'gap: var(--s2)', 'padding: calc(-1 * var(--s1)) var(--inset)', 'font-size: 0',
      'font-size: inherit', 'font: 600 var(--text-caption)/1rem var(--font-mono)', 'font: italic 500 var(--text-body)/1.5 var(--font-body)',
      'font: inherit', 'padding: var(--x, 0px)', 'scroll-padding-bottom: 3rem',
    ]) expect(flagged(decl), decl).toBe(false);
  });

  it('keys an exception to its selector, not the whole file', () => {
    const [banner] = scaleExceptions;
    expect(isException(banner.file, { selector: banner.selector, decl: banner.decl })).toBe(true);
    expect(isException(banner.file, { selector: '.other', decl: banner.decl })).toBe(false);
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
