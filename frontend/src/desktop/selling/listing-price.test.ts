import { describe, expect, it } from 'vitest';
import type { Market, MarketItemEntry } from '../../contracts/data';
import type { ListingCandidate } from '../../contracts/listing';
import { listingPrice } from './listing-price';

const row = (over: Partial<ListingCandidate>): ListingCandidate => ({ slug: 'item', name: 'Item', owned: 1, low_sell: 0, avg_price: 0, ...over });
const entry = { low_sell: 18, avg: 19, median_90d: 20, median_now: 20, vol: 30, low5_avg: 19, low20_avg: 21 } as unknown as MarketItemEntry;
const market = { items: { item: entry } } as unknown as Market;

describe('listingPrice', () => {
  it('rounds the clearing price up, never down', () => {
    expect(listingPrice(row({ clearing_price: 9.2, low_sell: 9 }), null, null)).toBe(10);
  });
  it('never starts under the platinum floor', () => {
    expect(listingPrice(row({ clearing_price: 3, low_sell: 3 }), null, null)).toBe(5);
  });
  it('falls back to the low ask, then the average', () => {
    expect(listingPrice(row({ low_sell: 12 }), null, null)).toBe(12);
    expect(listingPrice(row({ avg_price: 14.4 }), null, null)).toBe(14);
  });
  it("applies the player's price rule to the row's market", () => {
    expect(listingPrice(row({ clearing_price: 12, low_sell: 12 }), { basis: 'median-90d', offset: 1 }, market)).toBe(21);
  });
  it('leaves a Trade Session row at its planned price', () => {
    const session = { platinum: 12 } as unknown as NonNullable<ListingCandidate['session']>;
    expect(listingPrice(row({ clearing_price: 12, low_sell: 12, session }), { basis: 'median-90d', offset: 1 }, market)).toBe(12);
  });
});
