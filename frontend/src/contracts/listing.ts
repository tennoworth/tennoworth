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
  sellable?: number;
  leveled?: number;
  /** The rank of a ranked row's copies; 0 or absent for unranked ones. */
  rank?: number | null;
  /** Of a ranked row's copies, those in use, which it never offers. */
  in_use?: number | null;
  /** Where those copies are equipped. */
  used_by?: import('./generated/domain').UsedBy | null;
  low_sell: number;
  avg_price: number;
  clearing_price?: number;
  kept_lvl?: number | null;
  proposed_quantity?: number;
  /** Copies already on an open warframe.market order with this row's
   *  identity. `sellable` leaves them out, but a send replaces the order's
   *  quantity, so the review starts at both together. */
  listed?: number;
  per_trade?: number;
  bulk?: boolean;
  session?: SessionConstraint;
  market?: MarketItemEntry;
}
