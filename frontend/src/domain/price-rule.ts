// A user's pricing rule: which market figure a suggested ask starts from, and
// how many platinum to add to it. My orders' health check flags and reprices
// sell listings by it, and the listing review prefills new listings with it, so a player who prices at "90-day median +1p" sees that
// number instead of the app's built-in "match the lowest ask". Set in
// Settings → Selling.
//
// The rule and the live-ask read are native (market_domain::listing); this
// file reads the stored setting and picks a snapshot row's evidence.

import { MAX_PRICE_OFFSET, MIN_PRICE_OFFSET, type PriceBasis, type PriceEvidence, type PriceRule } from '../contracts/generated/web';
import { call } from './native';

export type { PriceBasis, PriceEvidence, PriceRule };

/** Reproduces the behaviour before rules existed: match the lowest other ask. */
export const DEFAULT_PRICE_RULE: PriceRule = { basis: 'lowest-ask', offset: 0 };

/** The offsets the rule accepts (listing::MIN_PRICE_OFFSET, MAX_PRICE_OFFSET). */
export { MIN_PRICE_OFFSET, MAX_PRICE_OFFSET };

const BASES: readonly PriceBasis[] = ['lowest-ask', 'low5-avg', 'low20-avg', 'avg-48h', 'median-90d'];

/** The suggested per-unit ask, unrounded, or `null` when the rule's basis is
 *  unknown for this item. */
export function priceFromRule(rule: PriceRule, evidence: PriceEvidence): number | null {
  return call({ op: 'price_from_rule', input: { rule, evidence } });
}

export function parsePriceRule(raw: string | null): PriceRule {
  if (!raw) return DEFAULT_PRICE_RULE;
  try {
    const value = JSON.parse(raw) as Partial<PriceRule>;
    const basis = BASES.find(b => b === value.basis);
    const offset = value.offset;
    if (!basis || typeof offset !== 'number' || !Number.isInteger(offset)) return DEFAULT_PRICE_RULE;
    return { basis, offset: Math.min(MAX_PRICE_OFFSET, Math.max(MIN_PRICE_OFFSET, offset)) };
  } catch {
    return DEFAULT_PRICE_RULE;
  }
}
