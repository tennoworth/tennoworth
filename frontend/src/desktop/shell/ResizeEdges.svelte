<script lang="ts">
  // Without a system frame the window has no edges to grab. Windows draws
  // its own resize border outside the window; Linux gets these thin bands
  // along the inside of the edges instead, with the matching cursors.
  import { onMount } from 'svelte';
  import type { ResizeEdge, WindowChrome } from '../../adapters/window';

  let { chrome }: { chrome: WindowChrome } = $props();
  let maximized = $state(false);
  const EDGES: ResizeEdge[] = ['North', 'NorthEast', 'East', 'SouthEast', 'South', 'SouthWest', 'West', 'NorthWest'];
  const report = (error: unknown) => console.error('window resize failed', error);
  const read = () => { chrome.isMaximized().then((value) => { maximized = value; }, report); };
  onMount(() => {
    read();
    return chrome.onResized(read);
  });
  function grab(event: PointerEvent, edge: ResizeEdge) {
    if (event.button !== 0) return;
    event.preventDefault();
    chrome.startResize(edge).catch(report);
  }
</script>

{#if !maximized}
  {#each EDGES as edge (edge)}
    <div data-shell class="resize-edge" data-edge={edge} data-tauri-drag-region="false" aria-hidden="true" onpointerdown={(event) => grab(event, edge)}></div>
  {/each}
{/if}
