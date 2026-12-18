import { describe, expect, it } from 'vitest';
import { withSets } from './set-rows';
import type { CompleteSet } from '../../contracts/generated/domain';
import type { MarketItemEntry, OwnedRecord } from '../../contracts/data';
import { sessionSetReferences, type SessionCandidate } from '../../domain/trade-session';
import fixture from '../../../../tests/fixtures/planners/set-allocation.json';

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

// One rule for both surfaces: Sell's set rows and Trade Session's set
// candidates read the same native allocation over the same fixture. They
// differ only where the fixture says so: Sell gives copies to a winning set.
describe('set copies offered by Sell and Trade Session', () => {
  for (const { name, request, result } of fixture.cases) {
    // An owned map cannot hold a part twice, so Sell never sees the ambiguous one.
    const once = new Set(request.parts.map((part) => part.slug).filter((slug, _, all) => all.indexOf(slug) === all.lastIndexOf(slug)));
    const sets = request.sets.filter((set) => Object.keys(set.parts).every((slug) => once.has(slug)));
    it(`Sell: ${name}`, () => {
      const complete: CompleteSet[] = sets.map((set) => ({
        set_slug: set.slug, set_name: set.slug, copies: 0, set_low_sell: 1, set_vol: 1, parts_low_sell: 1, set_wins: set.takes_copies,
        parts: Object.entries(set.parts).map(([slug, required]) => ({ slug, name: slug, count: 0, required, low_sell: 1 })),
      }));
      const out = withSets(complete, new Map(request.parts.map((part) => [`${part.slug}|`, rec(part.slug, part.owned)])),
        new Map(request.parts.map((part) => [`${part.slug}|`, part.available])), true);
      expect(result.sets.map((set) => [set.slug, out.sets.get(`${set.slug}|`)?.count, out.availability.get(`${set.slug}|`)]))
        .toEqual(result.sets.map((set) => [set.slug, set.owned, set.copies]));
      expect(out.sets.size).toBe(result.sets.length);
      expect(Object.fromEntries([...out.inSets].map(([key, used]) => [key.slice(0, -1), used]))).toEqual(result.in_sets);
    });
    if (!request.sets.every((set) => set.takes_copies)) continue;
    it(`Trade Session references: ${name}`, () => {
      const parts: SessionCandidate[] = request.parts.map((part) => ({
        key: part.slug, slug: part.slug, name: part.slug, owned: part.owned, sellable: part.available, leveled: 0, type: 'Prime',
        hold: false, bulk: false, market: { low_sell: 'low_sell' in part ? part.low_sell : 0 } as MarketItemEntry,
      }));
      const items = Object.fromEntries(request.parts.map((part) => [part.slug, { low_sell: 'low_sell' in part ? part.low_sell : 0 } as MarketItemEntry]));
      const offered = sessionSetReferences(parts, Object.fromEntries(request.sets.map((set) => [set.slug, set.parts as Record<string, number>])), items);
      expect(offered.map((set) => [set.slug, set.owned, set.parts_low_sell])).toEqual(result.sets.map((set) => [set.slug, set.owned, set.parts_low_sell]));
    });
  }
});
