import { untrack } from 'svelte';
import { listingBlockReason as listingEligibilityBlockReason, listingActionLabel as listingEligibilityActionLabel, listingAction as listingEligibilityAction } from './eligibility';
import { t } from '../../i18n/i18n.svelte';
import { advisorInput, relicInput, scoreInput, setInput, type CalcInputs } from './calc-inputs';
import type { InventoryController } from '../inventory/controller.svelte';
import { pendingListableKeys, type ProtectionController } from './protection.svelte';
import type { ListingController } from './controller.svelte';
import type { FilterController, View } from './filters.svelte';
import type { DesktopServices } from '../../contracts/services';
import type { SellRow, TableSort } from '../../contracts/selling';
import { stagedRows, type TableView } from './staging';
import type { CompleteSet, RelicPlanEntry, SetReco, HistoryState, Verdict, ScoredInventoryFact } from '../../contracts/generated/domain';
import { withSets } from './set-rows';
import { createPreviousScan, placeCopies, setMarket } from './previous-scan.svelte';
import { DomainResult } from './domain-result.svelte';
import { computeResults as computeFilteredResults, computeAvailableTags, computeEmptyReason, type FilterState } from '../../domain/filter-engine';
import { PRESETS, presetFilterValues, presetStillMatches } from '../../domain/presets';
import { baroPhase } from '../../domain/baro-board';
import { baroLocation } from '../../ui/format';
import { allocationId, lookup } from '../../domain/market';
import { selectPicks } from '../../domain/sell-priority';

/** Why no Top pick shows: the view's filters hide those the Default preset
 *  has (`min-owned` when Min owned is among them, which that preset leaves
 *  alone), rules and listings hold every item worth listing, the copies are not known, or
 *  nothing owned is worth a pick. */
export type NoPicks = 'view' | 'min-owned' | 'held' | 'unknown' | 'none';

const DEFAULT_VIEW: FilterState = { ...presetFilterValues('default'), minOwned: 1, vaultOnly: false, ducatsOnly: false, minVol: 0, minMedian: 0, typesAny: [], sparesOnly: false, adviceOnly: false };

export function createSellWorkspace({ inventory, filters, protection, listing, services, getView, getNow }: { inventory: InventoryController; filters: FilterController; protection: ProtectionController; listing: ListingController; services: Pick<DesktopServices, 'scoreInventoryNative' | 'evaluateAdvisor' | 'setRecos' | 'completeSets' | 'relicPlan' | 'baroValue'>; getView: () => View; getNow: () => number }) {
  const { scoreInventoryNative, evaluateAdvisor, setRecos: loadSetRecos, completeSets: loadCompleteSets, relicPlan: loadRelicPlan } = services;
  let allocationMatches = $derived(protection.matchesInventory(inventory.resolved.owned, inventory.nativeSnapshotId));
  // Native holdings, row by row: which rows can be listed and the copies
  // each may offer (`market_domain::holdings`). None until they describe
  // the inventory on screen.
  let holdings = $derived(allocationMatches ? protection.state?.rows ?? null : null);
  // Rows native lists; until holdings arrive, the rows native will list are
  // candidates whose copies are not yet known.
  let listableKeys = $derived(holdings ? [...inventory.resolved.owned.keys()].filter(key => holdings![key]?.identity === 'listable') : pendingListableKeys(inventory.resolved.owned, inventory.market));
  let unknownKeys = $derived(new Set(listableKeys.filter(key => holdings?.[key]?.estimated == null)));
  // Rows whose copies nothing places (no holdings for the row, or a listable
  // row native could not estimate): their priority and values are unknown.
  let quantityUnknownKeys = $derived(new Set([...inventory.resolved.owned.keys()].filter(key => !holdings?.[key] || unknownKeys.has(key))));
  // The scan's rows whose copies are placed, held or not: what a rule can be
  // said to hide. A row nobody placed is unknown, never kept.
  let knownOwned = $derived(new Map([...inventory.resolved.owned].filter(([key]) => !quantityUnknownKeys.has(key))));
  // Allocation ids (see allocationId) whose quantity could not be placed.
  let unknownSlugs = $derived(new Set([...unknownKeys].map(key => allocationId(inventory.resolved.owned.get(key)!))));
  let guidanceUnavailable = $derived(listableKeys.length > 0 && unknownKeys.size === listableKeys.length);
  // The gate's rules live in features/selling/eligibility so they can be tested
  // without mounting this component; the shell only supplies their inputs.
  let eligibilityInputs = $derived({
    hasSnapshot: !!inventory.nativeSnapshotId,
    pullingInventory: inventory.pullingInventory,
    allocationMatches,
    hasProtection: !!protection.state,
    protectionSnapshotId: protection.state?.snapshot_id ?? null,
    nativeSnapshotId: inventory.nativeSnapshotId,
    goalUnresolved: !!protection.state?.goal_unresolved,
    protectionError: protection.error,
    wfmUnlocked: listing.wfmStatus?.unlocked ?? false,
    wfmSignedIn: listing.wfmStatus?.logged_in ?? false,
    unknown: protection.state?.unknown ?? 0,
    unchecked: protection.state?.unchecked ?? 0,
  });
  let listingBlockReason = $derived(listingEligibilityBlockReason(eligibilityInputs));
  let listingQuantitiesKnown = $derived(!listingBlockReason);
  let estimatedGuidance = $derived(!listingQuantitiesKnown);
  let listingActionLabel = $derived(listingEligibilityActionLabel(eligibilityInputs));
  let listingAction = $derived(listingEligibilityAction(eligibilityInputs));
  // Each row's copies are native's share of its item's: a fish's sizes share
  // the fish's, and the keep rules apply once per item.
  let availability = $derived(new Map([...inventory.resolved.owned.keys()].map(key => [key, listingQuantitiesKnown ? holdings?.[key]?.free ?? 0 : 0])));
  let guidance = $derived(placeCopies(inventory.resolved.owned, holdings, unknownKeys, estimatedGuidance));
  let guidanceAvailability = $derived(guidance.copies);
  let guidanceOwned = $derived(guidance.placed);
  let availableOwned = $derived(guidance.sellable);
  // Complete sets are judged on the copies that may be sold. A set that sells
  // better than its parts becomes a row of its own and takes its copies from
  // its parts; one that does not shows only in the Sets view. Spares mode is
  // about spare copies of items and Baro takes parts, not sets, so sets stay
  // out of both and leave their parts' copies free.
  const completeResult = new DomainResult<CompleteSet[]>(() => []);
  let completeSets = $derived(completeResult.value.filter(set => !set.parts.some(part => unknownSlugs.has(part.slug))));
  // Compared by value, so a recount of the same sets does not ask the advisor again.
  let completeSetKey = $derived(completeResult.value.map(set => set.set_slug).join(','));
  let completeSetSlugs = $derived(completeSetKey ? completeSetKey.split(',') : []);
  let showLosingSets = $derived(filters.activePreset === 'sets');
  let preset = $derived(filters.activePreset ? PRESETS[filters.activePreset] : null);
  // Scoring sees only the sets that win, so opening the Sets view (which adds
  // the losing ones, with nothing to sell) does not rescore the inventory.
  let offeredSets = $derived(preset?.sparesOnly || preset?.ducatsOnly ? [] : completeSets);
  let scoredSets = $derived(withSets(offeredSets, availableOwned, guidanceAvailability, false));
  // The sets the Default preset offers, whatever the preset in force.
  let defaultSets = $derived(offeredSets === completeSets ? scoredSets : withSets(completeSets, availableOwned, guidanceAvailability, false));
  // The copies Sell would offer as sets that beat their parts. Baro and the
  // Ducats preset count them as parts, and say that scrapping one breaks a set
  // worth more whole.
  let setCopies = $derived(preset?.ducatsOnly || getView() === 'baro' ? defaultSets.inSets : new Map<string, number>());
  let guidedSets = $derived(withSets(offeredSets, availableOwned, guidanceAvailability, showLosingSets));
  let sellOwned = $derived(new Map([...guidanceOwned, ...guidedSets.sets]));

  let results = $state<SellRow[]>([]);
  // The Sell table's column order. Native returns `results` already in it, so
  // the table shows them and "List on WFM" stages them in one order.
  let sort = $state<TableSort>({ key: 'sell_score', dir: -1 });
  // The Sell table pushes the rows its name filter and badge chips leave up
  // here so the "List on WFM" CTA stages only what the user can see, not the
  // unfiltered preset results.
  let tableView = $state<TableView>({ rows: [], active: false });

  let visibleColumns = $derived<string[] | null>(filters.columnChoice[filters.columnKey] ?? preset?.columns ?? null);
  // A preset's optional default sort, handed to ResultsTable. Stable object
  // identity per preset -> switching presets re-applies it; header clicks don't.
  // Spread a fresh object so the derived's identity changes whenever it
  // recomputes - re-selecting a preset then re-applies its sort.
  let presetSort = $derived.by(() => {
    void filters.presetPresses;
    const sort = preset?.defaultSort;
    return sort ? { ...sort } : null;
  });

  // The filter cascade's inputs, bundled for domain/filter-engine.ts - the
  // hand-set sliders/chips plus whatever the active preset restricts
  // (vault-only, ducats-only, min-volume, min-median).
  let sparesOnly = $derived(!!preset?.sparesOnly);
  let filterState = $derived<FilterState>({
    minPrice: filters.minPrice, minOwned: filters.minOwned, typeFilter: filters.typeFilter, hideAtLvl: filters.hideAtLvl, activeTags: filters.activeTags,
    vaultOnly: !!preset?.vaultOnly,
    ducatsOnly: !!preset?.ducatsOnly,
    minVol: preset?.minVol ?? 0,
    minMedian: preset?.minMedian ?? 0,
    typesAny: preset?.typesAny ?? [],
    sparesOnly,
    adviceOnly: !!preset?.adviceOnly,
  });

  // The per-calculation gates live in features/selling/calc-inputs so they can be
  // tested without mounting this component. The effects below supply the inputs
  // and the recompute epoch; the policies decide whether there is anything to run.
  // Getters, not a $derived object, so each effect depends only on the fields
  // its policy reads.
  const calcInputs: CalcInputs = {
    get owned() { return inventory.resolved.owned; },
    get availableOwned() { return availableOwned; },
    get market() { return inventory.market; },
    get available() { return scoredSets.availability; },
    get sparesOnly() { return sparesOnly; },
    get setSlugs() { return completeSetSlugs; },
  };

  let calculationEpoch = $state(0);
  // Whether complete sets are known (or will not come): scoring and advice
  // both wait for them, since a set row needs both and a run before them
  // would be repeated a moment later.
  let setsSettled = $derived(completeResult.phase === 'done' || completeResult.phase === 'error' || !!preset?.sparesOnly || guidanceUnavailable || !setInput(calcInputs));
  const advisorResult = new DomainResult<Map<string, Verdict>>(() => new Map());
  let historyState = $state<HistoryState>('current');
  let historyEpoch = $state(0);
  $effect(() => {
    void calculationEpoch;
    // A new price history can change which rows the calendar says to sell now.
    void historyEpoch;
    const run = advisorInput(calcInputs);
    if (!run) {
      untrack(() => { advisorResult.clear(); advised = false; historyState = 'current'; });
      return;
    }
    if (!setsSettled) return;
    // The last advice stays up while new advice loads, so a rescan does not
    // briefly offer as picks the rows the advisor says to hold.
    return untrack(() => advisorResult.start(async () => {
      const { verdicts, history } = await evaluateAdvisor({ slugs: run.slugs, snapshot: run.market.updated_at });
      historyState = history;
      return new Map(Object.entries(verdicts));
    }, { keep: true }));
  });
  let adviceMap = $derived(advisorResult.value);
  // Whether the advisor has answered for this inventory at all. Picks shown
  // before then would reorder under the player a moment later; after it, the
  // last advice stays up while new advice loads.
  let advised = $state(false);
  $effect(() => { if (advisorResult.phase === 'done' || advisorResult.phase === 'error') advised = true; });

  $effect(() => {
    // Depend ONLY on the filter primitives that define a preset (the void reads
    // below). Read/write activePreset inside untrack() so nulling the selection
    // when the user hand-edits a filter can't re-trigger this effect.
    void filters.minPrice; void filters.minOwned; void filters.hideAtLvl; void filters.typeFilter; void filters.activeTags.size;
    untrack(() => {
      if (filters.activePreset === null) return;
      if (!presetStillMatches(filters.activePreset, { minPrice: filters.minPrice, hideAtLvl: filters.hideAtLvl, typeFilter: filters.typeFilter, activeTags: filters.activeTags })) {
        filters.activePreset = null;
      }
    });
  });


  function clear() {
    void inventory.clear();
    results = [];
    tableView = { rows: [], active: false };
    for (const result of [defaultFacts, spareFacts, sessionFacts, advisorResult, setResult, completeResult, setFacts, relicResult]) result.clear();
    previousScan.clear();
  }

  const defaultFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
  const spareFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
  const setResult = new DomainResult<SetReco[]>(() => []);
  const relicResult = new DomainResult<RelicPlanEntry[]>(() => []);

  $effect(() => {
    void calculationEpoch;
    const run = scoreInput(calcInputs, 'default');
    if (!run) { untrack(() => defaultFacts.clear()); return; }
    // Which parts a set row takes is known once complete sets are in; scoring
    // before then would be thrown away a moment later.
    if (!setsSettled) return;
    return untrack(() => defaultFacts.start(() => scoreInventoryNative(run.owned, run.market, run.reserve, run.sparesOnly, run.available)));
  });
  $effect(() => {
    void calculationEpoch;
    const run = scoreInput(calcInputs, 'spare');
    if (!run) { untrack(() => spareFacts.clear()); return; }
    return untrack(() => spareFacts.start(() => scoreInventoryNative(run.owned, run.market, run.reserve, run.sparesOnly, run.available)));
  });
  // Everything there is to sell, whatever the preset or filters show: a set
  // that sells better counts once and the parts it uses up do not.
  let everySet = $derived(withSets(completeSets, availableOwned, guidanceAvailability, false));
  let sellableCount = $derived([...[...defaultFacts.value.values()].filter(row => row.sellable > 0).map(row => row.key), ...everySet.sets.keys()]
    .filter(key => (everySet.availability.get(key) ?? 0) > 0).length);
  let currentFacts = $derived(sparesOnly ? spareFacts : defaultFacts);
  // Trade Session lets a set compete with its own parts, so it scores the
  // parts on their copies from before Sell's winning sets take them: Sell's
  // facts leave every part of a winning set at 0, and the set dropped out.
  // Scored only while the session is open.
  const sessionFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
  $effect(() => {
    void calculationEpoch;
    const run = getView() === 'session' ? scoreInput(calcInputs, 'session') : null;
    if (!run) { untrack(() => sessionFacts.clear()); return; }
    const available = availability;
    return untrack(() => sessionFacts.start(() => scoreInventoryNative(run.owned, run.market, run.reserve, false, available)));
  });


  // Only the set count holds a set's parts back in the Ducats preset, so
  // nothing is offered there while it is unknown. The last count stands while
  // the sets are counted again.
  let setsCounted = $state(false);
  $effect(() => {
    if (completeResult.phase === 'done') setsCounted = true;
    else if (completeResult.phase === 'idle') setsCounted = false;
  });
  let setsError = $derived(preset?.ducatsOnly ? completeResult.error : null);
  let setsPending = $derived(!!preset?.ducatsOnly && completeResult.phase === 'loading' && !setsCounted && !setsError);

  let calculationError = $derived((guidanceUnavailable ? t('listing.calculationBlocked') : null) ?? currentFacts.error ?? setsError ?? (filterState.adviceOnly ? advisorResult.error : null));
  let calculationPending = $derived(inventory.resolved.owned.size > 0 && !!inventory.market &&
    ((!protection.state && protection.loading) || setsPending || currentFacts.phase === 'idle' || currentFacts.phase === 'loading' || (filterState.adviceOnly && advisorResult.phase === 'loading')));
  let picksPending = $derived(calculationPending || (!calculationError && !advised && advisorInput(calcInputs) !== null));
  let calculationsReady = $derived(!calculationPending && !calculationError && currentFacts.phase === 'done');
  // The rows the bulk "List on WFM" action stages (desktop/selling/staging.ts).
  let listableRows = $derived(!calculationsReady || estimatedGuidance ? [] : stagedRows(results, tableView));
  $effect(() => {
    const facts = guidedSets.sets.size ? new Map([...currentFacts.value, ...setFacts.value]) : currentFacts.value;
    results = computeFilteredResults(sellOwned, inventory.market, filterState, facts, adviceMap, guidedSets.availability, sort, inventory.deltas, quantityUnknownKeys).map(row => {
      const set = guidedSets.info.get(row.slug);
      const inSets = guidedSets.inSets.get(row.key ?? row.slug);
      const breaksSet = preset?.ducatsOnly ? setCopies.get(row.key ?? row.slug) : undefined;
      return set ? { ...row, set } : inSets ? { ...row, in_sets: inSets } : breaksSet ? { ...row, breaks_set: breaksSet } : row;
    });
  });
  let noPicks = $derived.by((): NoPicks | null => {
    if (!inventory.market || selectPicks(results).length) return null;
    if (defaultSets.sets.size && setFacts.phase === 'loading') return null;
    const facts = defaultSets.sets.size ? new Map([...defaultFacts.value, ...setFacts.value]) : defaultFacts.value;
    const rows = computeFilteredResults(new Map([...guidanceOwned, ...defaultSets.sets]), inventory.market, DEFAULT_VIEW, facts, adviceMap, defaultSets.availability, undefined, undefined, quantityUnknownKeys);
    if (selectPicks(rows).length) return filters.minOwned > 1 ? 'min-owned' : 'view';
    const known = rows.filter(row => !row.quantity_unknown);
    if (rows.length && !known.length) return 'unknown';
    return known.length && known.every(row => row.sellable === 0) ? 'held' : 'none';
  });
  // With no set to pick from the free copies, whether all the copies would
  // give one: the player then has the parts and their rules hide them.
  const heldSets = new DomainResult<boolean>(() => false);
  $effect(() => {
    const market = inventory.market;
    const owned = knownOwned;
    if (getView() !== 'sets' || setResult.phase !== 'done' || setResult.value.length || !market?.set_to_parts || !owned.size) { untrack(() => heldSets.clear()); return; }
    return untrack(() => heldSets.start(async () => (await loadSetRecos(owned, market)).length > 0));
  });
  $effect(() => {
    void calculationEpoch;
    const run = setInput(calcInputs);
    if (!run || guidanceUnavailable) { untrack(() => setResult.clear()); return; }
    return untrack(() => setResult.start(() => loadSetRecos(run.owned, run.market)));
  });
  $effect(() => {
    void calculationEpoch;
    const run = relicInput(calcInputs);
    if (!run) { untrack(() => relicResult.clear()); return; }
    return untrack(() => relicResult.start(() => loadRelicPlan(run.owned, run.market, Number.MAX_SAFE_INTEGER)));
  });
  $effect(() => {
    void calculationEpoch;
    const run = setInput(calcInputs);
    if (!run || guidanceUnavailable) { untrack(() => completeResult.clear()); return; }
    return untrack(() => completeResult.start(() => loadCompleteSets(run.owned, run.market), { keep: true }));
  });
  // Set rows are scored on their own with no reserve: the copies kept back
  // were already taken from their parts. A preset that offers no sets scores
  // Default's, to say whether that preset has picks.
  const setFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
  $effect(() => {
    void calculationEpoch;
    const { sets: owned, availability: available } = offeredSets === completeSets ? guidedSets : defaultSets;
    const market = inventory.market;
    if (!owned.size || !market) { untrack(() => setFacts.clear()); return; }
    const scoped = setMarket(market, owned);
    return untrack(() => setFacts.start(() => scoreInventoryNative(owned, scoped, 0, false, available)));
  });
  let setRecos = $derived(setResult.value.filter(reco => !(inventory.market?.set_to_parts?.[reco.set_slug]?.parts ?? []).some(part => unknownSlugs.has(part.slug))));


  // Available tags: every tag on a row surviving the OTHER filters
  // (price/owned/type/kept), with its live count. Empty chips still render so
  // the user can see what categories exist in their inventory.
  let availableTags = $derived.by(() => {
    if (!inventory.resolved.owned.size || !inventory.market) return [];
    return computeAvailableTags(new Map([...inventory.resolved.owned, ...guidedSets.sets]), inventory.market, filterState, adviceMap, guidedSets.availability, quantityUnknownKeys);
  });

  // Auto-derived options for the type dropdown: every category that has at
  // least one sellable item. Built off owned + market (not `results`), so it
  // doesn't shrink when the user narrows by min-price / min-owned.
  let availableTypes = $derived.by(() => {
    if (!inventory.resolved.owned.size || !inventory.market) return [];
    const set = new Set<string>();
    for (const rec of inventory.resolved.owned.values()) {
      if (lookup(inventory.market, rec.slug)) set.add(rec.type || 'Unknown');
    }
    return [...set].sort();
  });


  let totalPotential = $derived(
    results.reduce((s, r) => s + r.potential_plat, 0)
  );

  // Since-last-scan deltas for the Sell summary cells: "Sellable ▲12" means
  // twelve more rows under the current preset and filters.
  const previousScan = createPreviousScan({
    get owned() { return inventory.resolved.owned; },
    get previousOwned() { return inventory.previousOwned; },
    get market() { return inventory.market; },
    get holdings() { return holdings; },
    get previousHoldings() { return allocationMatches ? protection.state?.previous ?? null : null; },
    get estimated() { return estimatedGuidance; },
    get filterState() { return filterState; },
    get epoch() { return calculationEpoch; },
    get current() {
      return calculationsReady && setsSettled && setFacts.phase !== 'loading'
        ? { sellable: results.filter(row => row.sellable > 0).length, potential: totalPotential } : null;
    },
  }, services);
  let prevSummary = $derived(previousScan.summary);
  // Row-level "what changed": keys new since the last scan, keys gone, keys
  // whose count moved. `deltas` only covers keys present now (diffOwned walks
  // the current map), so removals come from the previous map directly.
  let sinceScan = $derived.by(() => {
    if (!inventory.previousOwned) return null;
    let added = 0, removed = 0, changed = 0;
    for (const [key, d] of inventory.deltas) {
      if (!inventory.previousOwned.has(key)) added += 1;
      else if (d !== 0) changed += 1;
    }
    for (const key of inventory.previousOwned.keys()) if (!inventory.resolved.owned.has(key)) removed += 1;
    return { added, removed, changed };
  });

  let emptyReason = $derived.by(() =>
    currentFacts.phase !== 'done' || (filterState.adviceOnly && advisorResult.phase !== 'done') ? null : computeEmptyReason(inventory.resolved.owned, inventory.market, filterState, results.length, filters.activePreset, adviceMap, guidedSets.availability, quantityUnknownKeys)
  );


  let voidTrader = $derived.by(() => {
    const b = inventory.market?.baro;
    if (!b) return null;
    return { ...b, location: baroLocation(b.location) };
  });

  // What Baro would take: the copies free to scrap, which the Ducats preset
  // shows too, and whether rules or listings hold the rest.
  const ducatResult = new DomainResult<{ count: number; total: number; heldBack: boolean; inSets: number } | null>(() => null);
  $effect(() => {
    if (getView() !== 'baro' || !knownOwned.size) { ducatResult.clear(); return; }
    const owned = knownOwned;
    const free = availableOwned;
    const whole = new Map([...setCopies].map(([key, count]) => [key, { ...free.get(key)!, count }]));
    const market = inventory.market;
    return ducatResult.start(async () => {
      const [value, all, inSets] = await Promise.all([services.baroValue([], market, free), services.baroValue([], market, owned), whole.size ? services.baroValue([], market, whole) : null]);
      return { count: value.fodderItems ?? 0, total: value.fodderDucats ?? 0, heldBack: (all.fodderItems ?? 0) > (value.fodderItems ?? 0), inSets: inSets?.fodderItems ?? 0 };
    });
  });
  let ducatStats = $derived(ducatResult.value);

  let showBaroCard = $derived(voidTrader != null);

  let baroState = $derived(voidTrader ? baroPhase(voidTrader.activation, voidTrader.expiry, getNow()) : null);
  // Ticks each minute and on focus (see the onMount below). Anything that shows
  // time left reads this: `Date.now()` inside a `$derived` is not tracked.
  type ListedRow = { key?: string; slug: string; subtype?: string | null; rank?: number | null; set?: unknown };
  function countedFor(row: ListedRow): number | null {
    if (!holdings) return null;
    // Holdings name only the set orders they counted, so a set they do not
    // name is unlisted when they counted any row's listings at all.
    if (row.set) return protection.state?.own_sets?.[row.slug] ?? (Object.values(holdings).some((held) => held.own_listed != null) ? 0 : null);
    return holdings[row.key ?? `${row.slug}|${row.subtype ?? ''}${row.rank ? `|${row.rank}` : ''}`]?.own_listed ?? null;
  }
  return { clear,
    get voidTrader() { return voidTrader; },
    get ducatStats() { return ducatStats; },
    get showBaroCard() { return showBaroCard; },
    get baroState() { return baroState; },

    get allocationMatches() { return allocationMatches; },
    get quantityUnknownKeys() { return quantityUnknownKeys; },
    get unknownSlugs() { return unknownSlugs; },
    get guidanceUnavailable() { return guidanceUnavailable; },
    get eligibilityInputs() { return eligibilityInputs; },
    get listingBlockReason() { return listingBlockReason; },
    get listingQuantitiesKnown() { return listingQuantitiesKnown; },
    get estimatedGuidance() { return estimatedGuidance; },
    get listingActionLabel() { return listingActionLabel; },
    get listingAction() { return listingAction; },
    /** Each part's listable copies before any set takes them. Trade Session
     *  reads these: it shares each part between its set and itself, where Sell
     *  has already moved a winning set's copies out of its parts. */
    get availability() { return availability; },
    get guidanceAvailability() { return guidanceAvailability; },
    get guidanceOwned() { return guidanceOwned; },
    get availableOwned() { return availableOwned; },
    /** Copies on the row's own open order, read with its free copies; 0 when
     *  holdings do not describe the current inventory. A set row is no scan
     *  row: its order's copies come from holdings' own set orders. */
    listedFor(row: ListedRow) { return countedFor(row) ?? 0; },
    /** The same, but null where holdings could not count the row's listings. */
    countedFor,
    get results() { return results; },
    get sort() { return sort; },
    set sort(value: TableSort) { sort = value; },
    get tableView() { return tableView; },
    set tableView(value: typeof tableView) { tableView = value; },
    get visibleColumns() { return visibleColumns; },
    get presetSort() { return presetSort; },
    get sparesOnly() { return sparesOnly; },
    get filterState() { return filterState; },
    /** Why advice has no price history behind it, for the notice above the views it ranks. */
    get historyNote() { return historyState === 'current' ? null : historyState; },
    reloadHistory: () => { historyEpoch += 1; },
    get calculationEpoch() { return calculationEpoch; },
    set calculationEpoch(value: typeof calculationEpoch) { calculationEpoch = value; },
    get adviceMap() { return adviceMap; },
    get currentFacts() { return currentFacts; },
    get calculationError() { return calculationError; },
    get calculationPending() { return calculationPending; },
    get calculationsReady() { return calculationsReady; },
    /** Top picks wait for the first advice as well as the scores. */
    get picksPending() { return picksPending; },
    get listableRows() { return listableRows; },
    get setRecos() { return setRecos; },
    get completeSets() { return completeSets; },
    get completeResult() { return completeResult; },
    get noPicks() { return noPicks; },
    get heldSetsError() { return heldSets.error; },
    /** Why Set picks is empty; null until that is known. */
    get noSets(): 'scan' | 'unknown' | 'held' | 'none' | null {
      if (!inventory.resolved.owned.size) return 'scan';
      // A part whose copies are not known took its set off the list, or the
      // check for held parts failed: neither says the player owns too little.
      if (!knownOwned.size || setResult.value.length || heldSets.phase === 'error') return 'unknown';
      if (heldSets.phase === 'loading') return null;
      return heldSets.value ? 'held' : 'none';
    },
    get availableTags() { return availableTags; },
    get availableTypes() { return availableTypes; },
    get totalPotential() { return totalPotential; },
    get sellableCount() { return sellableCount; },
    get prevSummary() { return prevSummary; },
    get sinceScan() { return sinceScan; },
    get emptyReason() { return emptyReason; },
    get advisorResult() { return advisorResult; },
    get defaultFacts() { return defaultFacts; },
    /** Facts for Trade Session: scored on `availability`, before any set takes its parts. */
    get sessionFacts() { return sessionFacts; },
    get spareFacts() { return spareFacts; },
    get setResult() { return setResult; },
    get relicResult() { return relicResult; },
  };
}
