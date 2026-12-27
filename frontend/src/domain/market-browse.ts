// The no-inventory landing browser's lists (MarketBrowser.svelte). Each list
// is one native call (market_domain::browse, documented there) over the rows
// of the baked market.json it reads; this file sends those rows in snapshot
// order and builds the rendered rows from the snapshot's own entries.

import type { Market, MarketItemEntry, RivenDispoChange, VaultStatus } from '../contracts/data';
import { declaredMarket } from './declared-market';
import { scoringEntry } from './market';
import { call, native } from './native';

/** A single item row rendered by the browser (search, movers, vaulted). */
export interface BrowseRow {
  slug: string;
  name: string;
  avg: number;
  vol: number;
  medians_7d?: number[];
  vault?: VaultStatus;
  // Move vs the 90-day baseline, in percent. null when not computable.
  deltaPct: number | null;
  // The 90-day median itself, drawn as the sparkline's reference line.
  median90: number | null;
  // Top-of-book + demand + ducats, so the landing tables can carry the same
  // columns as the workspace (Low ask · Top buy · Demand · Ducats).
  lowSell: number;
  topBuy: number;
  ratio: number;
  ducats: number | null;
}

/** Reverse-catalog + name lookup, built once from a snapshot. */
export interface BrowseIndex {
  // One entry per priceable catalog item, for type-ahead search.
  names: Array<{ slug: string; name: string; nameLower: string }>;
  nameOf(slug: string): string;
}

type Items = Record<string, unknown> | null | undefined;
const asNumber = (v: unknown): number | null => typeof v === 'number' ? v : null;
// What `<` and `-` read; JSON carries NaN as null, which the rules read as NaN.
const toNumber = (v: unknown): number => Number(v);
const positive = (v: unknown): number | null => typeof v === 'number' && v > 0 ? v : null;

export function buildBrowseIndex(market: { catalog?: Market['catalog'] | null; items?: Items } | null | undefined): BrowseIndex {
  const items = market?.items;
  const { names, labels } = call({ op: 'browse_index', input: {
    catalog: market?.catalog ? Object.entries(market.catalog) : null,
    items: items ? Object.entries(items).map(([slug, e]) => [slug, !!e]) : null,
  } });
  const bySlug = new Map(labels);
  return {
    names,
    nameOf: (slug) => bySlug.get(slug) ?? call({ op: 'slug_name', input: slug }),
  };
}

function toRow(index: BrowseIndex, slug: string, e: MarketItemEntry, vault?: VaultStatus): BrowseRow {
  const delta = native().web_delta_pct(asNumber(e.median_now) ?? Number.NaN, asNumber(e.median_90d) ?? Number.NaN);
  return {
    slug,
    name: index.nameOf(slug),
    avg: e.avg,
    vol: e.vol,
    medians_7d: e.medians_7d,
    vault,
    deltaPct: Number.isNaN(delta) ? null : delta,
    median90: positive(e.median_90d),
    lowSell: e.low_sell,
    topBuy: e.top_buy,
    ratio: e.ratio,
    ducats: positive(e.ducats),
  };
}

export function searchItems(
  market: Market | null | undefined,
  index: BrowseIndex,
  query: string,
  limit = 12
): BrowseRow[] {
  return searchMatches(market, index, query, limit).rows;
}

/** `limit` matches from the `start`th best, and how many names matched in all. */
export function searchMatches(
  market: Market | null | undefined,
  index: BrowseIndex,
  query: string,
  limit = 12,
  start = 0
): { rows: BrowseRow[]; total: number } {
  const q = query.trim().toLowerCase();
  const items = market?.items;
  if (!q || !items) return { rows: [], total: 0 };
  const vault = market?.vault_status;
  // One call per keystroke over every priced name. Measured 2026-11-23 against
  // the real market.json (3,893 names): ~1 ms with the request's encoding.
  const listed = index.names.filter((n) => items[n.slug]);
  const hits = call({ op: 'search_items', input: {
    query: q, limit: listed.length, names: listed.map((n) => [n.nameLower, toNumber(items[n.slug]!.vol)]),
  } });
  const rows = hits.slice(start, start + limit).map((i) => {
    const { slug } = listed[i]!;
    return toRow(index, slug, items[slug]!, vault?.[slug]);
  });
  return { rows, total: hits.length };
}

export interface MoversOpts {
  minVol?: number;
  minPrice?: number;
  limit?: number;
}

export function topMovers(
  market: Market | null | undefined,
  index: BrowseIndex,
  opts: MoversOpts = {}
): { risers: BrowseRow[]; fallers: BrowseRow[] } {
  const items = market?.items;
  if (!items) return { risers: [], fallers: [] };
  const vault = market?.vault_status;
  const entries = Object.entries(items).filter(([, e]) => e);
  const { risers, fallers } = call({ op: 'top_movers', input: {
    items: entries.map(([, e]) => ({
      avg: asNumber(e.avg), vol: toNumber(e.vol), median_now: asNumber(e.median_now), median_90d: asNumber(e.median_90d),
    })),
    ...(opts.minVol === undefined ? {} : { min_vol: opts.minVol }),
    ...(opts.minPrice === undefined ? {} : { min_price: opts.minPrice }),
    ...(opts.limit === undefined ? {} : { limit: opts.limit }),
  } });
  const rows = (at: number[]) => at.map((i) => {
    const [slug, e] = entries[i]!;
    return toRow(index, slug, e, vault?.[slug]);
  });
  return { risers: rows(risers), fallers: rows(fallers) };
}

// The highest-value currently-vaulted items (vault_status × items).
export function vaultedTop(
  market: Market | null | undefined,
  index: BrowseIndex,
  limit = 12
): BrowseRow[] {
  const items = market?.items;
  const vault = market?.vault_status;
  if (!items || !vault) return [];
  const entries = Object.entries(vault);
  const picked = call({ op: 'vaulted_top', input: {
    rows: entries.map(([slug, status]) => ({
      status: typeof status === 'string' ? status : null,
      avg: items[slug] ? asNumber(items[slug].avg) : null,
    })),
    limit,
  } });
  return picked.map((i) => {
    const [slug, status] = entries[i]!;
    return toRow(index, slug, items[slug]!, status);
  });
}

/** The rows of a list the pipeline published as slugs, in its order. */
export function boardRows(market: Market, index: BrowseIndex, slugs: string[]): BrowseRow[] {
  return slugs.flatMap((slug) => {
    const entry = market.items[slug];
    return entry ? [toRow(index, slug, entry, market.vault_status?.[slug])] : [];
  });
}

export interface BaroStockRow { name: string; ducats: number | null; price: number | null; perDucat: number | null; slug: string | null }

/** All of Baro's stock in the Baro board's order (market_domain::baro::stock_rank:
 *  most platinum per ducat first, unpriced last), with the price and ratio
 *  that order is built from. */
export function baroStockList(market: Market | null | undefined): BaroStockRow[] {
  const inv = market?.baro?.inventory;
  if (!market || !Array.isArray(inv) || inv.length === 0) return [];
  const stock = inv.filter((s) => s && typeof s.item === 'string').map((s) => ({
    item: s.item,
    ducats: asNumber(s.ducats) ?? undefined,
    slug: typeof s.slug === 'string' ? s.slug : undefined,
  }));
  // Slug resolution and pricing happen natively, by the board's own rule.
  const ranked = call({ op: 'baro_stock_rank', input: { stock, market: declaredMarket('baro_stock_rank', market) } });
  return ranked.map((r) => {
    const s = stock[r.index]!;
    return { name: s.item, ducats: s.ducats ?? null, price: r.price, perDucat: r.plat_per_ducat, slug: r.slug || null };
  });
}

/** Disposition changes from the snapshot's rolling log, newest first, capped. */
export function dispositionChanges(market: Market | null | undefined, limit = 12): RivenDispoChange[] {
  const changes = market?.rivens?.changes;
  if (!Array.isArray(changes)) return [];
  return call({ op: 'disposition_changes', input: { changes, limit } }).map((i) => changes[i]!);
}

/** A hand-off row: a market row plus the three numbers only the desktop app can
 *  fill (owned · priority · stack value), with SAMPLE owned counts so the
 *  landing can show what a completed row looks like. The pipeline picks the
 *  rows and scores them with the desktop's priority (`handoff_sample`); stack
 *  value is owned × clearing price, as the desktop's is. */
export interface HandoffRow extends BrowseRow {
  owned: number;
  score: number;
  /** null when the item has no price. */
  potential: number | null;
}

export function handoffSample(
  market: Market | null | undefined,
  index: BrowseIndex,
): HandoffRow[] {
  const items = market?.items;
  const picks = market?.handoff_sample;
  if (!items || !Array.isArray(picks)) return [];
  const backed = picks.filter((pick) => pick && typeof pick.slug === 'string' && items[pick.slug]);
  const kept = call({ op: 'handoff_sample', input: {
    picks: backed.map((pick) => ({ owned: pick.owned, score: pick.score, item: scoringEntry(items[pick.slug]!) })),
  } });
  return kept.map(({ at, owned, score, potential }) => {
    const { slug } = backed[at]!;
    return { ...toRow(index, slug, items[slug]!, market?.vault_status?.[slug]), owned, score, potential };
  });
}
