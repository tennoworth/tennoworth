<script lang="ts">
  // A load or save that failed, with the action that puts it right beside it.
  import { busy } from './keyboard-actions';
  import { t } from '../i18n/i18n.svelte';

  interface Props {
    message: string;
    onretry: () => unknown;
    /** For a caller that tracks the run itself; otherwise a returned promise is followed. */
    retrying?: boolean;
    label?: string;
    busyLabel?: string;
  }
  let { message, onretry, retrying = false, label, busyLabel }: Props = $props();
  let running = $state(false);
  let active = $derived(retrying || running);
  async function retry() {
    if (active) return;
    running = true;
    try { await onretry(); } finally { running = false; }
  }
</script>

<div class="ui-notice ui-toolbar retry-notice" data-tone="bad" role="alert">
  <span>{message}</span>
  <button type="button" class="btn" {@attach busy(() => active)} onclick={retry}>{active ? (busyLabel ?? t('ui.retrying')) : (label ?? t('ui.retry'))}</button>
</div>
