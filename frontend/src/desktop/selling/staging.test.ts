import { describe, expect, it } from 'vitest';
import type { SellRow } from '../../contracts/selling';
import { MAX_PLAN_ITEMS } from '../../domain/limits';
import { stagedRows } from './staging';

const row = (key: string, extra: Partial<SellRow> = {}) => ({ key, slug: key, subtype: null, sellable: 1, ...extra }) as SellRow;
const keys = (rows: SellRow[]) => rows.map((r) => r.key);

describe('stagedRows', () => {
  it('stages at most a plan of rows, from the top', () => {
    const results = Array.from({ length: MAX_PLAN_ITEMS + 30 }, (_, i) => row(`r${i}`));
    const staged = stagedRows(results, { rows: [], active: false });
    expect(staged).toHaveLength(MAX_PLAN_ITEMS);
    expect(staged[0]!.key).toBe('r0');
    expect(staged.at(-1)!.key).toBe(`r${MAX_PLAN_ITEMS - 1}`);
  });

  // Ducats sorts by plat per 100 ducats, ascending: the parts best fed to Baro
  // come first. A sort is for reading the table; the best 50 by score still go,
  // in the order shown.
  it('stages the best-scoring rows whatever the sort, in the order on screen', () => {
    const results = Array.from({ length: MAX_PLAN_ITEMS + 30 }, (_, i) => row(`r${i}`, { sell_score: i }));
    const best = new Set(results.slice(30).map((r) => r.key));
    const byScore = stagedRows([...results].reverse(), { rows: [], active: false });
    const ascending = stagedRows(results, { rows: [], active: false });
    expect(new Set(keys(byScore))).toEqual(best);
    expect(new Set(keys(ascending))).toEqual(best);
    expect(keys(ascending)).toEqual(results.slice(30).map((r) => r.key));
    expect(keys(byScore)).toEqual(results.slice(30).map((r) => r.key).reverse());
    // A filter still decides the candidates, even weak ones.
    const shown = results.slice(0, 3);
    expect(keys(stagedRows(results, { rows: shown, active: true }))).toEqual(['r0', 'r1', 'r2']);
  });

  // Native holdings give a relic no copies to offer, so it has none spare.
  it('keeps only the rows a table filter leaves, and leaves out rows with no spare copy', () => {
    const results = [row('a'), row('relic', { subtype: 'intact', sellable: 0 }), row('fish', { subtype: 'large', variant: 'large' }), row('kept', { sellable: 0 }), row('b')];
    expect(keys(stagedRows(results, { rows: [], active: false }))).toEqual(['a', 'fish', 'b']);
    expect(keys(stagedRows(results, { rows: [row('b'), row('relic')], active: true }))).toEqual(['b']);
  });

  it('stages in the order on screen while a scan\'s order is held', () => {
    // Native already re-sorted after the scan; the table still shows the
    // order from before it until the player re-sorts.
    const results = [row('c'), row('a'), row('b')];
    const shown = [row('a'), row('b'), row('c')];
    expect(keys(stagedRows(results, { rows: shown, active: false }))).toEqual(['a', 'b', 'c']);
    expect(keys(stagedRows(results, { rows: [shown[1]!, shown[2]!], active: true }))).toEqual(['b', 'c']);
    // A row the table has not reported yet goes last rather than vanishing.
    expect(keys(stagedRows([...results, row('d')], { rows: shown, active: false }))).toEqual(['a', 'b', 'c', 'd']);
  });
});
