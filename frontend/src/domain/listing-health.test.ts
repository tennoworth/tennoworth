// @ts-nocheck
import { describe, it, expect } from 'vitest';
import { assessListings as assessReport, ownedKey, ownedEvidence, parseHealthPrefs } from './listing-health.js';
import { DEFAULT_PRICE_RULE } from './price-rule';
import settingFixture from '../../../tests/fixtures/listing-health-setting.json';

const assessListings = (orders, prefs) => assessReport(orders, prefs).issues;
const assessListing = (o, prefs) => assessListings([o], prefs);

const live = (over = {}) => ({
  slug: 'x', sells: [], buys: [], low_sell: null, top_buy: null, own_ask: null, own_bid: null, error: null, ...over,
});
const order = (over = {}) => ({
  id: 'o1', slug: 'x', name: 'X', platinum: 20, quantity: 1, type: 'sell', live: null, owned: null, ...over,
});

describe('assessListing', () => {
  it('flags overpriced when another online ask is lower, suggesting a match (not an undercut)', () => {
    const [i] = assessListing(order({ platinum: 20, live: live({ low_sell: 15, sells: [15, 18] }) }));
    expect(i.kind).toBe('overpriced');
    expect(i.suggested).toBe(15);
  });

  it('flags underbid when a live buyer bids above the ask', () => {
    const [i] = assessListing(order({ platinum: 10, live: live({ low_sell: 12, top_buy: 11 }) }));
    expect(i.kind).toBe('underbid');
    expect(i.suggested).toBe(11);
  });

  it('is quiet when the ask is competitive', () => {
    expect(assessListing(order({ platinum: 12, live: live({ low_sell: 12, top_buy: 9 }) }))).toEqual([]);
    expect(assessListing(order({ platinum: 12, live: live({ low_sell: 14, top_buy: 9 }) }))).toEqual([]);
  });

  it('ignores live rows that failed, and never assesses buy orders', () => {
    expect(assessListing(order({ platinum: 99, live: live({ low_sell: 1, error: 'HTTP 404' }) }))).toEqual([]);
    expect(assessListing(order({ type: 'buy', platinum: 1, live: live({ low_sell: 5, top_buy: 4 }) }))).toEqual([]);
  });

  it('flags quantity above what the scan found, and ghosts when nothing is owned', () => {
    const [q] = assessListing(order({ quantity: 5, owned: 2 }));
    expect(q.kind).toBe('excess-qty');
    expect(q.suggested).toBe(2);
    const [g] = assessListing(order({ quantity: 1, owned: 0 }));
    expect(g.kind).toBe('not-owned');
    expect(g.suggested).toBe(0);
    expect(assessListing(order({ quantity: 1, owned: null }))).toEqual([]);
    expect(assessListing(order({ quantity: 2, owned: 2 }))).toEqual([]);
  });

  it('a listing can carry a price issue and a quantity issue at once', () => {
    const issues = assessListing(order({ platinum: 20, quantity: 3, owned: 1, live: live({ low_sell: 15 }) }));
    expect(issues.map((i) => i.kind).sort()).toEqual(['excess-qty', 'overpriced']);
  });
});

describe('summary / ownedKey', () => {
  it('counts by kind', () => {
    const { summary } = assessReport([
      order({ id: 'a', platinum: 20, live: live({ low_sell: 15 }) }),
      order({ id: 'b', platinum: 5, live: live({ low_sell: 9, top_buy: 7 }) }),
      order({ id: 'c', quantity: 3, owned: 0 }),
    ]);
    expect(summary).toEqual({ overpriced: 1, underbid: 1, underpriced: 0, excessQty: 0, notOwned: 1, total: 3 });
  });
  it('keys owned quantities by slug + refinement, not rank', () => {
    expect(ownedKey('lith_c5_relic', 'intact')).toBe('lith_c5_relic|intact');
    expect(ownedKey('primed_flow', null)).toBe('primed_flow|');
    expect(ownedKey('primed_flow', undefined)).toBe('primed_flow|');
  });
});

describe('ownedEvidence', () => {
  const owned = new Map([['primed_flow|', 3], ['lith_c5_relic|intact', 2], ['ash_prime_set|', 0]]);
  const composed = new Set(['ash_prime_set']);

  it('reports nothing assessable without a scan', () => {
    expect(ownedEvidence('primed_flow', null, null, null, composed)).toBeNull();
    expect(ownedEvidence('primed_flow', null, null, undefined, composed)).toBeNull();
  });

  it('uses a count the scan actually carries, including zero', () => {
    expect(ownedEvidence('primed_flow', null, null, owned, composed)).toBe(3);
    // Zero is evidence: the scan looked at this slug and found none.
    expect(ownedEvidence('ash_prime_set', null, null, owned, composed)).toBe(0);
  });

  it('honours relic refinement when keying', () => {
    expect(ownedEvidence('lith_c5_relic', 'intact', null, owned, composed)).toBe(2);
    expect(ownedEvidence('lith_c5_relic', 'radiant', null, owned, composed)).toBe(0);
  });

  it('does not judge a ranked listing by the unranked copies a scan counts', () => {
    const unranked = new Map([['arcane_energize|', 2]]);
    expect(ownedEvidence('arcane_energize', null, 5, unranked, composed)).toBeNull();
    // With no unranked copy the listing is unknown too, not "not owned".
    expect(ownedEvidence('arcane_energize', null, 5, new Map(), composed)).toBeNull();
    expect(ownedEvidence('arcane_energize', null, 0, unranked, composed)).toBe(2);
    expect(ownedEvidence('arcane_energize', null, 0, new Map(), composed)).toBe(0);
  });

  it('does not judge a variant the scan cannot tell apart', () => {
    const fish = new Map([['mawfish|', 4]]);
    for (const size of ['small', 'medium', 'large', 'basic', 'adorned', 'magnificent']) {
      expect(ownedEvidence('mawfish', size, null, fish, composed)).toBeNull();
    }
    for (const variant of ['revealed', 'unrevealed', 'regular', 'atragraph', 'blueprint', 'crafted']) {
      expect(ownedEvidence('x', variant, null, new Map(), composed)).toBeNull();
    }
  });

  it('treats an absent composed item as unassessable, not as zero owned', () => {
    // A set is assembled from parts, so a scan of items never reports it:
    // absent from the map is no evidence either way.
    const withoutSet = new Map([['ash_prime_blueprint|', 1]]);
    expect(ownedEvidence('ash_prime_set', null, null, withoutSet, composed)).toBeNull();
    // When the map does carry the set, that evidence is used as it stands.
    expect(ownedEvidence('ash_prime_set', null, null, owned, composed)).toBe(0);
  });

  it('still reports an ordinary item as unowned when the scan does not list it', () => {
    // Only composed items get the benefit of the doubt; absent really does mean
    // absent for everything a scan can see.
    expect(ownedEvidence('primed_flow', null, null, new Map(), composed)).toBe(0);
    expect(ownedEvidence('lith_c5_relic', 'radiant', null, new Map(), composed)).toBe(0);
  });

  it('assesses no absence until the market says which items are composed', () => {
    // Before the snapshot loads, a listed set looks like any other absent item.
    expect(ownedEvidence('ash_prime_set', null, null, new Map(), null)).toBeNull();
    expect(ownedEvidence('primed_flow', null, null, new Map(), null)).toBeNull();
    // A count the scan carries does not depend on the market.
    expect(ownedEvidence('primed_flow', null, null, owned, null)).toBe(3);
  });
});

describe('health preferences', () => {
  const rule = (basis, offset) => ({ basis, offset });
  const prefs = (over = {}) => ({ rule: DEFAULT_PRICE_RULE, tolerance: 0, muted: [], ...over });

  it('targets the player rule instead of the lowest ask', () => {
    const median = rule('median-90d', 1);
    const [i] = assessListing(order({ platinum: 40, live: live({ low_sell: 30 }), stats: { median90d: 34 } }), prefs({ rule: median }));
    expect(i.kind).toBe('overpriced');
    expect(i.suggested).toBe(35);
    expect(assessListing(order({ platinum: 35, live: live({ low_sell: 30 }), stats: { median90d: 34 } }), prefs({ rule: median }))).toEqual([]);
  });

  it('stays quiet when the rule basis is unknown for the item', () => {
    expect(assessListing(order({ platinum: 99, live: live({ low_sell: 30 }), stats: {} }), prefs({ rule: rule('median-90d', 1) }))).toEqual([]);
  });

  it('lets an ask sit within the tolerance above the target', () => {
    const o = order({ platinum: 17, live: live({ low_sell: 15 }) });
    expect(assessListing(o, prefs({ tolerance: 2 }))).toEqual([]);
    expect(assessListing(o, prefs({ tolerance: 1 }))[0].kind).toBe('overpriced');
  });

  it('drops muted verdicts and keeps the rest', () => {
    const o = order({ quantity: 5, owned: 2, platinum: 20, live: live({ low_sell: 15 }) });
    expect(assessListings([o], prefs({ muted: ['overpriced'] })).map(i => i.kind)).toEqual(['excess-qty']);
  });

  it('parses the stored setting defensively', () => {
    const r = rule('avg-48h', 1);
    expect(parseHealthPrefs('{"tolerance":3,"muted":["underbid","bogus"]}', r)).toEqual({ rule: r, tolerance: 3, muted: ['underbid'] });
    expect(parseHealthPrefs('{"tolerance":-4}', r)).toEqual({ rule: r, tolerance: 0, muted: [] });
    expect(parseHealthPrefs('nope', r)).toEqual({ rule: r, tolerance: 0, muted: [] });
    expect(parseHealthPrefs(null, r)).toEqual({ rule: r, tolerance: 0, muted: [] });
  });

  it('mutes what the desktop trade check mutes', () => {
    for (const { raw, muted } of settingFixture.cases) {
      expect(parseHealthPrefs(raw, DEFAULT_PRICE_RULE).muted, String(raw)).toEqual(muted);
    }
  });
});

describe('a troll undercut on the live book', () => {
  it('is skipped for the next believable ask and named on the issue', () => {
    const [i] = assessListing(order({ platinum: 20, stats: { median: 18 }, live: live({ low_sell: 2, sells: [2, 14, 15] }) }));
    expect(i).toMatchObject({ kind: 'overpriced', suggested: 14, ignoredAsk: 2 });
  });

  it('does not flag a listing that only sits above the troll', () => {
    expect(assessListing(order({ platinum: 14, stats: { median: 18 }, live: live({ low_sell: 2, sells: [2, 14] }) }))).toEqual([]);
  });

  it('applies the price rule to the believable ask', () => {
    const prefs = { rule: { basis: 'lowest-ask', offset: -1 }, tolerance: 0, muted: [] };
    const [i] = assessListing(order({ platinum: 20, stats: { median: 18 }, live: live({ low_sell: 2, sells: [2, 14] }) }), prefs);
    expect(i).toMatchObject({ suggested: 13, ignoredAsk: 2 });
  });
});

describe('whole-platinum targets', () => {
  const low5 = { rule: { basis: 'low5-avg', offset: 0 }, tolerance: 0, muted: [] };

  it('does not flag an ask that already sits at the rounded-up target', () => {
    expect(assessListing(order({ platinum: 16, stats: { low5Avg: 15.4 }, live: live({ low_sell: 15, sells: [15, 16] }) }), low5)).toEqual([]);
  });

  it('suggests the whole price a reprice will send', () => {
    const [i] = assessListing(order({ platinum: 17, stats: { low5Avg: 15.4 }, live: live({ low_sell: 15, sells: [15, 16] }) }), low5);
    expect(i).toMatchObject({ kind: 'overpriced', suggested: 16, suggestedLot: 16 });
  });

  it('still flags a bulk lot that is one platinum over', () => {
    const [i] = assessListing(order({ platinum: 40 / 6, perTrade: 6, live: live({ low_sell: 6.5, sells: [6.5] }) }));
    expect(i).toMatchObject({ kind: 'overpriced', suggestedLot: 39, suggested: 6.5 });
    expect(assessListing(order({ platinum: 39 / 6, perTrade: 6, live: live({ low_sell: 6.5, sells: [6.5] }) }))).toEqual([]);
  });

  it('does not let float noise in the lot total add a platinum', () => {
    // (2.2 - 1) x 5 is 6.000000000000001 in floating point.
    const rule = { rule: { basis: 'low5-avg', offset: -1 }, tolerance: 0, muted: [] };
    const [i] = assessListing(order({ platinum: 7 / 5, perTrade: 5, stats: { low5Avg: 2.2 }, live: live({ low_sell: 2, sells: [2] }) }), rule);
    expect(i).toMatchObject({ kind: 'overpriced', suggestedLot: 6 });
  });
});

describe('a snapshot average the entry lacks', () => {
  // An older snapshot leaves low5_avg out; its evidence key is still there,
  // so the live asks must not stand in for it.
  it('gives no low5 verdict rather than averaging the live asks', () => {
    const o = order({ platinum: 30, stats: { low5Avg: undefined, median: 2 }, live: live({ low_sell: 20, sells: [20, 22, 24] }) });
    expect(assessListing(o, { rule: { basis: 'low5-avg', offset: 0 }, tolerance: 0, muted: [] })).toEqual([]);
  });
});

describe('ranked listings', () => {
  // A rank the snapshot does not describe arrives with only the rank-0 median.
  const arcane = (over = {}) => order({ platinum: 21, stats: { median: 2 }, live: live({ low_sell: 20, sells: [20, 22, 24] }), ...over });

  it('averages the live asks of a rank the snapshot does not describe', () => {
    const rule = { basis: 'low5-avg', offset: 0 };
    expect(assessListing(arcane(), { rule, tolerance: 0, muted: [] })).toEqual([]);
    const [i] = assessListing(arcane({ platinum: 30 }), { rule, tolerance: 0, muted: [] });
    expect(i).toMatchObject({ kind: 'overpriced', suggested: 22 });
  });

  it('gives no rule verdict when the basis exists only for rank 0', () => {
    expect(assessListing(arcane(), { rule: { basis: 'median-90d', offset: 0 }, tolerance: 0, muted: [] })).toEqual([]);
  });

  it('prefers the snapshot figures of a rank it does describe', () => {
    const stats = { low5Avg: 26, median90d: 27, median: 25 };
    const [i] = assessListing(arcane({ stats }), { rule: { basis: 'low5-avg', offset: 0 }, tolerance: 0, muted: [] });
    expect(i).toMatchObject({ kind: 'underpriced', suggested: 26 });
    const [j] = assessListing(arcane({ stats }), { rule: { basis: 'median-90d', offset: 0 }, tolerance: 0, muted: [] });
    expect(j).toMatchObject({ kind: 'underpriced', suggested: 27 });
  });
});

describe('underpriced listings', () => {
  it('flags an ask well under the target and suggests the target', () => {
    const [i] = assessListing(order({ platinum: 10, live: live({ low_sell: 25, sells: [25] }) }));
    expect(i).toMatchObject({ kind: 'underpriced', current: 10, suggested: 25, suggestedLot: 25 });
    expect(i.thin).toBeUndefined();
  });

  it('leaves an ordinary undercut alone', () => {
    expect(assessListing(order({ platinum: 23, live: live({ low_sell: 25, sells: [25] }) }))).toEqual([]);
    expect(assessListing(order({ platinum: 100, live: live({ low_sell: 110, sells: [110] }) }))).toEqual([]);
  });

  it('lets a live bid above the ask win', () => {
    expect(assessListing(order({ platinum: 10, live: live({ low_sell: 25, sells: [25], top_buy: 12 }) })).map(i => i.kind)).toEqual(['underbid']);
  });

  it('marks a thin book, but not without a volume for that rank', () => {
    expect(assessListing(order({ platinum: 10, vol: 2, live: live({ low_sell: 25, sells: [25] }) }))[0].thin).toBe(true);
    expect(assessListing(order({ platinum: 10, vol: null, live: live({ low_sell: 25, sells: [25] }) }))[0].thin).toBeUndefined();
  });

  it('can be muted', () => {
    expect(parseHealthPrefs('{"muted":["underpriced"]}', DEFAULT_PRICE_RULE).muted).toEqual(['underpriced']);
    expect(assessListing(order({ platinum: 10, live: live({ low_sell: 25, sells: [25] }) }), { rule: DEFAULT_PRICE_RULE, tolerance: 0, muted: ['underpriced'] })).toEqual([]);
  });
});
