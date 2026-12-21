import { readFileSync, readdirSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { parseSync } from 'vite';
import homeMarket from '../../../../tests/fixtures/public-market/home.json';

const sources = import.meta.glob<string>(['../../**/*.ts', '../../**/*.svelte', '!../../**/*.test.ts', '!../../dev/**'], { query: '?raw', import: 'default', eager: true });

// The folders are the rule: src/desktop/ needs the desktop's capabilities,
// src/site/ is the hosted surface, src/features/ is feature UI either surface
// may mount, src/ui/ is primitives. Nothing below names a feature.
const DESKTOP = /^\.\.\/\.\.\/(desktop\/|adapters\/(desktop|services)\.ts$)/;
const SITE = /^\.\.\/\.\.\/site\//;
const under = (folder: string) => (path: string) => path.startsWith(`../../${folder}/`);

function imports(path: string, source: string, runtimeOnly = false): string[] {
  const scripts = path.endsWith('.svelte')
    ? Array.from(source.matchAll(/<script[^>]*>([\s\S]*?)<\/script>/g), match => match[1])
    : [source];
  return scripts.flatMap(script => parse(path, script).body.flatMap(node => {
    if (node.type !== 'ImportDeclaration' && node.type !== 'ExportNamedDeclaration' && node.type !== 'ExportAllDeclaration') return [];
    if (!node.source) return [];
    if (runtimeOnly) {
      if ((node.type === 'ImportDeclaration' ? node.importKind : node.exportKind) === 'type') return [];
      const kinds = node.type === 'ImportDeclaration'
        ? node.specifiers.map(specifier => specifier.type === 'ImportSpecifier' ? specifier.importKind : 'value')
        : node.type === 'ExportNamedDeclaration' ? node.specifiers.map(specifier => specifier.exportKind) : [];
      if (kinds.length > 0 && kinds.every(kind => kind === 'type')) return [];
    }
    return [node.source.value];
  }));
}

function parse(path: string, source: string) {
  const { program, errors } = parseSync(path, source, { lang: 'ts', astType: 'ts' });
  expect(errors, path).toEqual([]);
  return program;
}

function calls(path: string, source: string): string[] {
  const found: string[] = [];
  function visit(node: unknown): void {
    if (Array.isArray(node)) { node.forEach(visit); return; }
    if (!node || typeof node !== 'object') return;
    if ('type' in node && node.type === 'CallExpression') {
      const { callee } = node as unknown as { callee: { start: number; end: number } };
      found.push(source.slice(callee.start, callee.end));
    }
    Object.values(node).forEach(visit);
  }
  visit(parse(path, source));
  return found;
}

describe('architecture boundaries', () => {
  it('keeps domain calculations independent of runtime and presentation', () => {
    const graph = staticGraph();
    for (const [path, source] of Object.entries(sources).filter(([path]) => under('domain')(path))) {
      // Domain code reads contracts and other domain code, nothing else.
      expect((graph.get(path) ?? []).filter(dependency => !under('domain')(dependency) && !under('contracts')(dependency)), path).toEqual([]);
      const runtimeCalls = calls(path, source).filter(call => /^(fetch|Date\.now|localStorage\.|indexedDB\.|window\.|document\.)/.test(call));
      expect(runtimeCalls, path).toEqual([]);
    }
  });

  it('lets domain code read only shared fixtures beyond domain and contracts', () => {
    // A JSON import is allowed only from tests/fixtures/ and only when a Rust
    // test reads the same file, so the value it carries has a native gate too.
    const rust = readdirSync('../rust', { recursive: true, encoding: 'utf8' })
      .filter(file => file.endsWith('.rs') && !file.split(/[\\/]/).includes('target'))
      .map(file => readFileSync(`../rust/${file}`, 'utf8'))
      .join('\n');
    const outside: string[] = [];
    for (const [path, source] of Object.entries(sources).filter(([path]) => under('domain')(path))) {
      for (const specifier of imports(path, source)) {
        if (!specifier.startsWith('.')) { outside.push(`${path}: ${specifier}`); continue; }
        const target = new URL(specifier, new URL(path, 'https://source.invalid/src/dev/')).pathname;
        if (target.endsWith('.json')) {
          const fixture = target.startsWith('/tests/fixtures/') && target.slice('/tests/fixtures/'.length);
          if (!fixture || !rust.includes(fixture)) outside.push(`${path}: ${specifier}`);
        } else if (![target, `${target}.ts`, target.replace(/\.js$/, '.ts')].some(candidate => `../..${candidate.replace(/^\/src/, '')}` in sources)) {
          outside.push(`${path}: ${specifier}`);
        }
      }
    }
    expect(outside, 'domain/ imports domain/, contracts/ and Rust-read fixtures only').toEqual([]);
  });

  it('keeps feature implementations on injected capabilities', () => {
    // Only main.ts and the two shells choose implementations; everything they
    // mount receives capabilities.
    const graph = staticGraph();
    const chooses = (path: string) => path === '../../main.ts' || under('desktop/shell')(path) || under('site/shell')(path) || under('adapters')(path) || under('admin')(path);
    for (const [path, dependencies] of graph) {
      if (chooses(path)) continue;
      expect(dependencies.filter(under('adapters')), path).toEqual([]);
    }
  });

  it('keeps shared and hosted code off the desktop, and shared code off the site', () => {
    const graph = staticGraph();
    for (const [path, dependencies] of graph) {
      if (under('features')(path) || under('site')(path) || under('ui')(path)) expect(dependencies.filter(dependency => DESKTOP.test(dependency)), path).toEqual([]);
      if (under('features')(path) || under('ui')(path)) expect(dependencies.filter(dependency => SITE.test(dependency)), path).toEqual([]);
    }
  });

  it('checks every production component instead of suppressing diagnostics', () => {
    for (const [path, source] of Object.entries(sources).filter(([path]) => path.endsWith('.svelte'))) {
      expect(source, path).not.toMatch(/@ts-nocheck/);
    }
  });

  it('keeps the homepage off the fields its market copy omits', () => {
    // The homepage loads market-home.json, which lacks these fields; a reader
    // reachable from it would see them as missing data.
    const graph = runtimeGraph();
    const reached = new Set<string>();
    const pending = ['../../site/shell/HostedShell.svelte'];
    while (pending.length) {
      const path = pending.pop()!;
      if (reached.has(path)) continue;
      reached.add(path);
      pending.push(...(graph.get(path) ?? []));
    }
    expect(reached.size).toBeGreaterThan(30);
    const readers = [...reached].flatMap(path => homeMarket.omit
      .filter(field => new RegExp(`(?:\\.|\\?\\.|\\[['"])${field}\\b`).test(sources[path]))
      .map(field => `${path}: ${field}`));
    expect(readers).toEqual([]);
  });
});

// The hosted roots: every module main.ts loads from site/, read from main.ts
// itself so a new entry cannot be left unchecked, and the prerender entry,
// which renders the pages main.ts later hydrates.
const PRERENDER = '../../site/pages/render.ts';
function hostedEntries(): string[] {
  const loaded = Array.from(sources['../../main.ts'].matchAll(/import\('\.\/(site\/[^']+\.svelte)'\)/g), match => `../../${match[1]}`);
  expect(loaded.length, 'main.ts loads no hosted shell').toBeGreaterThan(0);
  return [...loaded, PRERENDER];
}

function runtimeGraph(): Map<string, string[]> { return graph(true); }
function staticGraph(): Map<string, string[]> { return graph(false); }

function graph(runtimeOnly: boolean): Map<string, string[]> {
  const graph = new Map<string, string[]>();
  for (const [path, source] of Object.entries(sources)) {
    const dependencies: string[] = [];
    for (const specifier of imports(path, source, runtimeOnly)) {
      if (!specifier.startsWith('.')) continue;
      // Keys are relative to src/dev/gates/, two levels below src/.
      const target = '../..' + new URL(specifier, new URL(path, 'https://source.invalid/src/dev/')).pathname;
      const resolved = [target, target + '.ts', target + '.svelte', target.replace(/\.js$/, '.ts')].find(candidate => candidate in sources);
      if (resolved) dependencies.push(resolved);
    }
    graph.set(path, dependencies);
  }
  return graph;
}

it('keeps static production imports acyclic and hosted dependencies public', () => {
  const graph = runtimeGraph();
  const complete = new Set<string>();
  function visit(path: string, stack: string[]): void {
    expect(stack, `Import cycle: ${[...stack, path].join(' -> ')}`).not.toContain(path);
    if (complete.has(path)) return;
    for (const dependency of graph.get(path) ?? []) visit(dependency, [...stack, path]);
    complete.add(path);
  }
  for (const path of graph.keys()) visit(path, []);
  const reached = new Set<string>();
  function hosted(path: string, from: string): void {
    if (reached.has(path)) return;
    reached.add(path);
    expect(path, `reached from ${from}`).not.toMatch(DESKTOP);
    for (const dependency of graph.get(path) ?? []) hosted(dependency, from);
  }
  const entries = hostedEntries();
  for (const entry of entries) {
    expect(sources[entry], entry).toBeDefined();
    hosted(entry, entry);
  }
});

it('finds dependencies in both component scripts and re-exports', () => {
  const source = `<script context="module" lang="ts">export { service } from '../../adapters/services';</script>
    <script lang="ts">import { view } from '../features/orders/view';</script>`;
  expect(imports('source.svelte', source)).toEqual(['../../adapters/services', '../features/orders/view']);
});

it('keeps runtime side effects and value re-exports but omits type-only edges', () => {
  expect(imports('source.ts', `
    import type { A } from './types-a';
    import { type B } from './types-b';
    export type * from './types-c';
    export { type D } from './types-d';
    import {} from './side-effect';
    import './initialize';
    export { value, type E } from './mixed';
    export * from './public';
  `, true)).toEqual(['./side-effect', './initialize', './mixed', './public']);
});

it('finds nested calls by their source text', () => {
  expect(calls('source.ts', "const é = '–'; function f() { return [Date.now(), g(() => fetch('/x'))]; }"))
    .toEqual(['Date.now', 'g', 'fetch']);
});
