import { describe, it, expect } from 'vitest';
import { validSessionLot, listingTrades, splitByTrades } from './trade-session';
import { ALLOWANCE_CHANGED_EVENT } from '../contracts/events';
import lots from '../../../tests/fixtures/trade-session/lots.json';
import events from '../../../tests/fixtures/trade-session/events.json';

// Selection itself is native (market_domain::trade_session, which reads the
// modes/sets/selector fixtures); the review modal still checks lots locally.
describe('Trade Session', () => {
  it('pins the Rust event name', () => expect(ALLOWANCE_CHANGED_EVENT).toBe(events.allowance_changed));
  for (const row of lots.filter(r => r.per_trade != null)) {
    it(row.name, () => expect(validSessionLot(row.quantity, row.per_trade!, row.bulk_tradable)).toBe(row.valid));
  }
  it('invalid lots cannot create invalid trade arithmetic', () => {
    for (const lot of [0, -1, NaN, Infinity, 1.5, 7]) expect(validSessionLot(12, lot, true)).toBe(false);
  });

  it('counts a listing\'s trades in the lot it is sent in', () => {
    expect(listingTrades(9, true, 20)).toBe(3);
    expect(listingTrades(12, true, 20)).toBe(2);
    expect(listingTrades(7, true, 20)).toBe(7);
    expect(listingTrades(9, false, 20)).toBe(9);
    // No lot passes the 3000p lot limit: 6 at 600p go 3 a trade.
    expect(listingTrades(6, true, 600)).toBe(2);
    expect(listingTrades(0, true, 20)).toBe(0);
    expect(listingTrades(2.5, false, 20)).toBe(0);
    // Every lot it implies is one the planner accepts.
    for (const price of [5, 600, 3000]) for (let q = 1; q <= 30; q++) {
      const lot = q / listingTrades(q, true, price);
      expect(validSessionLot(q, lot, true)).toBe(true);
      expect(lot * price).toBeLessThanOrEqual(3000);
    }
  });

  it('splits at the trades left without reordering, and not at all when the allowance is unknown', () => {
    const rows = [{ n: 'a', t: 2 }, { n: 'b', t: 3 }, { n: 'c', t: 1 }];
    const by = (r: { t: number }) => r.t;
    expect(splitByTrades(rows, by, 4)).toEqual({ today: [rows[0]], later: [rows[1], rows[2]], used: 2, laterTrades: 4 });
    expect(splitByTrades(rows, by, 6)).toEqual({ today: rows, later: [], used: 6, laterTrades: 0 });
    expect(splitByTrades(rows, by, 0).today).toEqual([]);
    expect(splitByTrades(rows, by, null)).toEqual({ today: rows, later: [], used: 6, laterTrades: 0 });
  });
});

