// @ts-nocheck - fixture-driven parity check; full TS shapes here would be busy-work.
//
// The score is native; these are the pieces of its rules the views still
// call synchronously, checked against the fixtures the native side reads.
import { describe, it, expect } from 'vitest';
import { selectPicks } from './sell-priority.js';
import { computeResults } from './filter-engine.js';
import { PRESETS } from './presets.js';
import pickFloor from '../../../tests/fixtures/sell-priority/pick-floor.json';

// The fixture names a row's timing and calendar verdict; the Sell table hands
// picks the native answer those make, so each row is answered by the table.
const filters = { minPrice: 0, minOwned: 1, typeFilter: 'all', hideAtLvl: 11, activeTags: new Set(), vaultOnly: false, ducatsOnly: false,
  minVol: 0, minMedian: 0, typesAny: [], sparesOnly: false, adviceOnly: false };
const answered = (r) => {
  const owned = new Map([['x', { slug: 'x', name: 'x', type: 'Mods', count: 1, kept_lvl: null, leveled: 0, subtype: null }]]);
  const fact = { key: 'x', sellable: 1, clearing_price: 45, sell_score: 10, patience: false, ducats: null, plat_per_100d: null, potential_plat: 50, raw_value: 50,
    medians_7d: [], median_90d: null, delta_90d_pct: null, timing: r.timing, demand: { usage: null, inherited: false, liquidity: 'unknown', band: null } };
  const advice = new Map(r.advice ? [['x', { advice: r.advice, cause: { kind: 'settled' }, reasons: [] }]] : []);
  const [row] = computeResults(owned, { items: { x: { avg: 50, low_sell: 45, top_buy: 40, vol: 10, ratio: 1 } } }, filters, new Map([['x', fact]]), advice);
  return { ...r, row_advice: row.row_advice };
};

describe('sell-priority rules the views share with the native side', () => {
  it('picks the rows the native digest does', () => {
    for (const c of pickFloor.cases) {
      expect(selectPicks([answered({ sellable: c.sellable, patience: c.patience, timing: c.timing, advice: c.advice, sell_score: c.score })]).length, c.name).toBe(c.pick ? 1 : 0);
    }
  });
  it('ranks several rows as the tray and the digest do', () => {
    for (const list of pickFloor.lists) {
      // Top picks come from Sell's table, which the default preset's price floor narrows first.
      const rows = list.rows
        .filter(r => r.price === undefined || r.price >= PRESETS.default.minPrice)
        .map(r => answered({ ...r, sell_score: r.score }));
      expect(selectPicks(rows, { cap: pickFloor.max_picks }).map(r => r.name), list.name).toEqual(list.picks);
    }
  });
});
