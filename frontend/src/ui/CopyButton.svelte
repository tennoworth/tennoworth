<script lang="ts">
  import { t } from '../i18n/i18n.svelte';
  import { copyText } from './clipboard';
  let { text, label, name }: { text: string; label?: string; name?: string } = $props();

  let copied = $state(false);
  let timer: ReturnType<typeof setTimeout> | undefined;

  async function copy(): Promise<void> {
    await copyText(text);
    copied = true;
    clearTimeout(timer);
    timer = setTimeout(() => (copied = false), 1400);
  }
</script>

<button class={['copybtn', { copied }]} onclick={copy} aria-label={name ?? t('ui.copyCommand', { command: text })}>
  {copied ? t('ui.copied') : label ?? t('ui.copy')}
</button>

<style>
  .copybtn {
    appearance: none;
    background: var(--panel-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-ctl);
    color: var(--muted);
    font-size: var(--text-caption);
    padding: 0 var(--s2);
    cursor: pointer;
    white-space: nowrap;
    transition: color 120ms ease, background 120ms ease;
  }
  .copybtn:hover { color: var(--accent); background: var(--panel); }
  .copybtn.copied { color: var(--good); }
</style>
