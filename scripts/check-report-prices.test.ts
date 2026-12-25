import { expect, test } from 'bun:test';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join } from 'node:path';
import { ROOT } from './lib/repo.ts';
import { clientSources, problems, READERS } from './check-report-prices.ts';

function tree(files: Record<string, string>, run: (root: string) => void) {
  const root = mkdtempSync(join(tmpdir(), 'report-prices-'));
  try {
    for (const [path, text] of Object.entries({ 'rust/a/src/lib.rs': '', 'frontend/src/main.ts': '', ...files })) {
      mkdirSync(dirname(join(root, path)), { recursive: true });
      writeFileSync(join(root, path), text);
    }
    run(root);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

test('a rule in Rust, a planner or a view that reads the prices is refused', () => {
  tree({
    'rust/market-domain/src/sets.rs': 'struct S { p25: f64 }',
    'frontend/src/domain/pick.ts': "fetch(base + '/api/reports' + '/prices')",
    'rust/market-domain/src/picks.rs': 'let medians = reports::community::medians();',
    'frontend/src/desktop/Sell.svelte': 'let x: CommunityRivenPrice;',
    'frontend/src/desktop/View.svelte': 'let x: CommunityRivenPrice;',
  }, (root) => {
    expect(problems(root, ['frontend/src/desktop/View.svelte']).map(line => line.split(' ')[0]).sort()).toEqual([
      'frontend/src/desktop/Sell.svelte', 'frontend/src/domain/pick.ts', 'rust/market-domain/src/picks.rs', 'rust/market-domain/src/sets.rs',
    ]);
  });
});

test('tests, the preview and the publishing service are not client readers', () => {
  tree({
    'rust/tennoworth-collectors/src/reports/mod.rs': 'p25',
    'rust/a/src/tests.rs': 'p25',
    'rust/a/src/tests/case.rs': 'p25',
    'frontend/src/dev/preview.ts': 'p25',
    'frontend/src/desktop/View.test.ts': 'p25',
  }, root => expect(problems(root, [])).toEqual([]));
});

test('a listed file that stopped reading the prices comes off the list', () => {
  tree({}, root => expect(problems(root, ['frontend/src/main.ts'])).toEqual([
    'frontend/src/main.ts no longer reads reported prices; take it off the list',
  ]));
});

test('only the listed files read reported prices', () => {
  expect(clientSources(ROOT).length).toBeGreaterThan(300);
  expect(problems(ROOT, READERS)).toEqual([]);
});
