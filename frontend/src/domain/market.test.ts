import { describe, expect, it } from 'vitest';
import { allocationId, isMarket, pricedVariant, replacesMarket, shareBySlug, unrankedOwned, variantEntry } from './market';
import type { MarketItemEntry } from '../contracts/data';
import cases from '../../../tests/fixtures/market-contract/cases.json';
import ordering from '../../../tests/fixtures/market-contract/ordering.json';
import published from '../../public/market.json';

it.each(cases)('market contract: $name', ({ body, valid }) => {
  expect(isMarket(body)).toBe(valid);
});

it.each(ordering)('snapshot ordering: $name', ({ current, next, now, replaces }) => {
  expect(replacesMarket(current, next, Date.parse(now))).toBe(replaces);
});

it('the bundled snapshot satisfies the runtime contract', () => {
  expect(isMarket(published)).toBe(true);
});

describe('variants priced apart', () => {
  const tier = { avg: 12, low_sell: 11, low5_avg: 12, low20_avg: 13, top_buy: 9, vol: 4, ratio: 0.5, buys: 1, sells: 2, median_now: 12, median_90d: 12 };
  const fish: MarketItemEntry = {
    avg: 2, low_sell: 2, top_buy: 1, vol: 60, ratio: 1, buys: 3, sells: 9, medians_7d: [2, 2], donch_top_90d: 3, donch_bot_90d: 1, vol_28d: 20,
    tags: ['fish'], subtypes: ['small', 'medium', 'large'], by_subtype: { large: tier },
  };

  it('prices a fish size by its own tier, without the busiest size trend', () => {
    const large = variantEntry(fish, 'large')!;
    expect([large.low_sell, large.vol, large.median_90d, large.tags]).toEqual([11, 4, 12, ['fish']]);
    expect([large.medians_7d, large.donch_top_90d, large.vol_28d]).toEqual([[], 0, 0]);
  });

  it('gives a size without a tier no price rather than another size\'s', () => {
    expect(variantEntry(fish, 'medium')).toBeNull();
  });

  it('reads a relic refinement or an unsized row from the item itself', () => {
    const relic = { ...fish, subtypes: undefined, by_subtype: undefined };
    expect(variantEntry(relic, 'radiant')).toBe(relic);
    expect(variantEntry(fish, null)).toBe(fish);
    expect(variantEntry(null, 'large')).toBeNull();
    expect([pricedVariant(fish, 'large'), pricedVariant(fish, 'radiant'), pricedVariant(relic, 'radiant')]).toEqual([true, false, false]);
  });

  it('shares an item\'s copies among its rows in order', () => {
    const rows = new Map([
      ['fish|small', { slug: 'fish', n: 4 }],
      ['fish|large', { slug: 'fish', n: 3 }],
      ['mod|', { slug: 'mod', n: 2 }],
    ]);
    const shared = shareBySlug(rows, (row) => row.n, (slug) => (slug === 'fish' ? 5 : 9));
    expect([...shared]).toEqual([['fish|small', 4], ['fish|large', 1], ['mod|', 2]]);
  });

  it('gives each rank of an item its own allocation', () => {
    const rows = new Map<string, { slug: string; rank?: number; n: number }>([
      ['mod|', { slug: 'mod', n: 3 }],
      ['mod||10', { slug: 'mod', rank: 10, n: 2 }],
    ]);
    const shared = shareBySlug(rows, (row) => row.n, (id) => ({ mod: 1, 'mod||10': 2 })[id] ?? 0);
    expect([...shared]).toEqual([['mod|', 1], ['mod||10', 2]]);
    expect(allocationId({ slug: 'mod', rank: 10 })).toBe('mod||10');
  });
});

it('leaves ranked rows out of the unranked view, keeping identity when there are none', () => {
  const plain = new Map([['mod|', { rank: undefined as number | undefined }]]);
  expect(unrankedOwned(plain)).toBe(plain);
  const mixed = new Map([['mod|', { rank: undefined as number | undefined }], ['mod||10', { rank: 10 }]]);
  expect([...unrankedOwned(mixed).keys()]).toEqual(['mod|']);
  expect(unrankedOwned(mixed)).toBe(unrankedOwned(mixed));
});
