<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import { selectPicks } from '../../domain/sell-priority';
  import { pickReason } from '../selling/pick-reason';
  import type { SellRow } from '../../contracts/selling';
  import type { Market, TradeAllowance } from '../../contracts/data';
  import type { PriceRule } from '../../domain/price-rule';
  import { listingPrice } from '../selling/listing-price';
  import { plat } from '../../ui/format';
  import { busy } from '../../ui/keyboard-actions';

  let { results, market, priceRule, bulkSlugs, liveListed = () => 0, ready, pending, hasInventory, restoring = false, canList, blockReason, actionLabel, tradeAllowance, adviceError, adviceRetrying, historyNote, calculationError, marketLoadError, marketReloading, onreloadmarket, onlist, oncheck, onretry }: {
    results: SellRow[];
    market: Market | null;
    priceRule: PriceRule;
    /** Items that trade in bulk, which price in lots; null when not known. */
    bulkSlugs: ReadonlySet<string> | null;
    /** Copies on each row's own open order, which its listing replaces, so
     *  a pick is priced for the copies the review sends. */
    liveListed?: (row: SellRow) => number;
    ready: boolean;
    /** Calculations are under way. Not ready and not pending (quantities
     *  unknown, so nothing will be worked out) leaves only the block notice. */
    pending: boolean;
    hasInventory: boolean;
    /** Startup is still looking for the saved scan: no inventory is unknown, not missing. */
    restoring?: boolean;
    canList: boolean;
    /** Why listing waits (no scan, signed out, quantities unchecked), and the
     *  button that clears it; the same ones the desktop layout shows. */
    blockReason: string | null;
    actionLabel: string | null;
    tradeAllowance: TradeAllowance | null;
    /** Why the prime calendar advisor failed, when picks are still shown: they
     *  then include rows it would hold, so the layout says so, as the desktop
     *  layout does. */
    adviceError: string | null;
    /** The advice is being worked out again: Retry says so and ignores a
     *  second press, which would restart the run in flight. */
    adviceRetrying: boolean;
    /** Why the picks rank without the year of price history. */
    historyNote: 'loading' | 'missing' | null;
    /** Why the market snapshot did not load; nothing can be worked out
     *  without it. */
    marketLoadError: string | null;
    marketReloading: boolean;
    onreloadmarket: () => void;
    /** Why the picks cannot be worked out (the Sell / Wait preset without its
     *  advice, for one), shown instead of a wait that would never end. */
    calculationError: string | null;
    onlist: (rows?: SellRow | SellRow[]) => void;
    oncheck: () => void;
    onretry: () => void;
  } = $props();

  let picks = $derived(selectPicks(results));
  // What the player's price rule lists a pick at: named as the listing price,
  // apart from the pick's value, which is the one Sell shows.
  const price = (p: SellRow) => listingPrice(p, { quantity: p.sellable + liveListed(p), bulk: bulkSlugs?.has(p.slug) ?? false }, priceRule, market);
  let value = $derived(picks.reduce((sum, p) => sum + p.potential_plat, 0));
  let tradesLeft = $derived(tradeAllowance?.remaining ?? null);

  // A pick that cannot be listed yet hands the cursor to the notice, whose
  // button names what will happen (a scan, a sign-in, a keep setting); A only
  // moves there, so a second press is a choice made with that label in view.
  let noticeAction = $state<HTMLButtonElement>();
  function choose(p: SellRow) {
    if (canList) onlist(p);
    else noticeAction?.focus();
  }

  export function secondary() {
    if (!canList) oncheck();
    else if (ready && picks.length) onlist(picks);
  }
</script>

<section class="gm-section" aria-labelledby="gm-sell-title">
  <header class="gm-head">
    <h2 id="gm-sell-title">{t('gaming.sell')}</h2>
    {#if ready && picks.length}
      <p class="muted">{t('gaming.sellSummary', { count: picks.length, value: plat(value) })}{#if tradesLeft != null}{' · '}{t('sell.tradesLeft', { count: tradesLeft })}{/if}</p>
      {#if canList}<button type="button" class="gm-action" onclick={secondary}><kbd class="gm-key">X</kbd>{t('gaming.listAll')}</button>{/if}
    {/if}
  </header>
  {#if hasInventory && !canList}
    <div class="gm-notice caution-edge" role="status">
      <p>{blockReason}</p>
      <button type="button" class="gm-action primary" data-pad-default bind:this={noticeAction} onclick={oncheck}><kbd class="gm-key">X</kbd>{actionLabel ?? t('sell.checkListings')}</button>
    </div>
  {/if}
  {#if hasInventory && adviceError}
    <div class="gm-notice" data-tone="bad" role="status">
      <p>{t('shell.adviceUnavailable', { error: adviceError })}</p>
      <button type="button" class="gm-action" {@attach busy(() => adviceRetrying)} onclick={onretry}>{adviceRetrying ? t('shell.retryingCalculations') : t('shell.retryCalculations')}</button>
    </div>
  {/if}
  {#if hasInventory && historyNote}
    <div class="gm-notice" role="status"><p>{t(historyNote === 'loading' ? 'shell.historyLoading' : 'shell.historyMissing')}</p></div>
  {/if}
  {#if hasInventory && marketLoadError}
    <div class="gm-notice" data-tone="bad" role="alert">
      <p>{marketLoadError}</p>
      <button type="button" class="gm-action" {@attach busy(() => marketReloading)} onclick={onreloadmarket}>{marketReloading ? t('sell.reloadingMarket') : t('sell.reloadMarket')}</button>
    </div>
  {/if}
  {#if !hasInventory && restoring}
    <div class="gm-empty" role="status"><p>{t('shell.loadingScan')}</p></div>
  {:else if !hasInventory}
    <div class="gm-empty"><strong>{t('gaming.needScanTitle')}</strong><p>{t('gaming.needScanBody')}</p></div>
  {:else if !ready && calculationError}
    <div class="gm-notice" data-tone="bad" role="alert">
      <p>{t('sell.calculationError', { error: calculationError })}</p>
      <button type="button" class="gm-action" {@attach busy(() => pending)} onclick={onretry}>{pending ? t('shell.retryingCalculations') : t('sell.retryCalculations')}</button>
    </div>
  {:else if !ready}
    {#if pending}<div class="gm-empty"><p>{t('gaming.calculating')}</p></div>{/if}
  {:else if picks.length === 0}
    <div class="gm-empty"><strong>{t('gaming.noPicksTitle')}</strong><p>{t('gaming.noPicksBody')}</p></div>
  {:else}
    <ul class="gm-list" data-pad-scroll>
      {#each picks as p, index (p.key ?? p.slug)}
        <li>
          <button type="button" class="gm-row" data-pad-default={index === 0 && canList ? '' : undefined} aria-disabled={canList ? undefined : 'true'} data-item-slug={p.slug} data-item-name={p.name} onclick={() => choose(p)} aria-label={t('sell.listItem', { item: p.name })}>
            <span class="gm-main">
              <span class="gm-name">{p.name}</span>
              <span class="gm-sub">{pickReason(p)}</span>
            </span>
            <span class="gm-figs">
              <span class="gm-big mono">{plat(p.potential_plat)}<span class="unit">p</span></span>
              <span class="gm-sub mono">×{p.sellable} · {t('gaming.listsAt', { price: price(p) })}</span>
            </span>
            <span class="gm-verb">{t('gaming.list')}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>
