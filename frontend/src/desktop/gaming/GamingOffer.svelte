<script lang="ts">
  // The latest price-watch hit in the controller layout, where the desktop
  // banner is not shown: who and what, the whisper, Copy for a paste in game
  // chat, and a QR code that opens the item on warframe.market on a phone,
  // for players with no paste button or a clipboard that does not reach the game.
  import { onMount, tick } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { wfmItemUrl } from '../../ui/format';
  import QrCode from '../../ui/QrCode.svelte';
  import { useDesktopServices } from '../shell/desktop-context';
  import { WatchOfferState } from '../watches/offer.svelte';

  const watch = new WatchOfferState(useDesktopServices());
  onMount(() => watch.start());

  let dialog = $state<HTMLDialogElement>();
  let phoneButton = $state<HTMLButtonElement>();
  async function openPhone() {
    await tick();
    dialog?.showModal();
  }
  // The close event can arrive after the next press has already moved on, so
  // focus returns to the button only when it fell to the page.
  function phoneClosed() {
    const active = document.activeElement;
    if ((!active || active === document.body || dialog?.contains(active)) && phoneButton?.isConnected) phoneButton.focus({ preventScroll: true });
  }
  let gone = $derived(watch.fresh?.still_listed === false);
  function dismiss() {
    if (dialog?.open) dialog.close();
    void watch.dismiss();
  }
</script>

{#if watch.fresh}
  {const fresh = $derived(watch.fresh)}
  <section class="gm-offer" role="status" data-testid="gaming-watch-offer">
    <div class="gm-offer-text">
      <p class="gm-name">{t('offer.hit', { age: watch.age })} {t(fresh.side === 'sell' ? 'offer.sells' : 'offer.buys', { player: fresh.player, item: fresh.name, price: fresh.price, threshold: fresh.threshold })}</p>
      <code class="gm-whisper">{fresh.whisper}</code>
      {#if watch.checking}<p class="gm-sub">{t('offer.checking')}</p>
      {:else if fresh.still_listed === true}<p class="gm-sub">{t('offer.stillListed')}</p>
      {:else if fresh.still_listed === false}<p class="gm-sub gone">{t('offer.gone')}</p>
      {:else if watch.recheckError}<p class="gm-sub">{t('offer.recheckFailed', { error: watch.recheckError })}</p>{/if}
      {#if watch.copyError}<p class="gm-sub" role="alert">{watch.copyError}</p>{/if}
    </div>
    <div class="gm-offer-actions">
      <!-- Once the recheck finds the offer gone, whispering is no longer the next step: dismissing is. -->
      <button type="button" class={['gm-action', { primary: !gone }]} onclick={() => watch.copy()}>{t(watch.copied ? 'offer.copied' : 'offer.copy')}</button>
      <button type="button" class="gm-action" bind:this={phoneButton} onclick={openPhone}>{t('gaming.offerPhone')}</button>
      <button type="button" class={['gm-action', { primary: gone }]} onclick={dismiss}>{t('gaming.offerDismiss')}</button>
    </div>
  </section>
  <dialog bind:this={dialog} class="cryptobox gm-phone" aria-labelledby="gm-phone-title" onclose={phoneClosed}>
    <form method="dialog">
      <header><h3 id="gm-phone-title">{t('gaming.offerPhoneTitle')}</h3></header>
      <div class="gm-phone-body">
        <QrCode text={wfmItemUrl(fresh.slug)} label={t('gaming.offerPhoneCode', { item: fresh.name })} />
        <p>{t('gaming.offerPhoneHelp', { item: fresh.name, player: fresh.player })}</p>
      </div>
      <footer><button class="btn primary">{t('ui.close')}</button></footer>
    </form>
  </dialog>
{/if}

<style>
  .gm-offer {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--s3) var(--s4);
    margin: var(--s4) var(--s5) 0;
    padding: var(--s3) var(--s4);
    border: 1px solid var(--border);
    box-shadow: inset 3px 0 0 var(--fg);
    background: var(--panel);
  }
  .gm-offer-text { display: grid; gap: var(--s1); flex: 1 1 28rem; min-width: 0; }
  .gm-offer-text p { margin: 0; }
  /* The hit may be stale: the seller's order is gone, so whispering is a gamble. */
  .gm-offer-text .gone { padding-left: var(--s2); border-left: 2px dashed var(--warn); color: var(--warn); }
  .gm-whisper { font-family: var(--font-mono); font-size: var(--text-caption); overflow-wrap: anywhere; user-select: all; }
  .gm-offer-actions { display: flex; flex-wrap: wrap; gap: var(--s2); }
  /* Wider than the shared dialog's 420px so the code and its explanation sit
     side by side on the Deck's 1280 by 800 screen. */
  dialog.gm-phone { width: min(44rem, calc(100vw - 2 * var(--s4))); max-width: none; }
  .gm-phone-body { display: grid; grid-template-columns: 18rem minmax(0, 1fr); gap: var(--s5); align-items: center; }
  .gm-phone-body p { margin: 0; }
</style>
