import { describe, expect, it } from 'vitest';
import { pricePosition } from './price-scale';

describe('pricePosition', () => {
  it('gives each factor of ten the same width', () => {
    expect([1, 10, 100, 1000, 10_000].map(pricePosition)).toEqual([0, 25, 50, 75, 100]);
  });

  it('keeps prices in order, so an offer over the median is drawn right of it', () => {
    expect(pricePosition(160)).toBeGreaterThan(pricePosition(150));
    expect(pricePosition(149)).toBeLessThan(pricePosition(150));
  });

  it('holds a price past either end at that end', () => {
    expect(pricePosition(0)).toBe(0);
    expect(pricePosition(0.5)).toBe(0);
    expect(pricePosition(250_000)).toBe(100);
  });
});
