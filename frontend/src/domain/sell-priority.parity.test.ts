// @ts-nocheck - fixture-driven parity check; full TS shapes here would be busy-work.
//
// The score is native; these are the pieces of its rules the views still
// call synchronously, checked against the fixtures the native side reads.
import { describe, it, expect } from 'vitest';
import { selectPicks } from './sell-priority.js';
import { PRESETS } from './presets.js';
import pickFloor from '../../../tests/fixtures/sell-priority/pick-floor.json';

describe('sell-priority rules the views share with the native side', () => {
  it('picks the rows the native digest does', () => {
    for (const c of pickFloor.cases) {
      expect(selectPicks([{ sellable: c.sellable, patience: c.patience, timing: c.timing, advice: c.advice, sell_score: c.score }]).length, c.name).toBe(c.pick ? 1 : 0);
    }
  });
  it('ranks several rows as the tray and the digest do', () => {
    for (const list of pickFloor.lists) {
      // Top picks come from Sell's table, which the default preset's price floor narrows first.
      const rows = list.rows
        .filter(r => r.avg === undefined || r.avg >= PRESETS.default.minPrice)
        .map(r => ({ ...r, sell_score: r.score }));
      expect(selectPicks(rows, { cap: pickFloor.max_picks }).map(r => r.name), list.name).toEqual(list.picks);
    }
  });
});
