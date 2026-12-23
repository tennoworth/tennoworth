<script lang="ts">
  import { t } from '../../i18n/i18n.svelte';
  import PromptBanner from '../prompts/PromptBanner.svelte';
  import type { PromptSession } from '../prompts/prompt-session.svelte';
  import { SHARING_PROMPT } from '../prompts/policies';
  import { focusLater } from '../../ui/keyboard-actions';
  import SharingScale from './SharingScale.svelte';
  import SharingKinds from './SharingKinds.svelte';
  import { sharingSentence } from './sharing-status';
  import type { DiagnosticsCapability } from '../../contracts/diagnostics';
  import type { SharingCapability, SharingLevel, SharingStatus } from '../../contracts/sharing';
  let { transport, session, active, onsettings }: {
    transport: SharingCapability & Pick<DiagnosticsCapability, 'getDiagnostics'>;
    session: PromptSession;
    /** False while the shell shows something that should not be crowded, and
     *  on Settings, where the full control is already in view. */
    active: boolean;
    onsettings: () => void;
  } = $props();
  let status = $state<SharingStatus | null>(null);
  let saving = $state(false);
  let failed = $state(false);
  let answered = $state(false);
  let historyOff = $state(false);
  let settingsButton = $state<HTMLButtonElement>();
  // Someone who already shares something chose it, under the separate switches.
  const applies = (value: SharingStatus) => value.available && !value.chosen && value.level === 'nothing';
  // Re-read on each return from Settings, which may have changed the level.
  $effect(() => {
    if (!active) { answered = false; return; }
    void transport.getSharing().then(value => {
      status = value;
      if (!applies(value)) session.pass(SHARING_PROMPT.id);
    }).catch(() => { status = null; session.pass(SHARING_PROMPT.id); });
  });
  async function choose(level: SharingLevel) {
    saving = true; failed = false;
    try {
      const next = await transport.setSharingLevel(level);
      historyOff = next.diagnostics && (await transport.getDiagnostics().catch(() => null))?.enabled === false;
      status = next;
      answered = true;
      session.finish(SHARING_PROMPT.id);
      focusLater(() => settingsButton, { ifDropped: true });
    } catch { failed = true; }
    finally { saving = false; }
  }
</script>

{#if active && status?.available && (answered || applies(status))}
  <PromptBanner {session} id={SHARING_PROMPT.id} title={t(answered ? 'sharing.saved' : 'sharing.ask')} dismissLabel={t('prices.close')} dismissible={answered || failed}>
    {#if answered}
      <p role="status">{t(sharingSentence(status, historyOff))} {t('sharing.changeLater')}</p>
    {:else}
      <p>{t('sharing.askBody')}</p>
      <SharingScale level={null} {saving} onchoose={choose} />
      {#if failed}<p class="bad" role="alert">{t('sharing.askFailed')}</p>{/if}
      <details><summary>{t('sharing.eachLevel')}</summary><SharingKinds /><p class="terms">{t('sharing.delivery')}<a href="https://github.com/tennoworth/tennoworth/blob/main/SECURITY.md" target="_blank" rel="noopener noreferrer">{t('usage.termsLink')}</a>{t('usage.terms3')}</p></details>
    {/if}
    {#snippet actions()}
      {#if answered || failed}<button type="button" class="btn" bind:this={settingsButton} onclick={onsettings}>{t('prices.settings')}</button>{/if}
    {/snippet}
  </PromptBanner>
{/if}

<style>
  .bad { color: var(--bad); }
  summary { min-height: var(--ctl); cursor: pointer; color: var(--muted); font-size: var(--text-control); }
  .terms { padding-top: var(--s2); max-width: 75ch; color: var(--muted); font-size: var(--text-control); }
</style>
