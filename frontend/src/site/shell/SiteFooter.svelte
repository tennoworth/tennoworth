<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import KeyboardNavigation from '../../ui/KeyboardNavigation.svelte';
  import ThemeSwitcher from '../../ui/ThemeSwitcher.svelte';
  import { bugReportUrl, improvementUrl } from '../../features/feedback/feedback';
  import { formatStampUtcTime } from '../pages/model';
  import type { ThemeController } from '../../ui/theme';
  import type { SettingsStore } from '../../contracts/state-store';

  // One footer for the landing and every guide page.
  let { home = false, stamp = null, theme, store, shortcuts = false, onreport }: {
    home?: boolean;
    stamp?: string | null;
    theme?: ThemeController;
    store?: SettingsStore;
    /** Only the landing has keyboard shortcuts to explain. */
    shortcuts?: boolean;
    /** Opens the wrong-price report, where the landing has one. */
    onreport?: () => void;
  } = $props();
  const APP_COMMIT = __APP_COMMIT__;
  const reportUrl = bugReportUrl({ surface: 'Website', version: `build ${APP_COMMIT}` });
  let time = $derived(stamp && Number.isFinite(Date.parse(stamp)) ? formatStampUtcTime(stamp) : null);
</script>

<footer data-shell class="sitefoot">
  {#if shortcuts}<span data-shell class="keys"><KeyboardNavigation {store} /></span>{/if}
  <span data-shell class="grow">{t('shell.footer')}</span>
  {#if time}<span data-shell title={t('shell.snapshotTitle')}>{t('shell.snapshot', { time })}</span>{/if}
  <a data-shell href={home ? '#trust' : '/#trust'}>{t('shell.trust')}</a>
  {#if onreport}<button data-shell type="button" class="report-open" title={t('report.site.hint')} onclick={onreport}>{t('report.site.open')}</button>{/if}
  <a data-shell href={reportUrl} target="_blank" rel="noopener noreferrer">Report a problem</a>
  <a data-shell href={improvementUrl} target="_blank" rel="noopener noreferrer">Suggest an improvement</a>
  <a data-shell href="https://github.com/tennoworth/tennoworth" target="_blank" rel="noopener noreferrer">Source code</a>
  <!-- Not in the header: there the extra link wraps the row in wider
       fallback fonts until Plex loads, shifting the whole page. -->
  <a data-shell href="https://discord.gg/rTEsjdk8hy" target="_blank" rel="noopener noreferrer">Discord</a>
  <span data-shell class="end">
    <span data-shell class="ver" title="build {APP_COMMIT}">{APP_COMMIT}</span>
    <!-- The theme control's home is Settings → Appearance, inside the shell.
         A visitor who never searches never reaches the shell, so the mode
         control also sits here. -->
    {#if theme}<span data-shell class="foot-theme"><ThemeSwitcher {theme} compact label="Colour mode" /></span>{/if}
  </span>
</footer>

<style>
  .report-open { all: unset; cursor: pointer; text-decoration: underline solid var(--faint); text-underline-offset: 0.2em; }
  .report-open:focus-visible { outline: 2px solid var(--fg); outline-offset: 2px; }
  .end { display: inline-flex; align-items: center; gap: var(--s3); margin-left: auto; }
  /* A touch screen has no keys to learn. */
  @media (pointer: coarse) { .keys { display: none; } }
</style>
