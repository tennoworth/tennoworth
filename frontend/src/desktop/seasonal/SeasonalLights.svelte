<script lang="ts">
  // The app usually sits beside a game, so the lights only change while its own
  // window has the player's attention.
  let watched = $state(document.hasFocus());
</script>

<svelte:window onfocus={() => (watched = true)} onblur={() => (watched = false)} />

<div class={['lights', { watched }]} aria-hidden="true">
  <svg width="100%" height="14">
    <defs>
      <pattern id="season-wire" width="96" height="14" patternUnits="userSpaceOnUse">
        <path class="wire" d="M0 .5h12v1h12v1h12v1h24v-1h12v-1h12v-1h12M16 2v2M48 4v2M80 2v2" />
        <path class="bulb" d="M13 4h6v6h-6zM45 6h6v6h-6zM77 4h6v6h-6z" />
      </pattern>
      {#each ['M14 5h4v4h-4z', 'M46 7h4v4h-4z', 'M78 5h4v4h-4z'] as d, i}
        <pattern id="season-out-{i}" width="96" height="14" patternUnits="userSpaceOnUse"><path class="out" {d} /></pattern>
      {/each}
    </defs>
    <rect width="100%" height="14" fill="url(#season-wire)" />
    {#each [0, 1, 2] as i}<rect class="off" style:animation-delay="{i * -1.6}s" width="100%" height="14" fill="url(#season-out-{i})" />{/each}
  </svg>
</div>

<style>
  .lights { position: absolute; grid-column: 2; grid-row: 2; inset: 0 0 auto; height: 14px; pointer-events: none; }
  svg { display: block; }
  .wire { fill: none; stroke: var(--border); }
  .bulb { fill: var(--fg); }
  .out { fill: var(--panel); }
  .off { opacity: 0; animation: season-swap 4.8s step-end infinite paused; }
  .watched .off { animation-play-state: running; }
  @keyframes season-swap { 0% { opacity: 1; } 33.33% { opacity: 0; } }
  @media (prefers-reduced-motion: reduce) { .off { animation: none; } .off:nth-of-type(2) { opacity: 1; } }
  @media (forced-colors: active) { .lights { display: none; } }
  :global(.shell[data-season]) { position: relative; }
  :global(.shell[data-season] main.workspace :is(.wrap, .general-banner.stacked):not(.wrap *)) {
    border-image: url('./snow-light.svg') 8 64 0 / 8px 64px 0 / 8px 0 0 repeat;
  }
  :global(.shell[data-season] main.workspace :is(.wrap, .general-banner.stacked):not(.wrap *, :focus-visible)) { outline: 1px solid var(--border); outline-offset: -1px; }
  :global(html[data-mode='dark'] .shell[data-season] main.workspace :is(.wrap, .general-banner.stacked):not(.wrap *)) { border-image-source: url('./snow-dark.svg'); }
  @media (max-width: 900px) { .lights { display: none; } }
</style>
