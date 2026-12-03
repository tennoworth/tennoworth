<script lang="ts">
  import { untrack } from 'svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { focusView } from '../../ui/keyboard-actions';

  // After a run that ended in a crash. `take` answers true once, so it is asked
  // only when the notice can be shown. Other prompts wait for `outcome` to be
  // `none`, which a launch that offers this never reaches.
  let { active, take, onreview, outcome = $bindable('waiting') }: { active: boolean; take: () => Promise<boolean>; onreview: () => void; outcome?: 'waiting' | 'none' | 'offered' } = $props();
  let asked = false;
  let closed = $state(false);

  $effect(() => {
    if (!active || asked) return;
    asked = true;
    untrack(take).then((crashed) => { outcome = crashed ? 'offered' : 'none'; }, () => { outcome = 'none'; });
  });

  // The pressed button goes away, and the report returns focus to what had it.
  function close() {
    closed = true;
    focusView();
  }
</script>

{#if outcome === 'offered' && active && !closed}
  <section class="card ui-panel general-banner" aria-labelledby="crash-notice-title" data-testid="crash-notice">
    <div class="gb-body ui-stack">
      <strong id="crash-notice-title">{t('crash.title')}</strong>
      <p>{t('crash.body')}</p>
    </div>
    <div class="gb-actions">
      <button type="button" class="btn primary" onclick={() => { close(); onreview(); }}>{t('crash.review')}</button>
      <button type="button" class="btn ghost" onclick={close}>{t('prices.notNow')}</button>
    </div>
  </section>
{/if}
