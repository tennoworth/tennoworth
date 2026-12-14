// Persists the last-processed inventory so a page refresh keeps the table: the
// resolved owned-items map + metadata (~50 KB), not the raw 2 MB
// inventory.json - small enough for localStorage and avoids re-resolving.
//
// Older snapshot shapes are invalidated on load: a missing `kept_lvl` breaks
// the leveled-mod hide filter, a missing `leveled` lets native holdings treat
// genuinely-leveled (untradeable) copies as sellable, and missing `rivens`
// would force re-extraction from the inventory the snapshot does not keep.
import { readRivens, type OwnedRiven } from './rivens';
import type { OwnedRecord } from '../contracts/data';
import type { JsNumber } from '../contracts/generated/web';
import { call, jsNumber } from './native';

export interface Snapshot {
  nativeSnapshotId: number | null;
  ts: number;
  invName: string;
  owned: Map<string, OwnedRecord>;
  rivens: OwnedRiven[];
}

export interface SaveSnapshotInput {
  nativeSnapshotId?: number | null;
  invName: string;
  owned: Map<string, OwnedRecord>;
  /** Required so no caller can omit them from the encrypted export. */
  rivens: OwnedRiven[];
}

// The one place the stored snapshot payload is built: the local cache, the
// desktop store and the encrypted export all carry identical inventory
// records. Only the local cache carries native scan identity; an exported
// backup cannot authorize listing.
export function buildSnapshotPayload(
  { invName, owned, rivens }: SaveSnapshotInput,
  ts: number,
): { ts: number; invName: string; owned: Array<[string, Record<string, unknown>]>; rivens: OwnedRiven[] } {
  return {
    ts,
    invName,
    owned: [...owned.entries()].map(([key, rec]) => [
      key,
      {
        count: rec.count,
        name: rec.name,
        type: rec.type,
        slug: rec.slug,
        subtype: rec.subtype ?? null,
        kept_lvl: rec.kept_lvl ?? null,
        leveled: rec.leveled ?? 0,
        ...(rec.rank != null ? { rank: rec.rank, in_use: rec.in_use ?? rec.count, ...(rec.used_by ? { used_by: rec.used_by } : {}) } : {}),
      },
    ]),
    rivens,
  };
}

export function serializeSnapshot(input: SaveSnapshotInput, timestamp: number): string {
  return JSON.stringify({ ...buildSnapshotPayload(input, timestamp), nativeSnapshotId: input.nativeSnapshotId ?? null });
}

export function deserializeSnapshot(raw: string | null): Snapshot | null {
  if (!raw) return null;
  const p = JSON.parse(raw);
  return {
    nativeSnapshotId: Number.isSafeInteger(p.nativeSnapshotId) && p.nativeSnapshotId > 0 ? p.nativeSnapshotId : null,
    ts: p.ts,
    invName: p.invName,
    owned: new Map<string, OwnedRecord>(p.owned),
    rivens: readRivens(p.rivens),
  };
}

/** Count changes since the previous scan, for keys of `current`
 *  (market_domain::inventory::diff_owned). */
export function diffOwned(
  previous: Map<string, OwnedRecord> | null | undefined,
  current: Map<string, OwnedRecord>,
): Map<string, number> {
  if (!previous) return new Map();
  const counts = (owned: Map<string, OwnedRecord>) => [...owned].map(([key, rec]): [string, JsNumber] => [key, jsNumber(rec.count)]);
  return new Map(call({ op: 'diff_owned', input: { previous: counts(previous), current: counts(current) } }));
}
