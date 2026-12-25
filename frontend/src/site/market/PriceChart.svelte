<script lang="ts">
  import { drawChart } from '../../ui/motion';

  let { series, baseline = null, label, from, to }: { series: number[]; baseline?: number | null; label: string; from: string; to: string } = $props();
  const marks = $derived(series.length <= 14);
  const shape = $derived.by(() => {
    const all = baseline == null ? series : [...series, baseline];
    const low = Math.min(...all), high = Math.max(...all), span = high - low || 1;
    const y = (n: number) => high === low ? 50 : 90 - (n - low) / span * 80;
    return { points: series.map((n, i) => ({ x: i / Math.max(1, series.length - 1) * 100, y: y(n) })), base: baseline == null ? null : y(baseline) };
  });
</script>

<figure>
  <div class="plot" role="img" aria-label={label}>
    <svg {@attach drawChart} viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true">
      {#if shape.base != null}<line x1="0" x2="100" y1={shape.base} y2={shape.base} vector-effect="non-scaling-stroke" />{/if}
      <polyline points={shape.points.map(p => `${p.x},${p.y}`).join(' ')} vector-effect="non-scaling-stroke" />
    </svg>
    {#if marks}{#each shape.points as p, i (i)}<span class="mark" style:left="{p.x}%" style:top="{p.y}%"></span>{/each}{/if}
    {#if shape.base != null}<span class="usual" style:top="{shape.base}%">usual</span>{/if}
  </div>
  <figcaption><span>{from}</span><span>{to}</span></figcaption>
</figure>

<style>
  figure { display: grid; grid-template-columns: minmax(0, 1fr) 3rem; margin: 0; }
  .plot { position: relative; height: 6.5rem; }
  svg { position: absolute; inset: 0; width: 100%; height: 100%; overflow: visible; }
  polyline { fill: none; stroke: var(--fg); stroke-width: 2; }
  line { stroke: var(--muted); stroke-width: 1; stroke-dasharray: 2 4; }
  .mark { position: absolute; width: 0.4375rem; height: 0.4375rem; translate: -50% -50%; background: var(--fg); }
  .usual { position: absolute; left: 100%; margin-left: var(--s2); translate: 0 -50%; }
  .usual, figcaption { font-size: var(--text-caption); line-height: 1rem; color: var(--muted); }
  figcaption { grid-column: 1; display: flex; justify-content: space-between; gap: var(--s2); margin-top: var(--s2); }
</style>
