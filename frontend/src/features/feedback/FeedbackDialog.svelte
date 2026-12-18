<script lang="ts">
import { tick, untrack } from 'svelte';
import { feedbackSnapshot, feedbackLink, feedbackProblems, improvementUrl, reportText, type ReportedHistory } from './feedback';
import type { DiagnosticsCapability } from '../../contracts/diagnostics';
import type { ClipboardCapability } from '../../contracts/desktop';
import { busy } from '../../ui/keyboard-actions';
import type { DesktopServices } from '../../contracts/services';
import { t } from '../../i18n/i18n.svelte';
let { captureState, transport, services, onclosed }: { captureState: () => Parameters<typeof feedbackSnapshot>[0]; transport: Pick<DiagnosticsCapability, 'getDiagnostics' | 'componentStates'> & ClipboardCapability; services: Pick<DesktopServices, 'updateDiagnostics' | 'updateStatus' | 'desktopOpenExternalUrl'>; onclosed: () => void } = $props();
const { updateDiagnostics, updateStatus, desktopOpenExternalUrl } = untrack(() => services);
  let feedbackDialog: HTMLDialogElement;
  let feedbackTitle = $state<HTMLElement>();
  let bugLink = $state<HTMLAnchorElement>();
  type Captured = { state: Parameters<typeof feedbackSnapshot>[0]; operation: Parameters<typeof feedbackSnapshot>[2]; update: Parameters<typeof feedbackSnapshot>[1]; components: Parameters<typeof feedbackSnapshot>[3]; history: ReportedHistory };
  let captured = $state.raw<Captured | null>(null);
  let includeFeedbackState = $state(true);
  let includeHistory = $state(true);
  let hasHistory = $derived(Array.isArray(captured?.history) && captured.history.length > 0);
  let feedbackState = $derived(captured ? feedbackSnapshot(captured.state, captured.update, captured.operation, captured.components, hasHistory && !includeHistory ? 'left_out' : captured.history) : null);
  let copied = $state<'done' | 'failed' | null>(null);
  let copying = $state(false);
  let feedbackLoading = $state(false);
  let feedbackDownloadError = $state(false);
  let feedbackGeneration = 0;
  let feedbackFallbackKind = $state<'bug' | 'improvement' | null>(null);
  let bugReport = $derived(feedbackState ? feedbackLink(feedbackState, includeFeedbackState) : null);
  let reportedProblems = $derived(feedbackState && includeFeedbackState ? feedbackProblems(feedbackState) : []);

  let feedbackFallbackUrl = $derived(feedbackFallbackKind === 'bug' ? bugReport?.url : feedbackFallbackKind === 'improvement' ? improvementUrl : null);

  async function captureFeedback() {
    const generation = ++feedbackGeneration;
    feedbackLoading = true;
    feedbackDownloadError = false;
    copied = null;
    captured = { state: captureState(), operation: updateDiagnostics(), update: null, components: null, history: 'unknown' };
    // Feedback still works when a read fails or never answers. Each is read on
    // its own, so one that hangs does not cost the others.
    const [update, components, history] = await Promise.all([
      answer(updateStatus), answer(() => transport.componentStates()), answer(() => transport.getDiagnostics()),
    ]);
    if (generation !== feedbackGeneration) return;
    const reported: ReportedHistory = !history?.available ? 'unknown' : history.enabled ? [...history.entries].reverse() : 'off';
    captured = { ...captured, update, components, history: reported };
    feedbackLoading = false;
  }

  async function answer<T>(read: () => Promise<T>): Promise<T | null> {
    let timer: ReturnType<typeof setTimeout> | undefined;
    try {
      return await Promise.race([read(), new Promise<null>(resolve => { timer = setTimeout(() => resolve(null), 1500); })]);
    } catch {
      return null;
    } finally {
      clearTimeout(timer);
    }
  }

  async function copyReport() {
    if (!feedbackState) return;
    copied = null;
    copying = true;
    try {
      await transport.copyText(reportText(feedbackState));
      copied = 'done';
    } catch {
      copied = 'failed';
    } finally {
      copying = false;
    }
  }

  // A player who pressed Report a bug, or asked to review a crash report, lands
  // on the bug option; otherwise the dialog opens on its title, choosing nothing.
  export async function openFeedback(reason: 'general' | 'bug' = 'general') {
    feedbackFallbackKind = null;
    const capture = captureFeedback();
    await tick();
    feedbackDialog.showModal();
    (reason === 'bug' ? bugLink : feedbackTitle)?.focus();
    await capture;
  }

  async function openFeedbackLink(event: MouseEvent, url: string | undefined, loading = false, kind: 'bug' | 'improvement' = 'bug') {
    event.preventDefault();
    if (loading || !url) return;
    feedbackFallbackKind = null;
    try {
      if (!(await desktopOpenExternalUrl(url))) feedbackFallbackKind = kind;
    } catch {
      feedbackFallbackKind = kind;
    }
  }

  function downloadFeedback() {
    if (!feedbackState || !includeFeedbackState) return;
    feedbackDownloadError = false;
    try {
      const url = URL.createObjectURL(new Blob([JSON.stringify(feedbackState, null, 2)], { type: 'application/json' }));
      const link = document.createElement('a');
      link.href = url;
      link.download = 'tennoworth-diagnostics.json';
      document.body.appendChild(link);
      link.click();
      link.remove();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
    } catch {
      feedbackDownloadError = true;
    }
  }

</script>
<!-- Opened from the first-run More menu, the trigger is gone by the time the
     dialog closes; focus returns to the menu button instead of the page. -->
<dialog data-shell bind:this={feedbackDialog} class="cryptobox feedback-dialog" aria-labelledby="feedback-title" aria-describedby="feedback-description" onclose={onclosed}>
  <form data-shell method="dialog">
    <header data-shell>
      <h3 data-shell id="feedback-title" tabindex="-1" bind:this={feedbackTitle}>{t('feedback.title')}</h3>
      <p data-shell id="feedback-description">{t('feedback.lede')}</p>
    </header>
    <p data-shell class="feedback-note">{t('feedback.ask')}</p>
    <div data-shell class="feedback-options">
      <a data-shell bind:this={bugLink} href={bugReport?.url} aria-disabled={feedbackLoading} onclick={(event) => openFeedbackLink(event, bugReport?.url, feedbackLoading)} target="_blank" rel="noopener noreferrer">
        <strong data-shell>{t('feedback.bug')} <span data-shell aria-hidden="true">↗</span></strong>
        <span data-shell>{t('feedback.bugHelp')}</span>
      </a>
      <a data-shell href={improvementUrl} onclick={(event) => openFeedbackLink(event, improvementUrl, false, 'improvement')} target="_blank" rel="noopener noreferrer">
        <strong data-shell>{t('feedback.idea')} <span data-shell aria-hidden="true">↗</span></strong>
        <span data-shell>{t('feedback.ideaHelp')}</span>
      </a>
    </div>
    <label data-shell class="feedback-check"><input type="checkbox" bind:checked={includeFeedbackState} /> {t('feedback.include')}</label>
    <p data-shell class="feedback-note">{t('feedback.snapshotContents')}</p>
    {#if includeFeedbackState && hasHistory}
      <label data-shell class="feedback-check"><input type="checkbox" bind:checked={includeHistory} onchange={() => { copied = null; }} /> {t('feedback.includeHistory')}</label>
      <p data-shell class="feedback-note">{t('feedback.historyHolds')}</p>
    {/if}
    {#if reportedProblems.length || (includeFeedbackState && feedbackState?.signatures.length)}
      <div data-shell class="ui-notice feedback-problems" data-tone="warn" data-testid="feedback-problems">
        <strong data-shell>{t('feedback.included')}</strong>
        <ul data-shell>
          {#each reportedProblems as problem (problem.area)}<li data-shell>{problem.area}: {problem.summary}.</li>{/each}
          {#each feedbackState?.signatures ?? [] as signature (signature)}<li data-shell><code data-shell>{signature}</code></li>{/each}
        </ul>
        <span data-shell>{t('feedback.codesOnly')}</span>
      </div>
    {/if}
    {#if includeFeedbackState && feedbackState}
      <details data-shell class="feedback-state">
        <summary data-shell>{t('feedback.review')}</summary>
        <pre data-shell>{JSON.stringify(feedbackState, null, 2)}</pre>
      </details>
      <div data-shell class="ui-toolbar">
        <button data-shell type="button" class="btn" onclick={() => captureFeedback()} disabled={feedbackLoading}>{t('feedback.refresh')}</button>
        <button data-shell type="button" class="btn" onclick={downloadFeedback} disabled={feedbackLoading}>{t('feedback.download')}</button>
        <button data-shell type="button" class="btn" onclick={copyReport} use:busy={copying} disabled={feedbackLoading}>{t('feedback.copy')}</button>
      </div>
      <p data-shell class="feedback-note" aria-live="polite" data-testid="feedback-copied">{copied ? t(copied === 'done' ? 'feedback.copied' : 'feedback.copyFailed') : ''}</p>
    {/if}
    {#if feedbackLoading}<p data-shell class="feedback-note" role="status">{t('feedback.reading')}</p>{/if}
    {#if bugReport?.needsAttachment}<p data-shell class="feedback-note" role="status">{t('feedback.tooLarge')}</p>{/if}
    {#if feedbackDownloadError}<p data-shell role="alert">{t('feedback.downloadFailed')}</p>{/if}
    <p data-shell class="feedback-note">{t('feedback.github')}</p>
    {#if feedbackFallbackUrl}
      <p data-shell role="alert">{t('feedback.noBrowser')}</p>
      <label data-shell>{t('feedback.link')}<textarea data-shell class="ui-input" readonly value={feedbackFallbackUrl}></textarea></label>
    {/if}
    <footer data-shell><button data-shell type="submit" class="btn">{t('feedback.close')}</button></footer>
  </form>
</dialog>

