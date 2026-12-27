// @ts-nocheck
import { describe, it, expect } from 'vitest';
import { afterEach, vi } from 'vitest';
import { assessListings as assessReport, parseHealthPrefs } from './listing-health.js';
import { DEFAULT_PRICE_RULE } from './price-rule';
import settingFixture from '../../../tests/fixtures/listing-health-setting.json';
import floorFixture from '../../../tests/fixtures/listing-health/floor.json';

const assessListings = (orders, prefs) => assessReport(orders, prefs).issues;
const assessListing = (o, prefs) => assessListings([o], prefs);
// The desktop's verdict on a listing of `quantity` against `owned` scanned
// copies, as `order_verdicts` sends it on a watched scan.
const owning = (quantity, owned) => ({
  quantity,
  verdict: { kind: owned === 0 ? 'not_owned' : owned < quantity ? 'excess' : null, listed: quantity, fits: owned < quantity ? owned : null, scanned: owned, given: 0, unsure: 0, certain: true },
});

const live = (over = {}) => ({
  slug: 'x', sells: [], buys: [], low_sell: null, top_buy: null, own_ask: null, own_bid: null, error: null, ...over,
});
const order = (over = {}) => ({
  id: 'o1', slug: 'x', name: 'X', platinum: 20, quantity: 1, type: 'sell', live: null, ...over,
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
    const [q] = assessListing(order(owning(5, 2)));
    expect(q.kind).toBe('excess-qty');
    expect(q.suggested).toBe(2);
    const [g] = assessListing(order(owning(1, 0)));
    expect(g.kind).toBe('not-owned');
    expect(g.suggested).toBe(0);
    expect(assessListing(order({ quantity: 1 }))).toEqual([]);
    expect(assessListing(order(owning(2, 2)))).toEqual([]);
  });

  it('a listing can carry a price issue and a quantity issue at once', () => {
    const issues = assessListing(order({ platinum: 20, ...owning(3, 1), live: live({ low_sell: 15 }) }));
    expect(issues.map((i) => i.kind).sort()).toEqual(['excess-qty', 'overpriced']);
  });
});

describe('summary', () => {
  it('counts by kind', () => {
    const orders = [
      order({ id: 'a', slug: 'a', platinum: 20, live: live({ low_sell: 15 }) }),
      order({ id: 'b', slug: 'b', platinum: 5, live: live({ low_sell: 9, top_buy: 7 }) }),
      order({ id: 'c', slug: 'c', ...owning(3, 0) }),
    ];
    const { summary } = assessReport(orders);
    expect(summary).toEqual({ overpriced: 1, underbid: 1, underpriced: 0, excessQty: 0, notOwned: 1, keptQty: 0, overListed: 0, rankShort: 0, total: 3 });
  });
});

describe('quantity verdicts', () => {
  afterEach(() => { vi.restoreAllMocks(); });

  it('says a listing was checked only when the desktop measured it against a scan', () => {
    expect(assessReport([order(owning(1, 1))]).ownedChecked).toBe(true);
    expect(assessReport([order({ quantity: 1 })]).ownedChecked).toBe(false);
  });

  // A verdict the page cannot read must not pass as "nothing wrong" silently,
  // nor take the price checks down with it.
  it('logs a verdict it cannot read and judges the prices without it', () => {
    const error = vi.spyOn(console, 'error').mockImplementation(() => {});
    const broken = order({ platinum: 20, live: live({ low_sell: 15 }), quantity: 2, verdict: { kind: 'sideways', listed: 2 } });
    const report = assessReport([broken]);
    expect(report.issues.map((i) => i.kind)).toEqual(['overpriced']);
    expect(report.verdictsDropped).toBe(true);
    expect(assessReport([order(owning(1, 1))]).verdictsDropped).toBeUndefined();
    expect(error).toHaveBeenCalledTimes(1);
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
    const o = order({ ...owning(5, 2), platinum: 20, live: live({ low_sell: 15 }) });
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
    // (8.8 - 3) x 5 is 29.000000000000004 in floating point.
    const rule = { rule: { basis: 'low5-avg', offset: -3 }, tolerance: 0, muted: [] };
    const [i] = assessListing(order({ platinum: 7, perTrade: 5, stats: { low5Avg: 8.8 }, live: live({ low_sell: 8, sells: [8] }) }), rule);
    expect(i).toMatchObject({ kind: 'overpriced', suggestedLot: 29 });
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
    expect(i.slowVol).toBeUndefined();
  });

  it('leaves an ordinary undercut alone', () => {
    expect(assessListing(order({ platinum: 23, live: live({ low_sell: 25, sells: [25] }) }))).toEqual([]);
    expect(assessListing(order({ platinum: 100, live: live({ low_sell: 110, sells: [110] }) }))).toEqual([]);
  });

  it('lets a live bid above the ask win', () => {
    expect(assessListing(order({ platinum: 10, live: live({ low_sell: 25, sells: [25], top_buy: 12 }) })).map(i => i.kind)).toEqual(['underbid']);
  });

  it('gives the sales of a slow item, but not without a volume for that rank', () => {
    expect(assessListing(order({ platinum: 10, vol: 2, live: live({ low_sell: 25, sells: [25] }) }))[0].slowVol).toBe(2);
    expect(assessListing(order({ platinum: 10, vol: null, live: live({ low_sell: 25, sells: [25] }) }))[0].slowVol).toBeUndefined();
  });

  it('can be muted', () => {
    expect(parseHealthPrefs('{"muted":["underpriced"]}', DEFAULT_PRICE_RULE).muted).toEqual(['underpriced']);
    expect(assessListing(order({ platinum: 10, live: live({ low_sell: 25, sells: [25] }) }), { rule: DEFAULT_PRICE_RULE, tolerance: 0, muted: ['underpriced'] })).toEqual([]);
  });
});

describe('the least the app lists at', () => {
  const pick = ({ kind, suggested, suggestedLot, floored }) => ({ kind, suggested, suggestedLot, floored });
  for (const { name, order: over, prefs, expect: want } of floorFixture.health) {
    it(name, () => {
      const issues = assessListing(order({ ...over, live: live(over.live) }), { rule: DEFAULT_PRICE_RULE, tolerance: 0, muted: [], ...prefs });
      expect(issues.map(pick)).toEqual(want);
    });
  }
});
