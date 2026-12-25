<script lang="ts">
  import type { HiddenListings } from '../orders/hidden-listings.svelte';
  import { hiddenNames } from './hidden-names';
  import { busy, focusLater } from '../../ui/keyboard-actions';
  import { t } from '../../i18n/i18n.svelte';

  let { hidden, onopenorders }: {
    hidden: HiddenListings;
    /** Opens My orders on the hidden listings. */
    onopenorders: () => void;
  } = $props();
  const uid = $props.id();
  let offered = $derived(hidden.showable || hidden.busy);

  async function show() {
    await hidden.makeVisible();
    focusLater(undefined, { ifDropped: true });
  }
  function keep() {
    hidden.keep(hidden.waiting.map((o) => o.id));
    focusLater();
  }
</script>

{#if hidden.waiting.length}
  <div class={['ui-notice hidden-line', { 'action-banner': hidden.problem === null }]} role="group" aria-label={t('sell.hiddenListings')} data-tone={hidden.problem === null ? undefined : 'bad'}>
    <p id="{uid}-hidden">
      {t('sell.hiddenFromBuyers', { count: hidden.waiting.length })} <span class="muted">· {hiddenNames(hidden.waiting)}</span>
      {#if !offered}<button type="button" class="link" data-opens-view onclick={onopenorders}>{t('sell.myOrdersLink')}</button>{/if}
      {#if hidden.problem !== null}<span class="why" role="alert">{t('sell.hiddenFailed', { error: hidden.problem })}</span>{/if}
    </p>
    {#if offered}<button type="button" class="btn" aria-describedby="{uid}-hidden" {@attach busy(() => hidden.busy)} onclick={show}>{t(hidden.busy ? 'review.makingVisible' : 'sell.makeVisible')}</button>{/if}
    <button type="button" class="btn ghost" aria-describedby="{uid}-hidden" title={t('sell.keepHiddenTitle')} {@attach busy(() => hidden.busy)} onclick={keep}>{t('sell.keepHidden')}</button>
  </div>
{/if}

<style>
  .hidden-line { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s1) var(--s2); padding-block: var(--s1); font-size: var(--text-control); }
  p { flex: 0 1 auto; min-width: 0; margin: 0 var(--s2) 0 0; }
  .why { display: block; }
  .link { font: inherit; color: var(--accent); background: transparent; border: none; min-height: var(--ctl-xs); padding: 0 var(--s1); cursor: pointer; }
  .link:hover { text-decoration: underline; background: transparent; }
</style>
