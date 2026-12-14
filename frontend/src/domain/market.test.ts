import { describe, expect, it } from 'vitest';
import { allocationId, isMarket, replacesMarket, resolveMarketTiers, unrankedOwned } from './market';
import type { MarketTierQuery } from '../contracts/generated/web';
import cases from '../../../tests/fixtures/market-contract/cases.json';
import ordering from '../../../tests/fixtures/market-contract/ordering.json';
import tierCases from '../../../tests/fixtures/market-tiers/cases.json';
import entryCases from '../../../tests/fixtures/market-tiers/entries.json';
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

describe('allocation keys', () => {
  it('gives each rank of an item its own allocation', () => {
    expect(allocationId({ slug: 'mod' })).toBe('mod');
    expect(allocationId({ slug: 'mod', rank: 10 })).toBe('mod||10');
  });
});

// Entry-shaped expectations for market-domain::tiers, read by the same fixture
// in the Rust resolver tests.
describe('native market tier resolution', () => {
  it.each(entryCases.cases)('$name', (c) => {
    expect(resolveMarketTiers(c.queries as unknown as MarketTierQuery[])).toEqual(c.expect);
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
// assert the tier each thinks an owned row reads. The selection resolves
// natively (market_tiers); the reshaped entries are covered by entries.json.
describe('market tier selection parity', () => {
  it.each(tierCases.cases)('$name', (c) => {
    const item = c.item as unknown;
    const [priced, ranked] = resolveMarketTiers([
      { mode: 'priced', item, subtype: c.subtype ?? undefined, bulk: false, apply_variant: false },
      { mode: 'rank', item, rank: c.rank ?? undefined, bulk: false, apply_variant: false },
    ]);
    expect(priced?.priced_variant).toBe(c.expect.pricedVariant);
    const entry = ranked?.entry;
    const identity = entry == null ? null : (c.rank ?? 0) === 0 ? 'entry' : 'ranked';
    expect(identity).toBe(c.expect.rankTier);
  });
});
