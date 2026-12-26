<!-- The one "slow to sell" label: a quiet line under a sales figure, or a tag
     where the figure is not shown. Nothing for an item that sells. -->
<script lang="ts" module>
  import { t } from '../i18n/i18n.svelte';

  /** The item's own sales and what to expect when listing it. */
  export const slowWhy = (volume: number) => t('table.slow.why', { count: volume });
</script>

<script lang="ts">
  import { slowToSell } from '../domain/slow-to-sell';

  let { volume, tag = false, more = '', label = t('table.slow'), about = slowWhy(volume) }: {
    volume: number;
    tag?: boolean;
    /** A consequence only this view has, after the shared explanation. */
    more?: string;
    /** What the sales are of, when not of the whole row. */
    label?: string;
    about?: string;
  } = $props();

  let why = $derived([about, more].filter(Boolean).join(' '));
</script>

{#if slowToSell(volume)}
  <span class={['slow', { tag, note: !tag }]} title={why}>{label}{#if tag || more || label !== t('table.slow')}<span class="sr-only">: {why}</span>{/if}</span>
{/if}

<style>
  .note { display: block; font: 400 var(--text-caption)/1rem var(--font-body); letter-spacing: 0; white-space: nowrap; color: var(--muted); }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
</style>
