<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { busy } from '../../ui/keyboard-actions';
  import { useDesktopServices } from '../shell/desktop-context';
  import { LEDGER_CHANGED_EVENT, RECORDING_CHANGED_EVENT, TRADE_DETECTED_EVENT } from '../../contracts/events';
  import type { EeLogStatus, TradeRow } from '../../contracts/desktop';
  import type { Market } from '../../contracts/data';
  import { humanError } from '../../contracts/errors';
  import { itemSegments, ledgerSets, since, totals, tradeLines } from '../../domain/ledger';
  import { plat, shortStamp } from '../../ui/format';
  import Rich from '../../ui/Rich.svelte';

  /** The newest trades fit a few screens; the full history pages in the desktop layout. */
  const SHOWN = 50;
  /** More trades than the game's daily limit allows in a week, so its totals are whole. */
  const READ = 500;

  let { market, active }: {
    /** Names the prime sets, so a set traded as its parts reads as the set. */
    market: Pick<Market, 'catalog' | 'set_to_parts'> | null;
    active: boolean;
  } = $props();
  const { desktopListTrades, desktopEelogStatus, listenForTauriEvent } = useDesktopServices();

  let trades = $state<TradeRow[] | null>(null);
  let status = $state<EeLogStatus | null>(null);
  let loadError = $state<string | null>(null);
  let generation = 0;

  let retrying = $state(false);
  async function retry() {
    retrying = true;
    try { await load(); } finally { retrying = false; }
  }
  async function load() {
    const mine = ++generation;
    try {
      const [rows, log] = await Promise.all([desktopListTrades(READ), desktopEelogStatus()]);
      if (mine !== generation) return;
      trades = rows;
      status = log;
      loadError = null;
    } catch (error) {
      if (mine === generation) loadError = humanError(error);
    }
  }

  onMount(() => {
    void load();
    const offTrade = listenForTauriEvent(TRADE_DETECTED_EVENT, () => void load());
    const offLedger = listenForTauriEvent(LEDGER_CHANGED_EVENT, () => void load());
    const offRecording = listenForTauriEvent(RECORDING_CHANGED_EVENT, () => void load());
    return () => { offTrade(); offLedger(); offRecording(); };
  });
  $effect(() => { if (active) untrack(() => void load()); });

  let sets = $derived(ledgerSets(market));
  let week = $derived(totals(since(trades ?? [], 7, Math.floor(Date.now() / 1000))));
  let rows = $derived.by(() => {
    const shown = (trades ?? []).slice(0, SHOWN);
    const lines = tradeLines(shown, sets);
    return shown.map((trade, i) => {
      const traded = lines[i] ?? [];
      // Details needs one item: a trade of several opens none.
      const side = traded.filter((line) => line.direction === (trade.kind === 'purchase' ? 'received' : 'given'));
      const only = (side.length ? side : traded).length === 1 ? (side.length ? side : traded)[0] : null;
      const slug = only ? (only.kind === 'set' ? only.slug : market?.catalog?.[only.name.toLowerCase()] ?? null) : null;
      return { trade, items: itemSegments(trade.kind, traded), item: slug && only ? { slug, name: only.name } : null };
    });
  });
  let paused = $derived(status && typeof status.recording === 'object' ? status.recording.paused : null);

  const signed = (n: number) => `${n > 0 ? '+' : n < 0 ? '−' : ''}${plat(Math.abs(n))}`;
  const figure = (trade: TradeRow) => (trade.kind === 'sale' ? `+${plat(trade.plat)}` : trade.kind === 'purchase' ? `−${plat(trade.plat)}` : '-');
</script>

<section class="gm-section" aria-labelledby="gm-ledger-title">
  <header class="gm-head">
    <h2 id="gm-ledger-title">{t('gaming.ledger')}</h2>
    {#if trades?.length}
      <p class="muted">{t('gaming.ledgerWeek', { sold: plat(week.platIn), bought: plat(week.platOut), net: signed(week.net) })}</p>
    {/if}
  </header>
  {#if status && !status.path}
    <div class="gm-notice caution-edge"><p><Rich text={t('ledger.noLog')} /></p></div>
  {:else if paused}
    <div class="gm-notice" data-tone="bad" role="status"><p><Rich text={'ledger' in paused ? t('ledger.pausedSave') : t('ledger.pausedRead', { reason: paused.log.error })} /></p></div>
  {/if}
  {#if loadError}
    <div class="gm-notice" data-tone="bad" role="alert">
      <p>{t('ledger.loadFailed', { error: loadError })}</p>
      <button type="button" class="gm-action" data-pad-default {@attach busy(() => retrying)} onclick={retry}>{retrying ? t('ui.retrying') : t('ui.retry')}</button>
    </div>
  {:else if trades === null}
    <div class="gm-empty"><p>{t('gaming.loadingLedger')}</p></div>
  {:else if !trades.length}
    <div class="gm-empty"><p>{t('ledger.empty')}</p></div>
  {:else}
    <ul class="gm-list" data-pad-scroll>
      {#each rows as { trade, items, item }, index (trade.id)}
        {const out = $derived(trade.reading?.hidden ?? false)}
        <!-- svelte-ignore a11y_no_noninteractive_tabindex (A row is read-only; it takes focus so the cursor shows where the player is, and View opens its item.) -->
        <li class="gm-row static" tabindex="0" data-pad-default={index === 0 ? '' : undefined}
          data-item-slug={item?.slug} data-item-name={item?.name}>
          <span class="gm-main">
            <span class="gm-name">{items.map((segment) => segment.label).join(', ') || '-'}</span>
            <span class="gm-sub">{shortStamp(trade.at * 1000)}{#each items.filter((segment) => segment.parts) as segment (segment.label)}{' · '}{segment.parts}{/each}{' · '}{t(trade.kind === 'sale' ? 'gaming.tradeTo' : trade.kind === 'purchase' ? 'gaming.tradeFrom' : 'gaming.tradeWith', { player: trade.partner })}{#if trade.reading}{' · '}{t(out ? 'ledger.notCounted' : 'ledger.edited')}{/if}</span>
          </span>
          <span class="gm-figs"><span class="gm-big mono">{figure(trade)}{#if trade.kind !== 'trade'}<span class="unit">p</span>{/if}</span></span>
        </li>
      {/each}
    </ul>
  {/if}
  <p class="gm-tip muted">{#if !loadError && trades && trades.length > SHOWN}{t('gaming.ledgerNewest', { count: SHOWN })}{' '}{/if}{t('gaming.ledgerTip')}</p>
</section>
