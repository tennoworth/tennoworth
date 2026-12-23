<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import SharingSettings from './SharingSettings.svelte';
  import DiagnosticsSettings from './DiagnosticsSettings.svelte';
  import type { DesktopCapabilities } from '../../contracts/desktop';
  import type { ProblemHistory } from '../../contracts/diagnostics';
  import type { SharingStatus } from '../../contracts/sharing';
  let { transport, active = true, onfeedback }: {
    transport: DesktopCapabilities;
    active?: boolean;
    onfeedback?: () => void;
  } = $props();
  let sharing = $state<SharingStatus | null>(null);
  let history = $state<ProblemHistory | null>(null);
</script>

<SharingSettings {transport} {active} bind:status={sharing} historyOff={history !== null && !history.enabled} />
{#if onfeedback}
  <div class="ui-section-group">
    <h4>{t('sharing.yourCall')}</h4>
    <div class="ui-setting-row">
      <div class="ui-setting-copy">
        <strong>{t('sharing.feedback')}</strong>
        <p>{t('sharing.feedbackHelp')}</p>
      </div>
      <div class="ui-setting-control"><button type="button" class="btn ghost" onclick={onfeedback}>{t('sharing.sendFeedback')}</button></div>
    </div>
  </div>
{/if}
<DiagnosticsSettings {transport} bind:history shared={sharing?.diagnostics ?? null} />
