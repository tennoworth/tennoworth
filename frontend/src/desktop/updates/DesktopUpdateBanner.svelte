<script lang="ts">
  // Desktop update banner. Desktop-only by construction (see
  // adapters/desktop-update.ts) - only the desktop shell mounts it. State lives
  // in the shell's UpdateController, shared with Settings → Updates.
  import type { UpdateController } from './update-controller.svelte';
  import { LATEST_RELEASE_URL } from '../../contracts/update';
  import { t } from '../../i18n/i18n.svelte';
  import Rich from '../../ui/Rich.svelte';
  import UpdateProgress from './UpdateProgress.svelte';
  import { busy, focusLater } from '../../ui/keyboard-actions';

  let { updates }: { updates: UpdateController } = $props();
  // One button across check, install and restart, so the press that changes
  // the state keeps focus on it instead of dropping it to the page.
  const action = $derived(
    updates.installed ? { label: t('settings.restart'), primary: true, run: () => updates.restart() }
      : updates.info?.available ? { label: t(updates.installing ? 'settings.installing' : 'settings.install'), primary: true, run: () => updates.install() }
        : { label: t(updates.checking ? 'settings.checking' : 'update.checkAgain'), primary: false, run: () => updates.check({ announce: true }) },
  );
  // A key press only counts once the label it answers has been on screen a
  // moment: a held or doubled Enter on Check again must not land on the
  // Install that replaces it, which starts a download.
  const SETTLE_MS = 300;
  let settledAt = 0;
  let actionButton = $state<HTMLButtonElement>();
  $effect(() => {
    void action.label;
    if (actionButton && document.activeElement === actionButton) settledAt = performance.now() + SETTLE_MS;
  });
  // Only a key press is held back (a pointer click has a click count); the
  // pointer is aimed at the new label already. A fast double-click on Check
  // again can still reach Install if the check returns between the clicks;
  // that is accepted, as holding back every click would also swallow the
  // deliberate one.
  function run(event: MouseEvent) {
    if (event.detail === 0 && performance.now() < settledAt) return;
    action.run();
  }
  function skipRepeat(event: KeyboardEvent) {
    if (event.repeat && (event.key === 'Enter' || event.key === ' ')) event.preventDefault();
  }
  function dismiss() {
    updates.dismissed = true;
    focusLater();
  }
</script>

{#if (updates.announced || updates.info?.available) && !updates.dismissed}
  <div class="card ui-panel action-banner general-banner" data-testid="update-banner">
    <div class="gb-body">
      <!-- The download meter sits outside the live region, so its ticks are not read out. -->
      <div role="status">
      {#if updates.installed}
        <Rich text={t('update.installed', { version: updates.info?.version ?? '' })} />
      {:else if updates.installing}
        <Rich text={t('update.installing')} />
      {:else if updates.checking}
        <Rich text={t('update.checking')} />
      {:else if updates.info?.available}
        <Rich text={t(updates.automatic ? 'update.availableAuto' : 'update.available', { version: updates.info.version ?? '', current: updates.info.current_version })} />
      {:else if !updates.error}
        {#if updates.info?.support === 'appimage_required'}
          {t('settings.update.appimage')}
        {:else if updates.info?.support === 'disabled_test_build'}
          {t('settings.update.disabled')}
        {:else if updates.info?.outcome === 'ok'}
          {t('settings.update.current', { current: updates.info.current_version })}
        {:else if !updates.info || updates.info.outcome === 'offline'}
          {t('update.failed')}
        {:else}
          {t('update.failedLater')}
        {/if}
      {/if}
      {#if updates.needsManualInstall}
        <p data-testid="update-manual-install">
          {t('settings.manualBefore')}<a href={LATEST_RELEASE_URL} target="_blank" rel="noopener noreferrer">{t('settings.latestRelease')}</a>{t('settings.manualAfter')}
        </p>
      {/if}
      {#if updates.error}<p>{updates.error}</p>{/if}
      </div>
      {#if updates.installing && !updates.installed && updates.progress}<UpdateProgress progress={updates.progress} />{/if}
    </div>
    <div class="gb-actions">
      <button class={['btn', { primary: action.primary }]} bind:this={actionButton} {@attach busy(() => !updates.installed && (updates.installing || updates.checking))} onkeydown={skipRepeat} onclick={run}>{action.label}</button>
      <button class="gb-dismiss" aria-label={t('update.dismiss')} onclick={dismiss} disabled={updates.installing}>×</button>
    </div>
  </div>
{/if}

<style>
  @media (max-width: 35rem) {
    .general-banner .gb-actions { width: 100%; justify-content: flex-end; }
  }
</style>
