<script lang="ts">
  import { tick } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { offeredCopies, selectPicks } from '../../domain/sell-priority';
  import { pickReason } from '../selling/pick-reason';
  import type { NoPicks } from '../selling/sell-workspace.svelte';
  import type { SellRow } from '../../contracts/selling';
  import type { Market, TradeAllowance } from '../../contracts/data';
  import type { PriceRule } from '../../domain/price-rule';
  import { listingPrice } from '../selling/listing-price';
  import type { HiddenListings } from '../orders/hidden-listings.svelte';
  import { hiddenNames } from '../selling/hidden-names';
  import { plat, tierText, type Freshness } from '../../ui/format';
  import { busy } from '../../ui/keyboard-actions';

  let { hidden, onopenhidden, results, market, priceRule, bulkSlugs, liveListed = () => 0, ready, pending, hasInventory, restoring = false, canList, blockReason, actionLabel, tradeAllowance, adviceError, adviceRetrying, historyNote, calculationError, marketLoadError, marketReloading, marketFreshness = 'unknown', marketStaleness = null, onreloadmarket, onlist, oncheck, onretry, noPicks = 'none', onkeep, ondefaultview }: {
    /** Why no pick shows, and the way out of the two the pad cannot reach. */
    noPicks?: NoPicks;
    onkeep?: () => void;
    ondefaultview?: () => void;
    /** Listings buyers cannot see yet, which the player has not kept hidden. */
    hidden?: HiddenListings;
    /** Opens Orders on the hidden listings. */
    onopenhidden?: () => void;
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
    marketFreshness?: Freshness;
    /** Age of the price snapshot, e.g. "3 d ago"; null when unknown. */
    marketStaleness?: string | null;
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
  // apart from the pick's value, which is what Sell values its copies at. A
  // pick offers only the copies no better-selling set needs.
  const price = (p: SellRow) => listingPrice(p, { quantity: offeredCopies(p) + liveListed(p), bulk: bulkSlugs?.has(p.slug) ?? false }, priceRule, market);
  const worth = (p: SellRow) => p.sellable > 0 ? p.potential_plat / p.sellable * offeredCopies(p) : 0;
  let value = $derived(picks.reduce((sum, p) => sum + worth(p), 0));
  let tradesLeft = $derived(tradeAllowance?.remaining ?? null);

  // A pick that cannot be listed yet hands the cursor to the notice, whose
  // button names what will happen (a scan, a sign-in, a keep setting); A only
  // moves there, so a second press is a choice made with that label in view.
  let noticeAction = $state<HTMLButtonElement>();
  function choose(p: SellRow) {
    if (canList) onlist(p);
    else noticeAction?.focus();
  }

  // The picks take the place of the button that brought them back, so the
  // cursor goes to the best of them, not to whichever lies nearest.
  let section = $state<HTMLElement>();
  async function backToDefault() {
    ondefaultview?.();
    await tick();
    section?.querySelector<HTMLElement>('[data-pad-default]:not([disabled])')?.focus({ preventScroll: true });
  }

  // The hidden listings line goes with its last listing. When it takes the
  // cursor with it, the next thing to do is the best pick, not whatever lies
  // nearest the line. Read before the line leaves the page: showing a listing
  // takes a while, and the player may have moved on.
  let hiddenLine = $state<HTMLElement>();
  let hiddenShown = $derived(!!hidden?.line.length);
  $effect.pre(() => {
    if (hiddenShown || !hiddenLine?.contains(document.activeElement)) return;
    void tick().then(() => (section?.querySelector<HTMLElement>('.gm-list .gm-row') ?? section?.querySelector<HTMLElement>('[data-pad-default]:not([disabled])'))?.focus());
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
      <button type="button" class="gm-action" data-pad-retry {@attach busy(() => adviceRetrying)} onclick={onretry}>{adviceRetrying ? t('shell.retryingCalculations') : t('shell.retryCalculations')}</button>
    </div>
  {/if}
  {#if hasInventory && historyNote}
    <div class="gm-notice" role="status"><p>{t(historyNote === 'loading' ? 'shell.historyLoading' : 'shell.historyMissing')}</p></div>
  {/if}
  {#if hasInventory && marketLoadError}
    <div class="gm-notice" data-tone="bad" role="alert">
      <p>{marketLoadError}</p>
      <button type="button" class="gm-action" data-pad-retry {@attach busy(() => marketReloading)} onclick={onreloadmarket}>{marketReloading ? t('sell.reloadingMarket') : t('sell.reloadMarket')}</button>
    </div>
  {:else if hasInventory && marketFreshness === 'stale'}
    <div class="gm-notice caution-edge" role="status"><p>{marketStaleness ? t('sell.stalePrices', { age: marketStaleness }) : t('sell.stalePricesUnknown')}</p></div>
  {/if}
  {#if hidden && hiddenShown}
    <div class="gm-notice" bind:this={hiddenLine} role="group" aria-label={t('sell.hiddenListings')} data-tone={hidden.problem === null ? undefined : 'bad'}>
      <p>{t('sell.hiddenFromBuyers', { count: hidden.line.length })} <span class="muted">· {hiddenNames(hidden.line)}</span>{#if hidden.problem !== null}{' '}<span role="alert">{t('sell.hiddenFailed', { error: hidden.problem })}</span>{/if}</p>
      {#if hidden.showable || hidden.busy}<button type="button" class="gm-action" {@attach busy(() => hidden.busy)} onclick={() => void hidden.makeVisible()}>{t(hidden.busy ? 'review.makingVisible' : 'sell.makeVisible')}</button>
      {:else}<button type="button" class="gm-action" onclick={onopenhidden}>{t('gaming.orders')}</button>{/if}
      <button type="button" class="gm-action" {@attach busy(() => hidden.busy)} onclick={() => hidden.keep(hidden.waiting.map((o) => o.id))}>{t('sell.keepHidden')}</button>
    </div>
  {/if}
  {#if !hasInventory && restoring}
    <div class="gm-empty" role="status"><p>{t('shell.loadingScan')}</p></div>
  {:else if !hasInventory}
    <div class="gm-empty"><strong>{t('gaming.needScanTitle')}</strong><p>{t('gaming.needScanBody')}</p></div>
  {:else if !ready && calculationError}
    <div class="gm-notice" data-tone="bad" role="alert">
      <p>{t('sell.calculationError', { error: calculationError })}</p>
      <button type="button" class="gm-action" data-pad-retry {@attach busy(() => pending)} onclick={onretry}>{pending ? t('shell.retryingCalculations') : t('sell.retryCalculations')}</button>
    </div>
  {:else if !ready}
    {#if pending}<div class="gm-empty"><p>{t('gaming.calculating')}</p></div>{/if}
  {:else if picks.length === 0}
    {#if noPicks === 'view' || noPicks === 'min-owned'}
      <div class="gm-empty"><strong>{t('sell.noPicksViewTitle')}</strong><p>{t(noPicks === 'view' ? 'sell.noPicksViewBody' : 'sell.noPicksMinOwnedBody')}</p>{#if ondefaultview}<button type="button" class="gm-action primary" data-pad-default onclick={backToDefault}>{t('sell.backToDefault')}</button>{/if}</div>
    {:else if noPicks === 'held'}
      <div class="gm-empty"><strong>{t('sell.noPicksHeldTitle')}</strong><p>{t('sell.noPicksHeldBody')}</p>{#if onkeep}<button type="button" class="gm-action primary" data-pad-default onclick={onkeep}>{t('keep.change')}</button>{/if}</div>
    {:else if noPicks === 'unknown'}
      <div class="gm-empty"><strong>{t('sell.noPicksUnknownTitle')}</strong><p>{t('sell.noPicksUnknownBody')}</p></div>
    {:else}
      <div class="gm-empty"><strong>{t('gaming.noPicksTitle')}</strong><p>{t('gaming.noPicksBody')}</p></div>
    {/if}
  {:else}
    <ul class="gm-list" data-pad-scroll>
      {#each picks as p, index (p.key ?? p.slug)}
        {const tier = $derived(tierText(p.rank, p.variant))}
        <li>
          <button type="button" class="gm-row" data-pad-default={index === 0 && canList ? '' : undefined} aria-disabled={canList ? undefined : 'true'} data-item-slug={p.slug} data-item-name={p.name} onclick={() => choose(p)} aria-label={t('sell.listItem', { item: tier ? `${p.name} · ${tier}` : p.name })}>
            <span class="gm-main">
              <span class="gm-name">{p.name}{#if tier}<span class="gm-sub">{' · '}{tier}</span>{/if}</span>
              <span class="gm-sub">{pickReason(p)}</span>
            </span>
            <span class="gm-figs">
              <span class="gm-big mono">{plat(worth(p))}<span class="unit">p</span></span>
              <span class="gm-sub mono">×{offeredCopies(p)} · {t('gaming.listsAt', { price: price(p) })}</span>
            </span>
            <span class="gm-verb">{t('gaming.list')}</span>
          </button>
        </li>
      {/each}
    </ul>
  {/if}
</section>
