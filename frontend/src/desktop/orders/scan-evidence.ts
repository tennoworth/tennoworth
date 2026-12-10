// The latest scan as My orders' quantity checks read it. Whether it is
// evidence is native (market_domain::listing::assess_against_scan); this
// gathers what the inventory controller holds.

import type { OwnedRecord } from '../../contracts/data';
import { ownedKey, type OwnershipScan } from '../../domain/listing-health';

export interface HeldInventory {
  resolved: { owned: ReadonlyMap<string, OwnedRecord>; unresolved: Readonly<Record<string, number>> };
  source: 'scan' | 'saved' | 'import' | null;
  lastUpdated: number | null;
  refreshFailed: boolean;
}

/** Tradeable copies per slug|refinement, copies above rank 0 per slug, and
 *  what decides whether they are evidence. Null without a scan, so the checks
 *  stay silent rather than calling every listing a ghost. */
export function ordersScan(inventory: HeldInventory): Omit<OwnershipScan, 'sets' | 'traded'> | null {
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
    takenAt: inventory.lastUpdated,
    failed: inventory.refreshFailed,
    // Only a scan taken in this session knows what it could not name: a
    // restored or imported one keeps no count, so it is unknown, not none.
    unresolved: inventory.source === 'scan' ? Object.keys(inventory.resolved.unresolved).length : null,
  };
}
