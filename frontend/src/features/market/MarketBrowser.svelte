<script lang="ts">
  import { fitTable } from '../../ui/table-fit';
  import { pilotItems, itemPath } from './pages';
  import { keyboard, searchShortcut, tableNavigation } from '../../ui/keyboard.svelte';
  import { buildMetaDrift } from '../../domain/meta-drift';
  import { baroLocation, humanWindow, per100Ducats, plat, wfmItemUrl } from '../../ui/format';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import Rich from '../../ui/Rich.svelte';
  import { onMount, onDestroy, type Snippet } from 'svelte';
  import type { Market } from '../../contracts/data';
  import {
    buildBrowseIndex,
    searchMatches,
    topMovers,
    vaultedTop,
    dispositionChanges,
    handoffSample,
    baroStockList,
    type BrowseRow,
    type HandoffRow,
  } from '../../domain/market-browse';
  import Sparkline from '../../ui/Sparkline.svelte';
  import AvgPrice from '../../ui/AvgPrice.svelte';
  import { avgIsMedian } from '../../domain/avg-basis';
  import Pager from '../../ui/Pager.svelte';
  import { pageWindow } from '../../ui/paging';
  import { hasSparkline } from '../../ui/sparkline';
  import { yearViews, type History, type HistorySeries } from '../../domain/history';
  import { baroPhase, stockIsCurrent } from '../../domain/baro-board';
  import type { YearStats } from '../../contracts/generated/web';
  import MetaDriftPanel from './MetaDriftPanel.svelte';
  import { shimmer, type ShimmerMode } from '../../ui/shimmer';

  // Powered by the already-loaded market.json - the only fetch this component
  // can trigger is the optional year-long history, and only when the user
  // flips the "1 year" toggle (App passes the transport's loader so the
  // desktop keeps its egress in Rust).
  //
  // Every list is a table on the workspace's row anatomy
  // (28px head · 32px rows · mono numbers · same column names), so a visitor
  // reads the same columns here that the app ranks their inventory by. Own,
  // Priority and Stack value need the desktop scan; `handoff` renders sample
  // rows with them filled.
  let {
    market,
    staleness = null,
    freshness = 'unknown',
    loadHistory = null,
    handoff = undefined,
    syncUrl = false,
  }: {
    market: Market;
    staleness?: string | null;
    freshness?: 'fresh' | 'aging' | 'stale' | 'unknown';
    loadHistory?: (() => Promise<History | null>) | null;
    /** Hosted only: the hand-off panel (same rows, completed + install). */
    handoff?: Snippet<[HandoffRow[]]>;
    /** Hosted only: mirror the search in `?q=` so Back from an item restores it. */
    syncUrl?: boolean;
  } = $props();

  // svelte-ignore state_referenced_locally
  let query = $state(syncUrl ? new URLSearchParams(window.location.search).get('q') ?? '' : '');
  // Rewrites the current entry rather than pushing one per keystroke. Debounced
  // because Safari throws once a page calls replaceState 100 times in 10 seconds,
  // which a held Backspace reaches; blur flushes so a clicked result never
  // leaves before its query is in the URL.
  let urlTimer: ReturnType<typeof setTimeout> | undefined;
  function writeQueryUrl(): void {
    clearTimeout(urlTimer);
    urlTimer = undefined;
    const url = new URL(window.location.href);
    const next = query.trim() ? query : null;
    if (url.searchParams.get('q') === next) return;
    if (next === null) url.searchParams.delete('q');
    else url.searchParams.set('q', next);
    window.history.replaceState(window.history.state, '', url);
  }
  function scheduleQueryUrl(): void {
    if (!syncUrl) return;
    clearTimeout(urlTimer);
    urlTimer = setTimeout(writeQueryUrl, 250);
  }
  let searchFocused = $state(false);
  // Quietly shimmers at rest; in full while focused and waiting for a query, and
  // quiet again once results show so the eye moves to the table.
  let searchShimmer = $derived<ShimmerMode>(searchFocused && !query.trim() ? 'live' : 'idle');

  // 1-year view (history.json, on demand).
  let showYear = $state(false);
  let history = $state<History | null>(null);
  type HistState = 'idle' | 'loading' | 'ready' | 'unavailable';
  let histState = $state<HistState>('idle');
  async function toggleYear(): Promise<void> {
    showYear = !showYear;
    if (showYear && histState === 'idle' && loadHistory) {
      histState = 'loading';
      history = await loadHistory();
      histState = history ? 'ready' : 'unavailable';
    }
  }
  let yearMode = $derived(showYear && histState === 'ready');

  // Index + the standing reports are pure derivations of the snapshot.
  let index = $derived(buildBrowseIndex(market));
  const SEARCH_PREVIEW = 12;
  // Show all pages through the matches: "prime" alone matches hundreds, each
  // row with its own sparkline.
  const SEARCH_PAGE = 50;
  let resultsAll = $state(false);
  let resultsPage = $state(0);
  let search = $derived(resultsAll
    ? searchMatches(market, index, query, SEARCH_PAGE, resultsPage * SEARCH_PAGE)
    : searchMatches(market, index, query, SEARCH_PREVIEW));
  let results = $derived(search.rows);
  let resultsWindow = $derived(pageWindow(search.total, resultsPage, SEARCH_PAGE));
  let firstResult = $state<HTMLElement>();
  // Enter takes the keyboard to the first result. A lone match with a page on
  // this site opens that page; one that would leave for warframe.market only
  // takes focus, so the visitor is never sent away by a keypress.
  function onSearchKey(event: KeyboardEvent): void {
    if (event.key !== 'Enter' || event.isComposing || !results.length) return;
    const link = firstResult?.querySelector<HTMLAnchorElement>('td.l a');
    if (!link) return;
    event.preventDefault();
    if (search.total === 1 && !link.target) link.click(); else link.focus();
  }
  let movers = $derived(topMovers(market, index, { minVol: 20, minPrice: 10, limit: 8 }));
  let vaulted = $derived(vaultedTop(market, index, 8));
  let dispoChanges = $derived(dispositionChanges(market, 12));
  const CONTEXT_PREVIEW = 10;
  const BARO_PREVIEW = 5;
  let dispoAll = $state(false);
  let baroStockAll = $state(false);
  let hasMeta = $derived(!!buildMetaDrift(market));
  let contextTab = $state<'meta' | 'dispo'>('meta');
  let contextTabs = $derived([
    ...(hasMeta ? [{ id: 'meta' as const, label: t('market.metaDrift'), count: null }] : []),
    ...(dispoChanges.length ? [{ id: 'dispo' as const, label: t('market.dispositions'), count: dispoChanges.length }] : []),
  ]);
  let shownTab = $derived(contextTabs.some((tab) => tab.id === contextTab) ? contextTab : contextTabs[0]?.id);
  function onContextKey(event: KeyboardEvent): void {
    const ids = contextTabs.map((tab) => tab.id);
    const at = ids.indexOf(shownTab ?? ids[0]);
    const next = event.key === 'ArrowRight' ? (at + 1) % ids.length : event.key === 'ArrowLeft' ? (at - 1 + ids.length) % ids.length : event.key === 'Home' ? 0 : event.key === 'End' ? ids.length - 1 : -1;
    if (next < 0) return;
    event.preventDefault();
    contextTab = ids[next];
    document.getElementById(`ctx-tab-${ids[next]}`)?.focus();
  }
  let sample = $derived(handoff ? handoffSample(market, index) : []);
  // One native call for every row the 1-year columns show.
  let years = $derived.by(() => {
    const out = new Map<string, { stats: YearStats; spark: number[] }>();
    if (!yearMode || !history) return out;
    const shown = [...new Set([...results, ...movers.risers, ...movers.fallers, ...vaulted].map((r) => r.slug))];
    const series = shown.flatMap((slug): Array<[string, HistorySeries]> => {
      const s = history!.items[slug];
      return s ? [[slug, s]] : [];
    });
    yearViews(series.map(([, s]) => s)).forEach(({ stats, weekly }, i) => {
      if (stats) out.set(series[i]![0], { stats, spark: weekly });
    });
    return out;
  });
  function yearFor(slug: string) {
    return years.get(slug) ?? null;
  }
  function dispoDelta(from: number, to: number): string {
    const d = to - from;
    return `${d > 0 ? '+' : ''}${d.toFixed(2)}`;
  }
  function seenDate(iso: string): string {
    const at = Date.parse(iso);
    return Number.isFinite(at) ? new Date(at).toLocaleDateString(formatLocale(), { month: 'short', day: 'numeric' }) : '';
  }

  // Baro schedule and the last captured stock. market.json
  // carries activation/expiry/location and, when the scrape saw a visit, his
  // inventory - joined to prices through the catalog so the card can say what
  // each ducat item averages on WFM right now.
  let baro = $derived.by(() => {
    const b = market?.baro;
    if (!b) return null;
    return { ...b, location: baroLocation(b.location) };
  });
  let baroStock = $derived(baroStockList(market));
  let baroStockIsPast = $derived(Boolean(market?.baro) && !stockIsCurrent(market?.baro?.inventory_for, market?.baro?.activation));

  // A minute-resolution clock so the countdown ticks without a reload. Written
  // only by the interval (never read+written inside an $effect).
  let now = $state(Date.now());
  let timer: ReturnType<typeof setInterval> | undefined;
  onMount(() => {
    timer = setInterval(() => { now = Date.now(); }, 60000);
  });
  onDestroy(() => {
    if (timer) clearInterval(timer);
    clearTimeout(urlTimer);
  });

  const PHASE_LABEL = { here: 'market.leavesIn', incoming: 'market.arrivesIn', unknown: 'market.nextVisit' } as const;
  let baroState = $derived.by(() => {
    if (!baro) return null;
    const p = baroPhase(baro.activation, baro.expiry, now);
    return { ...p, label: t(PHASE_LABEL[p.phase]) };
  });

  function ratioText(r: number): string {
    return Number.isFinite(r) ? r.toFixed(2) : '-';
  }
</script>

{#snippet itemCell(r: BrowseRow, vaultTag = true)}
  <a href={handoff && pilotItems.includes(r.slug) ? itemPath(r.slug) : wfmItemUrl(r.slug)} target={handoff && pilotItems.includes(r.slug) ? undefined : "_blank"} rel="noopener noreferrer" title={r.name}>{r.name}</a>
  {#if r.vault === 'vaulted' && vaultTag}
    <span class="tag vaulted" title={t('market.vaultedHelp')}>{t('market.vaulted')}</span>
  {:else if r.vault === 'vaulting-soon'}
    <span class="tag soon" title={t('market.soonHelp')}>{t('market.soon')}</span>
  {/if}
{/snippet}

{#snippet deltaCell(r: BrowseRow)}
  {#if yearMode}
    {const y = $derived(yearFor(r.slug))}
    {#if y && y.stats.deltaPct != null && Math.abs(y.stats.deltaPct) >= 1}
      {#if y.stats.deltaPct > 0}
        <span class="up" title={t('market.yearUp', { pct: y.stats.deltaPct.toFixed(0), from: y.stats.baseline, to: y.stats.latest, low: y.stats.low, high: y.stats.high })}>▲{y.stats.deltaPct.toFixed(0)}%</span>
      {:else}
        <span class="down" title={t('market.yearDown', { pct: Math.abs(y.stats.deltaPct).toFixed(0), from: y.stats.baseline, to: y.stats.latest, low: y.stats.low, high: y.stats.high })}>▼{Math.abs(y.stats.deltaPct).toFixed(0)}%</span>
      {/if}
    {:else}
      <span class="flat">·</span>
    {/if}
  {:else if r.deltaPct != null && Math.abs(r.deltaPct) >= 1}
    {#if r.deltaPct > 0}
      <span class="up" title={t('market.medianUp', { pct: r.deltaPct.toFixed(0) })}>▲{r.deltaPct.toFixed(0)}%</span>
    {:else}
      <span class="down" title={t('market.medianDown', { pct: Math.abs(r.deltaPct).toFixed(0) })}>▼{Math.abs(r.deltaPct).toFixed(0)}%</span>
    {/if}
  {:else}
    <span class="flat" title={t('market.flat')}>·</span>
  {/if}
{/snippet}

{#snippet trendCell(r: BrowseRow, w: number, h: number)}
  {#if yearMode}
    {const y = $derived(yearFor(r.slug))}
    {#if y}
      {#if hasSparkline(y.spark)}
        <Sparkline class="spark year" series={y.spark} width={w} height={h}
          title={t('market.yearSpark', { low: y.stats.low, high: y.stats.high, days: y.stats.tradedDays })} />
      {/if}
    {:else}
      <span class="thin-hist" title={t('market.thinHelp')}>{t('market.thin')}</span>
    {/if}
  {:else if hasSparkline(r.medians_7d)}
    <Sparkline series={r.medians_7d} width={w} height={h} baseline={r.median90}
      title={r.median90 != null ? t('market.sparkMedian', { values: r.medians_7d.join(', '), median: r.median90 }) : t('market.spark', { values: r.medians_7d.join(', ') })} />
  {:else}
    <span class="faint">-</span>
  {/if}
{/snippet}

<!-- A price cell's value; missing stays "-" without a unit. -->
{#snippet price(v: number | null | undefined)}{plat(v)}{#if plat(v) !== '-'}<span class="unit">p</span>{/if}{/snippet}

<!-- Explains the asterisk on an Avg that is the 90-day median, in words a
     phone shows without hover. -->
{#snippet medianNote(rows: BrowseRow[])}
  {#if rows.some((r) => avgIsMedian(r.avg, r.vol))}
    <div class="line median-note"><span class="exp"><span aria-hidden="true">*</span> {t('market.medianAvg')}</span></div>
  {/if}
{/snippet}

<!-- Mini table: Item · Avg · Δ 90d · Trend · Vol 48h (+ Ducats). The price sits
     beside the name so a phone shows it first; trend and volume hide before it.
     Number columns size to their content, so a big move ("▲153%") or a busy
     item's volume is never cut. -->
{#snippet miniTable(rows: BrowseRow[], sortedKey: 'delta' | 'avg', ducats: boolean, emptyText: string, label: string)}
  {#if rows.length}
    <div class="scroll" {@attach fitTable} {@attach tableNavigation(() => label)}>
    <table class={['tw mini-table', { 'with-ducats': ducats }]}>
      <thead><tr>
        <th class="l">{t('market.col.item')}</th>
        <th class={{ sorted: sortedKey === 'avg' }} title={t('market.col.avgHelp')}>{t('market.col.avg')}</th>
        <th class={{ sorted: sortedKey === 'delta' }} title={t('market.col.deltaHelp')}>{t(yearMode ? 'market.col.delta1y' : 'market.col.delta')}</th>
        <th data-drop="1" title={t(yearMode ? 'market.col.trendYear' : 'market.col.trendWeek')}>{t('market.col.trend')}</th>
        <th data-drop="3" title={t('market.col.volHelp')}>{t('market.col.vol')}</th>
        {#if ducats}<th data-drop="2" title={t('market.col.ducatsHelp')}>{t('market.col.ducats')}</th>{/if}
      </tr></thead>
      <tbody>
        {#each rows as r (r.slug)}
          <tr data-report-item={r.slug} data-report-name={r.name}>
            <td class="l">{@render itemCell(r, !ducats)}</td>
            <td class="price"><AvgPrice avg={r.avg} vol={r.vol} unit /></td>
            <td>{@render deltaCell(r)}</td>
            <td>{@render trendCell(r, 56, 16)}</td>
            <td>{r.vol.toLocaleString(formatLocale())}</td>
            {#if ducats}<td>{#if r.ducats != null}<span class="ducat">{r.ducats}</span>{:else}<span class="faint">-</span>{/if}</td>{/if}
          </tr>
        {/each}
      </tbody>
    </table>
    </div>
    {@render medianNote(rows)}
  {:else}
    <div class="body"><p>{emptyText}</p></div>
  {/if}
{/snippet}

<section class="browser" data-testid="market-browser">

  <section class="wrap tw lookup" aria-label={t('market.lookup')}>
    <div class="bar">
      <span class="shimmer-field grow" {@attach shimmer(() => ({ mode: searchShimmer, sparks: true }))}>
        <input
          class="input"
          type="text"
          placeholder={t('market.searchHint')}
          bind:value={query}
          oninput={() => { resultsAll = false; resultsPage = 0; scheduleQueryUrl(); }}
          {@attach searchShortcut()}
          id="item-search"
          aria-label={t('market.search')}
          onkeydown={onSearchKey}
          onfocus={() => (searchFocused = true)}
          onblur={() => {
            searchFocused = false;
            if (urlTimer) writeQueryUrl();
          }}
        />
      </span>
      <span class="exp">{t('market.searchAbout')}{#if keyboard.enabled}<span class="key-hint">{' · '}<Rich text={t('market.toFocus', { key: keyboard.search })} /></span>{/if}</span>
      {#if loadHistory}
        <button class={['btn xs ghost year-toggle', { on: showYear }]} onclick={toggleYear} aria-pressed={showYear}
          title={t('market.yearHelp')}>
          {t(histState === 'loading' ? 'market.loadingYear' : 'market.year')}
        </button>
        {#if showYear && histState === 'unavailable'}<span class="exp note">{t('market.historyUnavailable')}</span>{/if}
        {#if showYear && histState === 'ready' && history?.through}<span class="exp note">{t('market.through', { date: history.through })}</span>{/if}
      {/if}
    </div>
    {#if freshness === 'stale'}
      <div class="line stale-note" data-tone="warn">{t('market.stale', { age: staleness ?? t('market.unknownTime') })}</div>
    {/if}
    {#if query.trim()}
      {#if results.length}
        <div class="scroll" {@attach fitTable} {@attach tableNavigation(() => t('market.searchTable'))}>
        <table class="tw results" bind:this={firstResult}>
          <thead><tr>
            <th class="l">{!resultsAll && search.total > results.length ? t('market.matchesOf', { shown: results.length, total: search.total }) : t('market.matches', { count: search.total })}</th>
            <th title={t('market.col.avgSell')}>{t('market.col.avg')}</th>
            <th title={t('market.col.deltaHelp')}>{t(yearMode ? 'market.col.delta1y' : 'market.col.delta')}</th>
            <th data-drop="1" title={t(yearMode ? 'market.col.trendYear' : 'market.col.trendWeek')}>{t('market.col.trend')}</th>
            <th data-drop="2" title={t('market.col.lowAskHelp')}>{t('market.col.lowAsk')}</th>
            <th data-drop="2" title={t('market.col.topBuyHelp')}>{t('market.col.topBuy')}</th>
            <th data-drop="3" title={t('market.col.volHelp')}>{t('market.col.vol')}</th>
            <th data-drop="1" title={t('market.col.demandHelp')}>{t('market.col.demand')}</th>
            <th data-drop="2" title={t('market.col.ducatsHelp')}>{t('market.col.ducats')}</th>
          </tr></thead>
          <tbody>
            {#each results as r (r.slug)}
              <tr data-report-item={r.slug} data-report-name={r.name}>
                <td class="l">{@render itemCell(r)}</td>
                <td class="price"><AvgPrice avg={r.avg} vol={r.vol} unit /></td>
                <td>{@render deltaCell(r)}</td>
                <td>{@render trendCell(r, 60, 18)}</td>
                <td>{@render price(r.lowSell)}</td>
                <td>{@render price(r.topBuy)}</td>
                <td>{r.vol.toLocaleString(formatLocale())}</td>
                <td>{ratioText(r.ratio)}</td>
                <td>{#if r.ducats != null}<span class="ducat">{r.ducats}</span>{:else}<span class="faint">-</span>{/if}</td>
              </tr>
            {/each}
          </tbody>
        </table>
        </div>
        {@render medianNote(results)}
        {#if resultsAll}<Pager window={resultsWindow} total={search.total} label={t('market.searchPages')} target={firstResult} onpage={(next) => (resultsPage = next)} />{/if}
        <div class="line">
          {#if search.total > SEARCH_PREVIEW}<button type="button" class="btn xs" aria-expanded={resultsAll} onclick={() => { resultsAll = !resultsAll; resultsPage = 0; }}>{resultsAll ? t('market.showTop', { count: SEARCH_PREVIEW }) : t('market.browseAll', { count: search.total })}</button>{/if}
          {#if handoff}
            <span class="exp">{t('market.handoffBefore')}<a href="#desktop">{t('market.desktopApp')}</a>{t('market.handoffAfter')}</span>
            <span class="grow"></span>
            <a href="#desktop">{t('market.seeCompleted')}</a>
          {:else}
            <span class="exp">{t('market.fillOnScan')}</span>
          {/if}
        </div>
      {:else}
        <div class="line"><span class="exp">{t('market.noMatch', { query: query.trim() })}</span></div>
      {/if}
    {/if}
  </section>

  <section class="two">
    <div class="wrap tw movers">
      <!-- Twin rails: each list is titled, so neither depends on the other's heading. -->
      <div class="rail">
        <h3 title={t('market.moversHelp')}>{t('market.rising')}</h3>
        <span class="exp">{t('market.moversAbout')}</span>
      </div>
      {@render miniTable(movers.risers, 'delta', false, t('market.noRisers'), t('market.risingTable'))}
    </div>
    <div class="wrap tw movers">
      <div class="rail">
        <h3 title={t('market.moversHelp')}>{t('market.falling')}</h3>
        <span class="exp">{t('market.moversAbout')}</span>
      </div>
      {@render miniTable(movers.fallers, 'delta', false, t('market.noFallers'), t('market.fallingTable'))}
    </div>
  </section>

  <section class="two-one">
    <div class="wrap tw vaulted">
      <div class="rail">
        <h3>{t('market.vaultedTitle')}</h3>
        <span class="exp">{t('market.vaultedAbout')}</span>
      </div>
      {@render miniTable(vaulted, 'avg', true, t('market.noVault'), t('market.vaultedTable'))}
      <div class="line"><span class="exp">{t('market.vaultedNote')}</span></div>
    </div>
    {#if baro && baroState}
      <div class="wrap tw baro">
        <div class="rail">
          <h3>{t('baro.title')}</h3>
          <span class="exp">{baro.location}{#if baroStock.length && baroStockIsPast} · {t('market.lastStock')}{/if}</span>
        </div>
        <div class="body">
          <div class="clock"><small>{baroState.label}</small>{humanWindow(baroState.windowMs)}</div>
          <p>
            {#if baroState.phase === 'here'}
              {t('market.baroAt', { location: baro.location })}
            {:else if baroState.phase === 'incoming'}
              {t('market.baroArrives', { location: baro.location })}
            {:else}
              {t('market.baroNext', { location: baro.location })}
            {/if}
            {t('market.baroAdvice')}
          </p>
        </div>
        {#if baroStock.length}
          <div class="scroll" {@attach fitTable} {@attach tableNavigation(() => t('market.baroTable'))}>
          <table class="tw baro-stock">
            <thead><tr>
              <th class="l">{t('market.col.item')}</th>
              <th data-drop="1" title={t('market.ducatPrice')}>{t('market.col.ducats')}</th>
              <th title={t('baro.col.nowHint')}>{t('baro.col.now')}</th>
              <th title={t('baro.col.per100Hint')}>{t('table.col.plat_per_100d')}</th>
            </tr></thead>
            <tbody>
              {#each baroStockAll ? baroStock : baroStock.slice(0, BARO_PREVIEW) as s (s.name)}
                <tr data-report-item={s.slug || undefined} data-report-name={s.name}>
                  <td class="l">{#if s.slug}<a href={wfmItemUrl(s.slug)} target="_blank" rel="noopener noreferrer">{s.name}</a>{:else}{s.name}{/if}</td>
                  <td>{#if s.ducats != null}<span class="ducat">{s.ducats}</span>{:else}<span class="faint">-</span>{/if}</td>
                  <td class="price">{@render price(s.price)}</td>
                  <td>{per100Ducats(s.perDucat)}{#if s.perDucat != null}<span class="unit">p</span>{/if}</td>
                </tr>
              {/each}
            </tbody>
          </table>
          </div>
        {/if}
        <div class="line">
          {#if baroStock.length > BARO_PREVIEW}<button type="button" class="btn xs" aria-expanded={baroStockAll} onclick={() => (baroStockAll = !baroStockAll)}>{baroStockAll ? t('market.showTop', { count: BARO_PREVIEW }) : t('market.allItems', { count: baroStock.length })}</button>{/if}
          {#if handoff}<a href="#desktop">{t('market.ducatMath')}</a>{/if}
        </div>
      </div>
    {/if}
  </section>

  <!-- Hand-off: the same rows, completed by the desktop app (hosted only),
       straight after the lists a visitor came for. -->
  {#if handoff}
    {@render handoff(sample)}
  {/if}

  {#if hasMeta || dispoChanges.length}
    <section class="context" aria-label={t('market.context')}>
      <div class="ui-segmented context-tabs" role="tablist" aria-label={t('market.context')} tabindex="-1" onkeydown={onContextKey}>
        {#each contextTabs as tab (tab.id)}
          <button type="button" role="tab" id="ctx-tab-{tab.id}" aria-controls="ctx-panel-{tab.id}" aria-selected={shownTab === tab.id} tabindex={shownTab === tab.id ? 0 : -1} onclick={() => (contextTab = tab.id)}>{tab.label}{#if tab.count != null} <span class="n">{tab.count}</span>{/if}</button>
        {/each}
      </div>
      {#if shownTab === 'meta'}
        <div role="tabpanel" id="ctx-panel-meta" aria-labelledby="ctx-tab-meta"><MetaDriftPanel {market} limit={CONTEXT_PREVIEW} embedded /></div>
      {:else if dispoChanges.length}
        <div role="tabpanel" id="ctx-panel-dispo" aria-labelledby="ctx-tab-dispo">
        <section class="wrap tw dispo" data-testid="dispo-changes">
          <div class="rail">
            <h3>{t('market.dispoTitle')}</h3>
            <span class="exp">{t('market.dispoAbout')}</span>
          </div>
      <div class="scroll" {@attach fitTable} {@attach tableNavigation(() => t('market.dispoTable'))}>
      <table class="tw fixed dispo-table">
        <colgroup><col /><col style="width:8rem" /><col style="width:4rem" /><col style="width:5rem" /></colgroup>
        <thead><tr>
          <th class="l">{t('market.col.weapon')}</th>
          <th title={t('market.col.dispositionHelp')}>{t('market.col.disposition')}</th>
          <th>Δ</th>
          <th title={t('market.col.seenHelp')}>{t('market.col.seen')}</th>
        </tr></thead>
        <tbody>
          {#each dispoAll ? dispoChanges : dispoChanges.slice(0, CONTEXT_PREVIEW) as c (c.slug + c.seen_at)}
            <tr>
              <td class="l">{c.name}</td>
              <td class={{ up: c.to > c.from, down: c.to < c.from }} title={t('market.dispoMove', { from: c.from.toFixed(2), to: c.to.toFixed(2) })}>{c.from.toFixed(2)} → <strong>{c.to.toFixed(2)}</strong></td>
              <td class={{ up: c.to > c.from, down: c.to < c.from }}>{dispoDelta(c.from, c.to)}</td>
              <td>{seenDate(c.seen_at)}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      </div>
          {#if dispoChanges.length > CONTEXT_PREVIEW}
            <div class="line"><span class="exp">{dispoAll ? t('market.all', { count: dispoChanges.length }) : t('market.topOf', { shown: CONTEXT_PREVIEW, total: dispoChanges.length })}</span><span class="grow"></span><button type="button" class="btn xs" aria-expanded={dispoAll} onclick={() => (dispoAll = !dispoAll)}>{dispoAll ? t('market.showTop', { count: CONTEXT_PREVIEW }) : t('market.showAll', { count: dispoChanges.length })}</button></div>
          {/if}
        </section>
        </div>
      {/if}
    </section>
  {/if}
</section>

<style>
  .browser { display: flex; flex-direction: column; gap: var(--stack); min-width: 0; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: var(--stack); min-width: 0; }
  .two-one { display: grid; grid-template-columns: 2fr 1fr; gap: var(--stack); min-width: 0; }
  @media (max-width: 900px) {
    .two, .two-one { grid-template-columns: 1fr; }
  }

  .lookup .bar .exp :global(kbd) {
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    border: 1px solid var(--border);
    border-radius: var(--radius-tag);
    padding: 0 var(--s1);
    color: var(--fg);
  }
  .lookup .exp.note { flex-shrink: 0; }
  /* Pressed reads as the ink inversion, like every other pressed choice. */
  .year-toggle.on, .year-toggle.on:hover:not(:disabled) { background: var(--ink-bar); color: var(--on-ink); border-color: var(--ink-bar); }
  /* A touch screen has no key to press. */
  @media (pointer: coarse) { .key-hint { display: none; } }
  .stale-note { color: var(--warn); }
  .thin-hist { font-size: var(--text-caption); color: var(--muted); font-family: var(--font-body); }
  /* Narrower, Ducats drops first (Now and the ratio give it back), so the
     price and the ratio the list is ranked by stay in view. */
  .dispo-table { min-width: 34rem; }
  .dispo-table strong { font-weight: 600; }
  .context { display: flex; flex-direction: column; gap: var(--s2); min-width: 0; }
  .context-tabs { align-self: flex-start; }
  .context-tabs .n { font-family: var(--font-mono); font-size: var(--text-caption); }
  .wrap.vaulted { display: flex; flex-direction: column; }
  .wrap.vaulted > .line { margin-top: auto; }
  .wrap.vaulted > .line ~ .line { margin-top: 0; }
  .baro .line { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s3); }

  @media (max-width: 35rem) {
    .lookup .bar .shimmer-field { flex-basis: 100%; }
    .lookup .bar .year-toggle { margin-left: auto; }
  }

  .baro { display: flex; flex-direction: column; }
  .baro .body { display: flex; flex-direction: column; gap: var(--s2); }
  .baro .clock {
    font-family: var(--font-mono);
    font-size: var(--text-metric);
    line-height: 1.5rem;
    font-weight: 600;
    font-variant-numeric: tabular-nums;
    color: var(--fg);
  }
  .baro .clock small {
    font: 600 var(--text-caption)/1rem var(--font-ui);
    color: var(--muted);
    letter-spacing: 0.1em;
    text-transform: uppercase;
    margin-right: var(--s2);
  }
  .baro .line { margin-top: auto; }
  .baro .line a { color: var(--accent); }
  .lookup .line a { color: var(--accent); }
</style>
