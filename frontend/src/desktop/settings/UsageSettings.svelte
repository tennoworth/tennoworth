<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import { onMount } from 'svelte';
  import RetryNotice from '../../ui/RetryNotice.svelte';
  import type { DesktopCapabilities } from '../../contracts/desktop';
  import type { UsagePreferences } from '../../contracts/usage';
  let { transport }: { transport: DesktopCapabilities } = $props();
  let preference = $state<UsagePreferences | null>(null);
  let saving = $state(false);
  // The request that failed, so Try again repeats it.
  let failed = $state<{ message: string; retry: () => Promise<void> } | null>(null);
  async function load() {
    try { preference=await transport.getUsagePreferences(); failed=null; }
    catch { failed={ message: t('usage.loadFailed'), retry: load }; }
  }
  onMount(() => { void load(); });
  async function change(enabled: boolean) {
    saving=true; failed=null;
    try { preference=await transport.setUsagePreferences(enabled); }
    catch {
      try { preference=await transport.getUsagePreferences(); }
      catch { preference=null; }
      failed={ message: t(enabled ? 'usage.onFailed' : 'usage.offFailed'), retry: () => change(enabled) };
    }
    finally { saving=false; }
  }
</script>
<!-- A group inside Settings' "This app" panel: set once, so the full privacy
     terms sit one click away rather than filling the page. -->
<div class="ui-section-group">
  <h4 id="usage-settings-title">{t('usage.title')}</h4>
  <div class="ui-setting-row">
    <div class="ui-setting-copy">
      <label for="usage-sharing">{t('usage.share')}</label>
      <p>{t('usage.shareHelp')}</p>
    </div>
    <label class="ui-setting-check"><input id="usage-sharing" type="checkbox" checked={preference?.enabled ?? false} disabled={!preference?.available || saving} onchange={async event => { const input=event.currentTarget; await change(input.checked); input.checked=preference?.enabled ?? false; }}><span>{t('privacy.enabled')}</span></label>
  </div>
  {#if failed}<div class="failure"><RetryNotice message={failed.message} onretry={failed.retry} retrying={saving} /></div>{/if}
  <details class="terms">
    <summary>{t('privacy.whatIsSent')}</summary>
    <p>{t('usage.terms1')}</p>
    <p>{t('usage.terms2')}<a href="https://github.com/tennoworth/tennoworth/blob/main/SECURITY.md" target="_blank" rel="noopener noreferrer">{t('usage.termsLink')}</a>{t('usage.terms3')}</p>
  </details>
  {#if !preference && !failed}<p class="note" role="status">{t('privacy.loading')}</p>{/if}
  {#if preference && !preference.available}<p class="note">{t('privacy.unavailable')}</p>{/if}
</div>
<style>
  .terms { padding: var(--s2) var(--inset) 0; }
  .terms > summary { min-height: var(--ctl); cursor: pointer; color: var(--muted); font-size: var(--text-control); }
  .terms > p { margin: var(--s2) 0 0; max-width: 65ch; font-size: var(--text-control); line-height: var(--leading-body); color: var(--muted); }
  .note { margin: var(--s3) var(--inset) 0; font-size: var(--text-control); color: var(--muted); }
  .failure { margin: var(--s2) var(--inset) 0; }
</style>
