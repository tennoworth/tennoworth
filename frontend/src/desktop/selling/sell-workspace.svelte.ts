import { untrack } from 'svelte';
import { sellableQty } from '../../domain/sell-priority';
import { listingBlockReason as listingEligibilityBlockReason, listingActionLabel as listingEligibilityActionLabel, listingAction as listingEligibilityAction } from './eligibility';
import { t } from '../../i18n/i18n.svelte';
import { advisorInput, relicInput, scoreInput, setInput, type CalcInputs } from './calc-inputs';
import type { InventoryController } from '../inventory/controller.svelte';
import type { ProtectionController } from './protection.svelte';
import { ownListed } from './protection.svelte';
import type { ListingController } from './controller.svelte';
import type { FilterController, View } from './filters.svelte';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { DesktopServices } from '../../contracts/services';
import type { SellRow, TableSort } from '../../contracts/selling';
import { stagedRows, type TableView } from './staging';
import type { OwnedRecord } from '../../contracts/data';
import type { CompleteSet, RelicPlanEntry, SetReco, Verdict, ScoredInventoryFact } from '../../contracts/generated/domain';
import { withSets } from './set-rows';
import type { History } from '../../domain/history';
import { DomainResult } from './domain-result.svelte';
import { computeResults as computeFilteredResults, computeAvailableTags, computeEmptyReason, type FilterState } from '../../domain/filter-engine';
import { PRESETS, presetStillMatches } from '../../domain/presets';
import { baroPhase } from '../../domain/baro-board';
import { baroLocation } from '../../ui/format';
import { allocationId, lookup, pricedVariant, shareBySlug } from '../../domain/market';

export function createSellWorkspace({ inventory, filters, protection, listing, transport, services, getView, getNow }: { inventory: InventoryController; filters: FilterController; protection: ProtectionController; listing: ListingController; transport: DesktopCapabilities; services: Pick<DesktopServices, 'scoreInventoryNative' | 'evaluateAdvisor' | 'setRecos' | 'completeSets' | 'relicPlan' | 'baroValue'>; getView: () => View; getNow: () => number }) {
  const { scoreInventoryNative, evaluateAdvisor, setRecos: loadSetRecos, completeSets: loadCompleteSets, relicPlan: loadRelicPlan } = services;
  // A ranked row is supported only at the rank the snapshot prices; the ranks
  // in between have no market figures of their own.
  let supportedOwned = $derived(new Map([...inventory.resolved.owned].filter(([, row]) => (!row.subtype || pricedVariant(inventory.market?.items[row.slug], row.subtype)) && !row.slug.endsWith('_set') && !row.slug.endsWith('_relic') && inventory.market?.items[row.slug]
    && (row.rank == null || inventory.market.items[row.slug]?.ranked?.rank === row.rank))));
  let allocationMatches = $derived(protection.matchesInventory(inventory.resolved.owned, inventory.nativeSnapshotId));
  const allocation = (id: string) => {
    const [slug, , rank] = id.split('|');
    return rank === undefined ? protection.state?.items[id] : protection.state?.ranked?.[slug!]?.[rank];
  };
  // Allocation ids (see allocationId) whose quantity could not be placed.
  let unknownSlugs = $derived(new Set([...supportedOwned.values()].map(allocationId).filter(id => !allocationMatches || allocation(id)?.estimated == null)));
  let guidanceUnavailable = $derived(supportedOwned.size > 0 && unknownSlugs.size === supportedOwned.size);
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
    availableQuantities: Object.fromEntries([...supportedOwned.values()].map(allocationId).map(id => [id, allocation(id)?.available])),
    supportedSlugs: [...supportedOwned.values()].map(allocationId),
    // An allocation computed against a different inventory places nothing, so
    // every item reads as unknown.
    known: allocationMatches ? [...supportedOwned.values()].map(allocationId).filter(id => allocation(id)?.estimated != null) : [],
  });
  let listingBlockReason = $derived(listingEligibilityBlockReason(eligibilityInputs));
  let listingQuantitiesKnown = $derived(!listingBlockReason);
  let estimatedGuidance = $derived(!listingQuantitiesKnown);
  let listingActionLabel = $derived(listingEligibilityActionLabel(eligibilityInputs));
  let listingAction = $derived(listingEligibilityAction(eligibilityInputs));
  // The allocation counts copies per item, and a fish's sizes are rows of
  // their own, so the sizes share their item's copies.
  // Ranked copies keep none back but the ones in use.
  const wanted = (row: OwnedRecord) => row.rank != null ? sellableQty(row.count, 0, row.in_use ?? row.count) : sellableQty(row.count, filters.reserveCopies, row.leveled ?? 0);
  let availability = $derived(shareBySlug(inventory.resolved.owned,
    (row, key) => listingQuantitiesKnown && supportedOwned.has(key) ? wanted(row) : 0,
    (id) => allocation(id)?.available ?? 0));
  let guidanceAvailability = $derived(shareBySlug(inventory.resolved.owned,
    (row, key) => supportedOwned.has(key) && !unknownSlugs.has(allocationId(row)) ? wanted(row) : 0,
    (id) => (estimatedGuidance ? allocation(id)?.estimated : allocation(id)?.available) ?? 0));
  let guidanceOwned = $derived(new Map([...inventory.resolved.owned].filter(([, row]) => !unknownSlugs.has(allocationId(row)))));
  let availableOwned = $derived(new Map([...guidanceOwned].map(([key, row]) => [key, { ...row, count: guidanceAvailability.get(key) ?? 0, leveled: 0 }])));
  // Complete sets are judged on the copies that may be sold. A set that sells
  // better than its parts becomes a row of its own and takes its copies from
  // its parts; one that does not shows only in the Sets view. Spares mode is
  // about spare copies of items, so sets stay out of it.
  const completeResult = new DomainResult<CompleteSet[]>(() => []);
  let completeSets = $derived(completeResult.value.filter(set => !set.parts.some(part => unknownSlugs.has(part.slug))));
  let showLosingSets = $derived(filters.activePreset === 'sets');
  // Scoring sees only the sets that win, so opening the Sets view (which adds
  // the losing ones, with nothing to sell) does not rescore the inventory.
  let scoredSets = $derived(withSets(PRESETS[filters.activePreset ?? '']?.sparesOnly ? [] : completeSets, availableOwned, guidanceAvailability, false));
  let guidedSets = $derived(withSets(PRESETS[filters.activePreset ?? '']?.sparesOnly ? [] : completeSets, availableOwned, guidanceAvailability, showLosingSets));
  let sellOwned = $derived(new Map([...guidanceOwned, ...guidedSets.sets]));

  let results = $state<SellRow[]>([]);
  // The Sell table's column order. Native returns `results` already in it, so
  // the table shows them and "List on WFM" stages them in one order.
  let sort = $state<TableSort>({ key: 'sell_score', dir: -1 });
  // The Sell table pushes the rows its name filter and badge chips leave up
  // here so the "List on WFM" CTA stages only what the user can see, not the
  // unfiltered preset results.
  let tableView = $state<TableView>({ rows: [], active: false });

  let visibleColumns = $derived<string[] | null>(filters.columnChoice[filters.columnKey] ?? (filters.activePreset ? PRESETS[filters.activePreset]?.columns ?? null : null));
  // A preset's optional default sort, handed to ResultsTable. Stable object
  // identity per preset → switching presets re-applies it; header clicks don't.
  // Spread a fresh object so the derived's identity changes whenever it
  // recomputes - re-selecting a preset then re-applies its sort.
  let presetSort = $derived.by(() => {
    const sort = filters.activePreset ? PRESETS[filters.activePreset]?.defaultSort : null;
    return sort ? { ...sort } : null;
  });
  // The filter cascade's inputs, bundled for domain/filter-engine.ts - the
  // hand-set sliders/chips plus whatever the active preset restricts
  // (vault-only, ducats-only, min-volume, min-median).
  // Tradeable copies per slug|refinement from the latest scan - the My orders
  // panel's "you list ×5 but own 2" / "not owned" checks. Null without a scan
  // so those checks stay silent rather than calling every listing a ghost.
  let ownedQtyForOrders = $derived.by((): Map<string, number> | null => {
    if (!inventory.resolved.owned.size) return null;
    const m = new Map<string, number>();
    for (const rec of inventory.resolved.owned.values()) {
      if (rec.rank != null) continue;
      m.set(`${rec.slug}|${rec.subtype ?? ''}`, Math.max(0, rec.count - (rec.leveled ?? 0)));
    }
    return m;
  });

  let sparesOnly = $derived(!!PRESETS[filters.activePreset ?? '']?.sparesOnly);
  let filterState = $derived<FilterState>({
    minPrice: filters.minPrice, minOwned: filters.minOwned, typeFilter: filters.typeFilter, hideAtLvl: filters.hideAtLvl, activeTags: filters.activeTags,
    vaultOnly: !!PRESETS[filters.activePreset ?? '']?.vaultOnly,
    ducatsOnly: !!PRESETS[filters.activePreset ?? '']?.ducatsOnly,
    minVol: PRESETS[filters.activePreset ?? '']?.minVol ?? 0,
    minMedian: PRESETS[filters.activePreset ?? '']?.minMedian ?? 0,
    typesAny: PRESETS[filters.activePreset ?? '']?.typesAny ?? [],
    sparesOnly,
    adviceOnly: !!PRESETS[filters.activePreset ?? '']?.adviceOnly,
  });

  // ---- Hold-or-sell advisor inputs ----
  // The year-long history loads once, on demand, the first time a surface
  // that uses advice opens (the Hold/Sell preset or the Set picks view) -
  // same lazy pattern as the market browser's 1-year toggle. Verdicts
  // degrade gracefully to the calendar-only rules until it lands.
  const historyResult = new DomainResult<History | null>(() => null);
  let advisorHistory = $derived(historyResult.value);
  // The per-calculation gates live in features/selling/calc-inputs so they can be
  // tested without mounting this component. The effects below supply the inputs
  // and the recompute epoch; the policies decide whether there is anything to run.
  // Getters, not a $derived object: each effect then depends only on the fields
  // its policy reads. One derived object made every calculation restart when any
  // input changed, so toggling "spares only" blanked the default scoring.
  const calcInputs: CalcInputs = {
    get owned() { return inventory.resolved.owned; },
    get previousOwned() { return inventory.previousOwned; },
    get availableOwned() { return availableOwned; },
    get market() { return inventory.market; },
    get reserve() { return filters.reserveCopies; },
    get available() { return scoredSets.availability; },
    get sparesOnly() { return sparesOnly; },
    get advisorHistory() { return advisorHistory; },
  };

  $effect(() => {
    const wanted = filters.activePreset === 'holdsell' || getView() === 'sets';
    if (!wanted || untrack(() => historyResult.phase === 'done')) return;
    return untrack(() => historyResult.start(() => transport.loadHistory()));
  });
  let calculationEpoch = $state(0);
  const advisorResult = new DomainResult<Map<string, Verdict>>(() => new Map());
  $effect(() => {
    void calculationEpoch;
    const run = advisorInput(calcInputs);
    if (!run) {
      untrack(() => advisorResult.clear());
      return;
    }
    return untrack(() => advisorResult.start(async () => new Map(Object.entries(await evaluateAdvisor({ slugs: run.slugs, market: run.market, history: run.history, now_ms: Date.now() })))));
  });
  let adviceMap = $derived(advisorResult.value);

  $effect(() => {
    // Depend ONLY on the filter primitives that define a preset (the void reads
    // below). Read/write activePreset inside untrack() so nulling the selection
    // when the user hand-edits a filter can't re-trigger this effect - the old
    // version read AND wrote activePreset in the same body, which re-fired it
    // (flagged in the audit).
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
    for (const result of [defaultFacts, spareFacts, previousFacts, sessionFacts, advisorResult, setResult, completeResult, setFacts, relicResult]) result.clear();
  }

  let setsSettled = $derived(completeResult.phase === 'done' || completeResult.phase === 'error' || !!PRESETS[filters.activePreset ?? '']?.sparesOnly || guidanceUnavailable || !setInput(calcInputs));
  const defaultFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
  const spareFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
  const previousFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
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
  $effect(() => {
    void calculationEpoch;
    const run = scoreInput(calcInputs, 'previous');
    if (!run) { untrack(() => previousFacts.clear()); return; }
    return untrack(() => previousFacts.start(() => scoreInventoryNative(run.owned, run.market, run.reserve, run.sparesOnly)));
  });
  let currentFacts = $derived(sparesOnly ? spareFacts : defaultFacts);
  // Trade Session lets a set compete with its own parts, so it scores the
  // parts on their copies from before Sell's winning sets take them: Sell's
  // facts leave every part of a winning set at 0, and the set dropped out.
  // Scored only while the session is open.
  const sessionFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
  $effect(() => {
    void calculationEpoch;
    const run = getView() === 'session' ? scoreInput(calcInputs, 'default') : null;
    if (!run) { untrack(() => sessionFacts.clear()); return; }
    const available = availability;
    return untrack(() => sessionFacts.start(() => scoreInventoryNative(run.owned, run.market, run.reserve, false, available)));
  });




  let calculationError = $derived((guidanceUnavailable ? t('listing.calculationBlocked') : null) ?? currentFacts.error ?? (filterState.adviceOnly ? advisorResult.error : null));
  let calculationPending = $derived(inventory.resolved.owned.size > 0 && !!inventory.market &&
    ((!protection.state && protection.loading) || currentFacts.phase === 'idle' || currentFacts.phase === 'loading' || (filterState.adviceOnly && advisorResult.phase === 'loading')));
  let calculationsReady = $derived(!calculationPending && !calculationError && currentFacts.phase === 'done');
  // The rows the bulk "List on WFM" action stages (desktop/selling/staging.ts).
  let listableRows = $derived(!calculationsReady || estimatedGuidance ? [] : stagedRows(results, tableView));
  $effect(() => {
    const facts = guidedSets.sets.size ? new Map([...currentFacts.value, ...setFacts.value]) : currentFacts.value;
    results = computeFilteredResults(sellOwned, inventory.market, filterState, facts, adviceMap, guidedSets.availability, sort, inventory.deltas).map(row => {
      const set = guidedSets.info.get(row.slug);
      const inSets = guidedSets.inSets.get(row.key ?? row.slug);
      return set ? { ...row, set } : inSets ? { ...row, in_sets: inSets } : row;
    });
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
    return untrack(() => completeResult.start(() => loadCompleteSets(run.owned, run.market)));
  });
  // Set rows are scored on their own with no reserve: the copies kept back
  // were already taken from their parts.
  const setFacts = new DomainResult<Map<string, ScoredInventoryFact>>(() => new Map());
  $effect(() => {
    void calculationEpoch;
    const owned = guidedSets.sets;
    const market = inventory.market;
    if (!owned.size || !market) { untrack(() => setFacts.clear()); return; }
    const available = guidedSets.availability;
    // Only the sets being scored, not the snapshot's whole recipe book.
    const pick = <T,>(source: Record<string, T> | null | undefined) => Object.fromEntries([...owned.values()].flatMap(rec => source?.[rec.slug] ? [[rec.slug, source[rec.slug]]] : []));
    const scoped = { ...market, set_to_parts: pick(market.set_to_parts), usage: pick(market.usage) };
    return untrack(() => setFacts.start(() => scoreInventoryNative(owned, scoped, 0, false, available)));
  });
  let setRecos = $derived(setResult.value.filter(reco => !(inventory.market?.set_to_parts?.[reco.set_slug]?.parts ?? []).some(part => unknownSlugs.has(part.slug))));


  // Available tags = every tag that appears on a row surviving the OTHER
  // filters (price/owned/type/kept), with its live count. Empty chips
  // (count 0) are still rendered (strikethrough) so the user can see what
  // categories exist in their inventory rather than wondering where they
  // went. Sorted by count desc, then alphabetical.
  let availableTags = $derived.by(() => {
    if (!inventory.resolved.owned.size || !inventory.market) return [];
    return computeAvailableTags(new Map([...inventory.resolved.owned, ...guidedSets.sets]), inventory.market, filterState, adviceMap);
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


  // Total theoretical plat across visible results - for the stats strip.
  let totalPotential = $derived(
    results.reduce((s, r) => s + r.potential_plat, 0)
  );

  // Since-last-scan deltas for the Sell summary cells. The previous snapshot is
  // pushed through the SAME filter cascade as the live one, so "Sellable ▲12"
  // means twelve more rows under the current preset/filters - not a different
  // definition of sellable. One extra computeResults per filter change; the
  // cascade costs ~0.1 ms on a 2k-item inventory (measured 2026-08-01).
  let prevSummary = $derived.by(() => {
    if (!inventory.previousOwned || !inventory.market || previousFacts.phase !== 'done' || currentFacts.phase !== 'done') return null;
    const rows = computeFilteredResults(inventory.previousOwned, inventory.market, filterState, previousFacts.value);
    return {
      owned: inventory.previousOwned.size,
      sellable: rows.filter((r) => r.sellable > 0).length,
      potential: rows.reduce((s, r) => s + r.potential_plat, 0),
    };
  });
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

  // Friendly diagnosis of WHY the table is empty so we don't just shrug.
  let emptyReason = $derived.by(() =>
    currentFacts.phase !== 'done' || (filterState.adviceOnly && advisorResult.phase !== 'done') ? null : computeEmptyReason(inventory.resolved.owned, inventory.market, filterState, results.length, filters.activePreset, adviceMap)
  );


  let voidTrader = $derived.by(() => {
    const b = inventory.market?.baro;
    if (!b) return null;
    return { ...b, location: baroLocation(b.location) };
  });

  const ducatResult = new DomainResult<import('../../contracts/generated/domain').BaroValue | null>(() => null);
  $effect(() => {
    if (getView() !== 'baro') { ducatResult.clear(); return; }
    const owned = inventory.resolved.owned;
    const market = inventory.market;
    return ducatResult.start(() => services.baroValue([], market, owned));
  });
  let ducatStats = $derived(ducatResult.value ? { count: ducatResult.value.fodderItems ?? 0, total: ducatResult.value.fodderDucats ?? 0 } : null);

  let showBaroCard = $derived(voidTrader != null);

  let baroState = $derived(voidTrader ? baroPhase(voidTrader.activation, voidTrader.expiry, getNow()) : null);
  // Ticks each minute and on focus (see the onMount below). Anything that shows
  // time left reads this: `Date.now()` inside a `$derived` is not tracked.

  return { clear,
    get voidTrader() { return voidTrader; },
    get ducatStats() { return ducatStats; },
    get showBaroCard() { return showBaroCard; },
    get baroState() { return baroState; },

    get supportedOwned() { return supportedOwned; },
    get allocationMatches() { return allocationMatches; },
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
    /** Copies on this item's own open order, from the same orders read as its
     *  available count; 0 when the allocation is not the current inventory's. */
    listedFor(row: { slug: string; rank?: number | null; variant?: string | null }) { return allocationMatches ? ownListed(protection.state, row) : 0; },
    get results() { return results; },
    get sort() { return sort; },
    set sort(value: TableSort) { sort = value; },
    get tableView() { return tableView; },
    set tableView(value: typeof tableView) { tableView = value; },
    get visibleColumns() { return visibleColumns; },
    get presetSort() { return presetSort; },
    get ownedQtyForOrders() { return ownedQtyForOrders; },
    get sparesOnly() { return sparesOnly; },
    get filterState() { return filterState; },
    get advisorHistory() { return advisorHistory; },
    get calculationEpoch() { return calculationEpoch; },
    set calculationEpoch(value: typeof calculationEpoch) { calculationEpoch = value; },
    get adviceMap() { return adviceMap; },
    get currentFacts() { return currentFacts; },
    get calculationError() { return calculationError; },
    get calculationPending() { return calculationPending; },
    get calculationsReady() { return calculationsReady; },
    get listableRows() { return listableRows; },
    get setRecos() { return setRecos; },
    get availableTags() { return availableTags; },
    get availableTypes() { return availableTypes; },
    get totalPotential() { return totalPotential; },
    get prevSummary() { return prevSummary; },
    get sinceScan() { return sinceScan; },
    get emptyReason() { return emptyReason; },
    get historyResult() { return historyResult; },
    get advisorResult() { return advisorResult; },
    get defaultFacts() { return defaultFacts; },
    /** Facts for Trade Session: scored on `availability`, before any set takes its parts. */
    get sessionFacts() { return sessionFacts; },
    get spareFacts() { return spareFacts; },
    get previousFacts() { return previousFacts; },
    get setResult() { return setResult; },
    get relicResult() { return relicResult; },
  };
}
