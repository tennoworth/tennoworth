// The latest scan as My orders' quantity checks read it. Whether it is
// evidence is native (market_domain::listing::assess_against_scan); this
// gathers what the inventory controller holds.

import type { OwnedRecord } from '../../contracts/data';
import { ownedKey, type OwnershipScan } from '../../domain/listing-health';

export interface HeldInventory {
  resolved: { owned: ReadonlyMap<string, OwnedRecord>; unresolved: Readonly<Record<string, number>> };
  source: 'scan' | 'saved' | 'import' | null;
  refreshFailed: boolean;
  nativeSnapshotId: number | null;
}

/** The scan without what the desktop supplies for it: its stamp and the
 *  trades since (`scan_trades`, by `snapshotId`) and the sets (the snapshot). */
export type OrdersScan = Omit<OwnershipScan, 'sets' | 'traded' | 'takenAt'> & {
  /** The native snapshot shown; null for an imported backup, which has none
   *  and so is never evidence. */
  snapshotId: number | null;
};

/** Tradeable copies per slug|refinement, copies above rank 0 per slug, and
 *  what decides whether they are evidence. Null without a scan, so the checks
 *  stay silent rather than calling every listing a ghost. */
export function ordersScan(inventory: HeldInventory): OrdersScan | null {
  if (!inventory.resolved.owned.size) return null;
  const owned: Record<string, number> = {};
  const ranked: Record<string, number> = {};
  for (const rec of inventory.resolved.owned.values()) {
    if (rec.rank != null) ranked[rec.slug] = (ranked[rec.slug] ?? 0) + rec.count;
    else owned[ownedKey(rec.slug, rec.subtype)] = Math.max(0, rec.count - (rec.leveled ?? 0));
  }
  return {
    owned,
    ranked,
    snapshotId: inventory.nativeSnapshotId,
    failed: inventory.refreshFailed,
    // Only a scan taken in this session knows what it could not name: a
    // restored or imported one keeps no count, so it is unknown, not none.
    unresolved: inventory.source === 'scan' ? Object.keys(inventory.resolved.unresolved).length : null,
  };
}
