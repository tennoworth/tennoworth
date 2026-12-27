// The Sell view's filter cascade - price / owned / type / kept-level / tag
// chips / preset-only clauses. The clauses are native
// (market_domain::sell_filter), each existing once there; the table's rows,
// the chip counts and the empty-state diagnosis are one call each over the
// whole inventory. This file joins each owned record to its market entry and
// native fact, hands that row set to the module once, and builds the table's
// rows from each answer.

import type { ScoredInventoryFact, Verdict } from '../contracts/generated/domain';
import type { SellFilterRow, SellResult, EmptyReason as NativeEmptyReason } from '../contracts/generated/web';
import { lookup, resolveMarketTiers } from './market';
import type { PresetName } from './presets';
import { crowdedBook } from './book-depth';
import { call, jsNumber, native } from './native';
import { rememberTagGroups } from './tag-groups';
import type { Market, MarketItemEntry, OwnedRecord } from '../contracts/data';
import type { TableSort } from '../contracts/selling';

export interface FilterState {
  minPrice: number;
  minOwned: number;
  typeFilter: string;
  hideAtLvl: number;
  activeTags: Set<string>;
  /** From the active preset, if any - 0/false when no preset restricts these. */
  vaultOnly: boolean;
  ducatsOnly: boolean;
  minVol: number;
  minMedian: number;
  /** Preset-only: restrict to any of these row types (empty = no restriction). */
  typesAny: string[];
  /** Preset-only: Spares mode (market_domain::math::sell_priority::spare_qty). */
  sparesOnly: boolean;
  /** Preset-only: only rows the advisor has a verdict for. */
  adviceOnly: boolean;
}

export type EmptyReason = NativeEmptyReason & { preset?: PresetName | null };

interface Joined { key: string; rec: OwnedRecord; m: MarketItemEntry; variant: string | null }

const filtersFor = (f: FilterState) => ({
  min_price: jsNumber(f.minPrice), min_owned: jsNumber(f.minOwned), type_filter: f.typeFilter,
  hide_at_lvl: jsNumber(f.hideAtLvl), active_tags: [...f.activeTags], vault_only: !!f.vaultOnly,
  ducats_only: !!f.ducatsOnly, min_vol: jsNumber(f.minVol), min_median: jsNumber(f.minMedian),
  types_any: f.typesAny, spares_only: !!f.sparesOnly, advice_only: !!f.adviceOnly,
});

// The records with a market entry, each with the fields the clauses read. An
// inventory shares a few hundred market tags across its rows, so each tag
// travels once and rows name theirs by index.
function join(owned: Map<string, OwnedRecord>, market: Market | null | undefined, advice?: Map<string, Verdict>) {
  const joined: Joined[] = [];
  const rows: SellFilterRow[] = [];
  const tags: string[] = [];
  const tagIds = new Map<string, number>();
  const intern = (tag: string) => {
    let id = tagIds.get(tag);
    if (id === undefined) { id = tags.length; tags.push(tag); tagIds.set(tag, id); }
    return id;
  };
  const entries: Array<{ key: string; rec: OwnedRecord; base: MarketItemEntry | null }> = [];
  for (const [key, rec] of owned) entries.push({ key, rec, base: lookup(market, rec.slug) });
  const resolved = resolveMarketTiers(entries.map(({ rec, base }) => ({
    mode: 'row',
    item: base ?? null,
    subtype: rec.subtype ?? undefined,
    rank: rec.rank != null ? rec.rank : undefined,
    bulk: false,
    apply_variant: false,
  })));
  entries.forEach(({ key, rec }, index) => {
    const answer = resolved[index];
    const m = answer?.entry as MarketItemEntry | null | undefined;
    if (!m) return;
    const variant = answer?.priced_variant && rec.subtype ? rec.subtype : null;
    joined.push({ key, rec, m, variant });
    rows.push({
      name: rec.name, count: jsNumber(rec.count), type: rec.type ?? null,
      kept_lvl: rec.kept_lvl === null ? null : jsNumber(rec.kept_lvl), leveled: jsNumber(rec.leveled ?? 0),
      subtype: rec.subtype ?? null, avg: jsNumber(m.avg), low_sell: jsNumber(m.low_sell), top_buy: jsNumber(m.top_buy),
      ratio: jsNumber(m.ratio), vol: jsNumber(m.vol), median_90d: jsNumber(m.median_90d),
      ...(m.median_now ? { median_now: jsNumber(m.median_now) } : {}), ...(m.thin_median ? { thin_median: jsNumber(m.thin_median) } : {}),
      low5_avg: jsNumber(m.low5_avg), ducats: m.ducats == null ? null : jsNumber(m.ducats), tags: (m.tags ?? []).map(intern),
      vault: market?.vault_status?.[rec.slug] ?? null, advice: advice?.get(rec.slug)?.advice ?? null,
      cause: advice?.get(rec.slug)?.cause,
    });
  });
  return { joined, rows, tags };
}

// Row sets the module holds, most recently used first. A filter change re-runs
// the table, the chip counts and the previous scan's summary over unchanged
// rows; sending them again each time spent most of a keystroke re-reading the
// inventory (about 4 of 5.5 ms on 1,500 items). Every input is replaced, never
// mutated, when it changes (the market is `$state.raw`, the maps are derived),
// so identity says whether a held set still describes them. Room for the
// workspace's three sets plus the trade-session pane's and Set picks'.
const HELD_SETS = 5;
interface Held {
  module: object;
  inputs: readonly unknown[];
  joined: Joined[];
  id: number;
}
const held: Held[] = [];

function rowSet(
  owned: Map<string, OwnedRecord>,
  market: Market | null | undefined,
  advice?: Map<string, Verdict>,
  nativeFacts?: ReadonlyMap<string, ScoredInventoryFact>,
  availability?: ReadonlyMap<string, number>,
  unknown?: ReadonlySet<string>,
): Held {
  const module = native();
  const inputs = [owned, market, advice, nativeFacts, availability, unknown];
  const at = held.findIndex(h => h.module === module && h.inputs.every((input, i) => input === inputs[i]));
  if (at >= 0) {
    const [hit] = held.splice(at, 1);
    held.unshift(hit!);
    return hit!;
  }
  const { joined, rows, tags } = join(owned, market, advice);
  if (nativeFacts) {
    joined.forEach(({ key }, i) => {
      const fact = nativeFacts.get(key);
      if (fact) {
        const optional = (n: number | null) => n == null ? null : jsNumber(n);
        rows[i]!.fact = {
          sellable: jsNumber(fact.sellable), sell_score: jsNumber(fact.sell_score), timing: fact.timing,
          ducats: optional(fact.ducats), plat_per_100d: optional(fact.plat_per_100d), delta_90d_pct: optional(fact.delta_90d_pct),
        };
      }
    });
  }
  joined.forEach(({ key }, i) => {
    if (availability) rows[i]!.allocation = jsNumber(availability.get(key) ?? 0);
    if (unknown?.has(key)) rows[i]!.quantity_unknown = true;
  });
  const set: Held = { module, inputs, joined, id: call({ op: 'sell_rows_put', input: { tags, rows } }) };
  held.unshift(set);
  // A set from an earlier module instance went with it.
  for (const old of held.splice(HELD_SETS)) if (old.module === module) call({ op: 'sell_rows_drop', input: old.id });
  return set;
}

function buildRow({ key, rec, m, variant }: Joined, market: Market | null | undefined, fact: ScoredInventoryFact, native: SellResult, verdict?: Verdict) {
  const { clearing_price: row_price, sell_score, patience, ducats, plat_per_100d,
    medians_7d: medians, median_90d, delta_90d_pct, demand } = fact;
  const tags = Array.isArray(m.tags) ? m.tags : [];
  return {
    key,
    slug: rec.slug,
    subtype: rec.subtype ?? null,
    // What sets this row apart from other listings of the item, shown after
    // its name: a mod or arcane's rank, and a fish's size.
    rank: rec.rank ?? ((m.max_rank ?? m.ranked?.rank ?? 0) > 0 ? 0 : null),
    in_use: rec.in_use ?? null,
    used_by: rec.used_by ?? null,
    variant,
    name: rec.name,
    owned: rec.count,
    sellable: native.sellable,
    leveled: rec.leveled ?? 0,
    type: rec.type,
    kept_lvl: rec.kept_lvl,
    ducats,
    plat_per_100d,
    avg_price: m.avg,
    low_sell: m.low_sell,
    // The sanity-clamped ask (what the score already prices at) - the
    // listing modal prefills from this, not raw low_sell, so a lone
    // fantasy ask can't become the suggested price.
    clearing_price: row_price,
    low5_avg: m.low5_avg || 0,
    sells: m.sells,
    top_buy: m.top_buy,
    volume_48h: m.vol,
    ratio: m.ratio,
    potential_plat: native.potential_plat,
    // Raw stack value: owned × the avg of the ~5 cheapest live asks - "what
    // is this pile worth at current listings", no liquidity discounting
    // (that's sell_score's job).
    raw_value: native.raw_value,
    quantity_unknown: native.quantity_unknown,
    sell_score,
    patience,
    crowded: crowdedBook(m),
    timing: native.timing,
    medians_7d: medians,
    median_90d,
    delta_90d_pct,
    // Per-row metadata for the chip / badge surfaces. `tags` is already
    // the source of truth for filter chips; passing it on the row lets
    // ResultsTable render an [Aug] pill without re-looking-up the market
    // entry. vault_status drives the vault badge; absent = "available"
    // implicitly.
    tags,
    is_augment: tags.includes('augment'),
    vault_status: market?.vault_status?.[rec.slug] ?? null,
    // Advisor verdict for calendar-dated primes; null on everything else.
    advice: verdict?.advice ?? null,
    advice_cause: verdict?.cause ?? null,
    advice_reasons: verdict?.reasons ?? [],
    // The row's one answer: the Advice cell, its sort, the Sell / Wait
    // preset, the listing review and Top picks all read this.
    row_advice: native.advice,
    // Resolved once per row and reused by both scoring and DemandCell.
    demand,
  };
}

const BEST_FIRST: TableSort = { key: 'sell_score', dir: -1 };

/** The Sell table's filtered + scored rows, in the table's order: `sort`, with
 *  ties best score first. `deltas` is each row's change since the previous
 *  scan, by row key, for the Change column's order. */
export function computeResults(
  owned: Map<string, OwnedRecord>,
  market: Market | null | undefined,
  filters: FilterState,
  // score_inventory's rows for this inventory, reserve and spares mode. A row
  // without one is not shown: the table never scores on its own.
  nativeFacts: ReadonlyMap<string, ScoredInventoryFact>,
  advice?: Map<string, Verdict>,
  availability?: ReadonlyMap<string, number>,
  sort: TableSort = BEST_FIRST,
  deltas?: ReadonlyMap<string, number>,
  // Rows whose copies nothing places: their values are unknown.
  unknown?: ReadonlySet<string>,
) {
  const { joined, id } = rowSet(owned, market, advice, nativeFacts, availability, unknown);
  if (joined.length === 0) return [];
  const order = {
    sort: { key: sort.key, descending: sort.dir === -1 },
    deltas: sort.key === 'delta' && deltas ? joined.map(({ key }) => deltas.get(key) ?? 0) : [],
  };
  return call({ op: 'sell_results', input: { rows: id, filters: filtersFor(filters), ...order } }).map((answer) => {
    const row = joined[answer.index]!;
    return buildRow(row, market, nativeFacts.get(row.key)!, answer, advice?.get(row.rec.slug));
  });
}

/** Tag → count, for the chip row: every clause `computeResults` applies
 *  except the tag clause itself, so a chip's count is what clicking it
 *  yields. Most common first, then by name. */
export function computeAvailableTags(
  owned: Map<string, OwnedRecord>,
  market: Market | null | undefined,
  filters: FilterState,
  advice?: Map<string, Verdict>,
  availability?: ReadonlyMap<string, number>,
  unknown?: ReadonlySet<string>,
): Array<[string, number]> {
  const { joined, id } = rowSet(owned, market, advice, undefined, availability, unknown);
  if (joined.length === 0) return [];
  const available = call({ op: 'sell_tags', input: { rows: id, filters: filtersFor(filters) } });
  rememberTagGroups(available);
  // The name order is the locale's, so it stays with the page.
  return available.map(({ tag, count }): [string, number] => [tag, count]).sort((a, b) => b[1] - a[1] || a[0].localeCompare(b[0]));
}

/** Why the Sell table is empty: which single clause excludes the most
 * candidates, for the empty-state's "relax this filter" suggestion. */
export function computeEmptyReason(
  owned: Map<string, OwnedRecord>,
  market: Market | null | undefined,
  filters: FilterState,
  resultsLength: number,
  activePreset: PresetName | null,
  advice?: Map<string, Verdict>,
  availability?: ReadonlyMap<string, number>,
  unknown?: ReadonlySet<string>,
): EmptyReason | null {
  if (resultsLength > 0 || !owned.size) return null;
  const reason = call({ op: 'sell_empty_reason', input: { rows: rowSet(owned, market, advice, undefined, availability, unknown).id, filters: filtersFor(filters) } });
  return reason.kind === 'no-market' ? reason : { ...reason, preset: activePreset };
}
