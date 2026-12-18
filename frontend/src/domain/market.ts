import type { Market, MarketItemEntry } from '../contracts/data';
import type { ScoringMarketEntry } from '../contracts/generated/domain';
import type { MarketTierAnswer, MarketTierQuery } from '../contracts/generated/web';
import { call } from './native';

export function lookup(market: Market | null | undefined, slug: string): MarketItemEntry | null {
  // Guards a half-written market.json without `items`, so the page shows the
  // "no market data" state rather than an error card.
  return market?.items?.[slug] ?? null;
}

/** Native snapshot-tier resolution (market-domain::tiers): a batched query of
 *  owned rows, a rank, bulk-book normalisation or a price rule's evidence.
 *  The settled tier rules live in one place there, never as a TS copy. */
export function resolveMarketTiers(queries: MarketTierQuery[]): MarketTierAnswer[] {
  return queries.length === 0 ? [] : call({ op: 'market_tiers', input: { queries } });
}

/** The fields of a snapshot entry the native scorer reads, as it reads them. */
export function scoringEntry(m: MarketItemEntry): ScoringMarketEntry {
  return {
    vol: m.vol ?? null, low_sell: m.low_sell ?? null, avg: m.avg ?? null,
    median_now: m.median_now ?? null, median_90d: m.median_90d ?? null, thin_median: m.thin_median ?? null,
    low5_avg: m.low5_avg ?? null, ducats: m.ducats ?? null,
    donch_top_90d: m.donch_top_90d ?? null, donch_bot_90d: m.donch_bot_90d ?? null,
    vol_28d: m.vol_28d ?? null,
    top_buy: m.top_buy ?? null, medians_7d: Array.isArray(m.medians_7d) ? m.medians_7d : [],
  };
}

/** The allocation a row draws its copies from: its item's, or for ranked
 *  copies, that rank's, which the listing checks count apart. */
export function allocationId(row: { slug: string; rank?: number | null }): string {
  return row.rank != null ? `${row.slug}||${row.rank}` : row.slug;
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
  const provenance: unknown = market?.surface_provenance?.[key];
  // Only scalars cross: a nested value is just "present but not a stamp" to
  // the rule, and a deep one would exceed the request's nesting limit.
  const scalar = (v: unknown) => v !== null && typeof v === 'object' ? true : v ?? null;
  const record = provenance !== null && typeof provenance === 'object'
    ? provenance as { disposition?: unknown; data_fetched_at?: unknown } : null;
  const age = call({ op: 'surface_age', input: {
    provenance: record ? { disposition: scalar(record.disposition), data_fetched_at: scalar(record.data_fetched_at) } : scalar(provenance),
    surface_fetched_at: scalar(market?.surface_fetched_at?.[key]),
    present: !!market && key in market,
    now_ms: Number.isFinite(now) ? now : null,
  } });
  return age == null ? null : age.kind === 'unknown' ? 'unknown' : age.stamp;
}

// Native refresh uses the same bound; tests/fixtures/market-contract pins both.
const MAX_FUTURE_SKEW_MS = 60 * 60 * 1000;
export const RFC3339 = /^\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})$/i;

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
 *  stamp more than an hour ahead of the clock is no evidence of being newer:
 *  a 2099 stamp would block every later snapshot. The desktop cache also
 *  takes an equal stamp, to store its new ETag; ordering.json pins both. */
export function replacesMarket(current: string | null | undefined, next: string, nowMs: number): boolean {
  const held = Date.parse(current ?? '');
  if (!Number.isFinite(held) || held - nowMs > MAX_FUTURE_SKEW_MS) return true;
  const incoming = Date.parse(next);
  return Number.isFinite(incoming) && incoming > held;
}
