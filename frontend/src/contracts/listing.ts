import type { SessionConstraint, MarketItemEntry } from './data';
export interface ListingCandidate {
  inventory_snapshot_id?: number;
  components?: Record<string, number>;
  component_limits?: Record<string, number>;
  key?: string;
  slug: string;
  subtype?: string | null;
  /** The subtype when it is a variant priced apart (a fish's size), shown
   *  after the name. */
  variant?: string | null;
  name: string;
  owned: number;
  sellable: number;
  leveled?: number;
  /** The rank of a ranked row's copies; 0 or absent for unranked ones. */
  rank?: number | null;
  /** Of a ranked row's copies, those in use, which it never offers. */
  in_use?: number | null;
  /** Where those copies are equipped. */
  used_by?: import('./generated/domain').UsedBy | null;
  low_sell: number;
  /** The average of the five cheapest asks; absent when the snapshot has none. */
  low5_avg?: number;
  /** The asks in that book, at the row's own rank or size; absent when the
   *  snapshot does not say. */
  sells?: number;
  avg_price: number;
  /** The 48h volume of the entry `avg_price` comes from (its rank or size):
   *  0 means that average is the 90-day median. */
  volume_48h?: number;
  clearing_price: number;
  kept_lvl?: number | null;
  proposed_quantity?: number;
  /** Of `sellable`, the copies that make a set which sells better whole. */
  breaks_set?: number;
  /** Copies on the open order a send for this row replaces. `sellable`
   *  leaves them out, so the review starts at both together. */
  listed?: number;
  /** The copies one trade of that order moves, as a Trade Session plan read it. */
  listed_per_trade?: number;
  per_trade?: number;
  bulk?: boolean;
  session?: SessionConstraint;
  market?: MarketItemEntry;
  /** The Sell table's answer for the row: a row it says to wait on starts
   *  left out of a batch, for the player to tick back in. */
  row_advice?: import('./generated/web').RowAdvice | null;
  /** The player asked for this row although Sell says to wait, so it starts
   *  ticked in a batch too. */
  chosen?: boolean;
}
