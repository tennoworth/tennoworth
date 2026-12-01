<script lang="ts">
  // A QR code for a link the player can finish on a phone. Drawn locally as an
  // inline SVG: no image request, nothing leaves the device.
  import { qrPath } from './qr';

  let { text, label }: { text: string; label: string } = $props();
  const code = $derived(qrPath(text));
</script>

<svg class="qr" viewBox="0 0 {code.size} {code.size}" role="img" aria-label={label} shape-rendering="crispEdges">
  <rect width={code.size} height={code.size} />
  <path d={code.d} />
</svg>

<style>
  .qr { display: block; aspect-ratio: 1; }
  .qr rect { fill: var(--qr-light); }
  .qr path { fill: var(--qr-dark); }
</style>
