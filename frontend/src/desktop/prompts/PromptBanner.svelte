<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import { onMount, type Snippet } from 'svelte';
  import type { PromptSession } from './prompt-session.svelte';
  import { focusLater } from '../../ui/keyboard-actions';
  // An optional invitation that is safe to ignore. The owner mounts it only
  // while it applies; the session decides whether this launch asks it.
  let { session, id, title, dismissLabel, dismissible = true, stacked = false, children, actions }: {
    session: PromptSession;
    id: string;
    title: string;
    dismissLabel?: string;
    /** False when the body already holds an answer that changes nothing. */
    dismissible?: boolean;
    /** Actions under the text instead of at the far end of the row. */
    stacked?: boolean;
    children: Snippet;
    actions?: Snippet;
  } = $props();
  onMount(() => { session.claim(id); });
  let shown = $derived(session.current === id && !session.hidden);
</script>

{#if shown}
  <section class={["card ui-panel general-banner", { stacked }]} aria-label={title} data-prompt={id}>
    <div class="gb-body ui-stack">
      <strong>{title}</strong>
      {@render children()}
    </div>
    {#if dismissible}<div class="gb-actions">
      {@render actions?.()}
      <button type="button" class="btn ghost" onclick={() => { session.decline(); focusLater(); }}>{dismissLabel ?? t('prices.notNow')}</button>
    </div>{/if}
  </section>
{/if}

<style>
  .gb-body :global(p) { margin: 0; line-height: var(--leading-body); }
  @media (max-width: 35rem) {
    .general-banner:not(.stacked) .gb-actions { width: 100%; justify-content: flex-end; }
  }
  .general-banner.stacked { flex-direction: column; align-items: flex-start; }
  .stacked .gb-body { flex: none; max-width: 100%; }
  .stacked .gb-actions { margin-left: 0; }
  @media (max-height: 720px) {
    :global(main.workspace[data-shell]) > .general-banner.stacked { align-items: flex-start; padding-block: var(--s2); }
  }
</style>
