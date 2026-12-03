import type { Market, MarketItemEntry } from '../contracts/data';

const SURFACE_STALE_MS = 3 * 24 * 60 * 60 * 1000;

export function surfaceHasEvidence(disposition: string | undefined): boolean {
  return disposition === undefined || [
    'published_fresh', 'merged_partial', 'cleared_authoritative_empty', 'preserved_unchanged',
  ].includes(disposition);
}

export function lookup(market: Market | null | undefined, slug: string): MarketItemEntry | null {
  // Optional-chain guards a half-written `market.json` that's missing
  // the `items` key entirely (e.g. cron crashed mid-build). Without the
  // chain the resolver crashes on the first row and the page surfaces
  // an opaque error card instead of the "no market data" empty state.
  return market?.items?.[slug] ?? null;
}

/** Whether `subtype` is one of the variants the snapshot prices apart for
 *  this item (a fish's size), rather than a relic refinement. */
export function pricedVariant(m: MarketItemEntry | null | undefined, subtype: string | null | undefined): subtype is string {
  return !!subtype && !!m?.subtypes?.includes(subtype);
}

/** The entry an owned variant is priced by. A fish's size reads its own tier,
 *  without the item's trend and channel, which describe another size; a size
 *  without a tier has no price rather than another size's. Anything else
 *  reads the item's own entry. */
export function variantEntry(m: MarketItemEntry | null | undefined, subtype: string | null | undefined): MarketItemEntry | null {
  if (!m || !pricedVariant(m, subtype)) return m ?? null;
  const tier = m.by_subtype?.[subtype];
  if (!tier) return null;
  return { ...m, ...tier, medians_7d: [], donch_top_90d: 0, donch_bot_90d: 0, vol_28d: 0, ranked: undefined };
}

/** The allocation a row draws its copies from: its item's, or for ranked
 *  copies, that rank's, which the listing checks count apart. */
export function allocationId(row: { slug: string; rank?: number | null }): string {
  return row.rank != null ? `${row.slug}||${row.rank}` : row.slug;
}

/** Each row's copies once an allocation is shared among its rows: a fish's
 *  sizes are rows of their own, but what may be sold is counted per item.
 *  Rows take theirs in order. */
export function shareBySlug<T extends { slug: string; rank?: number | null }>(
  rows: Iterable<readonly [string, T]>,
  wanted: (row: T, key: string) => number,
  allowance: (id: string) => number,
): Map<string, number> {
  const left = new Map<string, number>();
  const shared = new Map<string, number>();
  for (const [key, row] of rows) {
    const id = allocationId(row);
    const remaining = left.get(id) ?? allowance(id);
    const take = Math.max(0, Math.min(wanted(row, key), remaining));
    left.set(id, remaining - take);
    shared.set(key, take);
  }
  return shared;
}

const unranked = new WeakMap<ReadonlyMap<string, unknown>, Map<string, unknown>>();
/** The owned rows without the ranked ones. Only Sell and its listing checks
 *  price ranked copies; planners, the calendar and Trade Session count the
 *  unranked copies a scan always reported. Cached so a derived input keeps
 *  its identity. */
export function unrankedOwned<T extends { rank?: number | null }>(owned: Map<string, T>): Map<string, T> {
  let rows = unranked.get(owned) as Map<string, T> | undefined;
  if (!rows) {
    rows = [...owned.values()].some(row => row.rank != null) ? new Map([...owned].filter(([, row]) => row.rank == null)) : owned;
    unranked.set(owned, rows);
  }
  return rows;
}


export function staleSurfaceTimestamp(
  market: Market | null | undefined,
  key: string,
  now: number,
): string | null {
  const provenance = market?.surface_provenance?.[key];
  if (provenance?.disposition && !surfaceHasEvidence(provenance.disposition)
    && provenance.disposition !== 'preserved_invalid'
    && provenance.disposition !== 'preserved_unavailable') {
    return 'unknown';
  }
  // The old payload is byte-for-byte current when its upstream content hash
  // was just revalidated; its original download time remains audit metadata.
  if (provenance?.disposition === 'preserved_unchanged') return null;

  const provenanceStamp = provenance?.data_fetched_at;
  const stamp = provenanceStamp === ''
    ? ''
    : provenanceStamp && Number.isFinite(Date.parse(provenanceStamp))
      ? provenanceStamp
      : market?.surface_fetched_at?.[key];
  if (!stamp) return provenance || (market && key in market) ? 'unknown' : null;
  const stampMs = Date.parse(stamp);
  if (!Number.isFinite(stampMs)) return 'unknown';
  if (now - stampMs < SURFACE_STALE_MS) return null;
  return stamp;
}

// Native refresh uses the same bound; tests/fixtures/market-contract pins both.
const MAX_FUTURE_SKEW_MS = 60 * 60 * 1000;
const RFC3339 = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})$/i;

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

/** The runtime market contract the desktop cache also enforces: an object with
 *  an RFC 3339 `updated_at` and a non-empty `items` object. A parseable body
 *  without prices must not replace real ones. Auxiliary maps stay optional and
 *  nullable. The local clock plays no part: a slow clock must not reject real
 *  snapshots. Release completeness is a separate, stricter check. */
export function isMarket(value: unknown): value is Market {
  if (!isRecord(value) || typeof value.updated_at !== 'string' || !RFC3339.test(value.updated_at)) return false;
  if (!Number.isFinite(Date.parse(value.updated_at))) return false;
  return isRecord(value.items) && Object.keys(value.items).length > 0;
}

/** Whether a snapshot stamped `next` should replace one stamped `current` at
 *  `nowMs`: when nothing usable is held, or `next` is strictly newer. A held
 *  stamp more than an hour ahead of the clock is no evidence of being newer;
 *  a 2099 stamp once blocked every later snapshot. The desktop cache also
 *  takes an equal stamp, to store its new ETag; ordering.json pins both. */
export function replacesMarket(current: string | null | undefined, next: string, nowMs: number): boolean {
  const held = Date.parse(current ?? '');
  if (!Number.isFinite(held) || held - nowMs > MAX_FUTURE_SKEW_MS) return true;
  const incoming = Date.parse(next);
  return Number.isFinite(incoming) && incoming > held;
}
