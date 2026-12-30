import { describe, it, expect } from 'vitest';

import { MAX_PLATINUM, MIN_PLATINUM, MAX_PLAN_ITEMS, MAX_PER_TRADE, MAX_PROTECTED, MAX_LIVE_QUERIES, maxLot } from './limits.js';
import limitsFixture from '../../../tests/fixtures/limits.json';

// Parity gate: wfm-trading enforces these natively (listing batches in
// plan.rs, order edits in listing.rs) from market-domain's limits.rs, which
// asserts the same fixture from its own test. Rust is the source of truth; drift here
// surfaces as the UI cheerfully accepting a batch the app then rejects.
describe('listing limits', () => {
  it('match the caps pinned in the shared fixture', () => {
    expect(MAX_PLAN_ITEMS).toBe(limitsFixture.max_plan_items);
    expect(MAX_PER_TRADE).toBe(limitsFixture.max_per_trade);
    expect(MIN_PLATINUM).toBe(limitsFixture.min_platinum);
    expect(MAX_PLATINUM).toBe(limitsFixture.max_platinum);
    expect(MAX_PROTECTED).toBe(limitsFixture.max_protected);
    expect(MAX_LIVE_QUERIES).toBe(limitsFixture.max_live_queries);
    expect(maxLot(true)).toBe(limitsFixture.max_lot.bulk);
    expect(maxLot(false)).toBe(limitsFixture.max_lot.single);
  });
});
