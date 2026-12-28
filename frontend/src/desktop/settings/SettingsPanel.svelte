<script lang="ts">
  import { busy as pending, focusLater, roving } from '../../ui/keyboard-actions';
  import PrivacySettings from './PrivacySettings.svelte';
  import NotificationSettings from '../notifications/NotificationSettings.svelte';
  import ThemeSwitcher from '../../ui/ThemeSwitcher.svelte';
  import Select from '../../ui/Select.svelte';
  import AppIconSetting from './AppIconSetting.svelte';
  import { useDisplay } from '../../ui/display.svelte';
  import PresenceSettings from '../presence/PresenceSettings.svelte';
  import PresenceMark from '../presence/PresenceMark.svelte';
  import type { PresenceController } from '../presence/presence.svelte';
  import { presenceLine, presenceMark, presenceWord } from '../presence/presence';
  import type { AppIconController } from './app-icon.svelte';
  import type { SeasonalLook } from '../seasonal/season.svelte';
  import { untrack, onMount, tick } from 'svelte';
  import type { ThemeController } from '../../ui/theme';
  import type { DesktopWfmStatus, DesktopCapabilities } from '../../contracts/desktop';
  import { AUTO_SCAN_CADENCE_CHOICES, OVERLAY_CARD_SCALE_MAX, OVERLAY_CARD_SCALE_MIN, type AutoScanSettings, type AutoScanStatus } from '../../contracts/desktop';
  import type { AutoScanController } from '../inventory/auto-scan.svelte';
  import { OVERLAY_LANGUAGES, type OverlayLanguage, type OverlaySettings, type OverlayStatus } from '../../contracts/data';
  import type { UpdateController } from '../updates/update-controller.svelte';
  import { LATEST_RELEASE_URL } from '../../contracts/update';
  import UpdateProgress from '../updates/UpdateProgress.svelte';
  import { humanError } from '../../contracts/errors';
  import { formatLocale, i18n, t } from '../../i18n/i18n.svelte';
  import { LANGUAGES, type LanguageCode } from '../../i18n/languages';
  import type { SettingsStore } from '../../contracts/state-store';
  import SettingsSection from './SettingsSection.svelte';
  import PriceRuleSetting from './PriceRuleSetting.svelte';
  import ListingHealthSetting from './ListingHealthSetting.svelte';
  import type { PricingController } from './pricing.svelte';
  import { SettingsSections, type SettingsTarget } from './sections.svelte';

  interface Props {
    /** The boot-time controller from ui/theme.ts. */
    theme: ThemeController;
    /** Desktop only. Shared with the update banner, so either can install. */
    updates?: UpdateController;
    onwhatsnew?: () => void;
    transport?: DesktopCapabilities;
    /** Desktop only. The shell owns the instance, so the panel and the shell
     *  read one source of truth for these preferences and this status. */
    autoScan?: AutoScanController;
    /** Desktop only: the window and tray icon colour. */
    appIcon?: AppIconController;
    /** Desktop only: the festive lights, snow and New Year greeting. */
    seasonal?: SeasonalLook;
    /** Desktop only: the user's warframe.market status. */
    presence?: PresenceController;
    wfmStatus?: DesktopWfmStatus | null;
    onwfmlogout?: () => Promise<void>;
    /** Opens the sign-in, or the saved sign-in when it is locked. */
    onwfmauth?: (code: 'needs_login' | 'needs_unlock') => void;
    /** Opens the page at this section (the inbox's "Notification settings",
     *  the sharing question's "Settings"), unfolding it first. */
    section?: SettingsTarget | null;
    /** Keeps which sections are collapsed; without it they fold for this visit only. */
    store?: SettingsStore;
    /** Desktop only: the price rule My orders judges listings by. */
    pricing?: PricingController;
    /** Whether Settings is on screen; it stays mounted while hidden. */
    active?: boolean;
    onsectionshown?: () => void;
    /** Desktop only: starts a report the player writes. */
    onfeedback?: () => void;
    /** Desktop only: switches and saves the app language. */
    onlanguage?: (code: LanguageCode) => Promise<void>;
    /** Steam Gaming Mode only: switches back to the controller layout. */
    ongaminglayout?: () => void;
  }
  let { theme, updates, onwhatsnew, transport, autoScan, appIcon, seasonal, presence, wfmStatus = null, onwfmlogout, onwfmauth, section = null, onsectionshown, onfeedback, active = true, onlanguage, ongaminglayout, store, pricing }: Props = $props();
  const display = useDisplay();
  const sections = untrack(() => new SettingsSections(store));

  let overlay = $state<OverlaySettings | null>(null);
  let overlayStatus = $state<OverlayStatus | null>(null);
  let overlayError = $state('');
  let savingOverlay = $state(false);
  let confirmingLogout = $state(false);
  let accountRow = $state<HTMLElement>();
  let loggingOut = $state(false);
  let logoutError = $state('');
  let savingAutoScan = $state(false);
  let statusGeneration = 0;
  let statusPolling = false;
  let disposed = false;
  // Diagnostics are for when recognition breaks, so they start collapsed -
  // unless they are already on, when their warning must stay in view.
  let troubleshootingOpen = $state(false);

  // Only a real change of session ends the question: a failed sign-out
  // re-reads the same status, and that must not wipe its error.
  let sessionKey = '';
  $effect(() => {
    const key = `${wfmStatus?.logged_in}:${wfmStatus?.unlocked}`;
    untrack(() => {
      if (key === sessionKey) return;
      sessionKey = key;
      confirmingLogout = false;
      logoutError = '';
    });
  });

  // Waits for the overlay settings: they load after mount and would push a
  // section scrolled to earlier down out of view.
  let sectionGeneration = 0;
  async function showSection(loaded: Promise<unknown>, wanted: SettingsTarget, generation: number) {
    sections.reveal(wanted);
    await loaded;
    await tick();
    if (disposed || !active || section !== wanted || generation !== sectionGeneration) return;
    const target = document.getElementById(`settings-${wanted}`);
    target?.scrollIntoView({ block: 'start' });
    target?.focus({ preventScroll: true });
    onsectionshown?.();
  }

  async function refreshOverlayStatus(read?: () => Promise<OverlayStatus>): Promise<void> {
    if (!transport || disposed) return;
    const generation = ++statusGeneration;
    const next = await (read ? read() : transport.overlayStatus());
    if (!disposed && generation === statusGeneration) overlayStatus = next;
  }

  // Settings stays mounted after the first visit, so a later deep link (the
  // inbox's settings link, the account shortcut) arrives as a prop change and
  // is shown once the pane is on screen.
  let loaded: Promise<unknown> = Promise.resolve();
  let mounted = $state(false);
  $effect(() => {
    const wanted = section;
    const onScreen = active;
    const ready = mounted;
    untrack(() => {
      const generation = ++sectionGeneration;
      if (ready && wanted && onScreen) void showSection(loaded, wanted, generation);
    });
  });

  onMount(() => {
    if (!transport) { mounted = true; return; }
    const initial = () => Promise.all([transport.getOverlaySettings(), refreshOverlayStatus()])
      .then(([settings]) => { if (!disposed) { overlay = settings; troubleshootingOpen = settings.diagnostics; } })
      .catch((error) => { if (!disposed) overlayError = String(error); });
    const refreshStatus = async () => {
      if (!overlay || statusPolling || savingOverlay || disposed) return;
      statusPolling = true;
      try { await Promise.allSettled([refreshOverlayStatus(), autoScan?.refreshStatus()]); }
      // A failed read retries next time; both reads must finish first.
      finally { statusPolling = false; }
    };
    loaded = initial();
    mounted = true;
    const timer = window.setInterval(() => {
      if (!active || document.hidden) return;
      void refreshStatus();
    }, 1000);
    const onVisibility = () => { if (active && !document.hidden) void refreshStatus(); };
    document.addEventListener('visibilitychange', onVisibility);
    return () => { disposed = true; window.clearInterval(timer); document.removeEventListener('visibilitychange', onVisibility); };
  });

  /** What the background loop is doing right now, in the user's terms. */
  function autoScanStatusText(status: AutoScanStatus | null): string {
    if (!status) return t('settings.scan.reading');
    if (!status.enabled) return t('settings.scan.manual');
    if (status.held) return t('settings.scan.held');
    if (status.lastError) return t('settings.scan.failed', { error: status.lastError });
    if (!status.gameRunning) return t('settings.scan.waiting');
    const last = status.lastScanAt ? t('settings.scan.last', { time: new Date(status.lastScanAt * 1000).toLocaleTimeString(formatLocale()) }) : '';
    const next = status.awaitingLoad ? t('settings.scan.awaitingLoad')
      : status.nextCheckAt ? t('settings.scan.next', { time: new Date(status.nextCheckAt * 1000).toLocaleTimeString(formatLocale()) }) : '';
    return [last, next].filter(Boolean).join(' ') || t('settings.scan.watching');
  }

  function autoScanSummary(): string {
    const settings = autoScan?.settings;
    if (!settings) return t('settings.loading');
    return settings.enabled ? t('settings.onEvery', { minutes: settings.cadenceMinutes }) : t('settings.off');
  }

  // Each language under its own name, the way language menus list them.
  let rewardLanguageChoices = $derived<{ value: OverlayLanguage; label: string }[]>([
    { value: 'auto', label: t('settings.sameAsGame') },
    ...OVERLAY_LANGUAGES.map((code) => ({ value: code, label: languageName(code) })),
  ]);
  const appLanguageChoices = LANGUAGES.filter((language) => language.offered).map((language) => ({ value: language.code as LanguageCode, label: language.native }));
  let switchingLanguage = $state(false);
  let languageFailed = $state(false);
  async function switchLanguage(code: LanguageCode) {
    switchingLanguage = true;
    languageFailed = false;
    try { await onlanguage?.(code); } catch (error) { console.error(error); languageFailed = true; } finally { switchingLanguage = false; }
  }
  function languageName(code: string): string {
    return LANGUAGES.find((language) => language.code === code)?.native ?? code;
  }

  function overlaySummary(): string {
    if (!overlay) return t('settings.loading');
    if (!overlay.enabled) return t('settings.off');
    if (!overlayStatus) return t('settings.on');
    return overlayStateText(overlayStatus);
  }

  function overlayStateText(status: OverlayStatus): string {
    return `${t(`settings.overlay.${status.state}`)} · ${t(status.ocrReady ? 'settings.ocrReady' : 'settings.ocrUnavailable')}`;
  }

  function lastRunText(): string {
    const run = overlayStatus?.lastRun;
    return run ? t('settings.lastRun', { outcome: run.outcome, found: run.recognizedSlots, expected: run.expectedSlots || '?', ms: run.timings.totalMs }) : t('settings.noRunYet');
  }

  function sessionText(): string {
    if (!wfmStatus) return t('settings.checkingSession');
    if (wfmStatus.unlocked) return t('settings.unlocked');
    if (wfmStatus.logged_in) return t('settings.locked');
    return t('settings.signedOut');
  }
  let signedOut = $derived(!!wfmStatus && !wfmStatus.logged_in && !wfmStatus.unlocked);
  let locked = $derived(!!wfmStatus && wfmStatus.logged_in && !wfmStatus.unlocked);
  // The status is shown only for a session this panel knows is open: the
  // presence channel can lag a sign-out or a lock.
  let showPresence = $derived(!!presence?.status?.signedIn && (wfmStatus?.unlocked ?? true));

  // `revert` puts the control back to the stored value: after a failed save it
  // would otherwise show a value never stored, and the next click would send its opposite.
  let cadenceOptions = $derived(AUTO_SCAN_CADENCE_CHOICES.map((minutes) => ({ value: minutes, label: t('settings.everyMinutes', { minutes }) })));

  async function saveAutoScan(next: AutoScanSettings, revert: (stored: AutoScanSettings) => void) {
    if (!autoScan) return;
    savingAutoScan = true;
    try {
      await autoScan.save(next);
    } finally {
      savingAutoScan = false;
    }
    if (autoScan.settingsError && autoScan.settings) revert(autoScan.settings);
  }

  async function saveOverlay(next: OverlaySettings) {
    if (!transport) return;
    const wasEnabled = overlay?.enabled ?? false;
    overlayError = '';
    savingOverlay = true;
    statusGeneration++;
    try {
      overlay = await transport.updateOverlaySettings(next);
      await refreshOverlayStatus(!wasEnabled && overlay.enabled ? () => transport!.setupOverlayCapture() : undefined);
    } catch (error) {
      overlayError = error instanceof Error ? error.message : String(error);
    } finally {
      savingOverlay = false;
    }
  }

  async function testOverlay() {
    if (!transport) return;
    overlayError = '';
    try {
      await transport.scanOverlayNow();
      await refreshOverlayStatus();
    } catch (error) {
      overlayError = error instanceof Error ? error.message : String(error);
    }
  }

  async function previewOverlay() {
    if (!transport) return;
    overlayError = '';
    try {
      await transport.previewRelicOverlay();
      await refreshOverlayStatus();
    } catch (error) {
      overlayError = error instanceof Error ? error.message : String(error);
    }
  }

  async function diagnosticsAction(action: 'open' | 'clear') {
    if (!transport) return;
    overlayError = '';
    try {
      if (action === 'open') await transport.openOverlayDiagnostics();
      else await transport.clearOverlayDiagnostics();
      await refreshOverlayStatus();
    } catch (error) {
      overlayError = error instanceof Error ? error.message : String(error);
    }
  }

  const accountControl = (selector: string) => () => accountRow?.querySelector<HTMLElement>(selector);
  function askLogout() {
    logoutError = '';
    confirmingLogout = true;
    focusLater(accountControl('.logout-confirm .keep'));
  }
  function cancelLogout() {
    confirmingLogout = false;
    focusLater(accountControl('.sign-out'));
  }
  async function logOutWfm() {
    if (!onwfmlogout || loggingOut) return;
    logoutError = '';
    loggingOut = true;
    try {
      await onwfmlogout();
      confirmingLogout = false;
      // Sign in replaces the button that asked.
      focusLater(accountControl('.sign-in, .sign-out'));
    } catch (error) {
      // The question stays: the reason usually names a step (finish the
      // saved batch) after which the same answer works.
      logoutError = humanError(error);
    } finally {
      loggingOut = false;
    }
  }
</script>

<section class="view-header">
  <h2>{t('settings.title')}</h2>
  <p class="lede">{t('settings.lede')}</p>
</section>

<div class="settings ui-reading">
  <!-- Most visits ask "is it running?", so the answers lead and link to the
       controls that change them. A link unfolds the section it points at. -->
  <div class="ui-summary-strip glance" aria-label={t('settings.currentState')}>
    {#if autoScan}<a href="#settings-scan" onclick={() => sections.reveal('scan')}><span class="k">{t('settings.autoScan')}</span><strong>{autoScanSummary()}</strong><span>{autoScanStatusText(autoScan.status)}</span></a>{/if}
    {#if transport}<a href="#settings-overlay" onclick={() => sections.reveal('overlay')}><span class="k">{t('settings.relicOverlay')}</span><strong>{overlaySummary()}</strong><span>{overlay?.enabled ? lastRunText() : t('settings.notReading')}</span></a>{/if}
    {#if showPresence && presence?.status}
      <!-- What buyers see is the everyday question. -->
      <a href="#settings-account" onclick={() => sections.reveal('account')}><span class="k">warframe.market</span><strong class="with-mark"><PresenceMark kind={presenceMark(presence.status)} />{presenceWord(presence.status)}</strong><span>{presenceLine(presence.status)}</span></a>
    {:else}
      <a href="#settings-account" onclick={() => sections.reveal('account')}><span class="k">warframe.market</span><strong class={{ ok: wfmStatus?.unlocked }}>{locked ? t('settings.lockedWord') : sessionText()}</strong><span>{locked ? t('settings.unlockToUse') : signedOut ? t('settings.signInToUse') : ''}</span></a>
    {/if}
  </div>
  <!-- Only sections the cards above do not already link to: each extra link
       was another Tab stop to the same place. -->
  <nav class="jump" aria-label={t('settings.sections')}>
    <span class="k">{t('settings.everyday')}</span>
    {#if pricing}<a href="#settings-selling" onclick={() => sections.reveal('selling')}>{t('settings.selling')}</a>{/if}
    {#if !transport}<a href="#settings-overlay" onclick={() => sections.reveal('overlay')}>{t('settings.relicOverlay')}</a>{/if}
    <a href="#settings-notifications" onclick={() => sections.reveal('notifications')}>{t('settings.notifications')}</a>
    <span class="k">{t('settings.setOnce')}</span>
    <a href="#settings-appearance" onclick={() => sections.reveal('appearance')}>{t('settings.appearance')}</a>
    <a href="#settings-updates" onclick={() => sections.reveal('updates')}>{t('settings.updates')}</a>
    {#if transport}<a href="#settings-privacy" onclick={() => sections.reveal('privacy')}>{t('settings.privacy')}</a>{/if}
  </nav>

  <p class="tier">{t('settings.everyday')}</p>
  {#if autoScan}
    <SettingsSection id="scan" title={t('settings.autoScan')} {sections}>
      {#if autoScan.settings}
        <div class="ui-setting-row">
          <div class="ui-setting-copy"><strong>{t('settings.status')}</strong><p>{autoScanStatusText(autoScan.status)}</p></div>
        </div>
        <div class="ui-setting-row">
          <div class="ui-setting-copy"><label for="auto-scan-enabled">{t('settings.scanAuto')}</label><p>{t('settings.scanAutoHelp')}</p></div>
          <div class="ui-setting-control">
            <label class="ui-setting-check"><input id="auto-scan-enabled" type="checkbox" checked={autoScan.settings.enabled} {@attach pending(() => savingAutoScan)} onchange={(event) => { const input = event.currentTarget; void saveAutoScan({ ...autoScan!.settings!, enabled: input.checked }, (stored) => (input.checked = stored.enabled)); }}><span>{t('settings.enabled')}</span></label>
            {#if autoScan.settings.enabled}
              <Select id="auto-scan-cadence" label={t('settings.scanEvery')} value={autoScan.settings.cadenceMinutes} options={cadenceOptions} disabled={savingAutoScan} onchange={(minutes) => void saveAutoScan({ ...autoScan!.settings!, cadenceMinutes: minutes }, () => {})} />
            {/if}
          </div>
        </div>
        <div class="ui-setting-row">
          <div class="ui-setting-copy"><label for="auto-scan-adopt">{t('settings.adopt')}</label><p>{t('settings.adoptHelp')}</p></div>
          <label class="ui-setting-check"><input id="auto-scan-adopt" type="checkbox" checked={autoScan.settings.adoptAutomatically} {@attach pending(() => savingAutoScan)} onchange={(event) => { const input = event.currentTarget; void saveAutoScan({ ...autoScan!.settings!, adoptAutomatically: input.checked }, (stored) => (input.checked = stored.adoptAutomatically)); }}><span>{t('settings.automatic')}</span></label>
        </div>
      {:else}<p class="exp inset">{t('settings.loadingScan')}</p>{/if}
      {#if autoScan.settingsError}<p class="error inset" role="alert">{autoScan.settingsError}</p>{/if}
    </SettingsSection>
  {/if}
  {#if pricing}
    <SettingsSection id="selling" title={t('settings.selling')} {sections}>
      <PriceRuleSetting {pricing} />
      <ListingHealthSetting {pricing} />
    </SettingsSection>
  {/if}
  <SettingsSection id="overlay" title={t('settings.overlayTitle')} {sections}>
    {#snippet actions()}
      {#if overlay}<button class="btn xs" onclick={previewOverlay} disabled={!overlay.enabled} {@attach pending(() => savingOverlay)}>{t('settings.previewOverlay')}</button><button class="btn xs" onclick={testOverlay} disabled={!overlay.enabled} {@attach pending(() => savingOverlay)}>{t('settings.scanRewards')}</button>{/if}
    {/snippet}
    {#if overlay}
      <div class="ui-setting-row">
        <div class="ui-setting-copy"><label for="overlay-enabled">{t('settings.recognition')}</label><p>{t('settings.recognitionHelp')}</p>{#if overlay.enabled && overlayStatus?.lastRun}<p>{lastRunText()}</p>{/if}</div>
        <div class="ui-setting-control">
          <label class="ui-setting-check"><input id="overlay-enabled" type="checkbox" checked={overlay.enabled} {@attach pending(() => savingOverlay)} onchange={(event) => saveOverlay({ ...overlay!, enabled: event.currentTarget.checked })}><span>{t('settings.enabled')}</span></label>
          {#if overlayStatus}<span class={['status', { good: ['watching', 'showing'].includes(overlayStatus.state) }]}>{overlayStateText(overlayStatus)}</span>{/if}
        </div>
      </div>
      <div class="split">
        <div class="ui-section-group">
          <h4>{t('settings.detection')}</h4>
          <div class="ui-setting-row">
            <div class="ui-setting-copy"><label for="overlay-auto">{t('settings.autoDetect')}</label><p>{t('settings.autoDetectHelp')}</p></div>
            <label class="ui-setting-check"><input id="overlay-auto" type="checkbox" checked={overlay.autoDetect} disabled={!overlay.enabled} {@attach pending(() => savingOverlay)} onchange={(event) => saveOverlay({ ...overlay!, autoDetect: event.currentTarget.checked })}><span>{t('settings.enabled')}</span></label>
          </div>
          <div class="ui-setting-row"><div class="ui-setting-copy"><label for="overlay-shortcut">{t('settings.retryShortcut')}</label><p>{t('settings.retryShortcutHelp')}</p></div><div class="ui-setting-control"><input id="overlay-shortcut" class="ui-input shortcut" value={overlay.shortcut} disabled={!overlay.enabled} {@attach pending(() => savingOverlay)} onblur={(event) => saveOverlay({ ...overlay!, shortcut: event.currentTarget.value })}></div></div>
          <div class="ui-setting-row">
            <div class="ui-setting-copy">
              <label id="overlay-language-label" for="overlay-language">{t('settings.rewardLanguage')}</label>
              <p>{t('settings.rewardLanguageHelp')}</p>
              {#if overlay.enabled && overlayStatus}<p>{overlayStatus.ocrLanguageNote ?? t('settings.rewardLanguageNow', { language: languageName(overlayStatus.ocrLanguage) })}</p>{/if}
            </div>
            <div class="ui-setting-control"><Select id="overlay-language" labelledby="overlay-language-label" value={overlay.ocrLanguage} options={rewardLanguageChoices} disabled={!overlay.enabled || savingOverlay} onchange={(choice) => saveOverlay({ ...overlay!, ocrLanguage: choice })} /></div>
          </div>
        </div>
        <div class="ui-section-group">
          <h4>{t('settings.rewardCards')}</h4>
          <div class="ui-setting-row"><div class="ui-setting-copy"><label for="overlay-scale">{t('settings.cardScale')}</label></div><div class="ui-setting-control"><input id="overlay-scale" type="range" min={OVERLAY_CARD_SCALE_MIN} max={OVERLAY_CARD_SCALE_MAX} step="0.05" value={overlay.scale} disabled={!overlay.enabled} {@attach pending(() => savingOverlay)} onchange={(event) => saveOverlay({ ...overlay!, scale: Number(event.currentTarget.value) })}><output class="mono" for="overlay-scale">{Math.round(overlay.scale * 100)}%</output></div></div>
          <div class="ui-setting-row"><div class="ui-setting-copy"><label for="overlay-prices">{t('settings.liveAsks')}</label><p>{t('settings.liveAsksHelp')}</p></div><label class="ui-setting-check"><input id="overlay-prices" type="checkbox" checked={overlay.livePrices} disabled={!overlay.enabled} {@attach pending(() => savingOverlay)} onchange={(event) => saveOverlay({ ...overlay!, livePrices: event.currentTarget.checked })}><span>{t('settings.enabled')}</span></label></div>
          <div class="ui-setting-row"><div class="ui-setting-copy"><label for="overlay-owned">{t('settings.ownedCount')}</label><p>{t('settings.ownedCountHelp')}</p></div><label class="ui-setting-check"><input id="overlay-owned" type="checkbox" checked={overlay.showOwned} disabled={!overlay.enabled} {@attach pending(() => savingOverlay)} onchange={(event) => saveOverlay({ ...overlay!, showOwned: event.currentTarget.checked })}><span>{t('settings.shown')}</span></label></div>
        </div>
      </div>
      <details class="troubleshooting" bind:open={troubleshootingOpen}>
        <summary>{t('settings.troubleshooting')}</summary>
        <div class="ui-setting-row"><div class="ui-setting-copy"><label for="overlay-diagnostics">{t('settings.diagnostics')}</label><p>{t('settings.diagnosticsHelp')}</p></div><label class="ui-setting-check"><input id="overlay-diagnostics" type="checkbox" checked={overlay.diagnostics} disabled={!overlay.enabled} {@attach pending(() => savingOverlay)} onchange={(event) => saveOverlay({ ...overlay!, diagnostics: event.currentTarget.checked })}><span>{t('settings.enabled')}</span></label></div>
        {#if overlay.diagnostics}<div class="diagnostics"><p class="side-note">{t('settings.diagnosticsWarning')}</p><div class="ui-toolbar"><button class="btn" onclick={() => diagnosticsAction('open')}>{t('settings.openDiagnostics')}</button><button class="btn" onclick={() => diagnosticsAction('clear')}>{t('settings.clearDiagnostics')}</button></div></div>{/if}
        <div class="requirements">
          {#if overlayStatus}<p class="status">{t('settings.backends', { capture: overlayStatus.backend, display: overlayStatus.presentationBackend })}</p>{/if}
          <p class="exp">{t('settings.requirements')}</p>
        </div>
      </details>
    {:else}<p class="exp inset">{t('settings.loadingOverlay')}</p>{/if}
    {#if overlayError}<p class="error inset" role="alert">{overlayError}</p>{/if}
  </SettingsSection>
  <NotificationSettings {sections} />

  <p class="tier">{t('settings.setOnce')}</p>
  <SettingsSection id="account" title={t('settings.account')} {sections}>
    <div class="account-session" bind:this={accountRow}>
      <div class="ui-setting-row">
        <div class="ui-setting-copy"><strong>{t('settings.session')}</strong><p>{t(signedOut ? 'settings.signInHelp' : locked ? 'settings.lockedHelp' : 'settings.logoutHelp')}</p></div>
        <div class="ui-setting-control">
          <span class={['status', { ok: wfmStatus?.unlocked }]}>{sessionText()}</span>
          {#if signedOut}
            {#if onwfmauth}<button type="button" class="btn primary sign-in" onclick={() => onwfmauth('needs_login')}>{t('settings.signIn')}</button>{/if}
          {:else if wfmStatus}
            {#if locked && onwfmauth}<button type="button" class="btn primary unlock" onclick={() => onwfmauth('needs_unlock')}>{t('settings.unlock')}</button>{/if}
            <button type="button" class="btn sign-out" aria-expanded={confirmingLogout} onclick={() => (confirmingLogout ? cancelLogout() : askLogout())}
              onkeydown={(event) => { if (event.key === 'Escape' && confirmingLogout && !loggingOut) { event.preventDefault(); event.stopPropagation(); cancelLogout(); } }} {@attach pending(() => loggingOut)}>{t('settings.logout')}</button>
          {/if}
        </div>
      </div>
      {#if confirmingLogout}
        <!-- svelte-ignore a11y_no_noninteractive_element_interactions (Escape backs out of the question.) -->
        <div class="ui-notice ui-toolbar logout-confirm" role="group" aria-labelledby="logout-question"
          onkeydown={(event) => { if (event.key === 'Escape' && !loggingOut) { event.preventDefault(); event.stopPropagation(); cancelLogout(); } }}>
          <span id="logout-question">{t('settings.askLogout')}</span>
          <button type="button" class="btn bad" {@attach pending(() => loggingOut)} onclick={logOutWfm}>{t(loggingOut ? 'settings.loggingOut' : 'settings.confirmLogout')}</button>
          <button type="button" class="btn keep" {@attach pending(() => loggingOut)} onclick={cancelLogout}>{t('settings.cancel')}</button>
        </div>
      {/if}
      {#if logoutError}<p class="error inset" role="alert">{t('settings.logoutFailed', { error: logoutError })}</p>{/if}
    </div>
    {#if presence}<PresenceSettings {presence} {locked} />{/if}
  </SettingsSection>
  <SettingsSection id="appearance" title={t('settings.appearance')} {sections}>
    {#if ongaminglayout}
      <div class="ui-setting-row">
        <div class="ui-setting-copy"><strong>{t('gaming.gamingLayout')}</strong><p>{t('gaming.gamingLayoutHelp')}</p></div>
        <div class="ui-setting-control"><button type="button" class="btn" onclick={ongaminglayout}>{t('gaming.useGamingLayout')}</button></div>
      </div>
    {/if}
    {#if onlanguage}
      <div class="ui-setting-row">
        <div class="ui-setting-copy"><strong id="app-language-label">{t('settings.appLanguage')}</strong><p>{t('settings.appLanguageHelp')}</p>
          {#if languageFailed}<p class="ui-notice" data-tone="bad" role="alert">{t('settings.appLanguageFailed')}</p>{/if}</div>
        <div class="ui-setting-control"><Select id="app-language" labelledby="app-language-label" value={i18n.language as LanguageCode} options={appLanguageChoices} disabled={switchingLanguage} onchange={(code) => void switchLanguage(code)} /></div>
      </div>
    {/if}
    <div class="ui-setting-row">
      <div class="ui-setting-copy"><strong>{t('settings.colourMode')}</strong><p>{t('settings.colourModeHelp')}</p></div>
      <div class="ui-setting-control"><ThemeSwitcher {theme} label={t('settings.colourMode')} /></div>
    </div>
    {#if appIcon}<AppIconSetting {appIcon} />{/if}
    {#if seasonal}
      <div class="ui-setting-row">
        <div class="ui-setting-copy"><strong id="seasonal-label">{t('settings.seasonal')}</strong><p>{t('settings.seasonalHelp')}</p></div>
        <div class="ui-setting-control"><label class="ui-setting-check"><input type="checkbox" aria-describedby="seasonal-label" checked={seasonal.enabled} onchange={(event) => seasonal.set(event.currentTarget.checked)}><span>{t('settings.enabled')}</span></label></div>
      </div>
    {/if}
    {#if display}
      <div class="ui-setting-row">
        <div class="ui-setting-copy"><strong>{t('settings.itemLists')}</strong><p>{t('settings.itemListsHelp')}</p><p class="credit">{t('settings.credit')}</p></div>
        <div class="ui-setting-control">
          <div class="ui-segmented" role="group" aria-label={t('settings.itemLists')} {@attach roving()}>
            <button type="button" aria-pressed={display.value === 'visual'} onclick={() => display.set('visual')}>{t('settings.visual')}</button>
            <button type="button" aria-pressed={display.value === 'compact'} onclick={() => display.set('compact')}>{t('settings.compact')}</button>
          </div>
        </div>
      </div>
    {/if}
  </SettingsSection>
  <SettingsSection id="updates" title={t('settings.updates')} {sections}>
    <div class="ui-setting-row">
      <div class="ui-setting-copy"><strong>{t('settings.appUpdates')}</strong><p>{t('settings.appUpdatesHelp')}</p></div>
      <div class="ui-setting-control">
        {#if onwhatsnew}<button class="btn" onclick={onwhatsnew}>{t('settings.whatsNew')}</button>{/if}
        {#if updates}
          {const info = $derived(updates.info)}
          {#if updates.installed}
            <button class="btn primary" onclick={() => updates.restart()}>{t('settings.restart')}</button>
          {:else if info?.available}
            <button class="btn primary" onclick={() => updates.install()} {@attach pending(() => updates.installing || updates.checking)}>{t(updates.installing ? 'settings.installing' : 'settings.install')}</button>
          {:else}
            <button class="btn" onclick={() => updates.check()} {@attach pending(() => updates.checking)}>{t(updates.checking ? 'settings.checking' : 'settings.checkUpdates')}</button>
          {/if}
          <span class="status" role="status">
            {#if updates.installed}{t('settings.update.installed', { version: info?.version ?? '' })}
            {:else if updates.installing}{t('settings.update.installing', { version: info?.version ?? '' })}
            {:else if info?.available}{t(updates.automatic ? 'settings.update.availableAuto' : 'settings.update.available', { version: info.version ?? '', current: info.current_version })}
            {:else if info?.checked && info.support === 'supported'}
              {#if info.outcome === 'ok'}{t('settings.update.current', { current: info.current_version })}
              {:else}{t(info.outcome === 'offline' ? 'update.failed' : 'update.failedLater')}{/if}
            {:else if info?.checked && info.support === 'appimage_required'}{t('settings.update.appimage')}
            {:else if info?.checked && info.support === 'disabled_test_build'}{t('settings.update.disabled')}{/if}
          </span>
          {#if updates.installing && updates.progress}<UpdateProgress progress={updates.progress} />{/if}
        {/if}
      </div>
    </div>
    {#if updates?.canAutomate}
      <div class="ui-setting-row">
        <div class="ui-setting-copy"><label for="auto-update">{t('settings.autoUpdate')}</label><p>{t('settings.autoUpdateHelp')}</p></div>
        <label class="ui-setting-check"><input id="auto-update" type="checkbox" checked={updates.automatic} onchange={(event) => void updates!.setAutomatic(event.currentTarget.checked)}><span>{t('settings.enabled')}</span></label>
      </div>
    {/if}
    {#if updates?.linuxRequirement}
      {const requirement = $derived(updates.linuxRequirement)}
      <p class="side-note manual" data-testid="settings-linux-requirement">{[t('settings.linuxRequirement', { required: requirement.glibc_required }), requirement.glibc_found ? t('settings.linuxRequirementFound', { found: requirement.glibc_found }) : ''].filter(Boolean).join(' ')}</p>
    {/if}
    {#if updates?.needsManualInstall}
      <p class="side-note manual action" data-testid="settings-update-manual-install">{t('settings.manualBefore')}<a href={LATEST_RELEASE_URL} target="_blank" rel="noopener noreferrer">{t('settings.latestRelease')}</a>{t('settings.manualAfter')}</p>
    {/if}
    {#if updates?.error}<p class="error inset" role="alert">{updates.error}</p>{/if}
  </SettingsSection>
  {#if transport}
    <SettingsSection id="privacy" title={t('settings.privacy')} {sections}>
      <PrivacySettings {transport} {active} {onfeedback} />
    </SettingsSection>
  {/if}
</div>

<style>
  .settings { display: flex; flex-direction: column; gap: var(--s4); }
  .lede { margin: 0; color: var(--muted); }
  .credit { font-size: var(--text-caption); }
  .inset { padding: 0 var(--inset) var(--s4); }
  .exp { margin: 0; font-size: var(--text-control); line-height: var(--leading-body); color: var(--muted); max-width: 85ch; }
  .shortcut { width: 100%; font-family: var(--font-mono); }
  input[type='range'] { width: 8rem; min-height: var(--ctl-lg); accent-color: var(--accent); }
  .mono { font-family: var(--font-mono); font-size: var(--text-caption); color: var(--muted); }
  /* Status words are prose, not data: body face, with a square for "signed in". */
  .status { font-size: var(--text-control); color: var(--muted); overflow-wrap: anywhere; }
  .status.ok::before, .glance strong.ok::before { content: ""; display: inline-block; width: 7px; height: 7px; margin-right: var(--s2); background: var(--good); vertical-align: 1px; }
  .good { color: var(--good); }
  .diagnostics { padding: 0 var(--inset) var(--s4); display: flex; flex-direction: column; gap: var(--s3); }
  /* Notes about the player's own action or system are plain ink; installing by
     hand is a next step, so it takes the ink action edge. */
  .side-note { margin: 0; padding-left: var(--s3); border-left: 2px solid var(--border); color: var(--fg); font-size: var(--text-control); line-height: var(--leading-body); }
  .side-note.action { border-left-color: var(--fg); }
  .error { margin: 0; color: var(--bad); font-size: var(--text-control); }
  .side-note.manual { margin: 0 var(--inset) var(--s4); }
  .logout-confirm { margin: 0 var(--inset) var(--s3); }

  /* The strip holds one to three cells, depending on what this build offers. */
  .glance { grid-template-columns: repeat(auto-fit, minmax(min(12rem, 100%), 1fr)); }
  .glance > a { overflow-wrap: anywhere; display: flex; flex-direction: column; gap: var(--s1); padding: var(--s3) var(--inset); min-width: 0; color: var(--fg); border-bottom: 0; }
  .glance > a + a { border-left: 1px var(--rule) var(--rule-ink); }
  .glance > a:hover { background: var(--panel-2); }
  .glance strong { font: 500 var(--text-body)/var(--leading-control) var(--font-body); overflow-wrap: anywhere; }
  .glance strong.with-mark { display: flex; align-items: center; gap: var(--s2); }
  .glance > a > span:last-child { font-size: var(--text-caption); line-height: var(--leading-body); color: var(--muted); overflow-wrap: anywhere; }
  .jump { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2) var(--s4); font-size: var(--text-control); }
  .jump .k, .tier { font: 600 var(--text-caption)/var(--leading-control) var(--font-ui); letter-spacing: .12em; text-transform: uppercase; color: var(--muted); }
  .jump .k:not(:first-child) { margin-left: var(--s2); padding-left: var(--s4); border-left: 1px var(--rule) var(--rule-ink); }
  .tier { display: flex; align-items: center; gap: var(--s3); margin: var(--s2) 0 calc(var(--s2) * -1); }
  /* A solid, faded line: it separates groups of sections, so it reads as
     structure rather than as another inner divider. A background, not a
     border, so WebKit snaps it to whole pixels. */
  .tier::after { content: ""; flex: 1; height: 1px; background: var(--hairline); }

  /* Detection and Reward cards side by side while each column can still hold
     a label beside its control; they stack with the rows below 760px. */
  .split { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); border-top: 1px var(--rule) var(--rule-ink); }
  .split > .ui-section-group { border-top: 0; min-width: 0; }
  .split > .ui-section-group + .ui-section-group { border-left: 1px var(--rule) var(--rule-ink); }
  .split .ui-setting-row { grid-template-columns: minmax(0, 1fr) auto; gap: var(--s3); }
  .split .shortcut { width: 9rem; }
  .troubleshooting { border-top: 1px var(--rule) var(--rule-ink); }
  .troubleshooting > summary { min-height: var(--ctl-lg); padding: var(--s1) var(--inset); cursor: pointer; color: var(--muted); font-size: var(--text-control); }
  .troubleshooting > .ui-setting-row { padding-top: var(--s2); }
  .requirements { display: flex; flex-direction: column; gap: var(--s2); padding: 0 var(--inset) var(--s4); }
  .requirements p { margin: 0; }

  @media (max-width: 1050px) { .split { grid-template-columns: minmax(0, 1fr); } .split > .ui-section-group + .ui-section-group { border-left: 0; border-top: 1px var(--rule) var(--rule-ink); } }
  @media (max-width: 760px) { .split .ui-setting-row { grid-template-columns: minmax(0, 1fr); gap: var(--s2); } .jump .k:not(:first-child) { margin-left: 0; padding-left: 0; border-left: 0; } }
</style>
