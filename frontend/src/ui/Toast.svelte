<script lang="ts">
  import { untrack } from 'svelte';
  import { t as tr } from '../i18n/i18n.svelte';
  import { focusLater } from './keyboard-actions';
  export interface ToastMessage {
    id: number;
    kind: 'error' | 'success' | 'info';
    text: string;
    about?: string;
  }

  let {
    toasts = [],
    ondismiss,
    subject,
  }: {
    toasts?: ToastMessage[];
    ondismiss?: (id: number) => void;
    /** The control a message is about (the row's Fix, ✎ or Remove), where
     *  focus returns when a focused message goes. */
    subject?: (about: string | undefined) => HTMLElement | null | undefined;
  } = $props();

  // Focus never moves to another toast: a confirmation fades and would drop
  // it again. When the focused message goes, however it goes (×, a later
  // success, a newer error, its fade), focus returns to what it was about,
  // or to the view when that control is gone.
  let focused: ToastMessage | null = null;
  function track(event: FocusEvent): void {
    const id = Number((event.target as HTMLElement).closest<HTMLElement>('.toast')?.dataset.id);
    focused = toasts.find(toast => toast.id === id) ?? null;
  }
  function leave(event: FocusEvent): void {
    if (event.relatedTarget) focused = null;
  }
  $effect(() => {
    const present = toasts.map(toast => toast.id);
    untrack(() => {
      if (!focused || present.includes(focused.id)) return;
      const about = focused.about;
      focused = null;
      focusLater(() => subject?.(about), { ifDropped: true });
    });
  });
</script>

<!-- Both live regions are always in the page, so the first message is read
     out too. Errors interrupt; confirmations wait their turn. A toast can
     name a trade partner, so a report blacks the stack out. -->
<div class="toast-stack" onfocusin={track} onfocusout={leave} data-report-private>
  {#each [{ kind: 'error', role: 'alert', kinds: ['error'] }, { kind: 'status', role: 'status', kinds: ['success', 'info'] }] as group (group.kind)}
    <div class="toast-group" role={group.role}>
      {#each toasts.filter(toast => group.kinds.includes(toast.kind)) as t (t.id)}
        <div class="toast {t.kind}" data-id={t.id}>
          <span class="toast-text">{t.text}</span>
          <button class="toast-dismiss" onclick={() => ondismiss?.(t.id)} aria-label={tr('ui.dismiss')}>×</button>
        </div>
      {/each}
    </div>
  {/each}
</div>

<style>
  .toast-stack {
    position: fixed;
    bottom: 18px;
    right: 18px;
    display: flex;
    flex-direction: column;
    z-index: var(--layer-toast);
    max-width: min(380px, calc(100vw - 36px));
  }
  .toast-group { display: flex; flex-direction: column; gap: var(--s2); }
  .toast-group:not(:empty) + .toast-group:not(:empty) { margin-top: var(--s2); }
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
