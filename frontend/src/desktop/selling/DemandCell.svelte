<script lang="ts">
  // Demand for one row: usage share, a liquidity read, and who buys it. Its job
  // is to break the tie between two rows that look identical on price and
  // spread; the tooltip says which parent the figure came from and which year
  // DE measured.
  import type { DemandRead } from '../../contracts/generated/domain';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import type { MessageKey } from '../../i18n/en';

  let { demand }: { demand: DemandRead } = $props();

  // Terse on purpose: a fixed-layout table cell cannot grow, and the full phrases
  // ("sells today", "underpriced") were clipped mid-word. The long form moves
  // into the tooltip.
  const LABEL: Record<DemandRead['liquidity'], MessageKey | null> = {
    'sells-today': 'demand.fast',
    underpriced: 'demand.cheap',
    slow: 'demand.slow',
    thin: 'demand.thin',
    unknown: null,
  };

  let band = $derived(demand.usage ? demand.band : null);

  let title = $derived.by(() => {
    const liq = t(`demand.phrase.${demand.liquidity}`);
    if (!demand.usage) return t('demand.noUsage', { liquidity: liq });
    const u = demand.usage;
    const parts = [
      t('demand.share', { share: u.share.toLocaleString(formatLocale(), { minimumFractionDigits: 2, maximumFractionDigits: 2 }), category: u.category, year: u.year }),
      t(demand.inherited ? 'demand.measuredOnParent' : 'demand.measuredOn', { item: u.name }),
    ];
    if (band) parts.push(t('demand.mostlyMr', { from: band.from, to: band.to }));
    parts.push(liq);
    return parts.join(' · ');
  });
</script>

<span class="demand" {title}>
  {#if demand.usage}
    <span class="share">{demand.usage.share.toFixed(1)}%</span>
    {#if demand.inherited}<span class="inh" aria-label={t('demand.inherited')}>↑</span>{/if}
  {:else}
    <span class="muted">-</span>
  {/if}
  <span class="liq liq-{demand.liquidity}">{LABEL[demand.liquidity] ? t(LABEL[demand.liquidity]!) : '-'}</span>
</span>

<style>
  .demand {
    display: inline-flex;
    align-items: baseline;
    gap: var(--s1);
    white-space: nowrap;
    cursor: help;
  }
  .share {
    font-variant-numeric: tabular-nums;
  }
  /* The arrow is the only marker that this number belongs to the parent, so it
     gets a label rather than being purely decorative. */
  .inh {
    color: var(--muted);
    font-size: var(--text-caption);
  }
  .muted {
    color: var(--muted);
  }
  .liq {
    font-size: var(--text-caption);
    letter-spacing: 0.04em;
    text-transform: uppercase;
  }
  .liq-sells-today,
  .liq-underpriced {
    color: var(--good);
  }
  .liq-slow {
    color: var(--fg);
  }
  /* Thin is a caution wherever it shows: amber with a dashed cue. */
  .liq-thin {
    color: var(--warn);
    text-decoration: underline dashed var(--warn);
    text-underline-offset: 2px;
  }
  .liq-unknown {
    color: var(--muted);
  }
</style>
