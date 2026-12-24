<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import Rich from '../../ui/Rich.svelte';
  import { onMount } from 'svelte';
  import { busy } from '../../ui/keyboard-actions';
  import RetryNotice from '../../ui/RetryNotice.svelte';
  import SharingScale from './SharingScale.svelte';
  import SharingKinds from './SharingKinds.svelte';
  import { sharingSentence } from './sharing-status';
  import DeletePriceReports from './DeletePriceReports.svelte';
  import type { SharingCapability, SharingLevel, SharingStatus } from '../../contracts/sharing';
  let { transport, status = $bindable(null), historyOff = false, active = true }: {
    transport: SharingCapability;
    /** What is shared now. Null until it is read, and when it cannot be. */
    status?: SharingStatus | null;
    historyOff?: boolean;
    /** Settings stays mounted while hidden, and the one-time question may be answered meanwhile. */
    active?: boolean;
  } = $props();
  let saving = $state(false);
  // The level the scale marks. One that nothing could keep is already in force,
  // but the next start would not follow it, so the mark stays on the last saved one.
  let settled = $state<SharingLevel | null>(null);
  function show(next: SharingStatus) {
    status = next;
    if (!next.unsaved || next.unsaved.survives_restart) settled = next.level;
  }
  let failed = $state<{ what: 'load' | 'level' | 'rivens' | 'repair'; retry: () => Promise<void>; level?: SharingLevel } | null>(null);
  const name = (level: SharingLevel) => t(`sharing.${level}`);
  // A level the settings refused is still unsaved after leaving and coming
  // back, or a reload, so the native status says so and not only this panel.
  const problem = $derived.by(() => {
    const unsaved = status?.unsaved;
    if (failed?.what === 'load') return { message: t('sharing.loadFailed'), retry: failed.retry };
    if (unsaved) return { message: unsaved.survives_restart ? t('sharing.lowerKept') : t('sharing.lowerFailed', { level: name(unsaved.level) }), retry: () => choose(unsaved.level) };
    if (failed?.what === 'level') return { message: status ? t('sharing.raiseFailed', { level: name(failed.level!) }) : t('sharing.lowerFailed', { level: name(failed.level!) }), retry: failed.retry };
    if (status?.blocked.length) return { message: t(failed?.what === 'repair' ? 'sharing.repairFailed' : 'sharing.blockedHelp') + (status.blocked.includes('prices') ? ` ${t('sharing.blockedPrices')}` : ''), retry: repair, label: t('sharing.repair') };
    return null;
  });

  async function load() {
    try { const next = await transport.getSharing(); show(next); if (failed?.what === 'load' || (failed?.what === 'level' && !next.unsaved)) failed = null; }
    catch { status = null; failed = { what: 'load', retry: load }; }
  }
  let mounted = $state(false);
  onMount(() => { mounted = true; });
  $effect(() => { if (mounted && active) void load(); });

  async function choose(level: SharingLevel) {
    saving = true; failed = null;
    try { show(await transport.setSharingLevel(level)); }
    catch {
      try { show(await transport.getSharing()); }
      catch { status = null; }
      failed = { what: 'level', level, retry: () => choose(level) };
    }
    finally { saving = false; }
  }
  async function repair() {
    saving = true; failed = null;
    try { show(await transport.repairSharing()); }
    catch { failed = { what: 'repair', retry: repair }; }
    finally { saving = false; }
  }
  async function includeRivens() {
    saving = true; failed = null;
    try { show(await transport.includeRivenSales()); }
    catch { failed = { what: 'rivens', retry: includeRivens }; }
    finally { saving = false; }
  }
</script>

<!-- One choice for everything sent on its own. The full terms sit in a
     disclosure; what each level sends is always in view. -->
<div class="ui-section-group" id="settings-sharing" tabindex="-1" aria-labelledby="sharing-title">
  <h4 id="sharing-title">{t('sharing.title')}</h4>
  <p class="lead">{t('sharing.lead')}</p>
  {#if status && status.level === null}<div class="ui-notice inset kept">{t('sharing.pricesOnly')}</div>{/if}
  <div class="inset"><SharingScale level={settled} {saving} disabled={!status?.available} again={Boolean(status?.unsaved)} onchoose={choose} /></div>
  {#if problem}{@render failure(problem)}{/if}
  <div class="inset status" role="status">
    {#if status}{t(sharingSentence(status, historyOff))}{:else if !failed}{t('privacy.loading')}{/if}
    {#if status?.prices}<Rich text={t('prices.sharedThisWeek', { count: status.sent_this_week })} />{/if}
  </div>
  {#if status && !status.available}<div class="inset note">{t('privacy.unavailable')}</div>{/if}
  {#if status}<div class="inset"><SharingKinds {status} {historyOff} /></div>{/if}
  {#if status?.prices && !status.rivens}
    <!-- Consent given under the first terms, which promised riven trades
         were never sent, does not stretch to them on its own. -->
    <div class="ui-setting-row rivens" data-testid="include-rivens">
      <div class="ui-setting-copy">
        <strong>{t('prices.rivensTitle')}</strong>
        <p>{t('prices.rivensHelp')}</p>
      </div>
      <div class="ui-setting-control"><button type="button" class="btn ghost" {@attach busy(() => saving)} onclick={includeRivens}>{t('prices.rivensInclude')}</button></div>
    </div>
    {#if failed?.what === 'rivens'}{@render failure({ message: t('prices.rivensFailed'), retry: failed.retry })}{/if}
  {/if}
  <details class="terms">
    <summary>{t('privacy.whatIsSent')}</summary>
    <p><Rich text={t('sharing.never')} /></p>
    <p>{t('sharing.newKinds')}</p>
    <p><strong>{t('sharing.count.kind')}</strong> {t('usage.terms1')}</p>
    <p><strong>{t('sharing.prices.kind')}</strong> {t('prices.terms1')}</p>
    <p>{t('prices.termsRivens')}</p>
    <p>{t('prices.termsRatings')}</p>
    <p>{t('prices.terms2')}</p>
    <p>{t('prices.terms3')}<a href="https://github.com/tennoworth/tennoworth/blob/main/docs/price-reports.md" target="_blank" rel="noopener noreferrer">{t('prices.termsLink')}</a>{t('prices.terms4')}</p>
    <p><strong>{t('sharing.diagnostics.kind')}</strong> {t('sharing.diagnostics.terms')}</p>
    <p>{t('sharing.delivery')}<a href="https://github.com/tennoworth/tennoworth/blob/main/SECURITY.md" target="_blank" rel="noopener noreferrer">{t('usage.termsLink')}</a>{t('usage.terms3')}</p>
  </details>
</div>
<DeletePriceReports {transport} available={status?.available ?? false} ondeleted={load} />

{#snippet failure(of: { message: string; retry: () => Promise<void>; label?: string })}
  <div class="inset failure"><RetryNotice message={of.message} onretry={of.retry} label={of.label} retrying={saving} /></div>
{/snippet}

<style>
  #settings-sharing:focus { outline: none; }
  .inset { margin-inline: var(--inset); }
  .lead { margin: 0; padding: 0 var(--inset) var(--s3); max-width: 70ch; color: var(--muted); font-size: var(--text-control); line-height: var(--leading-body); }
  .kept { margin-bottom: var(--s3); }
  .status, .note { margin-block: var(--s3); font-size: var(--text-control); line-height: var(--leading-body); }
  .note { color: var(--muted); }
  /* The shared count reads as a figure. */
  .status :global(b) { font-family: var(--font-mono); font-weight: inherit; }
  .rivens { padding-top: var(--s3) !important; }
  .terms { padding: var(--s2) var(--inset) 0; }
  .terms > summary { min-height: var(--ctl); cursor: pointer; color: var(--muted); font-size: var(--text-control); }
  .terms > p { margin: var(--s2) 0 0; max-width: 65ch; font-size: var(--text-control); line-height: var(--leading-body); color: var(--muted); overflow-wrap: anywhere; }
  .failure { margin-top: var(--s2); }
</style>
