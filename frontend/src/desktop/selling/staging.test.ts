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

  it('keeps only the rows a table filter leaves, and leaves out relics and rows with no spare copy', () => {
    const results = [row('a'), row('relic', { subtype: 'intact' }), row('fish', { subtype: 'large', variant: 'large' }), row('kept', { sellable: 0 }), row('b')];
    expect(keys(stagedRows(results, { rows: [], active: false }))).toEqual(['a', 'fish', 'b']);
    expect(keys(stagedRows(results, { rows: [row('b'), row('relic')], active: true }))).toEqual(['b']);
  });
});
