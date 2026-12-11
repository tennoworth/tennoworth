import { expect, test } from 'bun:test';
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { registered, uncalled, webviewSources } from './check-command-callers.ts';

test('reads the handler list by the last path segment', () => {
  const startup = 'builder\n  .invoke_handler(tauri::generate_handler![\n    crate::commands::a::first,\n    second,\n  ])\n  .run()';
  expect(registered(startup)).toEqual(['first', 'second']);
  expect(registered('no handler here')).toEqual([]);
});

test('a call counts and a mention in a comment does not', () => {
  const commands = ['direct', 'helper', 'double', 'template', 'mentioned'];
  const callers = [
    "invoke('direct')",
    "tracked('restart', 'helper')",
    'invoke("double")',
    'invoke(`template`)',
    '// mentioned is not called; see the docs for mentioned',
  ].join('\n');
  expect(uncalled(commands, callers)).toEqual(['mentioned']);
});

test('only something callable before the parenthesis makes a call', () => {
  const called = (callers: string) => uncalled(['x'], callers).length === 0;
  expect(called('/** see (`x`) */')).toBe(false);
  expect(called(' *  trades since (`x`, by `snapshotId`) and the sets')).toBe(false);
  expect(called("['a','x']")).toBe(false);
  expect(called("const list = ['a', 'x'];")).toBe(false);
  expect(called('// invoke(\'x\')')).toBe(false);
  expect(called("/**\n * invoke('x')\n */")).toBe(false);
  expect(called("resolveInvoke()<T>('x')")).toBe(true);
  expect(called("}>('x')")).toBe(true);
  expect(called("resolveInvoke()<{\n  a: string;\n}>('x')")).toBe(true);
  expect(called("this.runPlan('x')")).toBe(true);
  expect(called("trackedUpdate('check', 'x', () => {})")).toBe(true);
  expect(called("invoke(\n  'x',\n)")).toBe(true);
});

test("the dev preview's mocks and test files are not callers", () => {
  const dir = mkdtempSync(join(tmpdir(), 'command-callers-'));
  try {
    mkdirSync(join(dir, 'dev'));
    mkdirSync(join(dir, 'features'));
    writeFileSync(join(dir, 'dev', 'mock.ts'), "invoke('mocked')");
    writeFileSync(join(dir, 'features', 'view.test.ts'), "invoke('tested')");
    writeFileSync(join(dir, 'features', 'notes.md'), "invoke('documented')");
    writeFileSync(join(dir, 'features', 'View.svelte'), "invoke('viewed')");
    writeFileSync(join(dir, 'features', 'api.ts'), "invoke('fetched')");
    expect(uncalled(['mocked', 'tested', 'documented', 'viewed', 'fetched'], webviewSources(dir))).toEqual(['mocked', 'tested', 'documented']);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('every command the desktop registers has a caller', () => {
  const script = fileURLToPath(new URL('./check-command-callers.ts', import.meta.url));
  const run = spawnSync(process.execPath, [script], { encoding: 'utf8' });
  expect(run.stderr).toBe('');
  expect(run.status).toBe(0);
});
