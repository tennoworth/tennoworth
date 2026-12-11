<script lang="ts">
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import { selectPicks } from '../../domain/sell-priority';
  import { pickReason } from '../selling/pick-reason';
  import type { SellRow } from '../../contracts/selling';
  import type { Market, TradeAllowance } from '../../contracts/data';
  import type { PriceRule } from '../../domain/price-rule';
  import { listingPrice } from '../selling/listing-price';

  let { results, market, priceRule, ready, hasInventory, canList, blockReason, actionLabel, tradeAllowance, adviceError, calculationError, onlist, oncheck, onretry }: {
    results: SellRow[];
    market: Market | null;
    priceRule: PriceRule;
    ready: boolean;
    hasInventory: boolean;
    canList: boolean;
    /** Why listing waits (no scan, signed out, quantities unchecked), and the
     *  button that clears it; the same ones the desktop layout shows. */
    blockReason: string | null;
    actionLabel: string | null;
    tradeAllowance: TradeAllowance | null;
    /** Why the hold/sell advisor failed, when picks are still shown: they
     *  then include rows it would hold, so the layout says so, as the desktop
     *  layout does. */
    adviceError: string | null;
    /** Why the picks cannot be worked out (the Hold/sell preset without its
     *  advice, for one), shown instead of a wait that would never end. */
    calculationError: string | null;
    onlist: (rows?: SellRow | SellRow[]) => void;
    oncheck: () => void;
    /** Asks for the calculations again. */
    onretry: () => void;
  } = $props();

  let picks = $derived(selectPicks(results));
  // Each pick at the price its listing review starts from, not the market's
  // rounded clearing price.
  const price = (p: SellRow) => listingPrice(p, priceRule, market);
  let value = $derived(picks.reduce((sum, p) => sum + price(p) * p.sellable, 0));
  let tradesLeft = $derived(tradeAllowance?.remaining ?? null);

  // A arms the top pick, not Retry above it: when the picks arrive after the
  // advice notice, focus that landed on Retry moves to the first pick. Retry
  // stays one move up.
  let section = $state<HTMLElement>();
  let retry = $state<HTMLButtonElement>();
  let showsPicks = $derived(ready && picks.length > 0 && canList);
  $effect(() => {
    if (!showsPicks || !section) return;
    const active = document.activeElement;
    if (active && active !== document.body && active !== retry) return;
    section.querySelector<HTMLElement>('.gm-row[data-pad-default]')?.focus({ preventScroll: true });
  });

  export function secondary() {
    if (!canList) oncheck();
    else if (ready && picks.length) onlist(picks);
  }
</script>

<section class="gm-section" aria-labelledby="gm-sell-title" bind:this={section}>
  <header class="gm-head">
    <h2 id="gm-sell-title">{t('gaming.sell')}</h2>
    {#if ready && picks.length}
      <p class="muted">{t('gaming.sellSummary', { count: picks.length, value: value.toLocaleString(formatLocale()) })}{#if tradesLeft != null}{' · '}{t('sell.tradesLeft', { count: tradesLeft })}{/if}</p>
      {#if canList}<button type="button" class="gm-action" onclick={secondary}><kbd class="gm-key">X</kbd>{t('gaming.listAll')}</button>{/if}
    {/if}
  </header>
  {#if hasInventory && !canList}
    <div class="gm-notice" role="status">
      <p>{blockReason}</p>
      <button type="button" class="gm-action primary" data-pad-default onclick={oncheck}><kbd class="gm-key">X</kbd>{actionLabel ?? t('sell.checkListings')}</button>
    </div>
  {/if}
  {#if hasInventory && adviceError}
    <div class="gm-notice" role="status">
      <p>{t('shell.adviceUnavailable', { error: adviceError })}</p>
      <button type="button" class="gm-action" bind:this={retry} onclick={onretry}>{t('shell.retryCalculations')}</button>
    </div>
  {/if}
  {#if !hasInventory}
    <div class="gm-empty"><strong>{t('gaming.needScanTitle')}</strong><p>{t('gaming.needScanBody')}</p></div>
  {:else if !ready && calculationError}
    <div class="gm-notice" data-tone="bad" role="alert">
      <p>{t('sell.calculationError', { error: calculationError })}</p>
      <button type="button" class="gm-action" onclick={onretry}>{t('sell.retryCalculations')}</button>
    </div>
  {:else if !ready}
    <div class="gm-empty"><p>{t('gaming.calculating')}</p></div>
  {:else if picks.length === 0}
    <div class="gm-empty"><strong>{t('gaming.noPicksTitle')}</strong><p>{t('gaming.noPicksBody')}</p></div>
  {:else}
    <ul class="gm-list" data-pad-scroll>
      {#each picks as p, index (p.key ?? p.slug)}
        <li>
          <button type="button" class="gm-row" data-pad-default={index === 0 && canList ? '' : undefined} disabled={!canList} data-item-slug={p.slug} data-item-name={p.name} onclick={() => onlist(p)} aria-label={t('sell.listItem', { item: p.name })}>
            <span class="gm-main">
              <span class="gm-name">{p.name}</span>
              <span class="gm-sub">{pickReason(p)}</span>
            </span>
            <span class="gm-figs">
              <span class="gm-big mono">{(price(p) * p.sellable).toLocaleString(formatLocale())}<span class="unit">p</span></span>
              <span class="gm-sub mono">{p.sellable} × {t('gaming.each', { price: price(p) })}</span>
            </span>
            <span class="gm-verb">{t('gaming.list')}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>
