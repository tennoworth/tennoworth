// Contributor ids for price reports cost nothing, so one person can pose as
// the five a published median needs (docs/price-reports.md). Until that is
// solved the prices may be shown, never scored or judged by. Only the files
// below may read them; a new reader has to be added here deliberately.
import { readdirSync, readFileSync } from 'node:fs';
import { join, relative } from 'node:path';
import { fail, ROOT } from './lib/repo.ts';

/** Where the prices are published, the module that fetches them, what the app
 *  calls them, and the quartiles nothing else in the client has. */
const MARKERS = ['reports::community', 'reports/prices', 'riven-prices', 'community_riven_prices', 'CommunityRivenPrice', 'PlayersPrice', 'p25', 'p75'];

export const READERS = [
  // Fetch, register and type the prices; none computes with them.
  'rust/tennoworth-desktop/src/services/telemetry/reports/community.rs',
  'rust/tennoworth-desktop/src/shell/startup.rs',
  'frontend/src/adapters/desktop.ts',
  'frontend/src/adapters/services.ts',
  'frontend/src/contracts/price-reports.ts',
  'frontend/src/contracts/services.ts',
  // Print the prices. RivensPanel.test.ts compares these views with reports
  // absent, low and high.
  'frontend/src/desktop/rivens/RivenOffer.svelte',
  'frontend/src/desktop/rivens/RivensPanel.svelte',
];

/** The service that publishes the prices, and the preview's sample data. */
const SKIPPED = new Set(['rust/tennoworth-collectors', 'frontend/src/dev']);

export function readsPrices(text: string): boolean {
  return MARKERS.some(marker => text.includes(marker)) || (text.includes('/api/reports') && text.includes('/prices'));
}

/** The client's non-test sources under `root`, as slash-separated paths. */
export function clientSources(root: string): string[] {
  const out: string[] = [];
  const walk = (dir: string) => {
    for (const entry of readdirSync(dir, { withFileTypes: true })) {
      const path = join(dir, entry.name);
      const name = relative(root, path).replaceAll('\\', '/');
      if (entry.isDirectory()) {
        if (entry.name !== 'tests' && !SKIPPED.has(name)) walk(path);
      } else if (/\.(rs|ts|js|svelte)$/.test(entry.name) && !entry.name.includes('.test.') && entry.name !== 'tests.rs') {
        out.push(name);
      }
    }
  };
  for (const crate of readdirSync(join(root, 'rust'), { withFileTypes: true })) {
    if (!crate.isDirectory() || SKIPPED.has(`rust/${crate.name}`)) continue;
    if (readdirSync(join(root, 'rust', crate.name)).includes('src')) walk(join(root, 'rust', crate.name, 'src'));
  }
  walk(join(root, 'frontend/src'));
  return out;
}

export function problems(root: string, allowed: string[]): string[] {
  const readers = clientSources(root).filter(path => readsPrices(readFileSync(join(root, path), 'utf8')));
  return [
    ...readers.filter(path => !allowed.includes(path)).map(path => `${path} reads reported prices, which must not feed advice`),
    ...allowed.filter(path => !readers.includes(path)).map(path => `${path} no longer reads reported prices; take it off the list`),
  ];
}

if (import.meta.main) {
  const found = problems(ROOT, READERS);
  if (found.length) fail(found.join('\n'));
  console.log(`check-report-prices: ok (${READERS.length} readers)`);
}
