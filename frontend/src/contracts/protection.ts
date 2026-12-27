import type { AccountOrders, Gap, HeldRow, ListingsChecked, ProtectionPlan, RowHolding } from './generated/desktop';

export type { KeepSettings, ProtectionPlan } from './generated/desktop';

export interface Allocation {
  owned: number; protected: number; estimated: number | null; listed: number | null; available: number | null;
}

export interface ProtectionState {
  plan: ProtectionPlan;
  /** Whether the copies kept of every item cover ranked mods and arcanes. */
  keep_ranked?: boolean;
  snapshot_id: number | null;
  items: Record<string, Allocation>;
  /** Ranked copies by slug, then rank. Their protected copies are the ones in
   *  use, and with `keep_ranked` the spares the keep-copy setting holds; item
   *  rules protect unranked copies. */
  ranked?: Record<string, Record<string, Allocation>>;
  issues: string[];
  /** The goal's recipe no longer resolves: `estimated` still keeps the parts
   *  the recipe names, but `available` is null until the goal is reviewed. */
  goal_unresolved?: boolean;
  /** Whether any allocation keeps more copies than the scan holds, or keeps
   *  and lists more on a scan the app vouches for. */
  conflicts: boolean;
  /** Whether listings may exceed the copies owned, on a scan the app vouches
   *  for only in part: one to check, as My orders says. */
  may_conflict: boolean;
  /** Whether there are listings no order verdict could measure. */
  listings_unchecked: boolean;
  /** Listings the scan measured, of those it could; fewer when some were
   *  listed or raised since it. */
  listings_checked: ListingsChecked;
  /** Why the listings went unchecked, when the scan says; null otherwise. */
  unchecked_why: Gap | null;
  /** Each owned row's share of its allocation, by the row's key. */
  rows: Record<string, RowHolding>;
  /** Slugs the Keep editor can protect. */
  protectable: string[];
  /** Listable rows whose copies could not be placed. */
  unknown: number;
  /** Listable rows placed without current orders. */
  unchecked: number;
  /** Copies on each own set order, by set slug: a send for the set keeps them. */
  own_sets: Record<string, number>;
  /** Shares of the previous scan's rows the view sent, by the same listings
   *  and keep rules, so the two scans compare. */
  previous?: Record<string, RowHolding>;
}

/** Holdings, and the account's orders they were counted with. */
export interface HoldingsRead extends ProtectionState {
  account: AccountOrders;
}

/** The rows the Sell view shows: native confirms they are its latest scan's,
 *  or estimates from them when they are not. */
export interface ProtectionInventory {
  snapshot_id: number | null;
  rows: HeldRow[];
  /** The previous scan's rows of the items that changed since. */
  previous?: HeldRow[];
}
