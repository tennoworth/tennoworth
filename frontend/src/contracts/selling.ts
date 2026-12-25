import type { Cause, DemandRead } from './generated/domain';
import type { RowAdvice, SellSortKey } from './generated/web';

/** The Sell table's column order: a column and its direction (-1 is
 *  descending). The rows come back from native already in it. */
export interface TableSort {
  key: SellSortKey;
  dir: 1 | -1;
}
export interface SellRow {
  key?: string;
  /** A complete set the owned parts make, with its set-or-parts verdict. */
  set?: import('../desktop/selling/set-rows').SetRowInfo;
  /** Copies of this part a set row above is selling. */
  in_sets?: number;
  /** In the Ducats preset, copies of this part that make a set which sells
   *  better whole: free to scrap, but offered only by hand. */
  breaks_set?: number;
  slug: string;
  subtype: string | null;
  /** The rank of the copies the row counts, for an item listed by rank (0
   *  for unranked copies), else null. */
  rank?: number | null;
  /** Of a ranked row's copies, those in use, which it never offers. */
  in_use?: number | null;
  /** Where those copies are equipped. */
  used_by?: import('./generated/domain').UsedBy | null;
  /** The subtype when it is a variant priced apart (a fish's size). */
  variant?: string | null;
  name: string;
  owned: number;
  sellable: number;
  leveled: number;
  type: string;
  kept_lvl: number | null;
  ducats: number | null;
  plat_per_100d: number | null;
  avg_price: number;
  low_sell: number;
  clearing_price: number;
  low5_avg: number;
  /** The asks in the book `low5_avg` comes from (the row's rank or size). */
  sells?: number;
  top_buy: number;
  volume_48h: number;
  ratio: number;
  potential_plat: number;
  raw_value: number;
  sell_score: number;
  /** No allocation places the row's copies: priority, stack value and raw
   *  value are unknown, shown missing and sorted last. Absent is known. */
  quantity_unknown?: boolean;
  /** Advisor verdict for calendar-dated primes; null elsewhere. */
  advice?: 'sell_now' | 'hold' | 'neutral' | null;
  /** What decided `advice`, with the numbers its short reason prints. */
  advice_cause?: Cause | null;
  /** The advisor's full English detail, for the tooltip. */
  advice_reasons?: string[];
  /** The row's one answer, decided natively (sell_filter::row_advice); null
   *  is an empty Advice cell. */
  row_advice?: RowAdvice | null;
  patience: boolean;
  /** 20+ asks within 10% of each other (domain/book-depth.ts). */
  crowded: boolean;
  timing: 'hold' | 'drop' | 'peak' | 'neutral';
  medians_7d: number[];
  median_90d: number | null;
  delta_90d_pct: number | null;
  tags: string[];
  is_augment: boolean;
  vault_status: 'vaulted' | 'vaulting-soon' | 'available' | null;
  /** DE usage telemetry fused with the live market signal. Absent on
   *  snapshots built before the usage surface landed. */
  demand?: DemandRead;
}
