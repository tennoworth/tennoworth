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
  low_sell: number;
  avg_price: number;
  clearing_price?: number;
  kept_lvl?: number | null;
  proposed_quantity?: number;
  per_trade?: number;
  bulk?: boolean;
  session?: SessionConstraint;
  market?: MarketItemEntry;
}
