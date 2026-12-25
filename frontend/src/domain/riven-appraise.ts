// Riven appraisal and the comps sample read. Both are native
// (market_domain::rivens::appraise, which documents why the appraisal reports
// landmarks rather than a fitted distribution) and run from the view module
// (native.ts); this file is their call shape. The price always comes from the
// user - an offer they received, or their own estimate.

import type { RivenAuction } from '../contracts/desktop';
import type { RivenStatTier } from '../contracts/data';
import type { Appraisal, AppraisalCaveat, CompsSampleRead, PlayersSample, RollVerdict } from '../contracts/generated/web';
import { call } from './native';

export type { Appraisal, AppraisalCaveat, CompsSampleRead };

const num = (v: unknown) => Number(v) || 0;

/** Place an offer in a weapon's DE band. `roll` is the guide's verdict. */
export function appraise(
  price: number | null,
  tier: RivenStatTier | null | undefined,
  rerolls: number,
  locked = false,
  roll?: RollVerdict,
): Appraisal {
  return call({ op: 'appraise_riven', input: {
    price,
    tier: tier
      ? { avg: num(tier.avg), median: num(tier.median), min: num(tier.min), max: num(tier.max), stddev: num(tier.stddev), pop: num(tier.pop) }
      : null,
    rerolls,
    locked,
    roll,
  } });
}

/** How recent and how large a week of players' reports is. */
export function playersSample(week: string, sellers: number, nowMs: number): PlayersSample {
  return call({ op: 'riven_players_sample', input: { week, sellers, now_ms: Number.isFinite(nowMs) ? nowMs : null } });
}

/** What the comps sample on screen is, stated as facts. WFM's instants are
 *  read with Date.parse, as the listing-age column beside it reads them. */
export function describeComps(comps: readonly RivenAuction[], nowMs: number): CompsSampleRead {
  const instant = (ms: number) => (Number.isFinite(ms) ? ms : null);
  return call({ op: 'describe_riven_comps', input: {
    comps: comps.map((c) => ({ owner_status: c.owner_status, created_ms: instant(Date.parse(c.created ?? '')), traits: c.attributes.map((stat) => stat.url_name) })),
    now_ms: instant(nowMs),
  } });
}
