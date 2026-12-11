import type { HeldRow, KeptListing, RowHolding } from './generated/desktop';

export interface ProtectionPlan {
  reserves: Record<string, number>;
  goal: string | null;
}

export interface Allocation {
  owned: number; protected: number; estimated: number | null; listed: number | null; available: number | null;
  /** Copies on the item's own open sell orders, read from the same orders as
   *  `listed` (which also counts set orders split into their parts). */
  own_listed?: number | null;
  /** Copies on the item's own open orders for each size priced apart (a
   *  fish's), by size; `own_listed` leaves them out. */
  own_listed_variants?: Record<string, number>;
}

export interface ProtectionState {
  plan: ProtectionPlan;
  snapshot_id: number | null;
  items: Record<string, Allocation>;
  /** Ranked copies by slug, then rank. Their protected copies are the ones in
   *  use; the keep-copy setting and reserves protect unranked copies. */
  ranked?: Record<string, Record<string, Allocation>>;
  issues: string[];
  /** The goal's recipe no longer resolves: `estimated` still keeps the parts
   *  the recipe names, but `available` is null until the goal is reviewed. */
  goal_unresolved?: boolean;
  /** Whether any allocation keeps and lists more copies than the scan holds. */
  conflicts: boolean;
  /** Each owned row's share of its allocation, by the row's key. */
  rows: Record<string, RowHolding>;
  /** Slugs the Keep editor can protect. */
  protectable: string[];
  /** Listable rows whose copies could not be placed. */
  unknown: number;
  /** Listable rows placed without current orders. */
  unchecked: number;
  /** Own orders that sell copies the keep rules hold. */
  kept_listings: KeptListing[];
  /** Copies on each own set order, by set slug: a send for the set keeps them. */
  own_sets: Record<string, number>;
}

/** The rows the Sell view shows: native confirms they are its latest scan's,
 *  or estimates from them when they are not. */
export interface ProtectionInventory {
  snapshot_id: number | null;
  rows: HeldRow[];
}
