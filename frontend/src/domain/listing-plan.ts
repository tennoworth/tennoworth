import type { PendingPlan } from '../contracts/data';
import type { InterruptedBatch, RowVerdict, VerdictRequest } from '../contracts/generated/web';
import { call } from './native';

export type { InterruptedBatch, RowVerdict };

/** Each review row's price against the 48-hour average and the live book,
 *  judged by the player's price rule and tolerance, and what "Use live" sets
 *  (market_domain::review::review_verdicts). */
export function reviewVerdicts(request: VerdictRequest): RowVerdict[] {
  return call({ op: 'review_verdicts', input: request });
}

/**
 * What an interrupted listing batch should say for itself, or null when
 * nothing about it needs saying. A `pending` item was never sent; an
 * `uncertain_mutation` item may already have reached the market, so Resume
 * checks current orders before it does anything with one. The rule is
 * native (market_domain::listing::interrupted_batch).
 */
export function interruptedBatch(plan: PendingPlan | null | undefined): InterruptedBatch | null {
  const items = plan?.items ?? [];
  if (items.length === 0) return null;
  return call({ op: 'interrupted_batch', input: { statuses: items.map(i => String(i.status)) } });
}
