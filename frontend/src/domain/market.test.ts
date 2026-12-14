import { describe, expect, it } from 'vitest';
import { allocationId, isMarket, pricedVariant, replacesMarket, unrankedOwned, variantEntry } from './market';
import { marketAtRank } from './order-prices';
import type { MarketItemEntry } from '../contracts/data';
import cases from '../../../tests/fixtures/market-contract/cases.json';
import ordering from '../../../tests/fixtures/market-contract/ordering.json';
import tierCases from '../../../tests/fixtures/market-tiers/cases.json';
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

  it('does not lend a size the busiest size\'s thin-series cap', () => {
    expect(variantEntry({ ...fish, thin_median: 2 }, 'large')!.thin_median).toBeUndefined();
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

  it('gives each rank of an item its own allocation', () => {
    expect(allocationId({ slug: 'mod' })).toBe('mod');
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

// Shared with market_domain::holdings: both sides read the same inputs and
// assert the tier each thinks an owned row reads. The reshaped entries stay
// covered above until the consuming operations own the selection (R4b).
describe('market tier selection parity', () => {
  it.each(tierCases.cases)('$name', (c) => {
    const entry = c.item as unknown as MarketItemEntry;
    expect(pricedVariant(entry, c.subtype)).toBe(c.expect.pricedVariant);
    const tier = marketAtRank(entry, c.rank);
    const identity = tier === null ? null : (c.rank ?? 0) === 0 ? 'entry' : 'ranked';
    expect(identity).toBe(c.expect.rankTier);
  });

  it('reads an explicit rank 0 as the entry tier', () => {
    const entry = { ranked: { rank: 5 } } as unknown as MarketItemEntry;
    expect(marketAtRank(entry, 0)).toBe(entry);
    expect(marketAtRank(entry, null)).toBe(entry);
    expect(marketAtRank(entry, 5)).not.toBe(entry);
  });
});
