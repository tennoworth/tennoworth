<script lang="ts">
  import { t as tr } from '../i18n/i18n.svelte';
  export interface ToastMessage {
    id: number;
    kind: 'error' | 'success' | 'info';
    text: string;
  }

  let {
    toasts = [],
    ondismiss,
  }: {
    toasts?: ToastMessage[];
    ondismiss?: (id: number) => void;
  } = $props();
</script>

{#if toasts.length > 0}
  <div class="toast-stack" role="status" aria-live="polite">
    {#each toasts as t (t.id)}
      <div class="toast {t.kind}">
        <span class="toast-text">{t.text}</span>
        <button class="toast-dismiss" onclick={() => ondismiss?.(t.id)} aria-label={tr('ui.dismiss')}>×</button>
      </div>
    {/each}
  </div>
{/if}

<style>
  .toast-stack {
    position: fixed;
    bottom: 18px;
    right: 18px;
    display: flex;
    flex-direction: column;
    gap: var(--s2);
    z-index: var(--layer-toast);
    max-width: min(380px, calc(100vw - 36px));
  }
  .toast {
    display: flex;
    align-items: flex-start;
    justify-content: space-between;
    gap: var(--s2);
    background: var(--panel-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-panel);
    padding: var(--s2) var(--s3);
    box-shadow: var(--shadow-pop);
    font-size: var(--text-control);
    line-height: 1.5;
    color: var(--fg);
  }
  /* The edge is reserved for meaning: only toned toasts carry one. A result
     with nothing gained or broken is info and takes none. */
  .toast.error { border-left: 3px solid var(--bad); }
  .toast.success { border-left: 3px solid var(--good); }
  .toast-text { min-width: 0; }
  .toast-dismiss {
    min-width: var(--ctl-xs);
    min-height: var(--ctl-xs);
    background: transparent;
    border: none;
    color: var(--muted);
    font-size: var(--text-section);
    line-height: 1;
    cursor: pointer;
    padding: 2px var(--s1);
    flex-shrink: 0;
  }
  .toast-dismiss:hover { color: var(--fg); }
</style>
