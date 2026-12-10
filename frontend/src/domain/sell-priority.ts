// The sell-priority rules the views apply synchronously. Each rule is native
// (market_domain::math::sell_priority, documented there) and runs from the
// view module (native.ts); this file is the call shape plus the thresholds the
// views print in tooltips. The score comes from score_inventory on the desktop
// and from the pipeline's handoff_sample on the homepage.

import { call, native } from './native';

const num = (v: unknown) => Number(v) || 0;

/** Below this many closed trades / 48 h the book is too thin to trust its
 *  ask; the thin-book tags print it. liquidity-boundary.json pins it. */
export const LIQUID_VOL = 5;

/** The Top-picks floor, printed in the picks tooltip; pick-floor.json pins it. */
export const MIN_PICK_SCORE = 20;

/** Copies listable after the "Keep copies" reserve and leveled copies. */
export function sellableQty(count: number, reserve: number, leveled = 0): number {
  return native().web_sellable_qty(count, reserve, leveled);
}

// Where today's median sits in its 90-day channel: native scoring::timing
// decides it (tests/fixtures/sell-priority/timing.json). "hold" is a dip near
// the 90-day low, "drop" the same on heavy selling, "peak" a corroborated high.
export type TimingState = 'hold' | 'drop' | 'peak' | 'neutral';

// Only the fields selectPicks reads. Generic so the caller's full row passes
// through untouched: the picks UI and the listing modal need most of it.
export interface PickCandidate {
  sellable: number;
  patience: boolean;
  sell_score: number;
  /** A "hold" row sells near its 90-day low; a pick is "sell this now". */
  timing?: TimingState;
  /** The calendar advisor's verdict: its holds are no picks, its sell-now rows lead. */
  advice?: 'sell_now' | 'hold' | 'neutral' | null;
}

/** The Top picks of `rows`: the advisor's sell-now rows first, then best
 *  score, whatever order the rows come in (the Sell table's are in the
 *  player's column sort). A row the advisor says to hold is no pick. The
 *  evening digest applies the same rule, without the advice it does not have. */
export function selectPicks<T extends PickCandidate>(rows: T[], { cap }: { cap?: number } = {}): T[] {
  if (rows.length === 0) return [];
  const picked = call({ op: 'select_picks', input: {
    rows: rows.map(r => ({ sellable: num(r.sellable), patience: r.patience, hold: r.timing === 'hold', score: num(r.sell_score), advice: r.advice ?? undefined })),
    ...(cap === undefined ? {} : { cap }),
  } });
  return picked.map(i => rows[i]!);
}

/** The best `cap` rows by score, in the order given: List on WFM stages these
 *  from the rows the table's filters leave, so a sort never changes the batch. */
export function bestByScore<T extends { sell_score: number }>(rows: T[], cap: number): T[] {
  if (rows.length === 0) return [];
  return call({ op: 'best_by_score', input: { scores: rows.map(r => num(r.sell_score)), cap } }).map(i => rows[i]!);
}
