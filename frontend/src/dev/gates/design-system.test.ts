import { readFileSync } from 'node:fs';
import { parse, type AST } from 'svelte/compiler';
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

describe('number fields', () => {
  // Chromium steps a focused number under the wheel. The keep editor and the
  // Filters fields are being changed elsewhere and take the attachment there.
  const later = ['ProtectedPlan.svelte', 'SellPane.svelte'];
  type Tag = AST.RegularElement | AST.SvelteElement;
  type Expression = AST.SvelteElement['tag'];
  /** Every value written out for an expression, with ? for one known only at run time. */
  const values = (of: Expression): string[] => (of.type === 'Literal' ? [String(of.value)]
    : of.type === 'ConditionalExpression' ? [...values(of.consequent), ...values(of.alternate)] : ['?']);
  const typesOf = (value: AST.Attribute['value']) => (value === true ? [] : [value].flat())
    .flatMap((part) => (part.type === 'Text' ? [part.data] : values(part.expression)));
  /** Number fields that the wheel can change. A type only known at run time, or
   *  one a spread may bring, counts, since it may be a number. */
  const looseFields = (source: string) => {
    const found: string[] = [];
    const visit = (node: unknown): void => {
      if (Array.isArray(node)) { node.forEach(visit); return; }
      if (!node || typeof node !== 'object') return;
      const tag = node as Tag;
      const input = tag.type === 'RegularElement' ? tag.name === 'input' : tag.type === 'SvelteElement' && values(tag.tag).some((name) => /^(input|\?)$/.test(name));
      if (input) {
        const type = tag.attributes.find((a): a is AST.Attribute => a.type === 'Attribute' && a.name.toLowerCase() === 'type');
        const types = type ? typesOf(type.value) : tag.attributes.some((a) => a.type === 'SpreadAttribute') ? ['?'] : [];
        const steady = tag.attributes.some((a) => a.type === 'AttachTag' && a.expression.type === 'Identifier' && a.expression.name === 'steadyNumber');
        if (types.some((name) => /number|\?/i.test(name)) && !steady) found.push(source.slice(tag.start, tag.start + 60));
      }
      Object.values(node).forEach(visit);
    };
    visit(parse(source, { modern: true }).fragment);
    return found;
  };
  const looseIn = (sources: Record<string, string>) => Object.entries(sources)
    .filter(([file]) => !later.some((name) => file.endsWith(`/${name}`)))
    .flatMap(([file, source]) => looseFields(source).map((field) => `${file.split('/').at(-1)}: ${field}`));
  it('hold their value under the mouse wheel', () => {
    expect(looseIn(files)).toEqual([]);
  });
  it.each([
    ['a handler before the type', '<input oninput={(e) => x(e)} type="number">'],
    ['a type given as an expression', '<input type={"number"} />'],
    ['a type known only at run time', '<input type={kind} />'],
    ['a field inside a block', '{#if on}{#each rows as r}<label><input type="number" value={r}></label>{/each}{/if}'],
    ['a type that may be a number', '<input type={on ? "text" : "number"} />'],
    ['a type that may come with a spread', '<input {...props}>'],
    ['a spread on an input made by svelte:element', '<svelte:element this="input" {...props} />'],
    ['a spread on an element chosen at run time', '<svelte:element this={tag} {...props} />'],
    ['a number field made by svelte:element', '<svelte:element this="input" type="number" />'],
    ['an attachment of another name', '<input type="number" {@attach busy(() => on)}>'],
  ])('sees %s', (_, source) => {
    expect(looseIn({ '../../site/Sample.svelte': source })).toHaveLength(1);
    expect(looseIn({ '../../desktop/Sample.svelte': source.replace(/<(input|svelte:element)/, '<$1 {@attach steadyNumber}') })).toEqual([]);
  });
  it.each([
    '<input>', '<input type="checkbox" {...props}>', "<input type={shown ? 'text' : 'password'} {...props}>",
    '<svelte:element this="div" {...props} />', '<svelte:element this={heading} id="title" />',
  ])('passes %s', (source) => {
    expect(looseIn({ '../../site/Sample.svelte': source })).toEqual([]);
  });
});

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

describe('table.tw row cursor', () => {
  // yorha draws the row cursor as a cell background image, so a fill written
  // with the background shorthand silently erases that row's cursor.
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
      expect(shorthand, 'use background-color so the row cursor survives').toEqual([]);
    });
  }
});

describe('rail surfaces', () => {
  // A control on a rail takes the rail's hover tint and focus ring from one
  // list in app.css. A rail missing from it falls back to the paper hover,
  // which on the light ink bar sat under rail text at 1.19:1, and to the
  // --accent ring, which is the ink itself there.
  const app = withoutComments(sharedSheets['src/app.css']);
  const rules = (css: string) => [...css.matchAll(/([^{}]*)\{([^{}]*)\}/g)].map(([, selector, body]) => ({ selector: selector.trim().replace(/\s+/g, ' '), body }));

  // Splits on commas outside parentheses.
  const topLevel = (list: string) => {
    const out: string[] = [];
    let depth = 0;
    let part = '';
    for (const ch of list) {
      if (ch === '(') depth++;
      if (ch === ')') depth--;
      if (ch === ',' && depth === 0) { out.push(part.trim()); part = ''; } else part += ch;
    }
    if (part.trim()) out.push(part.trim());
    return out;
  };
  const argumentOf = (selector: string, fn: string) => {
    const start = selector.indexOf(`:${fn}(`);
    if (start < 0) return null;
    let depth = 0;
    for (let i = start + fn.length + 1; i < selector.length; i++) {
      if (selector[i] === '(') depth++;
      if (selector[i] === ')' && --depth === 0) return selector.slice(start + fn.length + 2, i);
    }
    return null;
  };
  const unglobal = (selector: string) => {
    let out = selector;
    for (let prev = ''; prev !== out; ) { prev = out; out = out.replace(/:global\(((?:[^()]|\([^()]*\))*)\)/g, '$1'); }
    return out.replace(/^html\[data-look=["']yorha["']\]\s*/, '').trim();
  };

  // The rail rules are the ones that name the rail list (it starts with the
  // panel rail) and give its controls the rail's hover or ring.
  const railRules = rules(app).filter(({ selector, body }) => /:(is|where)\(\.wrap\.tw > \.rail,/.test(selector) && /var\(--rail-hover\)|outline-color:\s*var\(--rail-fg\)/.test(body));
  const lists = railRules.map(({ selector }) => argumentOf(selector, 'is') ?? argumentOf(selector, 'where'));
  const surfaces = topLevel(lists[0] ?? '');

  it('repeats one surface list in the focus ring and both hover forms', () => {
    expect(railRules.map(({ selector }) => selector.replace(/^.*\) /, ''))).toEqual([':focus-visible', 'button:hover:where(:not(:disabled))', '.btn:not(.link):hover:not(:disabled)']);
    expect(new Set(lists).size, 'the rail rules must share one surface list').toBe(1);
  });

  // Rails that hold no control yet; each names why it is left out.
  const railExceptions: { file: string; selector: string; why: string }[] = [
    { file: 'src/features/calendar/CalendarBoard.svelte', selector: '.ui-panel > header', why: 'Next up heading and its time only.' },
    { file: 'src/features/calendar/CalendarMonth.svelte', selector: '.day > header', why: 'The chosen day heading and "UTC" only.' },
    { file: 'src/ui/KeyboardNavigation.svelte', selector: 'dialog.keyboard-dialog header', why: 'The dialog is a dialog.cryptobox, listed as such.' },
  ];
  const sheets: [string, string][] = [['src/app.css', app], ...componentSheets];
  const sources = new Map(Object.entries(files).map(([file, source]) => [file.replace(/^(\.\.\/)+/, 'src/'), source]));
  const painted = sheets.flatMap(([file, css]) => rules(css)
    .filter(({ body }) => /(^|[;\s])background(-color)?\s*:\s*var\(--rail-bg\)/.test(body))
    .flatMap(({ selector }) => topLevel(selector).map((part) => ({ file, selector: unglobal(part) }))));

  // A listed surface covers a rule's selector when they match, or when the
  // list qualifies it with a class the rule's own component carries. A
  // :not() on either side only narrows the surface, so it is set aside.
  const withoutNot = (selector: string) => selector.replace(/:not\([^()]*\)/g, '');
  const covered = ({ file, selector: painted }: { file: string; selector: string }) => surfaces.some((surface) => {
    const bare = withoutNot(surface);
    const selector = withoutNot(painted);
    if (bare === selector) return true;
    if (!bare.endsWith(` ${selector}`)) return false;
    const context = bare.slice(0, -selector.length - 1).match(/\.([\w-]+)/)?.[1];
    return context !== undefined && (sources.get(file) ?? '').includes(context);
  });

  it('lists every surface painted with --rail-bg', () => {
    expect(painted.length).toBeGreaterThan(10);
    const missing = painted.filter((rule) => !covered(rule) && !railExceptions.some((e) => e.file === rule.file && e.selector === rule.selector));
    expect(missing.map(({ file, selector }) => `${file}: ${selector}`), 'add the surface to the rail list in app.css').toEqual([]);
  });

  it('every rail exception still matches an uncovered rail', () => {
    const stale = railExceptions.filter((e) => !painted.some((rule) => rule.file === e.file && rule.selector === e.selector && !covered(rule)));
    expect(stale.map((e) => `${e.file}: ${e.selector}`)).toEqual([]);
  });

  it('no rule written for a control inside a listed rail fills it with paper or ink', () => {
    // On a rail --hover and --panel-2 are paper in light and the rail itself
    // in dark; --ink-bar is the light rail itself.
    const fills = sheets.flatMap(([file, css]) => rules(css)
      .filter(({ body }) => /(^|[;\s])background(-color)?\s*:\s*var\(--(hover|panel-2|ink-bar)\)/.test(body))
      .flatMap(({ selector }) => topLevel(selector).map((part) => ({ file, selector: unglobal(part) })))
      .filter(({ selector }) => surfaces.some((surface) => selector.startsWith(`${surface} `))));
    expect(fills.map(({ file, selector }) => `${file}: ${selector}`)).toEqual([]);
  });
  // CSS specificity as [ids, classes, types]: :is(), :not() and :has() take
  // their most specific argument, :where() counts nothing.
  const specificity = (selector: string): number[] => {
    const add = (a: number[], b: number[]) => a.map((v, i) => v + b[i]);
    const max = (list: number[][]) => list.reduce((best, s) => (s[0] - best[0] || s[1] - best[1] || s[2] - best[2]) > 0 ? s : best, [0, 0, 0]);
    let total = [0, 0, 0];
    let rest = selector.replace(/::[\w-]+/g, ' ');
    for (;;) {
      const m = rest.match(/:(is|not|has|where)\(/);
      if (!m || m.index === undefined) break;
      const inner = argumentOf(rest.slice(m.index), m[1])!;
      if (m[1] !== 'where') total = add(total, max(topLevel(inner).map(specificity)));
      rest = rest.slice(0, m.index) + ' ' + rest.slice(m.index + m[0].length + inner.length + 1);
    }
    const ids = (rest.match(/#[\w-]+/g) ?? []).length;
    const classes = (rest.match(/\.[\w-]+|\[[^\]]*\]|:[\w-]+/g) ?? []).length;
    const types = (rest.replace(/\[[^\]]*\]|[.#:][\w-]+/g, ' ').match(/(^|[\s>+~])[a-z][\w-]*/gi) ?? []).length;
    return add(total, [ids, classes, types]);
  };
  const outranks = (a: number[], b: number[]) => (a[0] - b[0] || a[1] - b[1] || a[2] - b[2]) > 0;

  it('outranks every shared hover that fills a button with paper or ink', () => {
    // A page-wide rule such as `button:hover { background: var(--hover) }`
    // reaches every rail control; the rail hover has to win over it there.
    const [, plain, btn] = railRules.map(({ selector }) => specificity(selector));
    const shared = [...sheets.slice(0, 1), ['src/shell.css', withoutComments(sharedSheets['src/shell.css'])] as [string, string]].flatMap(([file, css]) => rules(css)
      .filter(({ body }) => /(^|[;\s])background(-color)?\s*:\s*var\(--(hover|panel-2|ink-bar)\)/.test(body))
      .flatMap(({ selector }) => topLevel(selector).map((part) => ({ file, selector: part })))
      .filter(({ selector }) => /:hover/.test(selector) && !/[\s>+~]/.test(selector.replace(/^html(\[[^\]]*\])*\s+/, '').replace(/\([^()]*(\([^()]*\))?[^()]*\)/g, '()')))
      // shell.css marks its own markup [data-shell], none of which is a rail control.
      .filter(({ selector }) => /^(html(\[[^\]]*\])*\s+)?(button|\.btn)\b/.test(selector) && !selector.includes('[data-shell]')));
    expect(shared.length).toBeGreaterThan(1);
    // Equal specificity is not enough: the sheets' order differs between the
    // dev server and the build.
    const winners = shared.filter(({ selector }) => !outranks(/\.btn\b/.test(selector) ? btn : plain, specificity(selector)));
    expect(winners.map(({ file, selector }) => `${file}: ${selector}`), 'the rail hover rules in app.css must outrank it').toEqual([]);
  });

  it('counts specificity the way the cascade does', () => {
    expect(specificity('button:hover:not(:disabled)')).toEqual([0, 2, 1]);
    expect(specificity('html[data-look="yorha"] :where(.a > .b, .c) button:hover:where(:not(:disabled))')).toEqual([0, 2, 2]);
    expect(specificity('html[data-look="yorha"] .btn:not(.primary, .link, .ghost):hover:not(:disabled)')).toEqual([0, 5, 1]);
    expect(specificity('html[data-look="yorha"] :is(.wrap.tw > .rail, dialog.cryptobox:not(.x) header) .btn:not(.link):hover:not(:disabled)')).toEqual([0, 8, 1]);
  });
});

describe('one meaning per colour', () => {
  const rules = (css: string) =>
    [...css.matchAll(/([^{}]*)\{([^{}]*)\}/g)].map(([, selector, body]) => ({ selector: selector.trim().replace(/\s+/g, ' '), body }));
  const decls = (body: string) => [...body.matchAll(/(?:^|[;\s])([a-z-]+)\s*:\s*([^;]+)/g)].map(([, prop, value]) => ({ prop, value: value.trim() }));

  // Amber means "don't fully trust this", and its edge is dashed so the
  // caution never rests on hue alone. Declarations are read in order, so a
  // side's own shorthand without a dash makes that side solid again whatever
  // came before; the dash has to end up on every side the amber is drawn on.
  // Amber handed to a custom property is flagged too, since whatever reads the
  // property cannot be checked here, and so are an amber underline that is not
  // dashed and an amber fill with no dashed outline beside it.
  const edgeProp = /^(border|outline)(?:-(left|right|top|bottom|inline-start|inline-end|block-start|block-end))?(?:-(color|style|width))?$/;
  const physical: Record<string, string> = { 'inline-start': 'left', 'inline-end': 'right', 'block-start': 'top', 'block-end': 'bottom' };
  const sidesOf = (base: string, side: string | undefined) =>
    base === 'outline' ? ['outline'] : side ? [physical[side] ?? side] : ['left', 'right', 'top', 'bottom'];
  function solidCautionEdges(css: string): string[] {
    const found: string[] = [];
    for (const { selector, body } of rules(css)) {
      const all = decls(body);
      const dashed = new Map<string, boolean>();
      const amber = new Map<string, boolean>();
      for (const { prop, value } of all) {
        const edge = edgeProp.exec(prop);
        if (!edge) continue;
        // A shorthand resets the style and colour it does not name; -color,
        // -style and -width leave the others.
        if (edge[3] === 'style' || !edge[3]) for (const side of sidesOf(edge[1], edge[2])) dashed.set(side, /\bdashed\b/.test(value));
        if (edge[3] === 'color' || !edge[3]) for (const side of sidesOf(edge[1], edge[2])) amber.set(side, value.includes('var(--warn)'));
      }
      const underlineDashed = all.some(({ prop, value }) => /^text-decoration(-style)?$/.test(prop) && /\bdashed\b/.test(value));
      const strokeDashed = all.some(({ prop, value }) => prop === 'stroke-dasharray' && !/^(none|0)$/.test(value));
      const strokeAmber = all.some(({ prop, value }) => prop === 'stroke' && value.includes('var(--warn)'));
      // A fill is a caution only with a dashed amber outline around it.
      const dashedAmberOutline = [...dashed].some(([side, isDashed]) => isDashed && amber.get(side)) || (strokeAmber && strokeDashed);
      for (const { prop, value } of all) {
        if (!value.includes('var(--warn)')) continue;
        const edge = edgeProp.exec(prop);
        const solid = edge ? sidesOf(edge[1], edge[2]).some((side) => !dashed.get(side))
          : /^text-decoration/.test(prop) ? !underlineDashed
          : prop === 'stroke' ? !strokeDashed
          : /^(background(-color)?|fill)$/.test(prop) ? !dashedAmberOutline
          : prop.startsWith('--') || prop === 'box-shadow';
        if (solid) found.push(`${selector} { ${prop}: ${value} }`);
      }
    }
    return found;
  }

  // Which way a number moved is shown by ▲▼ and signs in ink, never by hue.
  function colouredDirections(css: string): string[] {
    return rules(css)
      .filter(({ selector }) => /\.(up|down|trend|delta|dispo-move|end)\b/.test(selector))
      .filter(({ body }) => decls(body).some(({ prop, value }) => /^(color|fill|background(-color)?)$/.test(prop) && /var\(--(good|bad|warn)\)/.test(value)))
      .map(({ selector }) => selector);
  }

  for (const [file, css] of [...scaleSheets, ['src/shell.css', withoutComments(sharedSheets['src/shell.css'])] as [string, string]]) {
    it(`${file.split('/').at(-1)} keeps each status hue to its one meaning`, () => {
      expect(css.includes('--ducat'), 'ducats are ink; the unit or the word carries the meaning').toBe(false);
      expect(solidCautionEdges(css), 'an amber edge is dashed; an inset shadow cannot be, so use .caution-edge').toEqual([]);
      expect(colouredDirections(css), 'direction is ink').toEqual([]);
    });
  }

  it('sees the shapes it has to catch', () => {
    expect(solidCautionEdges('.a { border-left: 3px solid var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.a { box-shadow: inset 3px 0 0 var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.a { border-color: var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.a { border-left: 3px dashed var(--warn); }')).toEqual([]);
    expect(solidCautionEdges('.a { border-color: var(--warn); border-style: dashed; }')).toEqual([]);
    expect(solidCautionEdges('.a { color: var(--warn); }')).toEqual([]);
    // Amber reaching an edge through a custom property.
    expect(solidCautionEdges('[data-kind="x"] { --k: var(--warn); }')).toHaveLength(1);
    // A dash on one side does not excuse a solid amber edge on another.
    expect(solidCautionEdges('.a { border-left: 3px dashed var(--border); border-top: 2px solid var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.a { border-left-style: dashed; border-color: var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.a { border-style: dashed; border-left-color: var(--warn); }')).toEqual([]);
    expect(solidCautionEdges('.a { border-left-style: dashed; border-left-color: var(--warn); }')).toEqual([]);
    expect(solidCautionEdges('.a { outline: 1px dashed var(--warn); }')).toEqual([]);
    // A side's own solid shorthand after a dashed `border`.
    expect(solidCautionEdges('.a { border: 1px dashed var(--border); border-left: 3px solid var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.a { border-left: 3px solid var(--warn); border-left-style: dashed; }')).toEqual([]);
    // An amber underline is dashed.
    expect(solidCautionEdges('.a { text-decoration: underline solid var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.a { text-decoration: underline dashed var(--warn); }')).toEqual([]);
    // An amber fill needs a dashed outline beside it.
    expect(solidCautionEdges('.dot.stale { background: var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.dot.stale { background: transparent; border: 1px dashed var(--warn); }')).toEqual([]);
    // The dashed side has to be the amber one.
    expect(solidCautionEdges('.x { background: var(--warn); border-bottom: 1px dashed var(--border); }')).toHaveLength(1);
    expect(solidCautionEdges('.x { background: var(--warn); border: 1px dashed var(--warn); }')).toEqual([]);
    // SVG paint: an amber stroke is dashed, and an amber fill sits inside one.
    expect(solidCautionEdges('.end { stroke: var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.end { stroke: var(--warn); stroke-dasharray: 2 2; }')).toEqual([]);
    expect(solidCautionEdges('.end { fill: var(--warn); }')).toHaveLength(1);
    expect(solidCautionEdges('.end { fill: var(--warn); stroke: var(--warn); stroke-dasharray: 2 2; }')).toEqual([]);
    expect(colouredDirections('.trend.down { color: var(--bad); }')).toHaveLength(1);
    expect(colouredDirections('table.tw .up, table.tw .good { color: var(--good); }')).toHaveLength(1);
    expect(colouredDirections('.end.up { fill: var(--good); }')).toHaveLength(1);
    expect(colouredDirections('.trend.up { color: var(--fg); }')).toEqual([]);
    expect(colouredDirections('.uptime { color: var(--good); }')).toEqual([]);
  });
});
