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
    place = 'corner',
  }: {
    toasts?: ToastMessage[];
    ondismiss?: (id: number) => void;
    /** The control a message is about (the row's Fix, ✎ or Remove), where
     *  focus returns when a focused message goes. */
    subject?: (about: string | undefined) => HTMLElement | null | undefined;
    /** `corner` is each view's own. `top` keeps clear of it; `flow` sits in a dialog's layout. */
    place?: 'corner' | 'top' | 'flow';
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
<div class="toast-stack {place}" onfocusin={track} onfocusout={leave} data-report-private>
  {#each [{ kind: 'error', role: 'alert', kinds: ['error'] }, { kind: 'status', role: 'status', kinds: ['success', 'info'] }] as group (group.kind)}
    <div class="toast-group" role={group.role}>
      {#each toasts.filter(toast => group.kinds.includes(toast.kind)) as t (t.id)}
        <div class="toast {t.kind}" data-id={t.id}>
          <p class="toast-text">{t.text}</p>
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
  .toast-stack.top { top: 72px; bottom: auto; max-height: 45vh; overflow-y: auto; }
  .toast-stack.flow { position: static; flex: none; max-width: none; max-height: 25vh; overflow-y: auto; }
  .toast-stack.flow .toast { box-shadow: none; }
  .toast-stack.flow:not(:has(.toast)) { position: absolute; }
  .toast-text { overflow-wrap: anywhere; }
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
  .toast-text { min-width: 0; margin: 0; }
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
