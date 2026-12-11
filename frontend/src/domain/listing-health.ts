// Listing health - the state of each of YOUR live WFM listings against two
// things the panel can know right now: the live top-of-book for that exact
// tier (with your own order already excluded - see wfm-trading `market::live_top`), and
// what your latest inventory scan says you still own.
//
// This is deliberately not the snapshot-based drift check in `order-drift.ts`
// (which stays as the always-available fallback). Live data removes that
// module's two caveats - the snapshot lags by up to 3 h and cannot tell whose
// order is whose - so the verdicts can be blunter. Everything is a
// suggestion; the user clicks. The verdicts are native: what each listing's
// player owns is the desktop's order verdict (`order_verdicts`), worded here by
// market_domain::listing; this file reads the stored preferences.

import { MAX_HEALTH_TOLERANCE, type HealthInput, type HealthIssue, type HealthKind, type HealthPrefs, type HealthReport } from '../contracts/generated/web';
import { call } from './native';
import { DEFAULT_PRICE_RULE, type PriceRule } from './price-rule';

export type { HealthInput, HealthIssue, HealthKind, HealthPrefs, HealthReport };

/** The largest tolerance the check accepts (listing::MAX_HEALTH_TOLERANCE). */
export { MAX_HEALTH_TOLERANCE };
export const HEALTH_KINDS: readonly HealthKind[] = ['overpriced', 'underbid', 'underpriced', 'excess-qty', 'not-owned', 'kept-qty', 'over-listed', 'rank-short'];

/** The verdicts from before preferences existed. */
const DEFAULT_HEALTH_PREFS: HealthPrefs = { rule: DEFAULT_PRICE_RULE, tolerance: 0, muted: [] };

/** Reads the `listing-health` setting. The rule is passed in because it has
 *  its own `price-rule` setting, shared with the Sell view. */
export function parseHealthPrefs(raw: string | null, rule: PriceRule): HealthPrefs {
  const fallback = { ...DEFAULT_HEALTH_PREFS, rule };
  if (!raw) return fallback;
  try {
    const value = JSON.parse(raw) as { tolerance?: unknown; muted?: unknown };
    const tolerance = typeof value.tolerance === 'number' && Number.isInteger(value.tolerance)
      ? Math.min(MAX_HEALTH_TOLERANCE, Math.max(0, value.tolerance)) : 0;
    const muted = Array.isArray(value.muted) ? HEALTH_KINDS.filter(kind => (value.muted as unknown[]).includes(kind)) : [];
    return { rule, tolerance, muted };
  } catch {
    return fallback;
  }
}

/** Every sell listing's verdicts, in listing order, and their tally. A
 *  listing's quantity verdict is the desktop's (`verdict`); one the page
 *  cannot read is logged and the listings are judged without any, marked
 *  `verdictsDropped` so a wire change never passes as "nothing wrong". */
export function assessListings(orders: readonly HealthInput[], prefs: HealthPrefs = DEFAULT_HEALTH_PREFS): HealthReport & { verdictsDropped?: true } {
  const assess = (orders: readonly HealthInput[]): HealthReport => call({ op: 'assess_listings', input: { orders: orders.map(keepPresentStats), prefs } });
  try {
    return assess(orders);
  } catch (error) {
    if (!orders.some(o => o.verdict != null)) throw error;
    console.error('Listing verdicts could not be read; judging without them.', error);
    return { ...assess(orders.map(o => ({ ...o, verdict: undefined }))), verdictsDropped: true };
  }
}

// JSON drops a key whose value is undefined, but a snapshot average that is
// present and unknown still keeps the live asks from standing in for it, so
// it travels as null.
function keepPresentStats(o: HealthInput): HealthInput {
  return o.stats && 'low5Avg' in o.stats ? { ...o, stats: { ...o.stats, low5Avg: o.stats.low5Avg ?? null } } : o;
}
