<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import type { OverlaySettings } from '../../contracts/data';
  import { humanError } from '../../contracts/errors';

  let { scanning, scanText, autoScanOn, overlay, wfmStatus, onscan, onautoscan, onoverlay, onconnect, onsignout, ondesktop }: {
    scanning: boolean;
    scanText: string;
    autoScanOn: boolean | null;
    overlay: OverlaySettings | null;
    wfmStatus: { logged_in: boolean; unlocked: boolean } | null;
    onscan: () => void;
    onautoscan: (on: boolean) => void;
    onoverlay: (on: boolean) => void;
    onconnect: () => void;
    onsignout: () => Promise<void>;
    ondesktop: () => void;
  } = $props();

  // Signing back in means typing on the on-screen keyboard, so the first A
  // only arms Sign out, as Orders and Watches arm what they remove; leaving
  // the row disarms it.
  let armed = $state(false);
  let signingOut = $state(false);
  let signOutError = $state<string | null>(null);
  async function pressAccount(): Promise<void> {
    if (!wfmStatus?.unlocked) { signOutError = null; onconnect(); return; }
    if (signingOut) return;
    if (!armed) { armed = true; signOutError = null; return; }
    armed = false;
    signingOut = true;
    try { await onsignout(); } catch (error) { signOutError = humanError(error); } finally { signingOut = false; }
  }
</script>

<section class="gm-section" aria-labelledby="gm-setup-title">
  <header class="gm-head"><h2 id="gm-setup-title">{t('gaming.setup')}</h2></header>
  <ul class="gm-list" data-pad-scroll>
    <li>
      <button type="button" class="gm-row" data-pad-default disabled={scanning} onclick={onscan}>
        <span class="gm-main"><span class="gm-name">{t('gaming.scanNow')}</span><span class="gm-sub">{scanText}</span></span>
        <kbd class="gm-key">Y</kbd>
      </button>
    </li>
    {#if autoScanOn != null}
      <li>
        <button type="button" class="gm-row" role="switch" aria-checked={autoScanOn} onclick={() => onautoscan(!autoScanOn)}>
          <span class="gm-main"><span class="gm-name">{t('gaming.autoScan')}</span><span class="gm-sub">{t('gaming.autoScanHelp')}</span></span>
          <span class={['gm-switch', { on: autoScanOn }]}>{autoScanOn ? t('gaming.on') : t('gaming.off')}</span>
        </button>
      </li>
    {/if}
    {#if overlay}
      <li>
        <button type="button" class="gm-row" role="switch" aria-checked={overlay.enabled} onclick={() => onoverlay(!overlay.enabled)}>
          <span class="gm-main"><span class="gm-name">{t('gaming.overlay')}</span><span class="gm-sub">{t('gaming.overlayHelp')}</span></span>
          <span class={['gm-switch', { on: overlay.enabled }]}>{overlay.enabled ? t('gaming.on') : t('gaming.off')}</span>
        </button>
      </li>
    {/if}
    <li>
      <!-- One button through every state, so signing out keeps the pad's focus on it. -->
      <button type="button" class="gm-row" aria-busy={signingOut} onclick={() => void pressAccount()} onblur={() => (armed = false)}>
        <span class="gm-main"><span class="gm-name">{t('gaming.account')}</span><span class="gm-sub">{signOutError ? t('gaming.signOutFailed', { error: signOutError }) : armed ? t('gaming.signOutArmed') : !wfmStatus?.logged_in ? t('gaming.accountHelp') : wfmStatus.unlocked ? t('gaming.wfmSignedIn') : t('gaming.wfmLocked')}</span></span>
        <span class="gm-verb">{!wfmStatus?.logged_in ? t('gaming.signIn') : wfmStatus.unlocked ? t(armed ? 'gaming.confirmSignOut' : 'gaming.signOut') : t('gaming.unlock')}</span>
      </button>
    </li>
    <li>
      <button type="button" class="gm-row" onclick={ondesktop}>
        <span class="gm-main"><span class="gm-name">{t('gaming.desktopLayout')}</span><span class="gm-sub">{t('gaming.desktopLayoutHelp')}</span></span>
      </button>
    </li>
  </ul>
  <p class="gm-tip muted">{t('gaming.pasteTip')}</p>
</section>
