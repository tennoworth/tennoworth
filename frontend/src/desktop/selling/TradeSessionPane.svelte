<script lang="ts">
  import { fitTable } from '../../ui/table-fit';
  import { useDesktopServices } from '../shell/desktop-context';
  const { desktopTradeSessionState, desktopLiveTopPrices, listenForTauriEvent, evaluateTradeSession } = useDesktopServices();
  import { onMount, onDestroy, untrack, type Snippet } from 'svelte';
  import BuyerAlternatives from './BuyerAlternatives.svelte';
  import { setAnswer } from './advice';
  import { busy, focusLater, roving } from '../../ui/keyboard-actions';
  import { LiveTopController } from './live-top.svelte';
  const liveTop = new LiveTopController({ desktopLiveTopPrices, listenForTauriEvent });
  onDestroy(() => liveTop.dispose());
  import { computeResults } from '../../domain/filter-engine';
  import { unrankedOwned } from '../../domain/market';
  import { SESSION_MODES, budgetFits, clampBudget, sessionBudget, sessionSetReferences, type SessionPlan, type SessionMode, type SessionRequest, type SessionRow, type SessionCandidate } from '../../domain/trade-session';
  import { sessionTradeLine } from './listing-review.svelte';
  
import { ALLOWANCE_CHANGED_EVENT } from '../../contracts/events';
  
  import { humanError } from '../../contracts/errors';
  import { plat, shortStamp } from '../../ui/format';
  import { formatLocale, i18n, t } from '../../i18n/i18n.svelte';
  import type { MessageKey } from '../../i18n/en';
  const MODE_TEXT: Record<SessionMode, [MessageKey, MessageKey]> = {
    fast: ['session.mode.fast', 'session.mode.fast.what'],
    'per-trade': ['session.mode.per-trade', 'session.mode.per-trade.what'],
    clear: ['session.mode.clear', 'session.mode.clear.what'],
    max: ['session.mode.max', 'session.mode.max.what'],
  };
  const CONFIDENCE: Record<string, MessageKey> = { scanned: 'session.confidence.scanned', tracked: 'session.confidence.tracked', estimated: 'session.confidence.estimated', unknown: 'session.confidence.unknown' };
  const confidenceWord = (value: string) => (CONFIDENCE[value] ? t(CONFIDENCE[value]) : value);
  /** A batch price far from what the row is judged against, in full: the 48h
   *  average, or the 90-day median of an item with no trade in 48 hours. */
  function cautionText(off: PriceOff): string {
    const pct = Math.abs(off.off ?? 0);
    const value = Number(off.reference.toFixed(2));
    if (off.anchor === 'median-90d') {
      return t((off.off ?? 0) < 0 ? 'session.cautionUnderMedian' : 'session.cautionOverMedian', { pct, median: value });
    }
    return t((off.off ?? 0) < 0 ? 'session.cautionUnder' : 'session.cautionOver', { pct, avg: value });
  }
  import type { Market, MarketItemEntry, OwnedRecord, TradeSessionState } from '../../contracts/data';
  import type { ScoredInventoryFact } from '../../contracts/generated/domain';
  import type { PriceOff, Verdict } from '../../contracts/generated/domain';
  import { steadyNumber } from '../../ui/steady-number';

  let { owned, market, advice, scanning, onscan, onreview, nativeFacts = new Map(), factsPhase = 'done', factsError = null, onretryFacts, availability, listingBlockReason = null, onrecheck, listingActionLabel, marketNotice, keep, pending, batchSaved = false, waitingSlugs = new Set(), active = true, sessionEpoch = 0 }: {
    keep?: Snippet;
    /** The interrupted-batch banner, shown here as on Sell. */
    pending?: Snippet;
    /** Whether a batch is saved; nothing new is sent until it is resumed or discarded. */
    batchSaved?: boolean;
    /** Items still to send or confirm in the saved batch. */
    waitingSlugs?: ReadonlySet<string>;
    /** Bumped when the WFM session changes; live prices belong to one account. */
    sessionEpoch?: number;
    /** Whether the view is on screen; it stays mounted while hidden. */
    active?: boolean;
    owned: Map<string, OwnedRecord>; market: Market | null;
    nativeFacts?: Map<string, ScoredInventoryFact>;
    /** Where the scoring behind `nativeFacts` stands: a batch planned from
     *  facts still loading, or from a failed scoring, would read as "nothing
     *  to sell" when the truth is "not calculated". */
    factsPhase?: 'idle' | 'loading' | 'done' | 'error';
    factsError?: string | null;
    onretryFacts?: () => void;
    advice: Map<string, Verdict>; scanning: boolean; onscan: () => Promise<void>;
    /** The plan to review, the request it was made from (the review plans
     *  again with it when a listing changed) and the state it was read with. */
    onreview: (plan: SessionPlan, request: SessionRequest, state: TradeSessionState) => void;
    availability?: ReadonlyMap<string, number>;
    listingBlockReason?: string | null;
    onrecheck?: () => void;
    listingActionLabel?: string;
    /** Shown in place of the batch while there are no prices to plan with. */
    marketNotice?: Snippet;
  } = $props();
  let mode = $state<SessionMode>('fast');
  let budget = $state<number | undefined>();
  let target = $state<number | undefined>();
  let sessionData = $state<TradeSessionState | null>(null);
  let error = $state<string | null>(null);
  let loading = $state(true);
  let liveBusy = $derived(liveTop.phase === 'running');
  let priceNote = $state<string | null>(null);
  let livePrices = $state<Record<string, Partial<MarketItemEntry>>>({});
  let priceSources = $state<Record<string, string>>({});
  let buyerSelection = $state<SessionRow | null>(null);
  const buyerButton = (key: string) => () => [...document.querySelectorAll<HTMLElement>('.compare-buyers')].find((el) => el.dataset.row === key);
  // The comparison opens in a row under its item; focus goes to it so it is
  // read, and back to the row's button when it closes.
  function compareBuyers(row: SessionRow) {
    buyerSelection = { ...row };
    focusLater(() => document.querySelector<HTMLElement>('.buyer-alternatives h3'));
  }
  function closeBuyers() {
    const key = buyerSelection?.key;
    buyerSelection = null;
    if (key) focusLater(buyerButton(key));
  }
  let disposed = false;
  let request = 0;
  let budgetInitialized = false;
  let lastPositiveBudget: number | null = null;
  let includeSets = $state(true);
  const filters = { minPrice: 0, minOwned: 0, typeFilter: 'all', hideAtLvl: Infinity,
    activeTags: new Set<string>(), vaultOnly: false, ducatsOnly: false, minVol: 0,
    minMedian: 0, typesAny: [], sparesOnly: false, adviceOnly: false };
  let listableSlugs = $derived.by(() => {
    const slugs = sessionData?.supported_slugs ?? sessionData?.snapshot_slugs;
    return slugs ? new Set(slugs) : undefined;
  });
  // Trade Session sells unranked copies; ranked ones are listed from Sell.
  // Each item's copies are counted natively: those a send may add, and those
  // its own listing already holds, which the row starts from.
  let parts = $derived(computeResults(unrankedOwned(owned), market, filters, nativeFacts, advice, availability).filter(r => !r.slug.endsWith('_set')).map(r => ({
    key: r.key, slug: r.slug, name: r.name, owned: r.owned, leveled: r.leveled,
    sellable: Math.min(r.sellable, copiesFree(r.slug)), subtype: r.subtype,
    ...(r.subtype ? {} : listedOn(r.slug)),
    type: r.type, hold: r.row_advice?.act === 'wait', waiting: waitingSlugs.has(r.slug),
    bulk: sessionData?.bulk_slugs.includes(r.slug) ?? false,
    supported: listableSlugs?.has(r.slug),
    market: { ...market!.items[r.slug], ...livePrices[r.slug] },
  })));
  /** The copies a send may add to the item's listing; the estimate while the orders are unread. */
  function copiesFree(slug: string): number {
    const copies = sessionData?.copies[slug];
    return copies ? copies.free ?? copies.estimated : 0;
  }
  function listedOn(slug: string): Pick<SessionCandidate, 'listed' | 'listed_per_trade' | 'holds' | 'listed_hidden' | 'verdict'> {
    const copies = sessionData?.copies[slug];
    return { listed: copies?.listed ?? 0, listed_per_trade: copies?.listed_per_trade ?? 0, holds: copies?.holds ?? null, listed_hidden: copies?.hidden ?? false, verdict: copies?.verdict };
  }
  // The sets the market prices, with each one's parts reference; their
  // copies are counted natively with the parts'. A set is offered only when
  // it sells better than its parts, the answer Sell and Set picks give, so
  // the batch never sells a set those views say to break up.
  let setRecipes = $derived(market && sessionData ? Object.fromEntries(Object.entries(sessionData.set_recipes ?? {}).filter(([slug]) => market.items[slug])) : {});
  let setReferences = $derived(market ? sessionSetReferences(parts, setRecipes, market.items) : []);
  let candidates = $derived.by<SessionCandidate[]>(() => {
    if (!includeSets || !market) return parts;
    const sets: SessionCandidate[] = Object.entries(setRecipes).filter(([slug]) => copiesFree(slug) > 0 && setReferences.find(set => set.slug === slug)?.set_wins === true).map(([slug, components]) => ({
      key: slug, slug, name: `${market.set_to_parts?.[slug]?.name ?? slug} Set`,
      // The parts back a set's listing too, so the sets they make count it.
      owned: setReferences.find(set => set.slug === slug)?.owned ?? 0,
      sellable: copiesFree(slug), ...listedOn(slug), leveled: 0, subtype: null, type: 'Set', hold: setAnswer(advice.get(slug), market.items[slug])?.act === 'wait', waiting: waitingSlugs.has(slug),
      bulk: false, supported: true, components, market: { ...market.items[slug], ...livePrices[slug] } }));
    return [...parts, ...sets];
  });
  // Signed out, locked or with listings unread, the batch is planned from the
  // copies the scan leaves after the keep rules. What is already listed may
  // hold some of them, so its figures read as estimates and nothing is sent.
  let estimated = $derived(!!listingBlockReason || (!!sessionData && !sessionData.orders_read));
  let plan = $state<SessionPlan>({ rows: [], trades: 0, listed_trades: 0, other_listings: null, total: 0, excluded: [], target: null, shortfall: null });
  let planning = $state(false);
  let planningError = $state<string | null>(null);
  /** Whether the shown plan was made from estimates, which a later read does not confirm. */
  let planEstimated = $state(false);
  /** The request the shown plan was made from, which the review plans again with. */
  let planned: SessionRequest | null = null;
  $effect(() => {
    // Until the session loads every quantity is 0, so there is nothing to plan.
    if (!sessionData) return;
    const input: SessionRequest = { candidates, mode, budget: budget ?? 0, target: target ?? null,
      remaining: sessionData.allowance.remaining ?? null, listings: sessionData.listings ?? null };
    const fromEstimates = estimated;
    let cancelled = false;
    planning = true;
    planningError = null;
    void evaluateTradeSession({ ...input, remaining: input.remaining ?? undefined, listings: input.listings ?? undefined }).then(next => {
      if (!cancelled) { plan = next; planEstimated = fromEstimates; planned = input; }
    }).catch(e => {
      if (!cancelled) planningError = humanError(e);
    }).finally(() => {
      if (!cancelled) planning = false;
    });
    return () => { cancelled = true; };
  });
  let cap = $state(0);
  let retained = $state<{ plan: SessionPlan; estimated: boolean } | null>(null);
  $effect(() => { if (plan.rows.length > 0) retained = { plan, estimated: planEstimated }; });
  let display = $derived(cap === 0 && retained ? retained.plan : plan);
  let displayEstimated = $derived(estimated || (cap === 0 && retained ? retained.estimated : planEstimated));
  // A comparison whose row leaves the batch, or comes back, moves to its new
  // place and fetches again; focus inside it follows to its title.
  let buyerInBatch = $derived(!!buyerSelection && display.rows.some((row) => row.key === buyerSelection?.key));
  $effect(() => {
    void buyerInBatch;
    untrack(() => { if (buyerSelection) focusLater(() => document.querySelector<HTMLElement>('.buyer-alternatives h3'), { ifDropped: true }); });
  });
  let allowance = $derived(sessionData?.allowance);
  // Once listing opens, the estimates on screen are counted again before the
  // batch can be reviewed; once it closes, they stop counting the account's
  // orders. Orders that still cannot be read leave a batch of estimates, which
  // its review counts against the account before anything is sent.
  let recounting = $state(false);
  let wasBlocked = untrack(() => !!listingBlockReason);
  $effect.pre(() => {
    const blocked = !!listingBlockReason;
    untrack(() => {
      if (blocked !== wasBlocked) { recounting = !blocked; void refresh(); }
      wasBlocked = blocked;
    });
  });
  // An empty batch counts as 0 listings only once something was planned from
  // real quantities; a failed or pending read has no total to show.
  let planKnown = $derived(display.rows.length > 0 || (!!sessionData && !planning && !planningError && !factsError && factsPhase !== 'loading'));
  // Why Review batch is off, said beside it. The listing block and a failed
  // plan have notices of their own; an empty batch says why below.
  let reviewBlock = $derived.by<string | null>(() => {
    if (loading || planning || listingBlockReason || planningError || error) return null;
    if (batchSaved) return t('session.batchSaved');
    if (allowance?.remaining == null) return t('session.scanForAllowance');
    if (allowance.remaining === 0) return null;
    if (!budgetFits(budget, cap)) return t('session.budgetRange', { count: cap });
    return null;
  });
  // An empty batch says what kept the items out, in the native planner's
  // words, rather than a list of things to try: the one reason when they
  // share it, else the list of reasons opens below.
  let topExclusion = $derived.by(() => {
    const counts = new Map<string, number>();
    for (const row of plan.excluded) counts.set(row.reason, (counts.get(row.reason) ?? 0) + 1);
    return [...counts].sort((a, b) => b[1] - a[1])[0] ?? null;
  });

  async function refresh() {
    const current = ++request;
    try {
      const next = await desktopTradeSessionState();
      if (disposed || current !== request) return;
      if (!next?.allowance || !next.copies || !Array.isArray(next.bulk_slugs)) throw new Error(t('session.dataUnavailable'));
      if (sessionData && sessionData.allowance.snapshot_id !== next.allowance.snapshot_id) retained = null;
      sessionData = next;
      const planned = sessionBudget({ budget: budget ?? null, last_positive: lastPositiveBudget, remaining: next.allowance.remaining ?? null, initialized: budgetInitialized });
      budget = planned.budget ?? undefined;
      cap = planned.cap;
      lastPositiveBudget = planned.last_positive;
      budgetInitialized = planned.initialized;
      error = null;
    } catch (e) {
      if (!disposed && current === request) error = humanError(e);
    } finally { if (!disposed && current === request) { loading = false; recounting = false; } }
  }

  async function scan() { await onscan(); await refresh(); }

  async function refreshPrices() {
    priceNote = null;
    const rows = plan.rows;
    const quotes = await liveTop.check(rows.map(r => ({ slug: r.slug, rank: 0, subtype: null })));
    if (disposed) return;
    if (!quotes) { priceNote = liveTop.error; return; }
    let failed = 0;
    const next = { ...livePrices };
    const sources = { ...priceSources };
    for (const row of rows) {
      const q = quotes.find(q => q.slug === row.slug && (q.rank ?? 0) === 0 && q.subtype == null);
      if (!q || q.error) { failed++; continue; }
      next[q.slug] = { low_sell: q.low_sell ?? 0, top_buy: q.top_buy ?? 0, price_basis: 'unit' };
      sources[q.slug] = t(q.low_sell == null ? 'session.noLiveAsk' : 'session.liveChecked', { time: new Date().toLocaleTimeString(formatLocale()) });
    }
    livePrices = next;
    priceSources = sources;
    priceNote = failed ? t('session.checksFailed', { count: failed }) : t('session.competitorsChecked');
  }

  // Live prices were fetched for the previous account (its platform, its own
  // orders excluded), so a new session starts from the cached snapshot again.
  let pricesEpoch = untrack(() => sessionEpoch);
  $effect(() => {
    const epoch = sessionEpoch;
    untrack(() => {
      if (epoch === pricesEpoch) return;
      pricesEpoch = epoch;
      liveTop.reset();
      livePrices = {};
      priceSources = {};
      priceNote = null;
    });
  });

  // Back on screen after being hidden: refresh at once rather than at the next poll.
  let wasActive = untrack(() => active);
  $effect(() => {
    const onScreen = active;
    untrack(() => { if (onScreen && !wasActive) void refresh(); wasActive = onScreen; });
  });

  onMount(() => {
    void refresh();
    const stop = listenForTauriEvent(ALLOWANCE_CHANGED_EVENT, () => void refresh());
    const timer = setInterval(() => { if (active) void refresh(); }, 10_000);
    return () => { disposed = true; clearInterval(timer); stop(); };
  });
</script>

<section class="view-header">
  <h2>{t('session.title')}</h2>
  <p class="lede">{t('session.lede')}</p>
</section>
{@render keep?.()}
{@render pending?.()}

<div class="ui-stack">
  <section class="ui-panel session-setup" aria-label={t('session.setup')}>
    <div class="ui-toolbar planning-controls">
      <div class="ui-field">
        <span>{t('session.goal')}</span>
        <div class="ui-segmented modes" role="group" aria-label={t('session.intent')} {@attach roving()}>
          {#each SESSION_MODES as choice}
            <button aria-pressed={mode === choice.id} title={t(MODE_TEXT[choice.id][1])}
              disabled={cap === 0 && !!retained} onclick={() => mode = choice.id}>{t(MODE_TEXT[choice.id][0])}</button>
          {/each}
        </div>
      </div>
      <label class="ui-field budget-field">{t('session.budget')}
        <input class="ui-input" aria-label={t('session.budget')} type="number" {@attach steadyNumber} min="1" max={cap} step="1"
          bind:value={budget} disabled={cap === 0} aria-describedby={cap > 0 ? 'budget-limit' : undefined}
          aria-invalid={cap > 0 && !budgetFits(budget, cap) ? 'true' : undefined}
          onchange={() => { if (budget != null) budget = clampBudget(budget, cap); }} />
      </label>
      {#if cap > 0}<span class="muted" id="budget-limit">{t(cap === allowance?.remaining ? 'session.cantExceed' : 'session.upTo', { count: cap })}</span>{/if}
    </div>
    <p class="muted">{t(MODE_TEXT[mode][1])}</p>
    <details class="session-options">
      <summary>{t('session.targetAndSets')}</summary>
      <div class="ui-toolbar">
        <label class="ui-field">{t('session.target')}
          <input class="ui-input" aria-label={t('session.targetLabel')} type="number" {@attach steadyNumber} min="1" step="1" bind:value={target} placeholder={t('session.noTarget')} disabled={cap === 0 && !!retained} />
        </label>
        <label class="sets-check"><input type="checkbox" bind:checked={includeSets} disabled={cap === 0 && !!retained} /> {t('session.includeSets')}</label>
      </div>
    </details>
    <div class="ui-toolbar allowance-status">
      <strong>
        {#if loading}{t('session.readingAllowance')}
        {:else if allowance?.remaining != null}
          {t(allowance.confidence === 'estimated' ? 'session.aboutTradesLeft' : 'session.tradesLeft', { count: allowance.remaining })}{#if allowance.mastery_rank != null}{t('session.mr', { rank: allowance.mastery_rank })}{/if}
        {:else}{t('session.allowanceUnknown')}{/if}
      </strong>
      <button class="btn" onclick={scan} disabled={scanning}>{t(scanning ? 'session.scanning' : 'session.scan')}</button>
      {#if error}<button class="btn ghost" onclick={refresh}>{t('session.retry')}</button>{/if}
    </div>
    {#if allowance?.observed_at}
      <p class="muted">{t('session.lastScan', { time: shortStamp(allowance.observed_at * 1000), confidence: confidenceWord(allowance.confidence) })}{#if allowance.monitoring}{t('session.tracking')}{/if}</p>
    {/if}
    {#if allowance?.reason}<p class="muted">{allowance.reason}</p>{/if}
    {#if error}<p class="ui-notice" data-tone="bad" role="alert">{error}</p>{/if}
    {#if !loading && allowance?.remaining === 0}
      <p class="ui-notice">{t('session.noTrades')}</p>
    {/if}
  </section>

  <section class="wrap tw session-batch" aria-label={t('session.batch')}>
    <div class="rail"><h3>{t('session.batch')}</h3><span class="exp">{t('session.reviewFirst')}</span></div>
    <div class="ui-stack session-body">
    {#if factsError}<p class="ui-notice" data-tone="bad" role="alert">{t('shell.salesUnavailable', { error: factsError })} {#if onretryFacts}<button class="btn" onclick={onretryFacts}>{t('shell.retryCalculations')}</button>{/if}</p>
    {:else if factsPhase === 'loading'}<p class="ui-notice" role="status">{t('shell.calculating')}</p>{/if}
    {#if listingBlockReason}<p class="ui-notice" data-tone="warn" role="status">{listingBlockReason} {#if onrecheck}<button class="btn" onclick={onrecheck}>{listingActionLabel ?? t('sell.checkListings')}</button>{/if}</p>{/if}
    {#if marketNotice}{@render marketNotice()}
    {:else}
    {#if !sessionData}<p class="muted" role="status">{t(error ? 'session.notLoaded' : 'session.updating')}</p>{/if}
    <div class="ui-toolbar">
      {#if planKnown}<h3>{t(displayEstimated ? 'session.summaryEstimated' : 'session.summary', { listings: display.rows.length, total: display.total.toLocaleString(formatLocale()) })}</h3>{/if}
      <button class="btn ghost" onclick={refreshPrices} disabled={planning || !!planningError || !plan.rows.length || cap === 0} {@attach busy(() => liveBusy)}>
        {t(liveBusy ? 'session.checkingPrices' : 'session.checkPrices')}
      </button>
      <button class="btn primary" disabled={!!listingBlockReason || batchSaved || loading || recounting || planning || !!planningError || !!error || !budgetFits(budget, cap) || !plan.rows.length || liveBusy}
        aria-describedby={reviewBlock ? 'review-block' : undefined}
        onclick={() => !listingBlockReason && !batchSaved && !recounting && sessionData && planned && onreview(plan, planned, sessionData)}>{t('session.review')}</button>
      {#if reviewBlock}<span class="muted" id="review-block">{reviewBlock}</span>{/if}
    </div>
    {#if planKnown}<p class="trade-line">{displayEstimated ? t('session.tradeLineEstimated', { trades: display.trades }) : sessionTradeLine(display.trades, display.listed_trades, allowance?.remaining ?? null)}</p>{/if}
    {/if}
    {#if !marketNotice && sessionData && !sessionData.orders_read}<p class="ui-notice" data-tone="warn" role="status">{t('session.ordersUnread')}</p>
    {:else if display.other_listings}<p class="muted">{t('session.otherListings', { count: display.other_listings })}</p>{/if}
    {#if display.rows.length}<p class="muted">{t('session.potentialNote', { age: market?.updated_at ? shortStamp(market.updated_at) : t('session.unknownAge') })}</p>{/if}
    {#if planning || recounting}<p role="status">{t('session.updating')}</p>{/if}
    {#if planningError}<p class="ui-notice" data-tone="bad" role="alert">{t('session.planError', { error: planningError })}</p>{/if}
    {#if priceNote}<p role="status">{priceNote}</p>{/if}
    {#if display.target != null}
      <p class="ui-notice" data-tone={display.shortfall === 0 && !displayEstimated ? 'good' : undefined}>
        <span>{display.shortfall === 0 ? t('session.covered') : t('session.short', { amount: display.shortfall?.toLocaleString(formatLocale()) ?? '' })}</span>
      </p>
    {/if}
    {#if display.rows.length}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard focus is needed to scroll the wide table.) -->
      <div class="wrap tw"><div class="scroll" {@attach fitTable} tabindex="0" role="region" aria-label={t('session.tableLabel')}>
        <table class="tw session-table">
          <thead><tr><th class="l">{t('session.col.item')}</th><th data-group title={t('session.col.qtyTitle')}>{t('session.col.qty')}</th><th title={t('session.col.perTradeTitle')}>{t('session.col.perTrade')}</th><th title={t('session.col.tradesTitle')}>{t('session.col.trades')}</th><th data-group>{t('session.col.ask')}</th><th data-drop="1">{t('session.col.bid')}</th><th data-group data-key>{t('session.col.potential')}</th><th class="l" data-group>{t('session.col.why')}</th></tr></thead>
          <tbody>
            {#each display.rows as row (row.key)}
              <tr data-report-item={row.slug} data-report-name={row.name}>
                <td class="l">{row.name}<small>{t(displayEstimated ? 'session.rowCountsEstimated' : 'session.rowCounts', { sellable: row.sellable, owned: row.owned })}</small>
                  {#if row.listed}
                    <!-- The relist moves the live order's price too, which the player should see before sending. -->
                    {const from = $derived(sessionData?.copies[row.slug]?.listed_platinum)}
                    <small>{from != null && Number(from.toFixed(2)) !== row.platinum ? t('session.listedCut', { listed: row.listed, from: Number(from.toFixed(2)), to: row.platinum }) : t('session.listedNote', { listed: row.listed })}</small>
                  {/if}
                  {#if row.components}
                    {const reference = $derived(setReferences.find(set => set.slug === row.slug)?.parts_price ?? null)}
                    {const prefix = $derived(row.name.replace(/ Set$/, ' '))}
                    <small>{t('session.perSet', { parts: Object.entries(row.components).map(([slug, count]) => {
                      const name = parts.find(part => part.slug === slug)?.name ?? slug;
                      return `${name.startsWith(prefix) ? name.slice(prefix.length) : name}${count > 1 ? ` ×${count}` : ''}`;
                    }).join(', ') })}</small>
                    {#if reference != null}<small>{t('session.setWins', { reference: `${plat(reference)}p` })}</small>{/if}
                  {/if}
                  <button class="btn ghost xs compare-buyers" data-row={row.key} aria-expanded={buyerSelection?.key === row.key} aria-label={t('session.compareBuyersFor', { item: row.name })} onclick={() => compareBuyers(row)}>{t('session.compareBuyers')}</button>
                </td>
                <td>{row.quantity}</td><td>{row.per_trade}</td><td>{row.trades}</td><td>{row.platinum}p<small>{priceSources[row.slug] ?? t('session.cachedReference')}</small>{#if row.price_off?.off != null}
                  <!-- A compact marker keeps the narrow price cell to one line; the Why column says it in full. -->
                  <small class="caution caution-edge">{t(row.price_off.off < 0 ? 'session.priceUnder' : 'session.priceOver', { pct: Math.abs(row.price_off.off) })}</small>
                {/if}</td>
                <td>{row.bid == null ? t('session.unknown') : `${Number(row.bid.toFixed(2))}p`}</td><td>{(row.quantity - (row.listed ?? 0)) * row.platinum}p</td><td class="reason">{row.reason}{#if row.price_off?.off != null}<span class="caution-note">{cautionText(row.price_off)}</span>{/if}</td>
              </tr>
              {#if buyerSelection?.key === row.key}
                <tr class="drawer-row">
                  <td colspan="8">
                    {#key buyerSelection}
                      <BuyerAlternatives slug={buyerSelection.slug} name={buyerSelection.name} quantity={buyerSelection.quantity}
                        ask={buyerSelection.platinum} onclose={closeBuyers} />
                    {/key}
                  </td>
                </tr>
              {/if}
            {/each}
          </tbody>
        </table></div>
      </div>
      <p class="muted">{t('session.tradesNote')}</p>
    {:else if sessionData && !marketNotice && !loading && !planning && !planningError && factsPhase !== 'loading' && !factsError}
      <!-- The planner words its reasons in English, so other languages do not quote one in their headline; the list below still shows it. -->
      {#if topExclusion && topExclusion[1] === plan.excluded.length && i18n.language === 'en'}
        <p>{t('session.noBatchBecause', { reason: topExclusion[0], count: topExclusion[1] })}</p>
      {:else if topExclusion}
        <p>{t('session.noBatchMixed', { count: plan.excluded.length })}</p>
      {:else}
        <p>{t('session.noBatch')}</p>
      {/if}
    {/if}
    {#if plan.excluded.length}
      <details open={!display.rows.length && plan.excluded.length <= 6}><summary>{t('session.excluded', { count: plan.excluded.length })}</summary>
        <ul>{#each plan.excluded as row}<li>{row.name}: {row.reason}</li>{/each}</ul>
      </details>
    {/if}
    </div>
  </section>
  <!-- A comparison whose row left the batch (a smaller budget) stays open below it. -->
  {#if buyerSelection && !buyerInBatch}
    {#key buyerSelection}
      <BuyerAlternatives slug={buyerSelection.slug} name={buyerSelection.name} quantity={buyerSelection.quantity}
        ask={buyerSelection.platinum} onclose={closeBuyers} />
    {/key}
  {/if}
</div>

<style>
  .planning-controls { align-items: end; gap: var(--s3) var(--s4); }
  .session-setup { gap: var(--s2); }
  .budget-field input { width: 5rem; }
  .session-options { padding-block: var(--s2); border-block: 1px var(--rule) var(--hairline); }
  .session-options > .ui-toolbar { margin-top: var(--s2); gap: var(--s4); align-items: end; }
  .sets-check { display: flex; align-items: center; gap: var(--s2); min-height: var(--ctl-lg); }
  .allowance-status { font-size: var(--text-control); }
  .session-body { padding: var(--s3) var(--inset); }
  /* Sized by content, so headers and figures are never cut off; Item takes
     the rest and Why wraps when room runs short. Below the 1200px window the
     table scrolls in its box. */
  .session-table th.l:first-child { width: 100%; min-width: 9rem; }
  .session-table th.l:last-child { width: auto; min-width: 8rem; }
  .reason { min-width: 18rem; white-space: normal; font-family: var(--font-body); }
  .session-table tr.drawer-row > td { background-color: var(--panel-2); height: auto; padding: 0; overflow: visible; text-align: left; font-family: var(--font-body); white-space: normal; }
  /* The comparison keeps to the visible box while the session table scrolls
     sideways; its own buyer table scrolls inside it. */
  .scroll { container-type: inline-size; }
  .drawer-row td > :global(.buyer-alternatives) { position: sticky; left: 0; box-sizing: border-box; width: 100cqi; max-width: 100cqi; margin: 0; }
  /* Fitting lets every column give way, and the Item column takes the slack;
     the Why column keeps room for its reason and a price caution, so neither
     stretches the row. */
  .scroll:global([data-fit="1"]) > .session-table th.l:last-child { min-width: 14rem; }
  /* The review's own caution, shown before the review opens. */
  small.caution { padding-left: var(--s2); color: var(--fg); text-align: left; white-space: nowrap; }
  .caution-note { display: block; }
  small { display: block; font-family: var(--font-body); font-size: var(--text-caption); color: var(--muted); line-height: var(--leading-body); white-space: normal; }
  h3 { font-size: var(--text-section); margin: 0; }
  .trade-line { font-size: var(--text-control); font-variant-numeric: tabular-nums; }
  p { margin: 0; }
  .ui-input { max-width: 12rem; }
</style>
