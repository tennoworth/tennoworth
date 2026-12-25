import { untrack } from 'svelte';
import type { DesktopServices } from '../../contracts/services';
import type { Market, OwnedRecord } from '../../contracts/data';
import type { ListingCandidate } from '../../contracts/listing';
import type { SellRow } from '../../contracts/selling';
import type { CompleteSet, ScoredInventoryFact, SetReco, Verdict } from '../../contracts/generated/domain';
import type { SetPickAction } from '../../contracts/generated/web';
import { call } from '../../domain/native';
import { HIDE_RANKED_OFF } from '../../domain/presets';
import { computeResults, type FilterState } from '../../domain/filter-engine';
import { rowAdvice } from './advice';
import { DomainResult } from './domain-result.svelte';
import { setMarket } from './previous-scan.svelte';
import { withSets } from './set-rows';

/** One Set picks row as the player can act on it. */
export interface SetPick {
  action: SetPickAction;
  /** What the row lists, as the listing review takes it: the set where it
   *  sells whole, then its spare parts. */
  rows: ListingCandidate[];
  /** Those of them Sell says to wait on, with Sell's reason. */
  waits: { slug: string; name: string; why: string }[];
}

export interface SetPicksInput {
  readonly active: boolean;
  readonly epoch: number;
  readonly market: Market | null;
  readonly recos: readonly SetReco[];
  readonly completeSets: readonly CompleteSet[];
  /** Each row's copies that may be sold, and the same by row key. */
  readonly sellable: ReadonlyMap<string, OwnedRecord>;
  readonly copies: ReadonlyMap<string, number>;
  /** Sell's native scores of the inventory's rows. */
  readonly facts: ReadonlyMap<string, ScoredInventoryFact>;
  readonly advice: Map<string, Verdict>;
  /** Copies already on the row's own open order. */
  listedFor(row: SellRow): number;
}

const EVERY_ROW: FilterState = {
  minPrice: 0, minOwned: 0, typeFilter: 'all', hideAtLvl: HIDE_RANKED_OFF, activeTags: new Set(), vaultOnly: false,
  ducatsOnly: false, minVol: 0, minMedian: 0, typesAny: [], sparesOnly: false, adviceOnly: false,
};

/** Joins each Set picks row to the Sell rows of what it lists, so its
 *  instruction, its advice and the review it opens are Sell's own. */
export function createSetPicks(input: SetPicksInput, services: Pick<DesktopServices, 'scoreInventoryNative'>) {
  let shares = $derived(withSets(input.completeSets, input.sellable, input.copies, false));
  const setFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
  $effect(() => {
    void input.epoch;
    const { sets, availability } = shares;
    const market = input.market;
    if (!input.active || !sets.size || !market) { untrack(() => setFacts.clear()); return; }
    return untrack(() => setFacts.start(() => services.scoreInventoryNative(sets, setMarket(market, sets), 0, false, availability), { keep: true }));
  });
  let sellRows = $derived.by(() => {
    if (!input.active) return new Map<string, SellRow>();
    const parts = new Set(input.recos.flatMap((reco) => (reco.spares ?? []).map((spare) => spare.slug)));
    const owned = new Map([...input.sellable].filter(([, row]) => !row.subtype && row.rank == null && parts.has(row.slug)));
    const rows = computeResults(new Map([...owned, ...shares.sets]), input.market, EVERY_ROW, new Map([...input.facts, ...setFacts.value]), input.advice, shares.availability);
    return new Map(rows.map((row) => [row.slug, shares.info.has(row.slug) ? { ...row, set: shares.info.get(row.slug)! } : row]));
  });
  function pick(reco: SetReco): SetPick {
    const set = reco.kind === 'complete-with-extras' && reco.set_wins === true ? sellRows.get(reco.set_slug) : undefined;
    // The copies already on a part's own order stay on it: a send replaces it.
    const parts = (reco.spares ?? []).flatMap((spare) => {
      const row = sellRows.get(spare.slug);
      return row && row.sellable > 0 ? [{ ...row, proposed_quantity: Math.min(spare.count, row.sellable) + input.listedFor(row) }] : [];
    });
    const rows: (SellRow & { proposed_quantity?: number })[] = set ? [set, ...parts] : parts;
    const names = new Map([[reco.set_slug, reco.set_name], ...(reco.spares ?? []).map((spare): [string, string] => [spare.slug, spare.name])]);
    const action = call({ op: 'set_pick_action', input: {
      kind: reco.kind, set_wins: reco.set_wins ?? null, set_act: set?.row_advice?.act ?? null, part_acts: parts.map((row) => row.row_advice?.act ?? null),
    } });
    return {
      action,
      // Listing against Wait is the player's own choice of these rows.
      rows: action === 'wait' ? rows.map((row) => ({ ...row, chosen: true })) : rows,
      waits: rows.flatMap((row) => row.row_advice?.act === 'wait' ? [{ slug: row.slug, name: names.get(row.slug) ?? row.name, why: rowAdvice(row)?.why ?? '' }] : []),
    };
  }
  let picks = $derived(new Map(input.active ? input.recos.map((reco) => [reco.set_slug, pick(reco)]) : []));
  return {
    get picks(): ReadonlyMap<string, SetPick> { return picks; },
    /** The sets' own scores are in, or there are none to wait for. */
    get settled() { return setFacts.phase === 'error' || [...shares.sets.keys()].every((key) => setFacts.value.has(key)); },
    get error() { return setFacts.error; },
  };
}
