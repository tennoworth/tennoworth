<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  /** `affecting` is 0 when nothing is known to touch the player's items, which
   *  is not the same as knowing that nothing does, so it says nothing. */
  let { onopen, affecting = 0 }: { onopen: () => void; affecting?: number } = $props();
</script>

<div class="ui-toolbar">
  <span>{affecting ? t('feed.titleAffects', { count: affecting }) : t('feed.title')}</span>
  <button type="button" class="btn" data-opens-view onclick={onopen}>{t('cal.open')}</button>
</div>

<style>
  span { color: var(--muted); font-size: var(--text-control); }
</style>
