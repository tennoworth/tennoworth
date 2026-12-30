<script lang="ts">
  import ResultsTable from './ResultsTable.svelte';
  import SlowToSell from '../../ui/SlowToSell.svelte';
  import Select from '../../ui/Select.svelte';
  import { tierText } from '../../ui/format';
  import { HIDE_RANKED_OFF, PRESET_NAMES, type PresetName } from '../../domain/presets';
  import { MAX_PLAN_ITEMS } from '../../domain/limits';
  import type { NoPicks } from './sell-workspace.svelte';
  import { offeredCopies, selectPicks, MIN_PICK_SCORE, MIN_PICK_VOL } from '../../domain/sell-priority';


  import type { Snippet } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import type { ProtectionState } from '../../contracts/protection';
  import type { Market, OwnedRecord, TradeAllowance } from '../../contracts/data';
  import type { PriceRule } from '../../domain/price-rule';
  import { listingPrice } from './listing-price';
  import { listingTrades, splitByTrades } from '../../domain/trade-session';
  import type { ListingCandidate } from '../../contracts/listing';
  import type { EmptyReason } from '../../domain/filter-engine';
  import type { SellRow, TableSort } from '../../contracts/selling';
  import { pickReason } from './pick-reason';
  import type { ListingReceipt, ListingReceipts } from './receipts.svelte';
  import type { HiddenListings } from '../orders/hidden-listings.svelte';
  import HiddenListingsNotice from './HiddenListingsNotice.svelte';
  import { untrack } from 'svelte';
  import { busy, focusLater, roving } from '../../ui/keyboard-actions';
  import { TAG_GROUPS, tagGroup, topTags, type TagGroup } from '../../domain/tag-groups';
  import { tagLabel, tagMatches } from './tag-labels';
  import Rich from '../../ui/Rich.svelte';
  import Missing from '../../ui/Missing.svelte';
  import { shimmer } from '../../ui/shimmer';
  import { steadyNumber } from '../../ui/steady-number';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import { weekendNudge } from '../../domain/weekend';
  import type { MessageKey } from '../../i18n/en';
  import { typeLabelKey } from './item-types';
  interface Props {
    minPrice: number; minOwned: number; typeFilter: string; hideAtLvl: number;
    activeTags: Set<string>; tableView: { rows: SellRow[]; active: boolean }; sort: TableSort;
    resolved: { owned: Map<string, OwnedRecord>; unresolved: Record<string, number> };
    allocation?: ProtectionState | null;
    results: SellRow[]; deltas: Map<string, number>; totalPotential: number;
    /** Every sellable item, before this view's filters: the sidebar's count. */
    allSellable?: number | null;
    prevSummary?: { owned: number; sellable: number; potential: number } | null;
    sinceScan?: { added: number; changed: number; removed: number } | null;
    ordersSummary?: { live: number; issues: number } | null;
    marketFreshness: 'unknown' | 'fresh' | 'aging' | 'stale';
    marketStaleness: string | null; marketLoadError: string | null;
    /** Loads the price snapshot again after it failed; busy while it runs. */
    onreloadmarket?: () => void; marketReloading?: boolean;
    listableRows: SellRow[]; availableTags: Array<[string, number]>; availableTypes: string[];
    visibleColumns: string[] | null; presetSort: TableSort | null;
    columnsCustomized?: boolean; oncolumnschange?: (columns: string[] | null) => void;
    emptyReason: EmptyReason | null; activePreset: PresetName | null; keepsNothing: boolean;
    filtersOpen: boolean; sellOnboardingDismissed: boolean;
    keepCopiesNudgeDismissed: boolean;
    /** What this session listed, so a listed pick says so in its own row. */
    receipts?: ListingReceipts;
    onmakevisible?: (receipt: ListingReceipt) => Promise<void>;
    /** Listings buyers cannot see yet, which the player has not kept hidden. */
    hidden?: HiddenListings;
    /** Opens My orders on the hidden listings. */
    onopenhidden?: () => void;
    onopenorders?: () => void;
    applyPreset(name: PresetName): void;
    toggleFiltersOpen(event: Event): void;
    dismissSellOnboarding(): void; dismissKeepCopiesNudge(): void;
    openListingFlow(rows?: ListingCandidate | ListingCandidate[]): void;
    /** Opens the Keep editor. */
    onkeep?: () => void;
    /** Opens the Keep editor with 1 copy of every item filled in, unsaved. */
    onsuggestkeep?: () => void;
    /** Why no pick shows, when none does. */
    noPicks?: NoPicks;
    pendingBanner: Snippet;
    // The keep-rules strip: rendered under the view title, after stale-data notices.
    keep?: Snippet;
    calculationPending?: boolean;
    /** Top picks are still being ranked, though the table may be ready. */
    picksPending?: boolean;
    calculationError?: string | null;
    calculationErrorShown?: boolean;
    estimatedGuidance?: boolean;
    canList?: boolean;
    /** Why listing is off, said on each pick's List; `account` when signing in or unlocking clears it. */
    listBlock?: { reason: string; account: 'signed-out' | 'locked' | null } | null;
    /** The warframe.market session, which decides what the trades line asks for. */
    wfmState?: 'signed-out' | 'locked' | 'unlocked' | null;
    unavailableCount?: number;
    listingActionLabel?: string;
    oncheckListings?: () => void;
    onretryCalculation?: () => void;
    /** Today's trades left, from the last scan; null while unknown. */
    tradeAllowance?: TradeAllowance | null;
    /** Items warframe.market trades in bulk (up to six per trade); null while
     *  unknown (warframe.market locked), so trade counts are ranges. */
    bulkSlugs?: ReadonlySet<string> | null;
    /** Copies on each row's own open order, which its listing replaces, so
     *  a pick is priced for the copies the review sends. */
    liveListed?: (row: SellRow) => number;
    /** Copies listed for a row, for its Own cell. */
    listedCopies?: (row: { key?: string; slug: string; subtype?: string | null; rank?: number | null; set?: unknown }) => number;
    /** For quoting a pick at the price its listing starts at. */
    priceRule?: PriceRule | null;
    market?: Market | null;
  }

  let {
    minPrice = $bindable(),
    minOwned = $bindable(),
    typeFilter = $bindable(),
    hideAtLvl = $bindable(),
    activeTags = $bindable(),
    tableView = $bindable(),
    sort = $bindable(),

    resolved, results, deltas, totalPotential, allSellable = null, allocation = null,
    prevSummary = null, sinceScan = null, ordersSummary = null,
    marketFreshness, marketStaleness, marketLoadError, onreloadmarket, marketReloading = false,
    listableRows, availableTags, availableTypes,
    visibleColumns, presetSort, emptyReason, columnsCustomized = false, oncolumnschange,
    activePreset, keepsNothing, filtersOpen,
    sellOnboardingDismissed, keepCopiesNudgeDismissed,

    applyPreset, toggleFiltersOpen, 
    dismissSellOnboarding, dismissKeepCopiesNudge,
    openListingFlow, onkeep, onsuggestkeep, noPicks = 'none', receipts, onmakevisible, onopenorders, hidden, onopenhidden = () => {},
    pendingBanner, keep, estimatedGuidance = false, canList = true, listBlock = null, wfmState = null, unavailableCount = 0, listingActionLabel, oncheckListings, calculationPending = false, picksPending = calculationPending, calculationError = null, onretryCalculation, calculationErrorShown = false,
  tradeAllowance = null, bulkSlugs = null, liveListed = () => 0, listedCopies, priceRule = null, market = null,
  }: Props = $props();

  // Was inline in the template, so it re-filtered the whole results array on
  // EVERY render of this pane - including every keystroke in the name filter,
  // which cannot change the answer. $derived recomputes only when results does.
  let calculationReady = $derived(!calculationPending && !calculationError);
  let sellableCount = $derived(results.filter((r) => r.sellable > 0).length);
  // With no row's copies known, a count or value of 0 would be a guess.
  let quantitiesUnknown = $derived(results.length > 0 && results.every((r) => r.quantity_unknown));

  // Since-last-scan deltas for the summary cells. prevSummary is the previous
  // snapshot pushed through the same filter cascade, so each Δ is in the cell's
  // own units. Null (no previous scan this session) hides them.
  let ownedDelta = $derived(prevSummary ? resolved.owned.size - prevSummary.owned : null);
  let sellableDelta = $derived(prevSummary ? sellableCount - prevSummary.sellable : null);
  let potentialDelta = $derived(prevSummary ? Math.round(totalPotential - prevSummary.potential) : null);
  function fmtDelta(d: number | null, unit = '') {
    if (d == null || d === 0) return null;
    const n = Math.abs(d).toLocaleString(formatLocale(), { maximumFractionDigits: 0 });
    return `${d > 0 ? '▲' : '▼'}${n}${unit}`;
  }
  // "Changes only" is session-only: it is a glance, not a preference, and it
  // means nothing after a reload (no deltas then).
  let changesOnly = $state(false);
  let tableRows = $derived(
    changesOnly ? results.filter((r) => (deltas.get(r.key ?? r.slug) ?? 0) !== 0) : results,
  );

  // The batch is the first MAX_PLAN_ITEMS listable rows (relics and rows with
  // no spare copies are not listable). The label stays count-free: the table
  // has no row selection, so a number there would read as a fixed batch size.
  let stagedCount = $derived(Math.min(listableRows.length, MAX_PLAN_ITEMS));
  let listTitle = $derived(t(tableView.active ? 'sell.listTitleView' : 'sell.listTitleTop', { count: stagedCount }));

  const typeLabel = (type: string) => {
    const key = typeLabelKey(type);
    return key ? t(key) : type;
  };
  // Alphabetical by the name shown, in the player's language; All stays first.
  let typeOptions = $derived([
    { value: 'all', label: t('sell.allTypes') },
    ...availableTypes
      .map((type) => ({ value: type, label: typeLabel(type) }))
      .sort((a, b) => a.label.localeCompare(b.label, formatLocale())),
  ]);
  // Preset names and hints come from the catalog by preset name; a preset
  // without catalog text fails the type check.
  const PRESET_TEXT: Record<PresetName, [MessageKey, MessageKey]> = {
    default: ['sell.preset.default', 'sell.preset.default.hint'],
    spares: ['sell.preset.spares', 'sell.preset.spares.hint'],
    ducats: ['sell.preset.ducats', 'sell.preset.ducats.hint'],
    trending: ['sell.preset.trending', 'sell.preset.trending.hint'],
    sets: ['sell.preset.sets', 'sell.preset.sets.hint'],
    holdsell: ['sell.preset.holdsell', 'sell.preset.holdsell.hint'],
    vault: ['sell.preset.vault', 'sell.preset.vault.hint'],
  };
  const presetLabel = (name: PresetName) => t(PRESET_TEXT[name][0]);
  const presetHint = (name: PresetName) => t(PRESET_TEXT[name][1]);

  function toggleTag(tag: string) {
    const next = new Set(activeTags);
    if (next.has(tag)) next.delete(tag); else next.add(tag);
    activeTags = next;
  }

  // A big inventory carries ~150 tags, most naming one Warframe or weapon. One
  // line keeps the broadest types and slots plus whatever is switched on; the
  // rest wait, grouped, behind "+ more".
  const GROUP_LABEL: Record<TagGroup, MessageKey> = {
    type: 'sell.tagGroup.type', slot: 'sell.tagGroup.slot', rarity: 'sell.tagGroup.rarity',
    era: 'sell.tagGroup.era', companion: 'sell.tagGroup.companion', name: 'sell.tagGroup.name',
  };
  let tagsOpen = $state(false);
  let tagQuery = $state('');
  // Opening the list moves focus into its box; one light pass shows where.
  let narrowFocused = $state(false);
  let narrowPulse = $state(0);
  let topTagSet = $derived(new Set(topTags(availableTags)));
  // While the list is open nothing moves under the pointer: a tag picked there
  // stays where it is, and joins the line once the list closes.
  let lineWhileOpen = $state<ReadonlySet<string>>(new Set());
  let shownTags = $derived(availableTags.filter(([tag]) => topTagSet.has(tag) || (tagsOpen ? lineWhileOpen : activeTags).has(tag)));
  let moreTags = $derived(availableTags.filter(([tag]) => !topTagSet.has(tag)));
  function setTagsOpen(open: boolean) {
    lineWhileOpen = new Set(activeTags);
    tagsOpen = open;
  }
  let tagGroups = $derived(TAG_GROUPS
    .map((group) => ({ group, tags: moreTags.filter(([tag]) => tagGroup(tag) === group && tagMatches(tag, tagQuery)) }))
    .filter(({ tags }) => tags.length > 0));

  // Top picks are built from `results`, so a sort click never changes them and
  // the table's own name search and badge chips do not narrow them; the filter
  // rail and the active preset do.
  let allPicks = $derived.by(() => selectPicks(results));
  // Snooze is session-only: a dismissed pick reappears on reload.
  let snoozedPicks = $state(new Set<string>());
  // A pick hidden here keeps its slot as an Undo receipt until the pick set
  // itself changes (a new scan or scope), so the next List never moves under
  // the pointer. Keyed on the picks' identities, not the array: background
  // recalculation rebuilds the array without changing what is picked.
  let receiptKeys = $state(new Set<string>());
  // Sorted, so two picks on an equal score swapping places is not a new set.
  let pickSignature = $derived(allPicks.map((p) => p.key ?? p.slug).sort().join('|'));
  let shownSignature = '';
  $effect(() => {
    const signature = pickSignature;
    untrack(() => { if (signature !== shownSignature) { shownSignature = signature; if (receiptKeys.size) receiptKeys = new Set(); } });
  });
  let picks = $derived(allPicks.filter((p) => !snoozedPicks.has(p.key ?? p.slug) || receiptKeys.has(p.key ?? p.slug)));
  // Hiding and undoing swap the row's buttons, so focus follows to the
  // replacement in the same row rather than falling to the page.
  const pickControl = (key: string, cls: string) => () => [...document.querySelectorAll<HTMLElement>(`.pick-actions .${cls}[data-pick]`)].find((el) => el.dataset.pick === key);
  function snoozePick(key: string) {
    snoozedPicks = new Set([...snoozedPicks, key]);
    receiptKeys = new Set([...receiptKeys, key]);
    focusLater(pickControl(key, 'pick-list'));
  }
  function undoSnooze(key: string) {
    const next = new Set(snoozedPicks);
    next.delete(key);
    snoozedPicks = next;
    const shown = new Set(receiptKeys);
    shown.delete(key);
    receiptKeys = shown;
    focusLater(pickControl(key, 'pick-list'));
  }
  // Once shown, its button is gone; focus stays in the row, on My orders.
  async function showListed(p: SellRow, listed: ListingReceipt) {
    await onmakevisible?.(listed);
    const key = p.key ?? p.slug;
    focusLater(() => [...document.querySelectorAll<HTMLElement>('.rs.receipt [data-pick]')].find((el) => el.dataset.pick === key), { ifDropped: true });
  }
  const isSnoozed = (p: SellRow) => snoozedPicks.has(p.key ?? p.slug);
  // Trades: each pick's count under the lot rule, and where today's trades run
  // out. Hidden picks spend nothing; the split keeps rank order.
  // Without the bulk list a count is a range (all bulk … none bulk), and a
  // range cannot place the divider, so there is none.
  // Counted in the lots the listing will actually go out in, not the fewest
  // trades the copies could fit: 9 arcanes list 3 a trade, so 3 trades.
  // A pick's listing replaces its live order, so it is priced and counted for
  // the free and listed copies together, as its review sends them.
  const pickCopies = (p: SellRow) => offeredCopies(p) + liveListed(p);
  const pickPrice = (p: SellRow, bulk = bulkSlugs?.has(p.slug) ?? false) => listingPrice(p, { quantity: pickCopies(p), bulk }, priceRule, market);
  const pickTrades = (p: SellRow) => listingTrades(pickCopies(p), bulkSlugs?.has(p.slug) ?? false, pickPrice(p));
  const pickTradeRange = (p: SellRow): [number, number] => bulkSlugs ? [pickTrades(p), pickTrades(p)] : [listingTrades(pickCopies(p), true, pickPrice(p, true)), pickCopies(p)];
  let tradesLeft = $derived(tradeAllowance?.remaining ?? null);
  let tradeSplit = $derived(splitByTrades(picks.filter((p) => !isSnoozed(p)), pickTrades, bulkSlugs ? tradesLeft : null));
  let picksCut = $derived(tradeSplit.later.length ? picks.indexOf(tradeSplit.later[0]) : null);
  // The day as cells: what the picks use, what stays free, what was already
  // traded. A day holds as many trades as the mastery rank, so without the rank
  // there is no gauge; without bulk status the picks' share is unknown and
  // only spent and free are drawn.
  let gauge = $derived.by(() => {
    const max = tradeAllowance?.mastery_rank ?? null;
    if (max == null || max <= 0 || tradesLeft == null || tradesLeft > max) return null;
    const plan = bulkSlugs ? tradeSplit.used : 0;
    return [...Array(plan).fill('plan'), ...Array(tradesLeft - plan).fill('free'), ...Array(max - tradesLeft).fill('spent')] as string[];
  });
  function resetIn(now = Date.now()): string {
    const d = new Date(now), left = Date.UTC(d.getUTCFullYear(), d.getUTCMonth(), d.getUTCDate() + 1) - now;
    const h = Math.floor(left / 3_600_000), m = Math.floor(left / 60_000) % 60;
    return h ? t('sell.resetHoursMinutes', { h, m }) : t('sell.resetMinutes', { m });
  }
  let picksOpen = $state(true);
  let picksShown = $derived(calculationReady && !picksPending && results.length > 0 && allPicks.length > 0);
  // A receipt already says its listing is hidden and offers to show it.
  let onReceipts = $derived.by(() => {
    if (!hidden || !picksShown || !picksOpen) return false;
    const said = new Set(picks.filter((p) => !isSnoozed(p)).map(listedReceipt).filter((r) => r?.visible === false).map((r) => r?.orderId));
    return hidden.waiting.every((o) => said.has(o.id));
  });
  const listedReceipt = (p: SellRow) => receipts?.forRow(p.slug, p.subtype, p.rank);
  const clock = (at: number) => new Date(at).toLocaleTimeString(formatLocale(), { hour: '2-digit', minute: '2-digit' });

  // Row B "active filter" chips - the Filters popover's state surfaced as
  // removable chips so a narrowed table never reads as a mysteriously short
  // one. Each × resets that one filter to its wide-open value.
  let activeFilterChips = $derived.by(() => {
    const out = [];
    if (minPrice > 0) out.push({ key: 'price', label: t('sell.chipMinPrice', { price: minPrice }), clear: () => (minPrice = 0) });
    if (minOwned > 1) out.push({ key: 'owned', label: t('sell.chipMinOwned', { count: minOwned }), clear: () => (minOwned = 1) });
    if (typeFilter !== 'all') out.push({ key: 'type', label: t('sell.chipType', { type: typeLabel(typeFilter) }), clear: () => (typeFilter = 'all') });
    if (hideAtLvl < HIDE_RANKED_OFF) out.push({ key: 'kept', label: t('sell.chipRanked', { rank: hideAtLvl }), clear: () => (hideAtLvl = HIDE_RANKED_OFF) });
    return out;
  });

  // Preset-driven empty states reset the preset; hand-filter ones relax the
  // offending slider. A price slider can't rescue a "no vaulted parts" empty.
  const NO_PICKS = {
    view: ['sell.noPicksViewTitle', 'sell.noPicksViewBody'], 'min-owned': ['sell.noPicksViewTitle', 'sell.noPicksMinOwnedBody'], held: ['sell.noPicksHeldTitle', 'sell.noPicksHeldBody'],
    unknown: ['sell.noPicksUnknownTitle', 'sell.noPicksUnknownBody'], none: ['sell.noPicksTitle', 'sell.noPicksBody'],
  } as const;
  const PRESET_EMPTY_KINDS = new Set(['tag', 'vault', 'ducats', 'vol', 'median', 'spares', 'advice']);
  function relaxFilters({ kind }: { kind: string }) {
    if (kind === 'price') minPrice = 1;
    if (kind === 'owned') minOwned = 1;
    if (kind === 'type')  typeFilter = 'all';
    if (kind === 'kept')  hideAtLvl = HIDE_RANKED_OFF;
    if (PRESET_EMPTY_KINDS.has(kind)) applyPreset('default');
  }

  // Close the filters popover on Escape (after an open Select has had its first
  // Escape) and return focus to the disclosure summary.
  function closeOnEscape(node: HTMLDetailsElement) {
    const onkeydown = (event: KeyboardEvent) => {
      if (event.key !== 'Escape' || event.defaultPrevented || !node.open) return;
      // An open Select list consumes its own Escape; only the next one closes this popover.
      if (event.target instanceof Element && event.target.closest('[role="combobox"][aria-expanded="true"], .ui-select-list')) return;
      event.preventDefault();
      event.stopPropagation();
      const summary = node.querySelector<HTMLElement>('summary');
      node.open = false;
      focusLater(() => summary);
    };
    node.addEventListener('keydown', onkeydown);
    return { destroy() { node.removeEventListener('keydown', onkeydown); } };
  }
</script>

<section class="view-header">
  <h2>{t(estimatedGuidance ? 'sell.titleEstimated' : 'sell.title')}</h2>
  <p class="lede">{t(estimatedGuidance ? 'sell.ledeEstimated' : 'sell.lede')}</p>
  <!-- Totals with since-last-scan deltas; Listed / Needs fixing appear once
       the orders panel has reported; the last cell is the since-scan state
       with the session-only "Changes only" toggle. -->
  <div class="vh-end">
  <div class="ui-totals" role="group" aria-label={t('sell.summary')}>
    <div class="cell">
      <span class="k">{t('sell.owned')}</span>
      <span class="v">{resolved.owned.size.toLocaleString(formatLocale())}</span>
      {#if fmtDelta(ownedDelta)}<span class={['d', { up: (ownedDelta ?? 0) > 0, down: (ownedDelta ?? 0) < 0 }]}>{fmtDelta(ownedDelta)}</span>{/if}
    </div>
    <div class="cell">
      <span class="k">{t(estimatedGuidance ? 'sell.opportunities' : 'sell.sellable')}</span>
      <span class="v" title={allSellable != null ? t('sell.sellableTitleOfAll', { all: allSellable }) : t('sell.sellableTitle')}>{#if calculationPending}<Missing mark="…" reason={t('sell.calculatingTotal')} />{:else if !calculationReady}{t('sell.unavailable')}{:else if quantitiesUnknown}<Missing reason={t('table.sellUnknown')} />{:else}{sellableCount.toLocaleString(formatLocale())}{#if allSellable != null && allSellable !== sellableCount}<span class="unit">{t('sell.ofAll', { all: allSellable })}</span>{/if}{/if}</span>
      {#if calculationReady && !quantitiesUnknown && fmtDelta(sellableDelta)}<span class={['d', { up: (sellableDelta ?? 0) > 0, down: (sellableDelta ?? 0) < 0 }]}>{fmtDelta(sellableDelta)}</span>{/if}
    </div>
    <div class="cell">
      <span class="k">{t(unavailableCount ? 'sell.knownEstimatedValue' : estimatedGuidance ? 'sell.estimatedValue' : 'sell.stackValue')}</span>
      <span class="v" title={t('table.help.potential_plat')}>{#if calculationPending}<Missing mark="…" reason={t('sell.calculatingTotal')} />{:else if !calculationReady}{t('sell.unavailable')}{:else if quantitiesUnknown}<Missing reason={t('table.sellUnknown')} />{:else}{totalPotential.toLocaleString(formatLocale(), { maximumFractionDigits: 0 })}<span class="unit">p</span>{/if}</span>
      {#if calculationReady && !quantitiesUnknown && fmtDelta(potentialDelta)}<span class={['d', { up: (potentialDelta ?? 0) > 0, down: (potentialDelta ?? 0) < 0 }]}>{fmtDelta(potentialDelta, 'p')}</span>{/if}
    </div>
    {#if ordersSummary}
      <div class="cell">
        <span class="k">{t('sell.listed')}</span>
        <span class="v">{ordersSummary.live.toLocaleString(formatLocale())}</span>
      </div>
      {#if ordersSummary.issues > 0}
        <div class="cell attn">
          <span class="k">{t('sell.needsFixing')}</span>
          <span class="v">{ordersSummary.issues.toLocaleString(formatLocale())}</span>
        </div>
      {/if}
    {/if}
    {#if sinceScan}
      <div class="cell since">
        <span><Rich text={t('sell.sinceScan', { added: sinceScan.added, changed: sinceScan.changed, removed: sinceScan.removed })} /></span>
        <button
          type="button"
          class={['changes-toggle', { on: changesOnly }]}
          aria-pressed={changesOnly}
          onclick={() => (changesOnly = !changesOnly)}
          title={t('sell.changesOnlyTitle')}
        >{changesOnly ? '☑' : '☐'} {t('sell.changesOnly')}</button>
      </div>
    {/if}
  </div>
  </div>
</section>

{#if !sellOnboardingDismissed}
  <div class="card sell-onboarding">
    <div class="so-body">
      <strong>{t('sell.howTitle')}</strong>
      <p class="muted"><Rich text={t('sell.howBody')} /></p>
    </div>
    <button class="dismiss" onclick={dismissSellOnboarding} aria-label={t('sell.dismiss')}>×</button>
  </div>
{/if}

{#if sellOnboardingDismissed && !keepCopiesNudgeDismissed && keepsNothing}
  <div class="card action-banner keep-nudge">
    <div class="kn-body">
      <p><strong>{t('sell.keepNudgeTitle')}</strong> <span class="muted">{t('sell.keepNudgeBody')}</span></p>
      {#if onsuggestkeep}<div class="ui-toolbar"><button class="btn" onclick={onsuggestkeep}>{t('keep.change')}</button></div>{/if}
    </div>
    <button class="dismiss" onclick={dismissKeepCopiesNudge} aria-label={t('sell.dismiss')}>×</button>
  </div>
{/if}

{#if calculationError && !calculationErrorShown && !calculationPending}
  <div class="ui-notice" data-tone="bad" role="alert">
    {t('sell.calculationError', { error: calculationError })}
    {#if onretryCalculation}<button class="btn" onclick={onretryCalculation}>{t('sell.retryCalculations')}</button>{/if}
  </div>
{/if}

{#if marketLoadError}
  <div class="ui-notice" data-tone="bad" role="alert">
    {marketLoadError}
    {#if onreloadmarket}<button class="btn" {@attach busy(() => marketReloading)} onclick={onreloadmarket}>{marketReloading ? t('sell.reloadingMarket') : t('sell.reloadMarket')}</button>{/if}
  </div>
{:else if marketFreshness === 'stale'}
  <p class="ui-notice" data-tone="warn">
    {marketStaleness ? t('sell.stalePrices', { age: marketStaleness }) : t('sell.stalePricesUnknown')}
  </p>
{/if}

{#if hidden && (!onReceipts || hidden.busy || hidden.problem !== null)}<HiddenListingsNotice {hidden} onopenorders={onopenhidden} />{/if}

{@render keep?.()}

{#if calculationReady && !picksPending && results.length > 0 && allPicks.length === 0}
  <div class="card empty">
    <div>
      <strong>{t(NO_PICKS[noPicks][0])}</strong>
      <p class="muted">{t(NO_PICKS[noPicks][1])}</p>
    </div>
    {#if noPicks === 'view' || noPicks === 'min-owned'}<button onclick={() => { if (noPicks === 'min-owned') minOwned = 1; applyPreset('default'); }}>{t('sell.backToDefault')}</button>
    {:else if noPicks === 'held' && onkeep}<button onclick={onkeep}>{t('keep.change')}</button>
    {:else if noPicks === 'unknown' && oncheckListings}<button onclick={oncheckListings}>{listingActionLabel ?? t('sell.checkListings')}</button>{/if}
  </div>
{/if}


{#snippet picksHead()}
  <div class="picks-title">
    <h3>{t('sell.topPicks')}</h3>
    <span class="muted picks-count">
      {picks.length !== allPicks.length ? t('sell.picksCountOf', { shown: picks.length, all: allPicks.length }) : t('sell.picksCount', { shown: allPicks.length })}
      {#if snoozedPicks.size > 0}
        · {t('sell.snoozed', { count: snoozedPicks.size })} <button type="button" class="link" onclick={() => (snoozedPicks = new Set())}>{t('sell.restore')}</button>
      {/if}
    </span>
  </div>
  <span
    class="muted picks-exp"
    title={t('sell.picksExplainTitle', { minScore: MIN_PICK_SCORE })}
  >{t('sell.picksExplain')}</span>
  {const weekend = $derived(weekendNudge(new Date()))}
  {#if weekend}
    <span class="muted picks-exp picks-weekend">{t(weekend === 'before' ? 'sell.weekendBefore' : 'sell.weekendDuring')}</span>
  {/if}
  {#if tradesLeft != null}
    <span class="muted picks-trades" role="status" title={tradesLeft > 0 && !bulkSlugs ? t(wfmState === 'locked' ? 'sell.unlockToCount' : wfmState === 'signed-out' ? 'sell.signInToCount' : 'sell.bulkUnknown') : undefined}>
      {#if gauge}<span class="trade-gauge" aria-hidden="true">{#each gauge as cell}<i class={cell}></i>{/each}</span>{/if}
      <span>{#if tradesLeft === 0}{t('sell.noTradesLeft')}{:else if !bulkSlugs}{t(tradeAllowance?.confidence === 'estimated' ? 'sell.aboutTradesLeft' : 'sell.tradesLeft', { count: tradesLeft })}{:else}{t(tradeAllowance?.confidence === 'estimated' ? 'sell.usesAboutTrades' : 'sell.usesTrades', { count: tradesLeft, used: tradeSplit.used })}{/if}{#if tradeSplit.later.length}{' · '}{t('sell.afterResetCount', { count: tradeSplit.later.length })}{/if}</span>
    </span>
  {/if}
  {#if !canList && listBlock?.account}
    <span class="muted picks-exp picks-blocked">{t(listBlock.account === 'locked' ? 'sell.picksUnlock' : 'sell.picksSignIn')}</span>
  {/if}
{/snippet}

{#snippet picksCutRow()}
  {const unlisted = $derived(tradeSplit.later.filter((p) => !listedReceipt(p)))}
  <span class="cut-label">{t('sell.afterReset', { time: resetIn() })}</span>
  <span class="muted">{tradesLeft === 0 ? t('sell.noTradesLeftSentence') : ''}{t(tradeSplit.later.length === 1 ? 'sell.laterNeedOne' : 'sell.laterNeedMany', { count: tradeSplit.laterTrades })}{tradesLeft ? t('sell.moreThanFree', { count: tradesLeft - tradeSplit.used }) : ''}{t('sell.listingIsFree')}</span>
  {#if unlisted.length}
    <button type="button" class="pick-list cut-list" disabled={!calculationReady || !canList} title={!canList ? listBlock?.reason : undefined} onclick={() => { if (calculationReady && canList) openListingFlow(unlisted); }}>{unlisted.length === 1 ? t('sell.listItNow') : t('sell.listTheseNow', { count: unlisted.length })}</button>
  {/if}
{/snippet}

{#snippet pickReasonCell(p: SellRow)}
  {const listed = $derived(listedReceipt(p))}
  {#if isSnoozed(p)}
    <div class="rs receipt">{t('sell.hiddenForSession')}</div>
  {:else if listed}
    <div class="rs receipt">
      <span class="tag" title={t(listed.visible === false ? 'sell.listedHiddenTitle' : listed.visible ? 'sell.listedVisibleTitle' : 'sell.listedUpdatedTitle')}>{t('sell.listedTag', { state: t(listed.visible === false ? 'sell.listedHidden' : listed.visible ? 'sell.listedVisible' : 'sell.listedUpdated') })}</span>
      <span><Rich text={t(listed.action === 'updated' ? 'sell.updatedReceipt' : 'sell.listedReceipt', { quantity: listed.quantity, price: listed.platinum, time: clock(listed.at) })} />{#if onopenorders}{' · '}<button type="button" class="link" data-opens-view data-pick={p.key ?? p.slug} onclick={onopenorders}>{t('sell.myOrdersLink')}</button>{/if}</span>
    </div>
  {:else}
  {const [lo, hi] = $derived(pickTradeRange(p))}
  <div class={['rs', { peak: p.timing === 'peak' }]}>
    <span class="t">
      {pickReason(p)}
      {#if lo > 0 && lo === hi}
        <span class="pick-trade-count" title={t(bulkSlugs?.has(p.slug) ? 'sell.bulkTrade' : 'sell.oneCopyPerTrade')}>{t('sell.tradeCount', { count: lo })}{#if lo > 1}{' · '}{t('sell.perTrade', { price: Math.round(pickPrice(p) * pickCopies(p) / lo) })}{/if}</span>
      {:else if lo > 0}
        <span class="pick-trade-count" title={t('sell.tradeRangeTitle')}>{t('sell.tradeRange', { lo, hi })}</span>
      {/if}
    </span>
    <SlowToSell volume={p.volume_48h} tag more={t('sell.slowPick', { minVol: MIN_PICK_VOL, minScore: MIN_PICK_SCORE })} />
  </div>
  {/if}
{/snippet}

{#snippet pickActionsCell(p: SellRow)}
  {const listed = $derived(listedReceipt(p))}
  {const label = $derived([p.name, tierText(p.rank, p.variant)].filter(Boolean).join(' · '))}
  {#if isSnoozed(p)}
    <span class="pick-actions"><button type="button" class="pick-list" data-pick={p.key ?? p.slug} onclick={() => undoSnooze(p.key ?? p.slug)} aria-label={t('sell.undoHiding', { item: label })}>{t('sell.undo')}</button></span>
  {:else if listed}
    <span class="pick-actions">
      {#if listed.visible === false && listed.orderId && onmakevisible}<button type="button" class="pick-list" data-pick={p.key ?? p.slug} onclick={() => void showListed(p, listed)} aria-label={t('sell.makeVisibleLabel', { item: label })}>{t('sell.makeVisible')}</button>{/if}
    </span>
  {:else}
  <span class="pick-actions">
    <button class="pick-list" data-pick={p.key ?? p.slug} disabled={!calculationReady || !canList} title={!canList ? listBlock?.reason : undefined} onclick={() => { if (calculationReady && canList) openListingFlow(p); }} aria-label={t('sell.listItem', { item: label })}>{t('sell.list')}</button>
    <button
      type="button"
      class="pick-snooze"
      onclick={() => snoozePick(p.key ?? p.slug)}
      aria-label={t('sell.hideItem', { item: label })}
      title={t('sell.hideForSession')}
    >×</button>
  </span>
  {/if}
{/snippet}

{#snippet picksEmpty()}
  <p class="muted picks-all-snoozed">{t('sell.allSnoozed')}</p>
{/snippet}

<!-- Bar 1 · scope: presets and their hint; the table adds the name filter
     and this Filters popover at the bar's end. -->
{#snippet scopeRow()}
  <div class="ui-segmented presets-row" role="group" aria-label={t('sell.scopePreset')} {@attach roving()}>
    {#each PRESET_NAMES as name}
      <button
        type="button"
        aria-pressed={activePreset === name}
        onclick={() => applyPreset(name)}
        title={presetHint(name)}
      >{presetLabel(name)}</button>
    {/each}
  </div>
  <span class="muted preset-hint">
    {activePreset ? presetHint(activePreset) : t('sell.customPreset')}
  </span>
{/snippet}

{#snippet filtersControl()}
  <details class="filter-disclosure" open={filtersOpen} ontoggle={toggleFiltersOpen} {@attach fromAction(closeOnEscape)}>
    <summary>
      <span class="dis-label">{t('sell.filters')}</span>
      {#if activeFilterChips.length > 0}<span class="dis-count">{activeFilterChips.length}</span>{/if}
      <span class="muted small">▾</span>
    </summary>
    <div class="filters-panel">
      <div class="filters-head">
        <span class="filters-title">{t('sell.filters')}</span>
        <button type="button" class="btn xs" onclick={(event) => {
          const disclosure = event.currentTarget.closest('details');
          if (!(disclosure instanceof HTMLDetailsElement)) return;
          const summary = disclosure.querySelector<HTMLElement>('summary');
          disclosure.open = false;
          focusLater(() => summary);
        }}>{t('sell.closeFilters')}</button>
      </div>
      <div class="filters">
        <label>
          {t('sell.minPrice')}
          <input type="number" {@attach steadyNumber} bind:value={minPrice} min="0" step="1" style="width:60px" />
          <span class="muted">p</span>
        </label>
        <label title={t('sell.minOwnedTitle')}>
          {t('sell.minOwned')}
          <input type="number" {@attach steadyNumber} bind:value={minOwned} min="1" step="1" style="width:50px" />
        </label>
        <span class="field">
          {t('sell.type')}
          <Select label={t('sell.type')} value={typeFilter} options={typeOptions} onchange={(next) => (typeFilter = next)} />
        </span>
        <label title={t('sell.hideRankedTitle')}>
          {t('sell.hideRanked')}
          <input type="number" {@attach steadyNumber} bind:value={hideAtLvl} min="0" max={HIDE_RANKED_OFF} step="1" style="width:55px" />
        </label>
        {#if onkeep}<button type="button" class="btn" title={t('sell.keepFromFilters')} onclick={onkeep}>{t('keep.change')}</button>{/if}
      </div>
    </div>
  </details>
{/snippet}

<!-- Bar 2 · categories as quiet text toggles, so the outlined active-filter
     chips beside them are the only outlined things on the line. -->
{#snippet tagChip(tag: string, count: number)}
  <button
    type="button"
    class={['chip', { active: activeTags.has(tag), zero: count === 0 }]}
    aria-pressed={activeTags.has(tag)}
    onclick={() => toggleTag(tag)}
    title={count === 0 ? t('sell.tagNoRows') : t('sell.tagRows', { count })}
  >
    <span class="chip-label">{tagLabel(tag)}<span class="chip-bold" aria-hidden="true">{tagLabel(tag)}</span></span>
    <span class="chip-count">{count}</span>
  </button>
{/snippet}

{#snippet clearTags()}
  <button type="button" class="chip-clear" onclick={() => { activeTags = new Set(); focusLater(() => document.querySelector<HTMLElement>(tagsOpen ? '#tags-narrow' : '.tagchips > button.chip')); }}>
    {t('sell.clearTags', { count: activeTags.size })}
  </button>
{/snippet}

{#snippet categoriesRow()}
  {#if availableTags.length > 0}
    <div class="toolbar-group tagchips" role="group" aria-label={t('sell.itemTypes')} {@attach roving(':scope > button.chip, :scope > button.tags-more')}>
      {#each shownTags as [tag, count] (tag)}
        {@render tagChip(tag, count)}
      {/each}
      {#if moreTags.length > 0}
        <button type="button" class="tags-more" aria-expanded={tagsOpen} aria-controls="all-tags"
          onclick={() => { setTagsOpen(!tagsOpen); if (tagsOpen) narrowPulse += 1; if (tagsOpen) focusLater(() => document.querySelector<HTMLElement>('#tags-narrow')); }}>
          {tagsOpen ? t('sell.tagsFewer') : t('sell.tagsMore', { count: moreTags.length })}
        </button>
      {/if}
      {#if activeTags.size > 0 && !tagsOpen}
        {@render clearTags()}
      {/if}
    </div>
    {#if activeTags.size >= 2 && !tagsOpen}
      <span class="tag-or-note">{t('sell.tagsOr')}</span>
    {/if}
    {#if tagsOpen && moreTags.length > 0}
      <!-- svelte-ignore a11y_no_static_element_interactions (Escape closes the list from any tag in it.) -->
      <div id="all-tags" class="all-tags" onkeydown={(event) => { if (event.key === 'Escape' && !event.defaultPrevented) { event.preventDefault(); event.stopPropagation(); setTagsOpen(false); focusLater(() => document.querySelector<HTMLElement>('.tagchips > button.tags-more')); } }}>
        <!-- Clear and the OR note keep their space here, so picking a tag never
             pushes the list down. -->
        <div class="tags-narrow-row">
          <span class="shimmer-field" {@attach shimmer(() => ({ mode: narrowFocused ? 'live' : 'off', pulse: narrowPulse }))}>
            <input id="tags-narrow" class="tags-narrow" type="text" placeholder={t('sell.tagsNarrow')} aria-label={t('sell.tagsNarrowLabel')} bind:value={tagQuery} onfocus={() => (narrowFocused = true)} onblur={() => (narrowFocused = false)} />
          </span>
          <span class={['tag-or-note', { reserved: activeTags.size < 2 }]} aria-hidden={activeTags.size < 2}>{t('sell.tagsOr')}</span>
          <span class={['tags-clear-slot', { reserved: activeTags.size === 0 }]} inert={activeTags.size === 0}>{@render clearTags()}</span>
        </div>
        {#each tagGroups as { group, tags } (group)}
          <div class={['tagset', { wide: tags.length > 8 }]} role="group" aria-label={t(GROUP_LABEL[group])} {@attach roving(':scope > button.chip')}>
            <span class="tagset-label">{t(GROUP_LABEL[group])} <span class="chip-count">{tags.length}</span></span>
            {#each tags as [tag, count] (tag)}
              {@render tagChip(tag, count)}
            {/each}
          </div>
        {:else}
          <p class="tags-none">{t('sell.tagsNoMatch', { query: tagQuery })}</p>
        {/each}
      </div>
    {/if}
  {/if}
{/snippet}

{#snippet narrowChips()}
  {#if activeFilterChips.length > 0}
    <div class="toolbar-group active-filters" role="group" aria-label={t('sell.activeFilters')} {@attach roving()}>
      {#each activeFilterChips as f, index (f.key)}
        <button type="button" class="chip fchip" aria-label={t('sell.removeFilter', { filter: f.label })} title={t('sell.removeFilterTitle')} onclick={() => {
          f.clear();
          // The chip is gone; the next one, or the Filters summary, takes focus.
          focusLater(() => {
            const left = [...document.querySelectorAll<HTMLElement>('.active-filters .fchip')];
            return left[Math.min(index, left.length - 1)] ?? document.querySelector<HTMLElement>('.filter-disclosure summary');
          });
        }}>
          {f.label}<span class="rm" aria-hidden="true">×</span>
        </button>
      {/each}
    </div>
    <div class="toolbar-divider" aria-hidden="true"></div>
  {/if}
{/snippet}

{#snippet listCta()}
  {#if !canList}
    <button class="list-cta" data-testid="desktop-list-check" onclick={oncheckListings}>{listingActionLabel ?? t('sell.checkListings')}</button>
  {:else}
    <!-- Stays focusable when there is nothing to list, so it can say why. -->
    <button
      class="list-cta"
      data-testid="desktop-list"
      onclick={() => { if (calculationReady && listableRows.length > 0) openListingFlow(); }}
      aria-disabled={!calculationReady || listableRows.length === 0 ? 'true' : undefined}
      aria-describedby="list-cta-scope"
      title={listTitle}
    >{t('sell.listOnWfm')}</button>
    <span id="list-cta-scope" class="muted list-scope">{!calculationReady ? t('sell.stillCalculating') : listableRows.length === 0 ? t(results.some((r) => r.sellable > 0 && offeredCopies(r) === 0) ? 'sell.onlySetParts' : 'sell.nothingToList') : t('sell.rowsToReview', { count: stagedCount })}</span>
  {/if}
{/snippet}

{@render pendingBanner()}



{#snippet emptyState()}
  {#if calculationReady && emptyReason}
  <div class="card empty flush">
    {#if emptyReason.kind === 'no-market'}
      <div>
        <strong>{t('sell.emptyNoMarketTitle')}</strong>
        <p class="muted"><Rich text={t('sell.emptyNoMarketBody', { age: marketStaleness ?? t('sell.neverUpdated') })} /></p>
      </div>
    {:else if emptyReason.kind === 'price'}
      <div>
        <strong>{t('sell.emptyPriceTitle', { count: emptyReason.excluded ?? 0, price: minPrice })}</strong>
        <p class="muted">{t('sell.emptyPriceBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'price' })}>{t('sell.emptyPriceAction')}</button>
    {:else if emptyReason.kind === 'owned'}
      <div>
        <strong>{t('sell.emptyOwnedTitle', { count: emptyReason.excluded ?? 0, min: minOwned })}</strong>
        <p class="muted">{t('sell.emptyOwnedBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'owned' })}>{t('sell.emptyOwnedAction')}</button>
    {:else if emptyReason.kind === 'type' && activePreset !== 'spares'}
      <div>
        <strong>{t('sell.emptyTypeTitle', { type: typeLabel(typeFilter) })}</strong>
        <p class="muted">{t('sell.emptyTypeBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'type' })}>{t('sell.emptyTypeAction')}</button>
    {:else if emptyReason.kind === 'kept'}
      <div>
        <strong><Rich text={t('sell.emptyKeptTitle', { count: emptyReason.excluded ?? 0, rank: hideAtLvl })} /></strong>
        <p class="muted">{t('sell.emptyKeptBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'kept' })}>{t('sell.emptyKeptAction')}</button>
    {:else if emptyReason.kind === 'vault'}
      <div>
        <strong>{t('sell.emptyVaultTitle')}</strong>
        <p class="muted">{t('sell.emptyVaultBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'vault' })}>{t('sell.backToDefault')}</button>
    {:else if emptyReason.kind === 'vol' || emptyReason.kind === 'median'}
      <div>
        <strong>{t('sell.emptyTrendingTitle')}</strong>
        <p class="muted">{t('sell.emptyTrendingBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: emptyReason.kind })}>{t('sell.backToDefault')}</button>
    {:else if emptyReason.kind === 'spares' || (emptyReason.kind === 'type' && activePreset === 'spares')}
      <div>
        <strong>{t('sell.emptySparesTitle')}</strong>
        <p class="muted">{t('sell.emptySparesBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'spares' })}>{t('sell.backToDefault')}</button>
    {:else if emptyReason.kind === 'advice'}
      <div>
        <strong>{t('sell.emptyAdviceTitle')}</strong>
        <p class="muted">{t('sell.emptyAdviceBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'advice' })}>{t('sell.backToDefault')}</button>
    {:else if emptyReason.kind === 'ducats'}
      <div>
        <strong>{t('sell.emptyDucatsTitle')}</strong>
        <p class="muted">{t('sell.emptyDucatsBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'ducats' })}>{t('sell.backToDefault')}</button>
    {:else if emptyReason.kind === 'reserved'}
      <div>
        <strong>{t('sell.emptyReservedTitle', { count: emptyReason.excluded ?? 0 })}</strong>
        <p class="muted">{t('sell.emptyReservedBody')}</p>
      </div>
      {#if onkeep}<button onclick={onkeep}>{t('keep.change')}</button>{/if}
    {:else if emptyReason.kind === 'tag' && activePreset === 'sets'}
      <div>
        <strong>{t('sell.emptySetsTitle')}</strong>
        <p class="muted">{t('sell.emptySetsBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'tag' })}>{t('sell.backToDefault')}</button>
    {:else if emptyReason.kind === 'tag'}
      <div>
        <strong>{t('sell.emptyTagTitle', { count: activeTags.size, tags: [...activeTags].join(', ') })}</strong>
        <p class="muted">{t('sell.emptyTagBody')}</p>
      </div>
      <button onclick={() => relaxFilters({ kind: 'tag' })}>{t('sell.backToDefault')}</button>
    {/if}
  </div>
  {/if}
{/snippet}

<!-- Controls live inside the table border (row A SCOPE · row B NARROW); the
     picks panel is rendered by the table so both share one colgroup. When the
     cascade leaves nothing, the empty-state card takes the table body's place
     and the presets stay reachable in row A. -->
<ResultsTable {allocation} quantityStatus {estimatedGuidance} results={tableRows} {deltas} {visibleColumns} {presetSort} bind:sort {columnsCustomized} {oncolumnschange}
  onfiltered={(rows, active) => (tableView = { rows, active: active || changesOnly })}
  scope={scopeRow} filters={filtersControl} categories={categoriesRow} narrow={narrowChips} cta={listCta}
  picks={picksShown ? picks : null} bind:picksOpen
  {picksPending}
  pickReceipt={(p) => isSnoozed(p) || !!listedReceipt(p)}
  listedFor={(r) => listedCopies?.(r) || null}
  onlistpart={calculationReady && canList ? (r) => openListingFlow(r) : undefined}
  {picksHead} {picksCut} {picksCutRow} pickActions={pickActionsCell} pickReason={pickReasonCell} {picksEmpty}
  empty={emptyState} />

<style>
  .picks-title { display: inline-flex; align-items: center; flex-wrap: wrap; gap: var(--s2); }
  .picks-title h3 { margin: 0; }




  .cell.since { color: var(--muted); }
  .cell.since :global(b) { color: var(--fg); font-weight: 600; font-family: var(--font-mono); }
  .changes-toggle {
    font: inherit;
    font-size: var(--text-caption);
    height: var(--ctl-xs);
    padding: 0 var(--s2);
    color: var(--muted);
    background: transparent;
    border: 1px solid transparent;
    border-radius: var(--radius-ctl);
    cursor: pointer;
    white-space: nowrap;
  }
  .changes-toggle:hover { color: var(--fg); background: var(--panel-2); }
  .changes-toggle.on { color: var(--accent); border-color: var(--accent); background: transparent; }
  .card {
    background: var(--panel);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    padding: var(--s3) var(--inset);
    display: flex;
    flex-direction: column;
    gap: var(--s3);
  }
  .card.empty {
    flex-direction: row;
    align-items: center;
    justify-content: space-between;
    gap: var(--s4);
  }
  .card.empty strong { font-weight: 600; }
  .card.empty p { margin: var(--s1) 0 0 0; }
  .card.empty button { flex-shrink: 0; }
  .card :global(code) { background: var(--panel-2); padding: 1px var(--s1); border-radius: var(--radius-input); font-family: var(--font-mono); font-size: inherit; }


  /* Controls inside the table border (rendered through ResultsTable's SCOPE /
     NARROW snippets). Groups wrap; heights are 28 (presets, chips). */
  .toolbar-group { display: flex; align-items: center; gap: var(--s2); flex-wrap: wrap; }
  .toolbar-divider { width: 1px; height: 1rem; background: var(--hairline); flex: 0 0 auto; margin: 0 var(--s1); }
  .link { font: inherit; color: var(--accent); background: transparent; border: none; padding: 0 var(--s1); cursor: pointer; }
  .link:hover { text-decoration: underline; background: transparent; }

  .preset-hint { font-size: var(--text-caption); min-width: 0; white-space: normal; }

  /* Filters disclosure - an inline toolbar item whose panel floats as a
     popover below the summary instead of pushing the toolbar's other
     groups down. Open state persists in localStorage so power users
     don't re-click every session. */
  .filter-disclosure { position: relative; }
  .filter-disclosure > summary {
    cursor: pointer;
    list-style: none;
    display: flex;
    align-items: center;
    gap: var(--s1);
    font-size: var(--text-caption);
    color: var(--muted);
    height: var(--ctl);
    padding: 0 var(--s2);
    border: 1px solid var(--border);
    border-radius: var(--radius-ctl);
    user-select: none;
  }
  .filter-disclosure > summary:hover { color: var(--fg); background: var(--panel-2); text-decoration: none; }
  .filter-disclosure > summary::-webkit-details-marker { display: none; }
  .filter-disclosure > summary::before {
    content: '+';
    font-family: var(--font-mono);
    font-size: var(--text-control);
    color: var(--muted);
    width: 10px;
    display: inline-block;
  }
  .filter-disclosure[open] > summary::before { content: '−'; color: var(--accent); }
  .filter-disclosure[open] > summary { color: var(--accent); border-color: var(--accent); }
  .filter-disclosure > summary .dis-label {
    color: var(--fg);
    font-weight: 600;
    letter-spacing: 0.04em;
    text-transform: uppercase;
    font-size: var(--text-caption);
  }
  .filter-disclosure[open] > summary .dis-label { color: var(--accent); }
  .dis-count {
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    color: var(--accent);
    border: 1px solid currentColor;
    border-radius: var(--radius-tag);
    padding: 0 var(--s1);
    line-height: 14px;
  }
  /* Viewport anchoring keeps the panel reachable when the toolbar rewraps. */
  .filters-panel {
    position: fixed;
    bottom: 1rem;
    right: 1rem;
    z-index: var(--layer-popover);
    width: min(52rem, calc(100vw - 2rem));
    max-width: none;
    max-height: calc(100dvh - 2rem);
    overflow: auto;
    background: var(--panel-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    padding: var(--s3);
    box-shadow: var(--shadow-pop);
  }
  .filters-head { display: flex; align-items: center; justify-content: space-between; gap: var(--s3); padding-bottom: var(--s2); margin-bottom: var(--s2); border-bottom: 1px var(--rule) var(--hairline); }
  .filters-title { font: 600 var(--text-caption)/var(--leading-control) var(--font-ui); letter-spacing: 0.12em; text-transform: uppercase; color: var(--muted); }
  .filters { display: flex; gap: var(--s3) var(--s5); align-items: center; flex-wrap: wrap; }
  .filters :is(label, .field) {
    display: inline-flex;
    align-items: center;
    gap: var(--s2);
    font-size: var(--text-caption);
    letter-spacing: 0.02em;
    color: var(--muted);
    text-transform: uppercase;
  }
  .filters input, .filters :global(.ui-select) { text-transform: none; letter-spacing: 0; }
  .filters :global(.ui-select) { min-height: var(--ctl); background: var(--bg); }


  /* First-session sell onboarding - above the stats strip, dismissed once. */
  .sell-onboarding {
    flex-direction: row;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--s3);
  }
  .sell-onboarding .so-body { min-width: 0; }
  .sell-onboarding strong { color: var(--fg); font-weight: 600; font-size: var(--text-control); }
  .sell-onboarding p :global(b) { color: var(--fg); font-weight: 600; font-size: var(--text-control); }
  .sell-onboarding p { margin: var(--s1) 0 0; font-size: var(--text-control); line-height: 1.5; }
  .sell-onboarding .dismiss {
    background: transparent;
    border: none;
    color: var(--muted);
    font-size: var(--text-section);
    line-height: 1;
    cursor: pointer;
    padding: var(--s1);
    flex-shrink: 0;
  }
  .sell-onboarding .dismiss:hover { color: var(--fg); }

  /* Keep-copies nudge - one-time education after the onboarding card is
     dismissed; reappearing until dismissed is the intent (it's a habit, not
     a task). */
  .keep-nudge {
    flex-direction: row;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--s3);
    border-left: 3px solid var(--fg);
  }
  .keep-nudge .kn-body { min-width: 0; }
  .keep-nudge p { margin: 0; }
  .keep-nudge .ui-toolbar { margin-top: var(--s2); }
  .keep-nudge strong { display: block; color: var(--fg); font-weight: 600; font-size: var(--text-control); }
  .keep-nudge .muted { font-size: var(--text-control); line-height: 1.5; }
  .keep-nudge :global(code) { font-family: var(--font-mono); font-size: inherit; }
  .keep-nudge .dismiss {
    background: transparent;
    border: none;
    color: var(--muted);
    font-size: var(--text-section);
    line-height: 1;
    cursor: pointer;
    padding: var(--s1);
    flex-shrink: 0;
  }
  .keep-nudge .dismiss:hover { color: var(--fg); }

  /* Tag chip row - pills, OR-combined among themselves, AND with the filters
     row above. Inactive chips show the live row-count; zero-count chips stay
     visible (strikethrough+muted) so vocabulary is discoverable. Chip row caps
     at ~96px with internal vertical scroll. */
  /* Type chips take their own line under the presets - real inventories carry
     10–20 tags, which cannot share a 40px line with six presets. */
  .tagchips { gap: 0 var(--s2); }
  .tags-more {
    font: inherit; font-size: var(--text-caption); color: var(--fg);
    min-height: var(--ctl-xs); padding: 0 var(--s2);
    background: transparent; border: 1px dashed var(--border); border-radius: var(--radius-ctl); cursor: pointer;
  }
  .tags-more:hover, .tags-more[aria-expanded="true"] { border-color: var(--fg); }
  /* The full list takes its own line under the row and scrolls inside itself. */
  .all-tags {
    flex: 1 0 100%; display: grid; grid-template-columns: repeat(auto-fit, minmax(min(15rem, 100%), 1fr));
    gap: var(--s2); white-space: normal;
    max-height: 22rem; overflow-y: auto; padding: var(--s2) 0;
    border-top: 1px var(--rule) var(--hairline);
  }
  .tags-narrow-row { grid-column: 1 / -1; display: flex; flex-wrap: wrap; align-items: center; gap: var(--s1) var(--s3); }
  .tags-narrow { height: var(--ctl); width: 16rem; max-width: 100%; padding: 0 var(--s3); font-size: var(--text-control); }
  .tag-or-note.reserved, .tags-clear-slot.reserved { visibility: hidden; }
  /* Each group is its own bounded box; the small ones share a row. */
  .tagset {
    display: flex; flex-wrap: wrap; align-content: flex-start; align-items: center; gap: 0 var(--s2);
    padding: 0 var(--s2) var(--s1);
    background: var(--panel-2); border: 1px solid var(--border); border-radius: var(--radius-panel);
  }
  .tagset.wide { grid-column: 1 / -1; }
  .tagset-label {
    flex: 1 0 100%; margin: 0 calc(-1 * var(--s2)) var(--s1); padding: var(--s1) var(--s2);
    border-bottom: 1px var(--rule) var(--hairline);
    font: 600 var(--text-caption) var(--font-ui); letter-spacing: 0.08em; text-transform: uppercase; color: var(--muted);
  }
  .tags-none { grid-column: 1 / -1; margin: 0; color: var(--muted); font-size: var(--text-caption); }
  .chip {
    font: inherit;
    display: inline-flex;
    align-items: center;
    gap: var(--s1);
    /* Keeps a 24px target while drawing as text. */
    min-height: var(--ctl-xs);
    padding: 0 var(--s1);
    font-size: var(--text-control);
    color: var(--fg);
    background: transparent;
    border: 0;
    border-bottom: 2px solid transparent;
    border-radius: 0;
    cursor: pointer;
  }
  .chip:hover { border-bottom-color: var(--border); }
  .chip.active { border-bottom-color: var(--fg); font-weight: 600; }
  /* Reserves the bold width, so picking a tag does not nudge the ones after it. */
  .chip-label { display: inline-grid; }
  .chip-bold { font-weight: 600; height: 0; overflow: hidden; visibility: hidden; }
  .chip.zero { color: var(--muted); text-decoration: line-through; cursor: default; }
  /* Active filters are state you can remove, so they keep an outline. */
  .chip.fchip { border: 1px solid var(--border); padding: 0 var(--s2); font-size: var(--text-caption); }
  .chip.fchip:hover { border-color: var(--fg); }
  .chip-count { font: var(--text-caption) var(--font-mono); color: var(--muted); }
  .chip-clear {
    background: transparent;
    border: none;
    color: var(--muted);
    font-size: var(--text-caption);
    cursor: pointer;
    padding: var(--s1) var(--s2);
  }
  .chip-clear:hover { color: var(--bad); }

  /* Primary CTA inside the presets row - pushed to the far right via
     margin-left:auto so it doesn't visually mix with the chip-style
     presets next to it. Same colour family as the accent. */
  .list-cta {
    height: var(--ctl-lg);
    padding: 0 var(--s4);
    background: var(--accent);
    color: var(--on-accent);
    border: 1px solid var(--accent);
    font-weight: 600;
    white-space: nowrap;
  }
  .list-cta:hover:not(:disabled) { filter: brightness(1.1); }


  .picks-exp { font-size: var(--text-caption); }
  .picks-count { font-size: var(--text-caption); white-space: nowrap; }
  .picks-trades { font-size: var(--text-caption); display: inline-flex; flex-wrap: wrap; align-items: center; gap: var(--s1) var(--s2); }
  /* One cell per trade of the day: filled = the picks, outlined = free, faint = already traded. */
  .trade-gauge { display: inline-flex; flex-wrap: wrap; gap: 2px; }
  .trade-gauge i { display: block; width: 0.25rem; height: 0.75rem; }
  .trade-gauge i.plan { background: var(--rail-fg); }
  .trade-gauge i.free { box-shadow: inset 0 0 0 1px var(--rail-fg); }
  .trade-gauge i.spent { background: color-mix(in srgb, var(--rail-fg) 35%, var(--rail-bg)); }
  .cut-list { margin-left: var(--s3); }
  .pick-trade-count { display: block; font-family: var(--font-mono); font-size: var(--text-caption); color: var(--muted); }
  .cut-label { font-family: var(--font-ui); font-size: var(--text-caption); font-weight: 600; letter-spacing: 0.12em; text-transform: uppercase; margin-right: var(--s3); }
  .picks-all-snoozed { margin: 0; }
  /* Reasons wrap while the adjacent actions retain their own space. */
  .rs { display: flex; align-items: center; gap: var(--s2); min-height: var(--row); font-size: var(--text-control); color: var(--muted); }
  .rs.receipt { flex-wrap: wrap; row-gap: var(--s1); padding-block: var(--s1); }
  .rs .t { flex: 1 1 0; min-width: 0; white-space: normal; }
  /* A pick near its 90-day high reads in Sell now's green. */
  .rs.peak .t { color: var(--good); }
  /* Only the number is data; the unit reads as prose. */
  .rs > .tag { flex-shrink: 0; margin-inline-start: 0; }
  .pick-actions { display: inline-flex; align-items: center; gap: var(--s1); max-width: 100%; }
  .pick-list { font-size: var(--text-caption); line-height: var(--leading-control); min-height: var(--ctl-xs); padding: 0 var(--s2); white-space: normal; }
  .pick-snooze {
    background: transparent;
    border: none;
    color: var(--muted);
    font-size: var(--text-section);
    line-height: 1;
    cursor: pointer;
    padding: 0 var(--s1);
    height: var(--ctl-xs);
    min-width: 24px;
  }
  .pick-snooze:hover { color: var(--bad); }
  .card.empty.flush { border: none; padding: var(--s2) 0; background: transparent; }

  /* What the view, the ranking and the weekend are about gives way to the
     first pick. */
  @media (min-width: 901px) and (max-height: 600px) {
    .view-header > .lede, .picks-exp:not(.picks-blocked) { display: none; }
  }
  @media (min-width: 901px) and (max-height: 720px) {
    .keep-nudge { align-items: center; gap: var(--s2); padding-block: var(--s1); }
    .keep-nudge .kn-body { display: flex; align-items: center; gap: var(--s3); flex: 1; }
    .keep-nudge strong { display: inline; }
    .keep-nudge .ui-toolbar { flex: none; margin: 0 0 0 auto; }
  }
  @media (max-width: 35rem) {
    .cell.since { flex-basis: 100%; }
    .card.empty { align-items: flex-start; flex-direction: column; }
    .card.empty button { align-self: stretch; }
    .filters-panel {
      position: fixed;
      top: auto;
      right: 1rem;
      bottom: 1rem;
      left: 1rem;
      width: auto;
      max-height: calc(100dvh - 2rem);
    }
    .filters { align-items: stretch; flex-flow: column nowrap; }
    .filters label { justify-content: space-between; }
    .list-cta { width: 100%; }
    .rs { height: auto; min-height: var(--row); flex-wrap: wrap; padding: var(--s1) 0; }
    .rs .t { flex-basis: calc(100% - 2rem); white-space: normal; overflow: visible; }
  }
</style>
