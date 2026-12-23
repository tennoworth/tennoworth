<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import { busy, roving } from '../../ui/keyboard-actions';
  import { SHARING_LEVELS, type SharingLevel } from '../../contracts/sharing';
  // Arrow keys move without choosing: a choice here sends data, so it takes
  // Enter, Space or a click.
  let { level, saving = false, disabled = false, again = false, onchoose }: {
    /** Null while the player has not picked one. */
    level: SharingLevel | null;
    saving?: boolean;
    disabled?: boolean;
    /** The current level can be chosen again, to save or repair it. */
    again?: boolean;
    onchoose: (level: SharingLevel) => void;
  } = $props();
  const at = $derived(level === null ? -1 : SHARING_LEVELS.indexOf(level));
</script>

<div class="scale" role="radiogroup" aria-label={t('sharing.scale')} {@attach roving()}>
  {#each SHARING_LEVELS as rung, i (rung)}
    <button type="button" role="radio" aria-checked={i === at} class={{ included: i > 0 && i < at }} {disabled} {@attach busy(() => saving)} onclick={() => { if (i !== at || again) onchoose(rung); }}>
      <span class="step">{t(`sharing.${rung}`)}</span>
      <small>{t(`sharing.${rung}.hint`)}</small>
    </button>
  {/each}
</div>

<style>
  .scale { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); border: 1px solid var(--border); background: var(--panel-2); }
  button { display: flex; flex-direction: column; gap: var(--s1); min-width: 0; padding: var(--s3); border: 0; border-left: 1px solid var(--hairline); border-radius: 0; background: transparent; color: var(--fg); font: inherit; text-align: left; cursor: pointer; }
  button:first-child { border-left: 0; }
  button:not(:disabled):hover { background: var(--hover); }
  button:focus-visible { outline: 2px solid var(--fg); outline-offset: -4px; }
  button:disabled { cursor: default; color: var(--muted); }
  .step { display: flex; align-items: center; gap: var(--s2); font: 600 var(--text-control)/var(--leading-control) var(--font-ui); overflow-wrap: anywhere; }
  .step::before { content: ""; flex: none; box-sizing: border-box; width: 9px; height: 9px; border: 1px solid currentColor; }
  .included .step::before, [aria-checked="true"] .step::before { background: currentColor; }
  small { font-size: var(--text-caption); line-height: var(--leading-body); color: var(--muted); }
  button[aria-checked="true"], button[aria-checked="true"]:hover { background: var(--ink-bar); color: var(--on-ink); }
  [aria-checked="true"] small { color: var(--on-ink-muted); }
  [aria-checked="true"]:focus-visible { outline-color: var(--on-ink); }
  @media (max-width: 700px) {
    .scale { grid-template-columns: minmax(0, 1fr); }
    button { border-left: 0; border-top: 1px solid var(--hairline); }
    button:first-child { border-top: 0; }
  }
</style>
