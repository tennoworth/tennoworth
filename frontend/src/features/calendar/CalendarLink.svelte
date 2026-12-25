<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  let { onopen }: { onopen: () => void } = $props();
</script>

<div class="ui-toolbar">
  <span>{t('feed.title')}</span>
  <button type="button" class="btn" data-opens-view onclick={onopen}>{t('cal.open')}</button>
</div>

<style>
  span { color: var(--muted); font-size: var(--text-control); }
</style>
