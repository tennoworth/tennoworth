// @ts-nocheck - vitest runs these as JS-style fixtures; full TS shapes here would be busy-work without catching real bugs.
import { describe, it, expect } from 'vitest';
//
// The rules are native; these run them through the view module, so they also
// check what the wrappers hand it (missing fields, a null kept_lvl, hold rows).
import { sellableQty, selectPicks, MIN_PICK_SCORE } from './sell-priority.js';
import pickFloor from '../../../tests/fixtures/sell-priority/pick-floor.json';

describe('sellableQty', () => {
  it('passes owned count through untouched when reserve is 0', () => {
    expect(sellableQty(5, 0)).toBe(5);
    expect(sellableQty(0, 0)).toBe(0);
  });

  it('subtracts the reserve from owned count', () => {
    expect(sellableQty(5, 1)).toBe(4);
    expect(sellableQty(5, 5)).toBe(0);
  });

  it('clamps at 0 rather than going negative when reserve exceeds owned', () => {
    expect(sellableQty(2, 5)).toBe(0);
    expect(sellableQty(0, 3)).toBe(0);
  });

  it('is backward-equivalent to the old 2-arg signature when leveled is 0 (default)', () => {
    expect(sellableQty(5, 1)).toBe(sellableQty(5, 1, 0));
    expect(sellableQty(2, 5)).toBe(sellableQty(2, 5, 0));
  });

  it('leveled copies satisfy the reserve when leveled > reserve', () => {
    // 5 owned, 2 leveled (untradeable), reserve only asks for 1 kept back -
    // the leveled copies already cover that, so sellable = 5 - 2 = 3.
    expect(sellableQty(5, 1, 2)).toBe(3);
  });

  it('the reserve holds back more than the leveled count when reserve > leveled', () => {
    // 5 owned, 1 leveled, but the user wants 3 kept back - reserve wins.
    expect(sellableQty(5, 3, 1)).toBe(2);
  });

  it('holds back everything when all owned copies are leveled', () => {
    expect(sellableQty(4, 0, 4)).toBe(0);
  });

  it('clamps at 0 rather than going negative when leveled exceeds owned', () => {
    expect(sellableQty(3, 0, 5)).toBe(0);
  });
});

describe('selectPicks', () => {
  // Minimal row shape - real callers pass the full `results` row (name,
  // slug, clearing_price, …); selectPicks only reads these and timing.
  function row(overrides = {}) {
    return { sellable: 5, patience: false, sell_score: 50, ...overrides };
  }

  it('returns nothing for empty input', () => {
    expect(selectPicks([])).toEqual([]);
  });

  it('excludes rows below the score floor', () => {
    const rows = [row({ sell_score: 5 }), row({ sell_score: 19.9 })];
    expect(selectPicks(rows)).toEqual([]);
  });

  it('excludes patience rows even when the score is high', () => {
    const rows = [row({ sell_score: 500, patience: true })];
    expect(selectPicks(rows)).toEqual([]);
  });

  it('excludes hold rows, which would sell near their 90-day low', () => {
    const rows = [row({ sell_score: 500, timing: 'hold' }), row({ sell_score: 400, timing: 'peak', key: 'peak' })];
    expect(selectPicks(rows).map((r) => r.key)).toEqual(['peak']);
  });

  it('reads a missing score or quantity as zero', () => {
    expect(selectPicks([row({ sell_score: Number.NaN }), row({ sellable: undefined })])).toEqual([]);
  });

  it('excludes rows with nothing sellable', () => {
    const rows = [row({ sell_score: 500, sellable: 0 })];
    expect(selectPicks(rows)).toEqual([]);
  });

  it('picks the best scores whatever column the rows are sorted by', () => {
    // The Sell table hands its rows over in the player's sort, here by name.
    const rows = [
      row({ key: 'alpha', sell_score: 30 }), row({ key: 'bravo', sell_score: 90 }), row({ key: 'charlie', sell_score: 25 }),
      row({ key: 'delta', sell_score: 70 }), row({ key: 'echo', sell_score: 60 }), row({ key: 'foxtrot', sell_score: 80 }),
    ];
    expect(selectPicks(rows).map((r) => r.key)).toEqual(['bravo', 'foxtrot', 'delta', 'echo', 'alpha']);
    expect(selectPicks([...rows].reverse()).map((r) => r.key)).toEqual(['bravo', 'foxtrot', 'delta', 'echo', 'alpha']);
  });

  it('respects an explicit cap', () => {
    const rows = Array.from({ length: 10 }, (_, i) => row({ sell_score: 100 - i, key: i }));
    const picks = selectPicks(rows, { cap: 3 });
    expect(picks).toHaveLength(3);
    expect(picks.map((r) => r.key)).toEqual([0, 1, 2]);
  });

  it('defaults the cap to the native pick count', () => {
    const rows = Array.from({ length: pickFloor.max_picks + 3 }, () => row());
    expect(selectPicks(rows)).toHaveLength(pickFloor.max_picks);
  });

  it('holds the score floor at MIN_PICK_SCORE', () => {
    const rows = [row({ sell_score: MIN_PICK_SCORE - 0.01 }), row({ sell_score: MIN_PICK_SCORE })];
    expect(selectPicks(rows)).toEqual([row({ sell_score: MIN_PICK_SCORE })]);
  });
});
