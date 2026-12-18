// @ts-nocheck - vitest runs these as JS-style fixtures; full TS shapes here would be busy-work without catching real bugs.
import { describe, it, expect } from 'vitest';
//
// The rules are native; these run them through the view module, so they also
// check what the wrappers hand it (missing fields, a null kept_lvl, hold rows).
import { selectPicks, MIN_PICK_SCORE } from './sell-priority.js';
import pickFloor from '../../../tests/fixtures/sell-priority/pick-floor.json';

describe('selectPicks', () => {
  // Minimal row shape - real callers pass the full `results` row (name,
  // slug, clearing_price, …); selectPicks only reads these and row_advice.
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

  it('excludes rows the Advice column says to wait on, and leads with the calendar sell now', () => {
    const answer = (act, basis) => ({ act, basis, overruled: false });
    const rows = [
      row({ sell_score: 500, row_advice: answer('wait', 'price') }),
      row({ sell_score: 400, row_advice: answer('sell_now', 'price'), key: 'peak' }),
      row({ sell_score: 30, row_advice: answer('sell_now', 'calendar'), key: 'released' }),
    ];
    expect(selectPicks(rows).map((r) => r.key)).toEqual(['released', 'peak']);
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
