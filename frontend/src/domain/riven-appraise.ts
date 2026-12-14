// The price always comes from the user - an offer they received, or their own
// estimate.

import type { RivenAuction } from '../contracts/desktop';
import type { RivenStatTier } from '../contracts/data';
import type { Appraisal, AppraisalCaveat, CompsSampleRead } from '../contracts/generated/web';
import { call } from './native';

export type { Appraisal, AppraisalCaveat, CompsSampleRead };

const num = (v: unknown) => Number(v) || 0;

export function appraise(
  price: number | null,
  tier: RivenStatTier | null | undefined,
  rerolls: number,
  locked = false,
): Appraisal {
  return call({ op: 'appraise_riven', input: {
    price,
    tier: tier
      ? { avg: num(tier.avg), median: num(tier.median), min: num(tier.min), max: num(tier.max), stddev: num(tier.stddev), pop: num(tier.pop) }
      : null,
    rerolls,
    locked,
  } });
}

/** What the comps sample on screen is, stated as facts. */
export function describeComps(comps: readonly RivenAuction[], nowMs: number): CompsSampleRead {
  const instant = (ms: number) => (Number.isFinite(ms) ? ms : null);
  return call({ op: 'describe_riven_comps', input: {
    comps: comps.map((c) => ({ owner_status: c.owner_status, created_ms: instant(Date.parse(c.created ?? '')), traits: c.attributes.map((stat) => stat.url_name) })),
    now_ms: instant(nowMs),
  } });
}
