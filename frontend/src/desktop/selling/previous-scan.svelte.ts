import { untrack } from 'svelte';
import type { DesktopServices } from '../../contracts/services';
import type { Market, OwnedRecord } from '../../contracts/data';
import type { RowHolding } from '../../contracts/generated/desktop';
import type { CompleteSet, ScoredInventoryFact } from '../../contracts/generated/domain';
import { allocationId } from '../../domain/market';
import { computeResults, type FilterState } from '../../domain/filter-engine';
import { DomainResult } from './domain-result.svelte';
import { withSets, type WithSets } from './set-rows';

type Owned = ReadonlyMap<string, OwnedRecord>;

const sameCopies = (a: OwnedRecord | undefined, b: OwnedRecord | undefined) =>
  !!a && !!b && a.count === b.count && (a.leveled ?? 0) === (b.leveled ?? 0) && (a.in_use ?? 0) === (b.in_use ?? 0);

/** The items whose copies differ between two scans. An item's rows share its
 *  kept and listed copies, so one changed row moves them all. */
export function changedItems(owned: Owned, previous: Owned): Set<string> {
  const changed = new Set<string>();
  for (const [key, row] of owned) if (!sameCopies(row, previous.get(key))) changed.add(row.slug);
  for (const [key, row] of previous) if (!owned.has(key)) changed.add(row.slug);
  return changed;
}

export interface PlacedCopies {
  /** Copies each row may sell: native's share of its item's. */
  copies: Map<string, number>;
  /** The rows whose copies are placed. */
  placed: Map<string, OwnedRecord>;
  /** Those rows holding only the copies they may sell. */
  sellable: Map<string, OwnedRecord>;
  /** Rows whose copies nothing places. */
  unknown: Set<string>;
  /** Allocation ids of the listable rows among them. */
  unknownItems: Set<string>;
}

/** What native holdings let each row of a scan sell. `estimated` reads the
 *  guidance native gives before the orders are read. */
export function placeCopies(owned: Owned, holdings: Readonly<Record<string, RowHolding>> | null, unplaced: ReadonlySet<string>, estimated: boolean): PlacedCopies {
  const copies = new Map([...owned.keys()].map((key): [string, number] => {
    const row = holdings?.[key];
    return [key, row?.identity === 'listable' ? (estimated ? row.estimated : row.free) ?? 0 : 0];
  }));
  const placed = new Map([...owned].filter(([key]) => !unplaced.has(key)));
  return {
    copies,
    placed,
    sellable: new Map([...placed].map(([key, row]) => [key, { ...row, count: copies.get(key) ?? 0, leveled: 0 }])),
    unknown: new Set([...owned.keys()].filter(key => !holdings?.[key] || unplaced.has(key))),
    unknownItems: new Set([...unplaced].map(key => allocationId(owned.get(key)!))),
  };
}

/** The market fields scoring set rows reads: only the sets scored, not the
 *  snapshot's whole recipe book. */
export function setMarket(market: Market, sets: Owned): Market {
  const pick = <T,>(source: Record<string, T> | null | undefined) => Object.fromEntries([...sets.values()].flatMap(rec => source?.[rec.slug] ? [[rec.slug, source[rec.slug]]] : []));
  return { ...market, set_to_parts: pick(market.set_to_parts), usage: pick(market.usage) } as Market;
}

export interface ScanSummary { owned: number; sellable: number; potential: number }

export interface PreviousScanInput {
  readonly owned: Map<string, OwnedRecord>;
  readonly previousOwned: Map<string, OwnedRecord> | null;
  readonly market: Market | null;
  /** Holdings of the current rows, and of the previous scan's changed items. */
  readonly holdings: Readonly<Record<string, RowHolding>> | null;
  readonly previousHoldings: Readonly<Record<string, RowHolding>> | null;
  readonly estimated: boolean;
  readonly filterState: FilterState;
  readonly epoch: number;
  /** The current scan under the same filters; null while it is worked out. */
  readonly current: Omit<ScanSummary, 'owned'> | null;
}

/**
 * The previous scan valued exactly as the current one is: the same listings,
 * keep rules, sets, prices and filters over the copies held then. The
 * difference is therefore only what the copies themselves changed.
 */
export function createPreviousScan(input: PreviousScanInput, services: Pick<DesktopServices, 'scoreInventoryNative' | 'completeSets'>) {
  const result = new DomainResult<{ split: WithSets; facts: Map<string, ScoredInventoryFact> } | null>(() => null);
  const changed = $derived(input.previousOwned ? changedItems(input.owned, input.previousOwned) : null);
  const advised = $derived(input.filterState.adviceOnly);
  const spares = $derived(input.filterState.sparesOnly);
  // The views the current scan offers no sets in (sell-workspace).
  const setless = $derived(spares || input.filterState.ducatsOnly);
  const placed = $derived.by(() => {
    const { previousOwned, holdings, previousHoldings } = input;
    // Advice is asked for the items held now, so it cannot pick rows from a
    // scan that held others.
    if (!previousOwned || !changed?.size || advised || !holdings || !previousHoldings) return null;
    const then = Object.fromEntries([...previousOwned].flatMap(([key, row]) => {
      const share = (changed.has(row.slug) ? previousHoldings : holdings)[key];
      return share ? [[key, share]] : [];
    }));
    const unplaced = new Set(Object.entries(then).filter(([, row]) => row.identity === 'listable' && row.estimated == null).map(([key]) => key));
    return placeCopies(previousOwned, then, unplaced, input.estimated);
  });
  $effect(() => {
    void input.epoch;
    const { previousOwned, market } = input;
    const copies = placed;
    const sparesOnly = spares;
    const partsOnly = setless;
    if (!previousOwned || !market || !copies) { untrack(() => result.clear()); return; }
    return untrack(() => result.start(async () => {
      const complete: CompleteSet[] = !partsOnly && market.set_to_parts && copies.sellable.size ? await services.completeSets(copies.sellable, market) : [];
      const split = withSets(complete.filter(set => !set.parts.some(part => copies.unknownItems.has(part.slug))), copies.sellable, copies.copies, false);
      const [rows, sets] = await Promise.all([
        services.scoreInventoryNative(previousOwned, market, 0, sparesOnly, split.availability),
        split.sets.size ? services.scoreInventoryNative(split.sets, setMarket(market, split.sets), 0, false, split.availability) : new Map<string, ScoredInventoryFact>(),
      ]);
      return { split, facts: new Map([...rows, ...sets]) };
    }));
  });
  const summary = $derived.by((): ScanSummary | null => {
    const { previousOwned, market, current } = input;
    if (!previousOwned || !market || !current || !changed) return null;
    if (!changed.size) return { owned: previousOwned.size, ...current };
    if (!placed || result.phase !== 'done' || !result.value) return null;
    const { split, facts } = result.value;
    const rows = computeResults(new Map([...placed.placed, ...split.sets]), market, input.filterState, facts, undefined, split.availability, undefined, undefined, placed.unknown);
    return { owned: previousOwned.size, sellable: rows.filter(row => row.sellable > 0).length, potential: rows.reduce((sum, row) => sum + row.potential_plat, 0) };
  });
  return {
    get summary() { return summary; },
    clear() { result.clear(); },
  };
}
