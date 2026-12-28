<script lang="ts">
  import PromptBanner from '../prompts/PromptBanner.svelte';
  import type { PromptSession } from '../prompts/prompt-session.svelte';
  import { SUPPORT_PROMPT, SUPPORT_URL } from '../prompts/policies';
  import { focusLater } from '../../ui/keyboard-actions';
  import { t } from '../../i18n/i18n.svelte';
  let { session, active }: { session: PromptSession; active: boolean } = $props();
</script>

{#if active}
  <PromptBanner {session} id={SUPPORT_PROMPT.id} title={t('support.title')} dismissLabel={t('support.notThisYear')} stacked>
    <p>{t('support.body')}</p>
    {#snippet actions()}
      <a class="btn primary" href={SUPPORT_URL} target="_blank" rel="noopener noreferrer" onclick={() => { session.decline(); focusLater(); }}>{t('support.ways')}</a>
    {/snippet}
  </PromptBanner>
{/if}
