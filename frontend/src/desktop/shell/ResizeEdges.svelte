<script lang="ts">
  // Linux draws no frame, shadow or resize border for a frameless window; these
  // bands fill the page's inset margin with the resize cursors.
  import { onMount } from 'svelte';
  import type { ResizeEdge, WindowChrome } from '../../adapters/window';

  let { chrome, inset = true }: { chrome: WindowChrome; inset?: boolean } = $props();
  let maximized = $state(false);
  const EDGES: ResizeEdge[] = ['North', 'NorthEast', 'East', 'SouthEast', 'South', 'SouthWest', 'West', 'NorthWest'];
  const report = (error: unknown) => console.error('window resize failed', error);
  const read = () => { chrome.isMaximized().then((value) => { maximized = value; }, report); };
  $effect(() => {
    document.documentElement.toggleAttribute('data-window-inset', inset && !maximized);
    return () => document.documentElement.removeAttribute('data-window-inset');
  });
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
