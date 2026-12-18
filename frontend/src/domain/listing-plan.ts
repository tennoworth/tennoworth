import type { PendingPlan } from '../contracts/data';
import type { InterruptedBatch, PlanProblem, PlanRequest, ReviewPlan, RowBounds, RowVerdict, VerdictRequest } from '../contracts/generated/web';
import { call } from './native';

export type { InterruptedBatch, PlanProblem, RowBounds, RowVerdict };

/** Each review row's price against its suggestion (and, with no rule of its
 *  own, the 48-hour average) and the live book,
 *  judged by the player's price rule and tolerance, and what "Use live" sets
 *  (market_domain::review::review_verdicts). */
export function reviewVerdicts(request: VerdictRequest): RowVerdict[] {
  return call({ op: 'review_verdicts', input: request });
}

/** Whether the listing review can send its batch and why not, with its
 *  trades, total and each row's lot (market_domain::review::review_plan). */
export function reviewPlan(request: PlanRequest): ReviewPlan {
  return call({ op: 'review_plan', input: request });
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

/** An item's display name from its slug, as the market names it. */
export function slugName(slug: string): string {
  return call({ op: 'slug_name', input: slug });
}
