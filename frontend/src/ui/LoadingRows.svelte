<script lang="ts">
  import { awaitData } from './motion';

  // Loading is not empty: until the first answer, a list holds its place and
  // says what it is waiting for, so nobody is told they have nothing. The bars
  // are static at the final row height (no shimmer), so the real rows fill in
  // where they will stay. A second placeholder of one wait takes no label.
  let { label, rows = 3, framed = false }: { label?: string; rows?: number; framed?: boolean } = $props();
</script>

<div class={['loading-rows', { framed }]} {@attach awaitData()}>
  {#if label}<p role="status">{label}</p>{/if}
  <div aria-hidden="true">
    {#each { length: rows } as _, i (i)}<div class="row"><span></span><span></span><span></span></div>{/each}
  </div>
</div>

<style>
  .loading-rows.framed { border: 1px solid var(--border); background: var(--panel); }
  p { margin: 0; padding: var(--s2) var(--inset); color: var(--muted); font-size: var(--text-control); border-bottom: 1px var(--rule) var(--hairline); }
  .row { display: grid; grid-template-columns: minmax(0, 3fr) 1fr 1fr; gap: var(--s4); align-items: center; min-height: var(--row); padding: 0 var(--inset); border-bottom: 1px var(--rule) var(--hairline); }
  .row:last-child { border-bottom: 0; }
  .row span { display: block; height: 0.45rem; background: var(--hairline); }
  .row span + span { width: 50%; justify-self: end; }
</style>
