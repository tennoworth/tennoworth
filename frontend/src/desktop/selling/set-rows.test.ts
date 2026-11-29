import { describe, expect, it } from 'vitest';
import { withSets } from './set-rows';
import type { CompleteSet } from '../../contracts/generated/domain';
import type { OwnedRecord } from '../../contracts/data';

const rec = (slug: string, count: number): OwnedRecord => ({ slug, name: slug, count, type: 'Weapon', subtype: null, kept_lvl: null, leveled: 0 });
const owned = new Map([['a|', rec('a', 5)], ['b|', rec('b', 3)], ['c|', rec('c', 9)]]);
const set = (wins: boolean, copies = 2): CompleteSet => ({
  set_slug: 'x_prime_set', set_name: 'X Prime', copies, set_low_sell: wins ? 60 : 30, set_vol: 40, parts_low_sell: 40, set_wins: wins,
  parts: [{ slug: 'a', name: 'Barrel', count: 5, required: 2, low_sell: 10 }, { slug: 'b', name: 'Blueprint', count: 3, required: 1, low_sell: 20 }],
});
const free = new Map([['a|', 5], ['b|', 3], ['c|', 9]]);

describe('set rows', () => {
  it('a winning set sells its copies and takes them from its parts', () => {
    const out = withSets([set(true)], owned, free, false);
    expect(out.sets.get('x_prime_set|')).toMatchObject({ slug: 'x_prime_set', name: 'X Prime Set', count: 2 });
    expect([...out.availability]).toEqual([['a|', 1], ['b|', 1], ['c|', 9], ['x_prime_set|', 2]]);
    expect([...out.inSets]).toEqual([['a|', 4], ['b|', 2]]);
    expect(out.info.get('x_prime_set')).toEqual({ parts: 'Barrel ×2, Blueprint', partsLowSell: 40, gap: 20, setWins: true, setVol: 40 });
  });

  it('a losing set shows only when asked, with nothing to sell and its parts left free', () => {
    expect(withSets([set(false)], owned, free, false).sets.size).toBe(0);
    const out = withSets([set(false)], owned, free, true);
    expect(out.availability.get('x_prime_set|')).toBe(0);
    expect(out.availability.get('a|')).toBe(5);
    expect(out.inSets.size).toBe(0);
    expect(out.info.get('x_prime_set')?.gap).toBe(-10);
  });

  it('never sells more sets than the given availability leaves parts for', () => {
    // Listing quantities can be lower than the guidance the verdict used.
    const out = withSets([set(true)], owned, new Map([['a|', 3], ['b|', 3]]), false);
    expect(out.availability.get('x_prime_set|')).toBe(1);
    expect(out.availability.get('a|')).toBe(1);
    const none = withSets([set(true)], owned, new Map([['a|', 1], ['b|', 3]]), false);
    expect(none.availability.get('x_prime_set|')).toBe(0);
    expect(none.inSets.size).toBe(0);
  });

  it('skips a set whose part is not in the inventory map', () => {
    const missing = new Map([['a|', rec('a', 5)]]);
    expect(withSets([set(true)], missing, free, true).sets.size).toBe(0);
  });
});
