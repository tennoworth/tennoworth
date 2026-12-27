<script lang="ts">
  import { busy, focusLater } from '../../ui/keyboard-actions';
  import { fitTable } from '../../ui/table-fit';
  import { useDesktopServices } from '../shell/desktop-context';
  const { desktopEelogStatus, desktopListTrades, desktopLedgerSummary, desktopSetTradeReading, desktopListingOutcomes, desktopSetListingOutcomes, desktopSetAutoClose, listenForTauriEvent } = useDesktopServices();
  import { onMount, onDestroy } from 'svelte';

import { LEDGER_CHANGED_EVENT, RECORDING_CHANGED_EVENT, TRADE_DETECTED_EVENT } from '../../contracts/events';
import { type EeLogStatus, type LedgerSummary, type ListingOutcomes, type TradeDetected, type TradeRow } from '../../contracts/desktop';
import type { Market } from '../../contracts/data';
import type { LedgerSet, LedgerTotals, TradeReading } from '../../contracts/generated/web';

  import { describeItems, itemSegments, ledgerSets, ledgerShares, tradeLines, rankSellers, topSellers, weekBounds, medianWeek } from '../../domain/ledger';
  import { outcomeRows, outcomeHeadline } from './outcomes';
  import { formatLocale, t as tr } from '../../i18n/i18n.svelte';
  import Rich from '../../ui/Rich.svelte';
  import { humanError } from '../../contracts/errors';
  import Toast from '../../ui/Toast.svelte';
  import Pager from '../../ui/Pager.svelte';
  import Meter from '../../ui/Meter.svelte';
  import Missing from '../../ui/Missing.svelte';
  import LoadingRows from '../../ui/LoadingRows.svelte';
  import RetryNotice from '../../ui/RetryNotice.svelte';
  import { pageWindow } from '../../ui/paging';
  import { plat, shortStamp } from '../../ui/format';
  import { createToastQueue } from '../../ui/toast-queue.svelte';
  import { steadyNumber } from '../../ui/steady-number';

  interface Props {
    /** The snapshot names the prime sets, so a set traded as its parts reads
     *  as the set. Without it, trades show the parts the log named. */
    market?: Pick<Market, 'catalog' | 'set_to_parts'> | null;
  }
  let { market = null }: Props = $props();
  let sets = $derived(ledgerSets(market));

  let trades = $state.raw<TradeRow[]>([]);
  /** Null until read, and when the read failed: the history stays readable, and
   *  its totals are unknown rather than zero. */
  let summary = $state.raw<LedgerSummary | null>(null);
  let summaryError = $state<string | null>(null);
  let status = $state<EeLogStatus | null>(null);
  let loadError = $state<string | null>(null);
  // Until the first answer the record is unknown, not empty.
  let loaded = $state(false);
  let autoClose = $state(true);
  let savingAutoClose = $state(false);
  /** Null until read, and when the read failed: the ledger must not fail with it. */
  let outcomes = $state<ListingOutcomes | null>(null);
  let savingOutcomes = $state(false);
  let loadGeneration = 0;
  let disposed = false;

  const toastQueue = createToastQueue(5000);
  const pushToast = toastQueue.push;

  /**
   * Recording health, so a pause is visible to someone who opens this surface
   * after it happened - the notification is sent once and cannot answer for the
   * present. Never a toast: a pause lasts until it is fixed, and a toast would
   * expire while the condition did not.
   */
  const paused = $derived(
    status && typeof status.recording === 'object' ? status.recording.paused : null,
  );
  const ledgerPaused = $derived(paused !== null && 'ledger' in paused);
  const pausedReason = $derived(
    paused === null ? '' : 'ledger' in paused ? paused.ledger.error : paused.log.error,
  );
  onDestroy(() => {
    disposed = true;
    toastQueue.dispose();
  });

  type Figures = { read: LedgerSummary | null; error: string | null };
  let figures: { sets: LedgerSet[]; answer: Promise<Figures> } | null = null;

  function askTotals(): void {
    const asked = sets;
    const answer = desktopLedgerSummary(weekBounds(12, Date.now()), asked)
      .then((read) => ({ read, error: null }), (e: unknown) => ({ read: null, error: humanError(e) }));
    figures = { sets: asked, answer };
  }
  async function latestTotals(): Promise<Figures> {
    for (;;) {
      const asked = figures!;
      const answer = await asked.answer;
      if (asked === figures) return answer;
    }
  }
  function showTotals({ read, error }: Figures): void {
    summary = read;
    summaryError = error;
  }

  async function load(): Promise<void> {
    const generation = ++loadGeneration;
    try {
      askTotals();
      const [rows, st, totals, listed] = await Promise.all([
        desktopListTrades(),
        desktopEelogStatus(),
        latestTotals(),
        desktopListingOutcomes().catch(() => null),
      ]);
      if (disposed || generation !== loadGeneration) return;
      trades = rows;
      loaded = true;
      status = st;
      showTotals(totals);
      outcomes = listed;
      autoClose = st.auto_close;
      loadError = null;
    } catch (e) {
      if (disposed || generation !== loadGeneration) return;
      loadError = humanError(e);
    }
  }

  async function retryTotals(): Promise<void> {
    await load();
    // The notice left with its button, so focus goes to the view.
    if (!summaryError) focusLater(undefined, { ifDropped: true });
  }

  // A new snapshot can name a set the last one lacked, which regroups the
  // history at once and top sellers with it.
  $effect(() => {
    const current = sets;
    if (!figures || figures.sets === current) return;
    askTotals();
    void latestTotals().then((totals) => { if (!disposed) showTotals(totals); });
  });

  onMount(() => {
    void load();
    const offTrade = listenForTauriEvent<TradeDetected>(TRADE_DETECTED_EVENT, (d) => {
      const kind = d.trade.kind;
      const head = kind === 'sale' ? tr('ledger.soldFor', { price: d.trade.plat }) : kind === 'purchase' ? tr('ledger.boughtFor', { price: d.trade.plat }) : tr('ledger.tradeDone');
      const adjusted = d.adjusted.length ? tr('ledger.listingsUpdated', { count: d.adjusted.length }) : '';
      // Only a sale is money gained; a purchase or swap is news, not success.
      pushToast(tr('ledger.tradeToast', { head, items: describeItems(d.trade, sets), partner: d.trade.partner, adjusted }), kind === 'sale' ? 'success' : 'info');
      void load();
    });
    // A trade is stored before its follow-up, which may wait a minute for the
    // account; a scan can settle a line later still.
    const offLedger = listenForTauriEvent(LEDGER_CHANGED_EVENT, () => void load());
    // A pause emits no trade event, so without this the notice would only appear
    // on the next mount - after the user had already completed trades it missed.
    const offRecording = listenForTauriEvent(RECORDING_CHANGED_EVENT, () => void load());
    return () => {
      disposed = true;
      offTrade();
      offLedger();
      offRecording();
    };
  });

  // Focus returns to the control a dismissed save error was about.
  function toastSubject(about: string | undefined): HTMLElement | null {
    if (about === 'auto-close') return document.getElementById('ledger-auto-close');
    if (about === 'outcomes') return document.getElementById('ledger-outcomes');
    const id = about?.split(':')[0];
    return id ? historyEl?.querySelector<HTMLElement>(`button.edit[data-trade="${id}"]`) ?? null : null;
  }

  async function toggleAutoClose(): Promise<void> {
    if (savingAutoClose) return;
    savingAutoClose = true;
    const next = !autoClose;
    try {
      await desktopSetAutoClose(next);
      autoClose = next;
      toastQueue.resolve('auto-close');
    } catch (e) {
      pushToast(tr('ledger.saveFailed', { error: humanError(e) }), 'error', { about: 'auto-close' });
    } finally {
      savingAutoClose = false;
    }
  }

  async function toggleOutcomes(): Promise<void> {
    if (!outcomes || savingOutcomes) return;
    savingOutcomes = true;
    try {
      await desktopSetListingOutcomes(!outcomes.enabled);
      outcomes = await desktopListingOutcomes();
      toastQueue.resolve('outcomes');
    } catch (e) {
      pushToast(tr('ledger.saveFailed', { error: humanError(e) }), 'error', { about: 'outcomes' });
    } finally {
      savingOutcomes = false;
    }
  }

  let outcomeTable = $derived(outcomes ? outcomeRows(outcomes) : []);

  let weeks = $derived(summary?.weeks ?? []);
  let weekMedian = $derived(medianWeek(weeks));
  let weekMax = $derived(Math.max(1, ...weeks.map((w) => w.plat)));
  let sellers = $derived(topSellers(rankSellers(summary?.sold ?? []), 8));
  let sellerMax = $derived(Math.max(1, sellers.top[0]?.plat ?? 0));
  const weekLabel = (ms: number) => new Date(ms).toLocaleDateString(formatLocale(), { month: 'short', day: 'numeric' });
  const weekTitle = (w: (typeof weeks)[number]) =>
    tr(w.partial ? 'ledger.weekTitlePartial' : 'ledger.weekTitle', { date: weekLabel(w.start), plat: plat(w.plat), count: w.sales });
  let page = $state(0);
  let historyEl = $state<HTMLElement>();
  let win = $derived(pageWindow(trades.length, page));
  let shown = $derived.by(() => {
    const page = trades.slice(win.start, win.end);
    const lines = tradeLines(page, sets);
    return page.map((trade, i) => ({ trade, items: itemSegments(trade.kind, lines[i] ?? []) }));
  });

  // Editing changes how a trade is read, never what the game logged: the
  // shares, the set grouping and whether it counts. Native storage checks the
  // shares again; the form only keeps an impossible save out of reach.
  interface Draft { id: number; asParts: boolean; hidden: boolean; shares: { name: string; plat: number | null }[] }
  let draft = $state<Draft | null>(null);
  let savingReading = $state(false);
  let editorEl = $state<HTMLElement>();
  const editButton = (id: number) => () => historyEl?.querySelector<HTMLElement>(`button.edit[data-trade="${id}"]`);

  function startShares(t: TradeRow, asParts: boolean) {
    const reading = { as_parts: asParts, shares: t.reading?.shares ?? null, hidden: false };
    return ledgerShares({ ...t, reading }, sets).map((s) => ({ name: s.name, plat: s.plat }));
  }
  function openEditor(t: TradeRow): void {
    draft = { id: t.id, asParts: t.reading?.as_parts ?? false, hidden: t.reading?.hidden ?? false, shares: startShares(t, t.reading?.as_parts ?? false) };
    focusLater(() => editorEl?.querySelector<HTMLElement>('input'));
  }
  function closeEditor(): void {
    const id = draft?.id;
    draft = null;
    if (id !== undefined) focusLater(editButton(id));
  }
  function setAsParts(t: TradeRow, on: boolean): void {
    if (draft) draft = { ...draft, asParts: on, shares: startShares(t, on) };
  }
  const hasSet = (t: TradeRow) => (tradeLines([{ ...t, reading: null }], sets)[0] ?? []).some((l) => l.kind === 'set');
  const splits = (t: TradeRow) => t.kind === 'sale' && (draft?.shares.length ?? 0) > 1;
  const valid = (n: number | null) => n !== null && Number.isInteger(n) && n >= 0;
  let left = $derived.by(() => {
    const t = draft && trades.find((row) => row.id === draft!.id);
    return t ? t.plat - draft!.shares.reduce((sum, s) => sum + (valid(s.plat) ? s.plat! : 0), 0) : 0;
  });
  function canSave(t: TradeRow): boolean {
    return !!draft && (!splits(t) || (draft.shares.every((s) => valid(s.plat)) && left === 0));
  }

  async function saveReading(t: TradeRow, reading: TradeReading | null): Promise<void> {
    if (savingReading) return;
    savingReading = true;
    try {
      await desktopSetTradeReading(t.id, reading);
      await load();
      closeEditor();
      toastQueue.resolve(`${t.id}:reading`);
    } catch (e) {
      pushToast(tr('ledger.saveFailed', { error: humanError(e) }), 'error', { about: `${t.id}:reading` });
    } finally {
      savingReading = false;
    }
  }
  function save(t: TradeRow): void {
    if (!draft || !canSave(t)) return;
    // Shares equal to the split by quantity are no edit: store none, so the
    // trade keeps following the default if the grouping later changes.
    const plain = ledgerShares({ ...t, reading: { as_parts: draft.asParts, shares: null, hidden: false } }, sets);
    const same = plain.length === draft.shares.length && plain.every((s, i) => s.name === draft!.shares[i]?.name && s.plat === draft!.shares[i]?.plat);
    const shares = splits(t) && !same ? Object.fromEntries(draft.shares.map((s) => [s.name, s.plat!])) : null;
    const reading = { as_parts: draft.asParts, shares, hidden: draft.hidden };
    void saveReading(t, !reading.as_parts && !reading.shares && !reading.hidden ? null : reading);
  }
  function editorKeys(event: KeyboardEvent, t: TradeRow): void {
    if (event.isComposing) return;
    if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); closeEditor(); }
    else if (event.key === 'Enter' && (event.target as HTMLElement).matches('input[type="number"]')) { event.preventDefault(); save(t); }
  }

  const when = (unixSecs: number) => shortStamp(unixSecs * 1000);
  function kindLabel(k: TradeRow['kind']): string {
    return tr(k === 'sale' ? 'ledger.kind.sale' : k === 'purchase' ? 'ledger.kind.purchase' : 'ledger.kind.trade');
  }
  function platCell(t: TradeRow): string {
    if (t.kind === 'sale') return `+${plat(t.plat)}p`;
    if (t.kind === 'purchase') return `−${plat(t.plat)}p`;
    return '-';
  }
  const soldBought = (t: LedgerTotals) => tr('ledger.soldBought', { sold: t.sales, bought: t.purchases });
  const signed = (n: number) => `${n > 0 ? '+' : n < 0 ? '−' : ''}${plat(Math.abs(n))}p`;
</script>

<section class="ui-stack ledger" data-testid="ledger">
  <!-- Totals sit in the header strip like every other view's; the sold and
       bought counts behind them are on the history rail. -->
  <header class="view-header">
    <h2>{tr('ledger.title')}</h2>
    <p class="lede">{tr('ledger.lede')}</p>
    <div class="vh-end">
      {#if !loadError && trades.length}
        <div class="ui-totals" role="group" aria-label={tr('ledger.summary')}>
          {#each [['ledger.netAllTime', summary?.all_time], ['ledger.last7', summary?.last_7_days]] as const as [label, sum] (label)}
            <div class="cell" title={sum && soldBought(sum)}><span class="k">{tr(label)}</span><span class={['v', { good: sum && sum.net > 0 }]}>{#if sum}{signed(sum.net)}{:else}<Missing reason={tr('ledger.totalsUnknown')} />{/if}</span></div>
          {/each}
          <div class="cell" title={tr('ledger.inOutTitle')}><span class="k">{tr('ledger.inOut')}</span><span class="v">{#if summary}{plat(summary.all_time.platIn)}p / {plat(summary.all_time.platOut)}p{:else}<Missing reason={tr('ledger.totalsUnknown')} />{/if}</span></div>
        </div>
      {/if}
      <button class="btn ghost" onclick={load}>{tr('ledger.refresh')}</button>
    </div>
  </header>
  {#if status}
    {#if !status.path}
      <p class="ui-notice" data-tone="warn">
        <Rich text={tr('ledger.noLog')} />
      </p>
    {/if}
    {#if paused}
      <!-- A trade that could not be saved or a log that cannot be read is a
           failure, so it is red. -->
      <p class="ui-notice" data-tone="bad" role="status">
        {#if ledgerPaused}
          <Rich text={tr('ledger.pausedSave')} /> <span class="muted">({pausedReason})</span>
        {:else}
          <Rich text={tr('ledger.pausedRead', { reason: pausedReason ?? '' })} /> <span class="muted">{tr('ledger.restartHint')}</span>
        {/if}
      </p>
    {/if}
    <!-- One setting, so one line rather than a titled panel. -->
    <div class="setting-line" role="group" aria-label={tr('ledger.automation')}>
      <label class="check" for="ledger-auto-close"><input id="ledger-auto-close" type="checkbox" checked={autoClose} onchange={toggleAutoClose} disabled={!status.path} {@attach busy(() => savingAutoClose)} /> {tr('ledger.autoClose')}</label>
      <span class="muted">{tr('ledger.autoCloseNote')}</span>
    </div>
  {/if}


  <!-- Answers "is selling working?" without opening anything. Bars start at
       zero on one scale; the running week is dimmed so a partial week does
       not read as a drop. The table view carries the exact values. -->
  {#if !loadError && trades.length && summaryError}
    <RetryNotice message={tr('ledger.totalsFailed', { error: summaryError })} onretry={retryTotals} />
  {:else if !loadError && trades.length}
    <div class="dash">
      <section class="wrap tw" aria-labelledby="ledger-weeks-title">
        <div class="rail"><h3 id="ledger-weeks-title">{tr('ledger.byWeek')}</h3><span class="exp">{weeks.length === 1 ? tr('ledger.thisWeek') : tr('ledger.lastWeeks', { count: weeks.length })}</span></div>
        <div class="dash-body">
          <div class="weeks" role="img" aria-label={tr('ledger.chartLabel', { count: weeks.length })}>
            {#if weekMedian !== null && weekMedian > 0}<div class="median" style:bottom="{(weekMedian / weekMax) * 100}%"></div>{/if}
            {#each weeks as w (w.start)}
              <div class="slot" title={weekTitle(w)}><div class={['wbar', { partial: w.partial }]} style:height="{(w.plat / weekMax) * 100}%"></div></div>
            {/each}
          </div>
          <div class="axis" aria-hidden="true">{#if weeks.length > 1}<span>{weekLabel(weeks[0]!.start)}</span>{/if}<span class="now">{tr('ledger.thisWeekSoFar')}</span></div>
          {#if weekMedian !== null && weekMedian > 0}<p class="caption">{tr('ledger.medianNote', { plat: plat(weekMedian) })}</p>{/if}
          <details class="table-view">
            <summary>{tr('ledger.showTable')}</summary>
            <div class="scroll" {@attach fitTable}>
              <table class="tw week-table">
                <thead><tr><th class="l" scope="col">{tr('ledger.col.week')}</th><th class="r" scope="col">{tr('ledger.col.realised')}</th><th class="r" scope="col">{tr('ledger.col.sales')}</th></tr></thead>
                <tbody>
                  {#each weeks as w (w.start)}
                    <tr><td class="l">{weekLabel(w.start)}{w.partial ? tr('ledger.soFar') : ''}</td><td class="mono r">{plat(w.plat)}p</td><td class="mono r">{w.sales}</td></tr>
                  {/each}
                </tbody>
              </table>
            </div>
          </details>
        </div>
      </section>
      <section class="wrap tw" aria-labelledby="ledger-sellers-title">
        <div class="rail"><h3 id="ledger-sellers-title">{tr('ledger.topSellers')}</h3><span class="exp">{tr('ledger.topSellersNote')}</span></div>
        {#if sellers.top.length}
          <ol class="sellers">
            {#each sellers.top as r (r.name)}
              <li>
                <span class="sname">{r.name}</span>
                <span class="sbar" aria-hidden="true"><span style:width="{(r.plat / sellerMax) * 100}%"></span></span>
                <span class="mono sval">{plat(r.plat)}p</span>
                <span class="mono muted sqty">×{r.qty}</span>
              </li>
            {/each}
            {#if sellers.other}
              <li class="other">
                <span class="sname">{tr('ledger.other', { count: sellers.other.items })}</span>
                <span class="sbar" aria-hidden="true"><span style:width="{Math.min(100, (sellers.other.plat / sellerMax) * 100)}%"></span></span>
                <span class="mono sval">{plat(sellers.other.plat)}p</span>
                <span class="sqty"></span>
              </li>
            {/if}
          </ol>
        {:else}
          <p class="dash-body caption">{tr('ledger.noSales')}</p>
        {/if}
      </section>
    </div>
  {/if}

  <section class="wrap tw" aria-labelledby="ledger-history-title">
    <div class="rail"><h3 id="ledger-history-title">{tr('ledger.history')}</h3>{#if loaded && !loadError}<span class="exp">{tr('ledger.confirmed', { count: trades.length })}{#if trades.length && summary}{` · ${soldBought(summary.all_time)}`}{/if}</span>{/if}</div>
  <!-- Open, as meters: it answers "did listing through TennoWorth work?" at a
       glance. Never announced; an empty or disabled record stays one line. -->
  {#if outcomes && !loadError}
    <details class="byitem outcomes" data-testid="listing-outcomes" open={outcomes.enabled && outcomeTable.length > 0}>
      <summary>{tr('ledger.outcomes')} <span class="muted">· {outcomeHeadline(outcomes)}</span></summary>
      {#if outcomes.enabled && outcomeTable.length}
        <p class="muted note">{tr('ledger.outcomesNote', { days: outcomes.window_days })}</p>
        <div class="outcome-groups">
          {#each outcomeTable as row (row.label)}
            <div class="og">
              <h4>{row.label} <span class="muted">· {tr('ledger.listings', { count: row.listings })}</span></h4>
              {#each row.meters as m (m.label)}<Meter label={m.label} value={m.value} max={m.max} text={m.text} />{/each}
              <p class="facts"><span>{tr('ledger.firstSale')} <b class="mono">{row.wait}</b></span><span title={row.priceTitle}>{tr('ledger.priceVsListed')} <b class="mono">{row.price}</b></span></p>
            </div>
          {/each}
        </div>
      {/if}
      <div class="setting-line">
        <label class="check" for="ledger-outcomes"><input id="ledger-outcomes" type="checkbox" checked={outcomes.enabled} onchange={toggleOutcomes} {@attach busy(() => savingOutcomes)} /> {tr('ledger.keepRecord')}</label>
        <span class="muted">{tr('ledger.keepRecordNote')}</span>
      </div>
    </details>
  {/if}
  {#if loadError}
    <RetryNotice message={tr('ledger.loadFailed', { error: loadError })} onretry={load} />
  {:else if !loaded}
    <LoadingRows label={tr('ledger.loading')} />
  {:else if trades.length === 0}
    <div class="ui-notice">{tr('ledger.empty')}</div>
  {:else}
    <div class="scroll" {@attach fitTable} bind:this={historyEl}>
      <table class="tw fixed trade-history">
        <colgroup><col style="width:11rem" /><col style="width:6rem" /><col /><col style="width:11rem" /><col style="width:7rem" /><col style="width:8rem" /><col style="width:2.75rem" /></colgroup>
        <thead><tr><th>{tr('ledger.col.when')}</th><th>{tr('ledger.col.trade')}</th><th class="l">{tr('ledger.col.items')}</th><th class="l" data-report-private>{tr('ledger.col.with')}</th><th class="r">{tr('ledger.col.plat')}</th><th>{tr('ledger.col.listing')}</th><th></th></tr></thead>
        <tbody>
          {#each shown as { trade: t, items } (t.id)}
            {const out = $derived(t.reading?.hidden ?? false)}
            <tr class={{ 'left-out': out }}>
              <td class="mono muted">{when(t.at)}</td>
              <td><span class="kind {t.kind}">{kindLabel(t.kind)}</span></td>
              <td class="l">{#each items as item, i}{i ? ', ' : ''}{item.label}{#if item.parts}{' '}<span class="parts">({item.parts})</span>{/if}{:else}-{/each}{#if t.reading}{' '}<span class="mark">· {tr(out ? 'ledger.notCounted' : 'ledger.edited')}</span>{/if}</td>
              <td class="l muted" data-report-private>{t.partner}</td>
              <td class={['mono r', { good: t.kind === 'sale' && !out }]}>{platCell(t)}</td>
              <td>{#if t.wfm_closed}<span class="muted" title={tr('ledger.listingUpdatedTitle')}>{tr('ledger.listingUpdated')}</span>{/if}</td>
              <td class="act"><button class="btn xs ghost edit" data-trade={t.id} aria-expanded={draft?.id === t.id} onclick={() => (draft?.id === t.id ? closeEditor() : openEditor(t))} title={tr('ledger.editTitle')} aria-label={tr('ledger.edit', { items: items.map((s) => s.label).join(', ') || '-' })}>✎</button></td>
            </tr>
            {#if draft?.id === t.id}
              <tr class="editor">
                <td colspan="7">
                  <!-- svelte-ignore a11y_no_noninteractive_element_interactions (Escape backs out; Enter in a share saves.) -->
                  <div class="reading" role="group" aria-label={tr('ledger.readingLabel')} bind:this={editorEl} onkeydown={(e) => editorKeys(e, t)}>
                    <p class="muted note">{tr('ledger.readingNote')}</p>
                    {#if splits(t)}
                      <div class="shares" role="group" aria-labelledby="ledger-shares-{t.id}">
                        <span class="k" id="ledger-shares-{t.id}">{tr('ledger.shares')}</span>
                        {#each draft.shares as share (share.name)}
                          <label class="share"><span>{share.name}</span><input type="number" {@attach steadyNumber} min="0" step="1" bind:value={share.plat} aria-label={tr('ledger.shareFor', { item: share.name })} /><span class="unit">p</span></label>
                        {/each}
                        <span class={['left mono', { bad: left !== 0 }]} aria-live="polite">{left > 0 ? tr('ledger.sharesLeft', { plat: plat(left) }) : left < 0 ? tr('ledger.sharesOver', { plat: plat(-left) }) : tr('ledger.sharesDone', { plat: plat(t.plat) })}</span>
                      </div>
                    {/if}
                    {#if hasSet(t)}
                      <label class="check"><input type="checkbox" checked={draft.asParts} onchange={(e) => setAsParts(t, e.currentTarget.checked)} /> {tr('ledger.asParts')}</label>
                    {/if}
                    <label class="check"><input type="checkbox" bind:checked={draft.hidden} /> {tr('ledger.leaveOut')}</label>
                    <div class="actions">
                      <button class="btn xs" onclick={() => save(t)} disabled={!canSave(t)} {@attach busy(() => savingReading)}>{tr('ledger.save')}</button>
                      <button class="btn xs ghost" onclick={closeEditor}>{tr('ledger.cancel')}</button>
                      {#if t.reading}<button class="btn xs ghost" onclick={() => saveReading(t, null)} {@attach busy(() => savingReading)}>{tr('ledger.revert')}</button>{/if}
                    </div>
                  </div>
                </td>
              </tr>
            {/if}
          {/each}
        </tbody>
      </table>
    </div>
    <Pager window={win} total={trades.length} label={tr('ledger.pages')} target={historyEl} onpage={(p) => (page = p)} />
  {/if}

  </section>
  <Toast toasts={toastQueue.toasts} ondismiss={toastQueue.dismiss} subject={toastSubject} />
</section>

<style>
  .setting-line { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s1) var(--s3); padding: var(--s1) 0; border-block: 1px var(--rule) var(--hairline); font-size: var(--text-control); }
  .setting-line .check { display: inline-flex; align-items: flex-start; gap: var(--s2); color: var(--fg); font-weight: 500; }
  .setting-line .muted { color: var(--muted); }
  .ledger { gap: var(--s4); }
  .ui-notice { margin: var(--s4) var(--inset); }
  .byitem { padding: var(--s3) var(--inset); }
  .ui-notice :global(code) { font-family: var(--font-mono); font-size: var(--text-caption); }
  .byitem summary { cursor: pointer; font-size: var(--text-control); }
  /* minmax(0, …): the wide table scrolls in its own region instead of widening
     the column, which clipped the note and the toggle in narrow windows. */
  .outcomes { display: grid; grid-template-columns: minmax(0, 1fr); gap: var(--s2); }
  .outcomes .note { margin: var(--s2) 0 0; font-size: var(--text-control); max-width: 70ch; }
  .outcomes .setting-line { margin-top: var(--s3); border-block-end: 0; }
  /* Fits the 1200px window; below that it scrolls in its box. */
  table.trade-history { min-width: 58rem; }
  /* A trade left out of the totals stays readable but stops claiming colour. */
  tr.left-out td { color: var(--muted); }
  .mark { color: var(--muted); font-size: var(--text-caption); white-space: nowrap; }
  td.act { text-align: right; }
  td.act .edit { color: var(--muted); border-color: transparent; }
  td.act .edit:hover, td.act .edit[aria-expanded="true"] { color: var(--fg); border-color: var(--border); }
  tr.editor > td { background-color: var(--panel-2); }
  .reading { display: grid; gap: var(--s2); padding: var(--s2) 0; font: var(--text-control) var(--font-body); letter-spacing: normal; text-transform: none; white-space: normal; text-align: left; }
  .reading .note { margin: 0; }
  .reading .check { display: inline-flex; align-items: flex-start; gap: var(--s2); color: var(--fg); }
  .shares { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s1) var(--s3); }
  .shares .k { color: var(--fg); font-weight: 600; }
  .share { display: inline-flex; align-items: center; gap: var(--s1); }
  .share input {
    font: inherit; font-family: var(--font-mono); font-size: var(--text-caption);
    height: var(--ctl-xs); width: 4.5rem; padding: 0 var(--s1);
    background: var(--panel); color: var(--fg);
    border: 1px solid var(--border); border-radius: var(--radius-input);
  }
  .share .unit, .shares .left { color: var(--muted); font-size: var(--text-caption); }
  .shares .left.bad { color: var(--bad); }
  .reading .actions { display: flex; gap: var(--s1); }
  .outcome-groups { margin-top: var(--s2); display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr)); gap: var(--s3) var(--s5); }
  .og { display: grid; gap: var(--s2); align-content: start; min-width: 0; }
  .og h4 { margin: 0; font-size: var(--text-control); font-weight: 600; color: var(--fg); }
  .og .facts { display: flex; flex-wrap: wrap; gap: var(--s1) var(--s3); margin: 0; font-size: var(--text-caption); color: var(--muted); }
  .og .facts b { color: var(--fg); font-weight: 600; }
  .dash { display: grid; grid-template-columns: minmax(0, 3fr) minmax(0, 2fr); gap: var(--s4); align-items: start; }
  @media (max-width: 47.5rem) { .dash { grid-template-columns: minmax(0, 1fr); } }
  .dash > section { margin: 0; }
  .dash-body { padding: var(--s3) var(--inset); display: grid; gap: var(--s2); }
  .weeks { position: relative; height: 9rem; display: flex; align-items: stretch; gap: 2px; border-bottom: 1px solid var(--border); }
  .weeks .slot { flex: 1; min-width: 0; display: flex; align-items: end; }
  .weeks .wbar { width: 100%; background: var(--ink-bar); }
  .weeks .wbar.partial { background: var(--muted); opacity: 0.55; }
  /* Same dotted --faint rule as Sparkline's 90-day median. */
  .weeks .median { position: absolute; left: 0; right: 0; height: 0; border-top: 1px dotted var(--faint); pointer-events: none; z-index: 1; }
  .axis .now { margin-left: auto; }
  .axis { display: flex; justify-content: space-between; gap: var(--s2); font: var(--text-caption)/1rem var(--font-mono); color: var(--muted); }
  .caption { margin: 0; font-size: var(--text-caption); color: var(--muted); }
  .table-view summary { cursor: pointer; font-size: var(--text-control); }
  .week-table { margin-top: var(--s2); }
  .sellers { list-style: none; margin: 0; padding: var(--s3) var(--inset); display: grid; gap: var(--s1); font-size: var(--text-control); }
  .sellers li { display: grid; grid-template-columns: minmax(0, 1fr) minmax(3rem, 6rem) auto 2.5rem; align-items: center; gap: var(--s2); }
  .sellers .sname { min-width: 0; overflow-wrap: anywhere; color: var(--fg); }
  .sellers .sbar { height: 8px; background: var(--panel-2); }
  .sellers .sbar > span { display: block; height: 100%; background: var(--ink-bar); }
  .sellers .other .sname { color: var(--muted); }
  .sellers .other .sbar > span { background: var(--muted); }
  .sellers .sval { text-align: right; color: var(--fg); }
  .sellers .sqty { text-align: right; }
  .r { text-align: right; }
  .mono { font-family: var(--font-mono); font-variant-numeric: tabular-nums; white-space: nowrap; }
  /* The trade type is a status word, not an advice tag: no box, no hue. */
  .kind { font: 500 var(--text-caption)/1rem var(--font-ui); letter-spacing: 0.1em; text-transform: uppercase; color: var(--fg); }
  .good, .v.good { color: var(--good); }
  .muted { color: var(--muted); font-family: var(--font-body); }
  .parts { color: var(--muted); }
  .empty { padding: var(--s2) 0; }
  .scroll { overflow: auto; }
</style>
