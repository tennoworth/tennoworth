import { call } from './native';
import { LIQUID_VOL, MIN_PICK_SCORE } from '../contracts/generated/web';

export { LIQUID_VOL, MIN_PICK_SCORE };

const num = (v: unknown) => Number(v) || 0;

// Where today's median sits in its 90-day channel: "hold" is a dip near the
// 90-day low, "drop" the same on heavy selling, "peak" a corroborated high.
export type TimingState = 'hold' | 'drop' | 'peak' | 'neutral';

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
 *  player's column sort). A row the advisor says to hold is no pick. The tray
 *  and the evening digest apply the same rule (sellables::top_picks). */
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
