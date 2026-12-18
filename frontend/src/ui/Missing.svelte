<script lang="ts">
  // Missing data is not zero: a value nobody knows yet reads as a muted mark,
  // and the reason is its tooltip and what assistive technology reads.
  let { reason, mark = '-' }: { reason: string; mark?: string } = $props();
</script>

<span class="missing" title={reason}><span aria-hidden="true">{mark}</span><span class="visually-hidden">{reason}</span></span>

<style>
  .missing { position: relative; color: var(--muted); font-weight: 400; cursor: help; }
</style>
