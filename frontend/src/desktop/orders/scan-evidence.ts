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
 *  trades since (`scan_trades`, by `snapshotId`), and the sets and the slugs
 *  it can name (the snapshot). */
export type OrdersScan = Omit<OwnershipScan, 'sets' | 'named' | 'traded' | 'takenAt'> & {
  /** The native snapshot shown; null for an imported backup, which has none
   *  and so is never evidence. */
  snapshotId: number | null;
};

/** Tradeable unranked copies per slug|refinement, and what decides whether
 *  they are evidence. A listing with a rank gets no quantity verdict, so ranked
 *  copies are not sent. Null without a scan, so the checks stay silent rather
 *  than calling every listing a ghost. */
export function ordersScan(inventory: HeldInventory): OrdersScan | null {
  if (!inventory.resolved.owned.size) return null;
  const owned: Record<string, number> = {};
  for (const rec of inventory.resolved.owned.values()) {
    if (rec.rank == null) owned[ownedKey(rec.slug, rec.subtype)] = Math.max(0, rec.count - (rec.leveled ?? 0));
  }
  return {
    owned,
    snapshotId: inventory.nativeSnapshotId,
    failed: inventory.refreshFailed,
    // Only a scan taken in this session knows what it could not name: a
    // restored or imported one keeps no count, so it is unknown, not none.
    // A restart also loses the trades made while the app was closed and any
    // failed rescan; the desktop gives a scan from another run no evidence
    // at all (scan_trades).
    unresolved: inventory.source === 'scan' ? Object.keys(inventory.resolved.unresolved).length : null,
  };
}
