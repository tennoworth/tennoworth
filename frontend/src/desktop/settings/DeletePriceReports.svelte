<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import RetryNotice from '../../ui/RetryNotice.svelte';
  import { busy, focusLater } from '../../ui/keyboard-actions';
  import type { SharingCapability } from '../../contracts/sharing';
  let { transport, available, ondeleted }: {
    transport: Pick<SharingCapability, 'erasePriceReports'>;
    available: boolean;
    ondeleted: () => unknown;
  } = $props();
  let erasing = $state(false);
  let erased = $state(false);
  let failed = $state(false);
  // Deleting cannot be undone, so it asks first, as Clear history does.
  let asking = $state(false);
  let group: HTMLElement | null = null;
  const find = (selector: string) => () => group?.querySelector<HTMLElement>(selector);
  function ask() {
    asking = true;
    focusLater(find('.erase-confirm .keep'));
  }
  function closeQuestion() {
    asking = false;
    focusLater(find('.erase'));
  }
  async function erase() {
    erasing = true; failed = false; erased = false;
    try {
      await transport.erasePriceReports();
      erased = true;
    } catch { failed = true; }
    finally { erasing = false; }
    // Try again repeats a delete already confirmed, so there is no question to close.
    if (asking) closeQuestion();
    if (erased) await ondeleted();
  }
</script>

<div class="ui-section-group" bind:this={group}>
  <div class="ui-setting-row">
    <div class="ui-setting-copy">
      <strong>{t('prices.remove')}</strong>
      <p>{t('sharing.removeHelp')}</p>
    </div>
    <div class="ui-setting-control"><button type="button" class="btn ghost erase" disabled={!available} aria-expanded={asking} {@attach busy(() => erasing)} onclick={() => (asking ? closeQuestion() : ask())}
      onkeydown={(event) => { if (event.key === 'Escape' && asking && !erasing) { event.preventDefault(); event.stopPropagation(); closeQuestion(); } }}>{t('prices.delete')}</button></div>
  </div>
  {#if asking}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (Escape backs out of the question.) -->
    <div class="ui-notice ui-toolbar erase-confirm" role="group" aria-labelledby="erase-question"
      onkeydown={(event) => { if (event.key === 'Escape' && !erasing) { event.preventDefault(); event.stopPropagation(); closeQuestion(); } }}>
      <span id="erase-question">{t('prices.askDelete')}</span>
      <button type="button" class="btn bad" {@attach busy(() => erasing)} onclick={erase}>{t(erasing ? 'prices.deleting' : 'prices.confirmDelete')}</button>
      <button type="button" class="btn keep" {@attach busy(() => erasing)} onclick={closeQuestion}>{t('prices.cancelDelete')}</button>
    </div>
  {/if}
  {#if failed}<div class="failure"><RetryNotice message={t('prices.eraseFailed')} onretry={erase} retrying={erasing} /></div>{/if}
  {#if erased}<p class="note" role="status">{t('prices.erased')}</p>{/if}
</div>

<style>
  .note { margin: var(--s3) var(--inset) 0; font-size: var(--text-control); color: var(--muted); }
  .failure { margin: var(--s2) var(--inset) 0; }
  .erase-confirm { margin: var(--s3) var(--inset) 0; }
</style>
