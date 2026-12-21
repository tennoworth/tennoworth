<script lang="ts">
  // The latest price-watch hit, ready to act on when the player switches to the
  // app: who to whisper, the whisper, and Copy. The controller layout shows the
  // same offer as GamingOffer.svelte; both follow it through WatchOfferState.
  import { onMount } from 'svelte';
  import { focusView } from '../../ui/keyboard-actions';
  import { useDesktopServices } from '../shell/desktop-context';
  import { WatchOfferState } from './offer.svelte';
  import { t } from '../../i18n/i18n.svelte';

  let { onwatches }: { onwatches?: () => void } = $props();
  const watch = new WatchOfferState(useDesktopServices());
  onMount(() => watch.start());
  function dismiss() { void watch.dismiss(); requestAnimationFrame(focusView); }
</script>

{#if watch.fresh}
  {const fresh = $derived(watch.fresh)}
  <div class="card ui-panel action-banner general-banner watch-offer" role="status" data-testid="watch-offer" data-region="notices">
    <div class="gb-body" data-report-private>
      <strong>{t('offer.hit', { age: watch.age })}</strong>
      {t(fresh.side === 'sell' ? 'offer.sells' : 'offer.buys', { player: fresh.player, item: fresh.name, price: fresh.price, threshold: fresh.threshold })}
      <code class="whisper">{fresh.whisper}</code>
      {#if watch.checking}<p class="state">{t('offer.checking')}</p>
      {:else if fresh.still_listed === true}<p class="state">{t('offer.stillListed')}</p>
      {:else if fresh.still_listed === false}<p class="state gone">{t('offer.gone')}</p>
      {:else if watch.recheckError}<p class="state">{t('offer.recheckFailed', { error: watch.recheckError })}</p>{/if}
      {#if watch.copyError}<p class="state" role="alert">{watch.copyError}</p>{/if}
    </div>
    <div class="gb-actions">
      <!-- Once the recheck finds the offer gone, whispering is no longer the next step: dismissing is. -->
      {#if fresh.still_listed === false}
        <button class="btn primary" onclick={dismiss}>{t('offer.dismissGone')}</button>
        <button class="btn" onclick={() => watch.copy()}>{t(watch.copied ? 'offer.copied' : 'offer.copy')}</button>
      {:else}
        <button class="btn primary" onclick={() => watch.copy()}>{t(watch.copied ? 'offer.copied' : 'offer.copy')}</button>
      {/if}
      {#if onwatches}<button class="btn" onclick={onwatches}>{t('offer.watches')}</button>{/if}
      <button class="gb-dismiss" aria-label={t('offer.dismiss')} onclick={dismiss}>×</button>
    </div>
  </div>
{/if}

<style>
  .whisper { display: block; margin-top: var(--s1); font-family: var(--font-mono); font-size: var(--text-control); overflow-wrap: anywhere; user-select: all; }
  .state { margin: var(--s1) 0 0; color: var(--muted); font-size: var(--text-control); }
  /* The hit may be stale: the seller's order is gone, so whispering is a gamble. */
  .state.gone { padding-left: var(--s2); border-left: 2px dashed var(--warn); color: var(--warn); }
</style>
