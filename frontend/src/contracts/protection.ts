export interface ProtectionPlan {
  reserves: Record<string, number>;
  goal: string | null;
}

export interface Allocation {
  owned: number; protected: number; estimated: number | null; listed: number | null; available: number | null;
  /** Copies on the item's own open sell orders, read from the same orders as
   *  `listed` (which also counts set orders split into their parts). */
  own_listed?: number | null;
}

export interface ProtectionState {
  plan: ProtectionPlan;
  snapshot_id: number | null;
  items: Record<string, Allocation>;
  /** Ranked copies by slug, then rank. Their protected copies are the ones in
   *  use; the keep-copy setting and reserves protect unranked copies. */
  ranked?: Record<string, Record<string, Allocation>>;
  issues: string[];
}

export interface ProtectionInventory {
  snapshot_id: number | null;
  items: Record<string, { count: number; leveled: number }>;
  ranked: Record<string, Record<string, { count: number; in_use: number }>>;
}
