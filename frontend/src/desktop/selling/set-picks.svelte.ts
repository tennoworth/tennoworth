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
import { rowAdvice, setAnswer } from './advice';
import { DomainResult } from './domain-result.svelte';
import { setMarket } from './previous-scan.svelte';
import { withSets } from './set-rows';

/** One Set picks row as the player can act on it. */
export interface SetPick {
  action: SetPickAction;
  /** Sell says to wait on all the row lists, or on the set it completes. */
  waiting: boolean;
  /** What the row lists, as the listing review takes it: the set where it
   *  sells whole, then its spare parts. */
  rows: ListingCandidate[];
  /** Those of them Sell says to wait on, with Sell's reason. */
  waits: { slug: string; name: string; why: string }[];
  /** What the row is worth: what it says to list, everything when it says to
   *  wait, or the gain of completing a set. */
  plat: number;
  /** The parts' share of that. */
  partsPlat: number;
  /** Sales in 48h of the slowest part it lists, and which part that is when
   *  it lists several; absent on a row about the set. */
  sellVol?: number;
  slowestPart?: string;
}

export interface SetPicksInput {
  readonly active: boolean;
  readonly epoch: number;
  readonly market: Market | null;
  readonly recos: readonly SetReco[];
  readonly completeSets: readonly CompleteSet[];
  readonly setsPhase: DomainResult<unknown>['phase'];
  readonly setsError: string | null;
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
  function join(reco: SetReco) {
    const set = reco.kind === 'complete-with-extras' && reco.set_wins === true ? sellRows.get(reco.set_slug) : undefined;
    // The copies already on a part's own order stay on it: a send replaces it.
    const parts = (reco.spares ?? []).flatMap((spare) => {
      const row = sellRows.get(spare.slug);
      return row && row.sellable > 0 ? [{ ...row, proposed_quantity: Math.min(spare.count, row.sellable) + input.listedFor(row) }] : [];
    });
    const rows: (SellRow & { proposed_quantity?: number })[] = set ? [set, ...parts] : parts;
    const names = new Map([[reco.set_slug, reco.set_name], ...(reco.spares ?? []).map((spare): [string, string] => [spare.slug, spare.name])]);
    return {
      reco, rows, set, parts,
      waits: rows.flatMap((row) => row.row_advice?.act === 'wait' ? [{ slug: row.slug, name: names.get(row.slug) ?? row.name, why: rowAdvice(row)?.why ?? '' }] : []),
    };
  }
  // Native decides each row's instruction, what it is worth and its place.
  let answer = $derived.by(() => {
    const joined = new Map((input.active ? input.recos : []).map((reco) => [reco.set_slug, join(reco)]));
    const { rows, to_list } = call({ op: 'set_picks', input: [...joined.values()].map(({ reco, set, parts }) => ({
      reco, set_act: (reco.kind === 'near-complete' ? setAnswer(input.advice.get(reco.set_slug), input.market?.items?.[reco.set_slug]) : set?.row_advice)?.act ?? null,
      parts: parts.map((row) => ({ slug: row.slug, count: Math.min(reco.spares!.find((spare) => spare.slug === row.slug)!.count, row.sellable), act: row.row_advice?.act ?? null })),
    })) });
    const picks = new Map(rows.map(({ set_slug, action, waits: waiting, plat, parts_plat, sell_vol, slowest_part }): [string, SetPick] => {
      const { rows: listed, waits } = joined.get(set_slug)!;
      // Listing against Wait is the player's own choice of these rows.
      return [set_slug, { action, waiting, plat, partsPlat: parts_plat, sellVol: sell_vol, slowestPart: slowest_part, waits, rows: action === 'wait' ? listed.map((row) => ({ ...row, chosen: true })) : listed }];
    }));
    return { picks, toList: to_list, recos: rows.map(({ set_slug }) => joined.get(set_slug)!.reco) };
  });
  // The rows and Sell's sets are two calculations over the same copies; a set
  // that beats its parts has nothing to list until Sell has its row.
  let unmatched = $derived(input.recos.some((reco) => reco.set_wins === true && !shares.sets.has(`${reco.set_slug}|`)));
  return {
    get picks(): ReadonlyMap<string, SetPick> { return answer.picks; },
    /** The rows, most valuable first, those that wait after the rest. */
    get recos(): readonly SetReco[] { return input.active ? answer.recos : input.recos; },
    /** What the rows say to list now, together. */
    get toList() { return answer.toList; },
    /** The sets' own scores are in, or there are none to wait for. */
    get settled() { return !(unmatched && (input.setsPhase === 'idle' || input.setsPhase === 'loading')) && (setFacts.phase === 'error' || [...shares.sets.keys()].every((key) => setFacts.value.has(key))); },
    get error() { return setFacts.error ?? (unmatched ? input.setsError : null); },
  };
}
