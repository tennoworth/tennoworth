<script lang="ts">
  import { avgIsMedian } from '../domain/avg-basis';
  import { t } from '../i18n/i18n.svelte';
  import { plat } from './format';

  // An item with no trade in the last 48 hours has no 48-hour average, so its
  // Avg is the 90-day median. That is a different figure, so it reads muted
  // with an asterisk the table's footnote explains, which a phone shows
  // without hover even when Vol 48h is hidden to fit.
  let { avg, vol, unit = false }: { avg: number; vol: number; unit?: boolean } = $props();
  let median = $derived(avgIsMedian(avg, vol));
</script>

{#if median}<span class="median-avg" title={t('market.medianAvg')}>{plat(avg)}{#if unit}<span class="unit">p</span>{/if}<span class="median-mark" aria-hidden="true">*</span><span class="visually-hidden">, {t('market.medianAvg')}</span></span>{:else}{plat(avg)}{#if unit && plat(avg) !== '-'}<span class="unit">p</span>{/if}{/if}

<style>
  .median-avg { position: relative; color: var(--muted); font-weight: 400; cursor: help; }
  /* The mark hangs in the cell's right gutter so the digits stay aligned with
     the rest of the column and the cell grows neither wider nor taller. */
  .median-mark { position: absolute; left: calc(100% - 1px); font-size: var(--text-caption); }
</style>
