import { describe, expect, it } from 'vitest';
import type { Market, MarketItemEntry } from '../../contracts/data';
import type { ListingCandidate } from '../../contracts/listing';
import type { PriceRule } from '../../domain/price-rule';
import { listingPrice } from './listing-price';
import listingPrices from '../../../../tests/fixtures/listing-price/cases.json';

const row = (over: Partial<ListingCandidate>): ListingCandidate => ({ slug: 'item', name: 'Item', owned: 1, sellable: 1, low_sell: 0, avg_price: 0, clearing_price: 0, ...over });
const entry = { low_sell: 18, avg: 19, median_90d: 20, median_now: 20, vol: 30, low5_avg: 19, low20_avg: 21 } as unknown as MarketItemEntry;
const market = { items: { item: entry } } as unknown as Market;
const one = { quantity: 1, bulk: false };
const session = { platinum: 12 } as unknown as NonNullable<ListingCandidate['session']>;

describe('listingPrice', () => {
  it('prices each shared case as the native review does', () => {
    for (const c of listingPrices.cases) {
      const e = c.evidence as { low5Avg?: number; low20Avg?: number; avg48h?: number; median90d?: number };
      const own = { price_basis: 'unit', low5_avg: e.low5Avg ?? 0, low20_avg: e.low20Avg ?? 0, avg: e.avg48h ?? 0, median_90d: e.median90d ?? 0 } as unknown as MarketItemEntry;
      const candidate = row({ clearing_price: c.ask, low_sell: c.ask, session: c.session ? session : undefined, market: own });
      expect(listingPrice(candidate, { quantity: c.quantity as number, bulk: c.bulk }, c.rule as PriceRule | null, null), c.name).toBe(c.expect);
    }
  });
  it("applies the player's price rule to the row's snapshot entry", () => {
    expect(listingPrice(row({ clearing_price: 12, low_sell: 12 }), one, { basis: 'median-90d', offset: 1 }, market)).toBe(21);
  });
  it('leaves a Trade Session row at its planned price', () => {
    expect(listingPrice(row({ clearing_price: 12, low_sell: 12, session }), one, { basis: 'median-90d', offset: 1 }, market)).toBe(12);
  });
});
