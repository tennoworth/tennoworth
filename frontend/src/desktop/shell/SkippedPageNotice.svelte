<script lang="ts">
  import { tick } from 'svelte';
  import type { MessageKey } from '../../i18n/en';
  import { t } from '../../i18n/i18n.svelte';
  import { focusLater } from '../../ui/keyboard-actions';
  import type { FilterController, View } from '../selling/filters.svelte';

  let { filters, gaming = false, ondismissed }: {
    filters: Pick<FilterController, 'skippedView'>;
    gaming?: boolean;
    /** Moves the focus on, where the view's heading is not the place for it. */
    ondismissed?: () => void;
  } = $props();

  const LABELS: Record<View, MessageKey> = {
    sell: 'shell.nav.sell', session: 'shell.nav.session', sets: 'shell.nav.sets', relics: 'shell.nav.relics', rivens: 'shell.nav.rivens',
    baro: 'shell.nav.baro', routines: 'shell.nav.routines', calendar: 'shell.nav.calendar', meta: 'shell.nav.meta', orders: 'shell.nav.orders',
    watches: 'shell.nav.watches', ledger: 'shell.nav.ledger', notifications: 'shell.nav.notifications', install: 'shell.nav.faq', settings: 'shell.nav.settings',
  };
  function dismiss() {
    filters.skippedView = null;
    if (ondismissed) void tick().then(ondismissed);
    else focusLater();
  }
</script>

{#if filters.skippedView}
  <div class={['card ui-panel general-banner', { gaming }]} role="status" data-testid="skipped-page-notice">
    <p class="gb-body">{t('shell.skippedPage', { page: t(LABELS[filters.skippedView]), opened: t(LABELS.sell) })}</p>
    <div class="gb-actions"><button type="button" class={gaming ? 'gm-action' : 'btn'} onclick={dismiss}>{t('shell.dismiss')}</button></div>
  </div>
{/if}

<style>
  p { margin: 0; }
  .gaming { margin: var(--s4) var(--s5) 0; align-items: center; }
</style>
