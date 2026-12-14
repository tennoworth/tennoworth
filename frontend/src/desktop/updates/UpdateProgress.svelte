<script lang="ts">
  // The download's bar and speed, shared by the update banner and Settings.
  import type { DownloadProgress } from './update-controller.svelte';
  import Meter from '../../ui/Meter.svelte';
  import { bytes } from '../../ui/format';
  import { t } from '../../i18n/i18n.svelte';

  let { progress }: { progress: DownloadProgress } = $props();
  const rate = $derived(progress.rate === null ? t('update.progress.measuring') : bytes(progress.rate, true));
  const text = $derived(
    progress.finished
      ? t('update.progress.done', { total: bytes(progress.total ?? progress.downloaded) })
      : progress.total
        ? t('update.progress.sized', { done: bytes(progress.downloaded), total: bytes(progress.total), rate })
        : t('update.progress.unsized', { done: bytes(progress.downloaded), rate }),
  );
</script>

<div class="update-progress" data-testid="update-progress">
  <Meter
    label={t(progress.finished ? 'update.progress.installing' : 'update.progress.downloading')}
    value={progress.finished ? 1 : progress.downloaded}
    max={progress.finished ? 1 : progress.total ?? 0}
    {text}
  />
</div>

<style>
  .update-progress { margin-top: var(--s2); max-width: 28rem; }
</style>
