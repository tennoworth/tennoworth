<!-- The last scan failed, or found nothing to trade: the desktop layout's
     notice, above every section, because Y scans from all of them. -->
<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import { busy } from '../../ui/keyboard-actions';

  let { problem, hasInventory, scanning, onretry, ondismiss }: {
    problem: { noTradeables: boolean; error: string };
    hasInventory: boolean;
    scanning: boolean;
    onretry: () => void;
    ondismiss: () => void;
  } = $props();
</script>

<div class={['gm-notice', { 'caution-edge': problem.noTradeables }]} data-tone={problem.noTradeables ? undefined : 'bad'} role={problem.noTradeables ? 'status' : 'alert'} data-testid="gaming-scan-notice">
  <div class="copy">
    <strong>{t(problem.noTradeables ? 'shell.noTradeables' : 'shell.refreshFailed')}</strong>
    {#if problem.noTradeables}
      <p>{problem.error}{#if hasInventory}{' '}{t('shell.savedKept')}{/if}</p>
    {:else}
      <p>{t(hasInventory ? 'shell.showingLast' : 'shell.tryAgain')}</p>
      {#if problem.error}<p class="muted">{problem.error}</p>{/if}
    {/if}
  </div>
  <button type="button" class="gm-action" data-scan-retry {@attach busy(() => scanning)} onclick={onretry}>{t(scanning ? 'gaming.scanning' : problem.noTradeables ? 'shell.scanAgain' : 'shell.retryScan')}</button>
  <button type="button" class="gm-action" onclick={ondismiss}>{t('shell.dismiss')}</button>
</div>

<style>
  .gm-notice { margin: var(--s4) var(--s5) 0; }
  .copy { display: grid; gap: var(--s1); flex: 1 1 20rem; min-width: 0; overflow-wrap: anywhere; }
</style>
