<script lang="ts">
  import { onMount } from 'svelte';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import { problemSignature, type DiagnosticsCapability, type ProblemHistory } from '../../contracts/diagnostics';
  import { busy as pending, focusLater } from '../../ui/keyboard-actions';

  let { transport, history = $bindable(null), shared = null }: {
    transport: Omit<DiagnosticsCapability, 'componentStates' | 'takeCrashNotice'>;
    history?: ProblemHistory | null;
    /** Whether the sharing level sends these codes. Null when it cannot be read. */
    shared?: boolean | null;
  } = $props();
  type Action = 'on' | 'off' | 'clear';
  let working = $state(false);
  let failed = $state<Action | 'load' | null>(null);
  let asking = $state<'off' | 'clear' | null>(null);
  let group: HTMLElement | null = null;

  const entries = $derived([...(history?.entries ?? [])].reverse());
  const total = $derived(entries.reduce((sum, entry) => sum + entry.count, 0));
  const find = (selector: string) => () => group?.querySelector<HTMLElement>(selector);

  onMount(() => { void load(); });

  async function load() {
    try {
      history = await transport.getDiagnostics();
      if (failed === 'load') failed = null;
    } catch {
      failed = 'load';
    }
  }

  async function run(action: Action) {
    working = true;
    try {
      history = action === 'clear' ? await transport.clearDiagnostics() : await transport.setDiagnosticsEnabled(action === 'on');
      failed = null;
    } catch {
      // Part of it may have happened, so show what is really there.
      try { history = await transport.getDiagnostics(); } catch { history = null; }
      failed = action;
    } finally {
      working = false;
    }
  }

  async function retry(action: Action | 'load') {
    await (action === 'load' ? load() : run(action));
    // Success removes the button that was just pressed.
    if (!failed) focusLater(find('#problem-history'));
  }

  function change(input: HTMLInputElement) {
    const enabled = input.checked;
    // The box follows the recorder, not the click.
    input.checked = history?.enabled ?? false;
    if (enabled) void run('on');
    else if (entries.length) ask('off');
    else void run('off');
  }

  function ask(action: 'off' | 'clear') {
    asking = action;
    focusLater(find('.history-confirm .keep'));
  }

  function closeQuestion() {
    const from = asking;
    asking = null;
    focusLater(find(from === 'clear' && entries.length ? '.clear-problems' : '#problem-history'));
  }

  async function confirmed() {
    if (!asking) return;
    await run(asking);
    closeQuestion();
  }

  const when = (hour: string) => new Date(hour).toLocaleString(formatLocale(), { month: 'short', day: 'numeric', hour: 'numeric' });
</script>

<!-- Kept on this computer. The Diagnostics level sends its codes, never the entries. -->
<div class="ui-section-group" bind:this={group}>
  <h4>{t('problems.title')}</h4>
  <div class="ui-setting-row">
    <div class="ui-setting-copy">
      <label for="problem-history">{t('problems.keep')}</label>
      <p>{t('problems.keepHelp')}{#if shared !== null}{' '}{t(shared ? 'problems.shared' : 'problems.notShared')}{/if}</p>
    </div>
    <label class="ui-setting-check"><input id="problem-history" type="checkbox" checked={history?.enabled ?? false} disabled={!history?.available} {@attach pending(() => working)} onchange={(event) => change(event.currentTarget)}><span>{t('privacy.enabled')}</span></label>
  </div>
  {#if history?.available}
    <div class="ui-setting-row">
      <div class="ui-setting-copy">
        <strong>{t('problems.recorded')}</strong>
        <p role="status">{t('problems.count', { count: total })}</p>
      </div>
      <div class="ui-setting-control"><button type="button" class="btn ghost clear-problems" disabled={!entries.length} {@attach pending(() => working)} onclick={() => ask('clear')}>{t('problems.clear')}</button></div>
    </div>
  {/if}
  {#if asking}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (Escape backs out of the confirmation.) -->
    <div class="ui-notice ui-toolbar history-confirm" role="group" aria-labelledby="problems-question"
      onkeydown={(event) => { if (event.key === 'Escape' && !working) { event.preventDefault(); event.stopPropagation(); closeQuestion(); } }}>
      <span id="problems-question">{t(asking === 'off' ? 'problems.askOff' : 'problems.askClear')}</span>
      <button type="button" class="btn bad" {@attach pending(() => working)} onclick={confirmed}>{t(asking === 'off' ? 'problems.confirmOff' : 'problems.confirmClear')}</button>
      <button type="button" class="btn keep" {@attach pending(() => working)} onclick={closeQuestion}>{t('problems.cancel')}</button>
    </div>
  {/if}
  {#if failed}
    {const action = $derived(failed)}
    <div class="ui-notice ui-toolbar failure" data-tone="bad" role="alert">
      <span>{t(`problems.failed.${action}`)}</span>
      <button type="button" class="btn xs" {@attach pending(() => working)} onclick={() => retry(action)}>{t('problems.retry')}</button>
    </div>
  {/if}
  {#if history?.available && !history.saved}<p class="note bad">{t('problems.notSaved')}</p>{/if}
  {#if history?.available}
    <details class="more" ontoggle={(event) => { if (event.currentTarget.open) void load(); }}>
      <summary>{t('problems.view')}</summary>
      {#if entries.length}
        <ol class="entries">
          {#each entries as entry (`${entry.hour} ${entry.version} ${problemSignature(entry)} ${entry.location}`)}
            <li><code>{problemSignature(entry)}</code>{#if entry.code === 'abnormal_exit'}<span>{t('problems.abnormalExit')}</span>{/if}{#if entry.location}<code>{entry.location}</code>{/if}<span>{t('problems.entry', { when: when(entry.hour), version: entry.version, count: entry.count })}</span></li>
          {/each}
        </ol>
      {:else}<p>{t('problems.empty')}</p>{/if}
    </details>
  {/if}
  <details class="more">
    <summary>{t('problems.what')}</summary>
    <p>{t('problems.whatIsKept')}</p>
    <p>{t('problems.terms2')}</p>
  </details>
  {#if !history && !failed}<p class="note" role="status">{t('privacy.loading')}</p>{/if}
  {#if history && !history.available}<p class="note">{t('problems.unavailable')}</p>{/if}
</div>

<style>
  .more { padding: var(--s2) var(--inset) 0; }
  .more > summary { min-height: var(--ctl); cursor: pointer; color: var(--muted); font-size: var(--text-control); }
  .more > p { margin: var(--s2) 0 0; max-width: 65ch; font-size: var(--text-control); line-height: var(--leading-body); color: var(--muted); overflow-wrap: anywhere; }
  .entries { margin: var(--s2) 0 0; padding: 0; list-style: none; font-size: var(--text-control); }
  .entries li { display: flex; flex-wrap: wrap; justify-content: space-between; gap: var(--s1) var(--s4); padding-block: var(--s2); border-top: 1px var(--rule) var(--hairline); }
  .entries code { font-size: inherit; overflow-wrap: anywhere; }
  .entries span { color: var(--muted); }
  .history-confirm, .failure { margin: var(--s3) var(--inset) 0; }
  .note { margin: var(--s3) var(--inset) 0; font-size: var(--text-control); color: var(--muted); }
  .note.bad { color: var(--bad); }
</style>
