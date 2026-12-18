<script lang="ts">
  import { SECTIONS, type Section } from './sections';
  import { t } from '../../i18n/i18n.svelte';

  let { section, onshow }: { section: Section; onshow: (section: Section) => void } = $props();
  const label = (s: Section) => t(`gaming.${s}` as 'gaming.sell');
</script>

<div class="gm-tabs" role="tablist" aria-label={t('gaming.sections')}>
  {#each SECTIONS as s (s)}
    <button type="button" role="tab" class="gm-tab" aria-selected={section === s} tabindex={-1} onclick={() => onshow(s)}><span class="label" data-label={label(s)}>{label(s)}</span></button>
  {/each}
</div>

<style>
  /* The cursor's outline reaches 5px past a tab; the gap keeps it clear of a
     selected neighbour's fill, so the two never read as one shape. */
  .gm-tabs { display: flex; gap: var(--s3); }
  .gm-tab {
    min-height: 2.75rem;
    padding: 0 var(--s4);
    border: 1px solid transparent;
    background: transparent;
    color: var(--rail-muted);
    font: inherit;
    font-family: var(--font-ui);
    font-size: var(--text-section);
    cursor: pointer;
    /* One line: a wrapped label grows the tab until the cursor's outline
       leaves the rail. */
    white-space: nowrap;
  }
  /* Selected is the rail's inversion, as in every single-choice group; the
     controller cursor (app.css) is an outline, so it never looks selected. */
  .gm-tab[aria-selected='true'] { background: var(--rail-fg); color: var(--rail-bg); border-color: var(--rail-fg); font-weight: 600; }
  /* Reserves the bold width, so selecting a tab does not nudge the ones after it. */
  .label { display: inline-grid; }
  .label::after { content: attr(data-label); font-weight: 600; height: 0; overflow: hidden; visibility: hidden; }
</style>
