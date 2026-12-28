<script lang="ts">
  import { onMount } from 'svelte';
  import { snowfall } from './snowfall';

  let canvas = $state<HTMLCanvasElement>();
  onMount(() => snowfall(canvas!));
</script>

<canvas class="snowfall" aria-hidden="true" bind:this={canvas}></canvas>

<style>
  .snowfall { position: fixed; pointer-events: none; color: var(--snow); }
  @media (prefers-reduced-motion: reduce), (forced-colors: active) { .snowfall { display: none; } }
</style>
