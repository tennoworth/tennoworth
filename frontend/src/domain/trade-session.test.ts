import { describe, it, expect } from 'vitest';
import { listingTrades, refreshCandidates, selectSession, splitByTrades, type SessionCandidate, type SessionRequest } from './trade-session';
import { MAX_PER_TRADE, MAX_PLATINUM, MIN_PLATINUM } from './limits';
import { ALLOWANCE_CHANGED_EVENT } from '../contracts/events';
import events from '../../../tests/fixtures/trade-session/events.json';
import wholeListings from '../../../tests/fixtures/trade-session/whole-listings.json';

// Selection itself is native (market_domain::trade_session, which reads the
// modes/sets/selector/lots fixtures), and so is the review's lot check
// (market_domain::review).
describe('Trade Session', () => {
  it('pins the Rust event name', () => expect(ALLOWANCE_CHANGED_EVENT).toBe(events.allowance_changed));

  // The review plans a batch again in the page, so the page's module must
  // plan whole listings as the native planner does.
  it.each(wholeListings.planner.map((c) => [c.name, c] as const))('plans whole listings in the page: %s', (_, c) => {
    const plan = selectSession(c.request as unknown as SessionRequest);
    expect(plan.rows.map((r) => [r.key, r.quantity, r.per_trade, r.trades])).toEqual(c.rows);
    expect([plan.trades, plan.listed_trades, plan.other_listings]).toEqual([c.trades, c.listed_trades, c.other_listings]);
    expect(plan.excluded.map((e) => [e.name, e.reason])).toEqual(c.excluded);
    // Each row keeps its candidate's market, which the review prices from.
    for (const row of plan.rows) expect(row.market).toEqual(c.request.candidates.find((x) => x.key === row.key)!.market);
  });

  it.each(wholeListings.refresh.map((c) => [c.name, c] as const))('refreshes candidates in the page: %s', (_, c) => {
    const refreshed = refreshCandidates(c.request.candidates as unknown as SessionCandidate[], c.request.copies as never, c.request.orders);
    expect(refreshed.map((r) => [r.key, r.sellable, r.listed, r.listed_per_trade, r.listed_hidden ?? false, r.holds ?? null])).toEqual(c.expect);
    expect(refreshed[0].market).toEqual(c.request.candidates[0].market);
  });

  it('counts a listing\'s trades in the lot it is sent in', () => {
    expect(listingTrades(9, true, 20)).toBe(3);
    expect(listingTrades(12, true, 20)).toBe(2);
    expect(listingTrades(7, true, 20)).toBe(7);
    expect(listingTrades(9, false, 20)).toBe(9);
    // No lot passes the lot limit: 6 at 600p go 3 a trade.
    expect(listingTrades(6, true, 600)).toBe(2);
    expect(listingTrades(0, true, 20)).toBe(0);
    expect(listingTrades(2.5, false, 20)).toBe(0);
    // Every lot it implies is one the planner accepts.
    for (const price of [MIN_PLATINUM, 600, MAX_PLATINUM]) for (let q = 1; q <= 30; q++) {
      const lot = q / listingTrades(q, true, price);
      expect(Number.isInteger(lot) && lot >= 1 && lot <= MAX_PER_TRADE && q % lot === 0).toBe(true);
      expect(lot * price).toBeLessThanOrEqual(MAX_PLATINUM);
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

