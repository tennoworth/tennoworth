import { describe, it, expect } from 'vitest';
import { orderUnitPrice, orderLotPrice } from './order-prices';
import cases from '../../../tests/fixtures/trade-session/prices.json';

describe('WFM unit and lot prices', () => {
  for (const c of cases) it(`${c.platinum}p / ${c.per_trade ?? 1} units`, () => {
    expect(orderUnitPrice(c.platinum, c.per_trade as number | null)).toBe(c.unit);
    if (c.unit != null) expect(orderLotPrice(c.unit, c.per_trade as number | null)).toBe(c.platinum);
  });
});
