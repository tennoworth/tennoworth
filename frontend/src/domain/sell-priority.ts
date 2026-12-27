// The sell-priority rules the views apply synchronously. Each rule is native
// (market_domain::math::sell_priority, documented there) and runs from the
// view module (native.ts); this file is the call shape plus the thresholds the
// views print in tooltips. The score comes from score_inventory on the desktop
// and from the pipeline's handoff_sample on the homepage.

import { call } from './native';
import { LIQUID_VOL, MIN_PICK_SCORE, MIN_PICK_VOL } from '../contracts/generated/web';
import type { RowAdvice } from '../contracts/generated/web';

/** The sales under which an item is slow to sell, and the two bars a Top
 *  pick clears, as the tooltips print them, generated from market_domain::math::sell_priority. */
export { LIQUID_VOL, MIN_PICK_SCORE, MIN_PICK_VOL };

/** The usual price from which a dip was followed by a lower price almost as
 *  often as a higher one, so its advice quotes no odds (timing.json). */
export const DEAR_PLAT = 100;

const num = (v: unknown) => Number(v) || 0;

// Only the fields selectPicks reads. Generic so the caller's full row passes
// through untouched: the picks UI and the listing modal need most of it.
export interface PickCandidate {
  sellable: number;
  patience: boolean;
  sell_score: number;
  /** The row's Advice answer (sell_filter::row_advice): a Wait is no pick,
   *  and the calendar's Sell now leads. */
  row_advice?: RowAdvice | null;
  /** Copies that make a set which sells better whole. */
  breaks_set?: number;
}

/** The copies to offer as they are: those that make a set which sells better
 *  whole wait for the player to list them by hand. */
export const offeredCopies = (r: Pick<PickCandidate, 'sellable' | 'breaks_set'>) => Math.max(0, num(r.sellable) - num(r.breaks_set));

/** Of `quantity` copies, those taken from such a set. */
export const setCopiesTaken = (r: Pick<PickCandidate, 'sellable' | 'breaks_set'> & { quantity: number }) => r.breaks_set ? Math.min(r.breaks_set, Math.max(0, num(r.quantity) - offeredCopies(r))) : 0;

/** The Top picks of `rows`: the calendar's Sell now rows first, then best
 *  score, whatever order the rows come in (the Sell table's are in the
 *  player's column sort). A row the Advice column says to wait on is no pick.
 *  The tray and the evening digest apply the same rule (sellables::top_picks). */
export function selectPicks<T extends PickCandidate>(rows: T[], { cap }: { cap?: number } = {}): T[] {
  if (rows.length === 0) return [];
  const picked = call({ op: 'select_picks', input: {
    rows: rows.map(r => ({
      sellable: offeredCopies(r), patience: r.patience, score: num(r.sell_score),
      hold: r.row_advice?.act === 'wait',
      advice: r.row_advice?.act === 'sell_now' && r.row_advice.basis === 'calendar' ? 'sell_now' : undefined,
    })),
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
