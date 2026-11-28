<script lang="ts">
  // The main window has no system title bar: these are its minimize,
  // maximize and close, the strip's last cell. Close hides to the tray, as the
  // system button did.
  import { onMount } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import type { WindowChrome } from '../../adapters/window';

  let { chrome }: { chrome: WindowChrome } = $props();
  let maximized = $state(false);
  const report = (error: unknown) => console.error('window control failed', error);
  const read = () => { chrome.isMaximized().then((value) => { maximized = value; }, report); };
  onMount(() => {
    read();
    return chrome.onResized(read);
  });
</script>

<div data-shell class="window-controls" data-tauri-drag-region="false" role="group" aria-label={t('window.controls')}>
  <button data-shell type="button" title={t('window.minimize')} aria-label={t('window.minimize')} onclick={() => chrome.minimize().catch(report)}>
    <svg data-shell viewBox="0 0 10 10" aria-hidden="true"><path d="M0 5.5h10" /></svg>
  </button>
  <button data-shell type="button" title={t(maximized ? 'window.restore' : 'window.maximize')} aria-label={t(maximized ? 'window.restore' : 'window.maximize')} onclick={() => chrome.toggleMaximize().then(read, report)}>
    {#if maximized}
      <svg data-shell viewBox="0 0 10 10" aria-hidden="true"><path d="M2.5 2.5V0.5h7v7h-2" /><rect x="0.5" y="2.5" width="7" height="7" /></svg>
    {:else}
      <svg data-shell viewBox="0 0 10 10" aria-hidden="true"><rect x="0.5" y="0.5" width="9" height="9" /></svg>
    {/if}
  </button>
  <button data-shell type="button" class="close" title={t('window.close')} aria-label={t('window.close')} onclick={() => chrome.close().catch(report)}>
    <svg data-shell viewBox="0 0 10 10" aria-hidden="true"><path d="M0.5 0.5l9 9M9.5 0.5l-9 9" /></svg>
  </button>
</div>
