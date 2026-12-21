<script lang="ts">
  // The status strip's warframe.market status: the word and its mark, opening
  // the same choices the website offers plus Follow the game.
  import { untrack } from 'svelte';
  import { PRESENCE_KEEP_FOR_CHOICES, type PresenceChoice } from '../../contracts/desktop';
  import type { PresenceController } from './presence.svelte';
  import PresenceMark from './PresenceMark.svelte';
  import { busy, closeOnFocusOut, roving } from '../../ui/keyboard-actions';
  import { t } from '../../i18n/i18n.svelte';
  import { PRESENCE_CHOICES, presenceHint, presenceLabel, keepForLabel, presenceAside, presenceHiddenWhilePlaying, presenceLine, presenceMark, presenceProblem, presenceUsable, presenceWord } from './presence';

  let { presence, onsettings }: { presence: PresenceController; onsettings?: () => void } = $props();

  let open = $state(false);
  let trigger = $state<HTMLButtonElement>();
  let choices = $state<HTMLFieldSetElement>();
  let pop = $state<HTMLDivElement>();
  /** Horizontal nudge that keeps the menu inside the window wherever the strip wrapped the trigger. */
  let shift = $state(0);
  /** Room below the strip, so a short window scrolls the menu instead of cutting it off. */
  let room = $state<number | null>(null);
  const keepChoices: (number | null)[] = [null, ...PRESENCE_KEEP_FOR_CHOICES];
  // Every word the trigger can show, so its width never depends on which one
  // is showing. A changing width rewrapped the status strip and moved the
  // whole window by a row on every status change.
  let sizers = $derived([...new Set([...PRESENCE_CHOICES.map(presenceLabel), t('presence.verify'), t('presence.unknown'), t('presence.connecting')])]);

  let status = $derived(presence.status);
  let usable = $derived(presenceUsable(status));
  let problem = $derived(status ? presenceProblem(status) : null);
  let aside = $derived(status ? presenceAside(status) : null);
  let tone = $derived(status?.problem === 'not_verified' ? 'bad' : status && presenceHiddenWhilePlaying(status) ? 'act' : null);

  $effect(() => {
    if (!open) return;
    const click = (e: MouseEvent): void => {
      if (!(e.target as HTMLElement | null)?.closest('.presence')) open = false;
    };
    const key = (e: KeyboardEvent): void => {
      if (e.key !== 'Escape') return;
      open = false;
      trigger?.focus();
    };
    document.addEventListener('click', click, true);
    document.addEventListener('keydown', key);
    return () => { document.removeEventListener('click', click, true); document.removeEventListener('keydown', key); };
  });

  $effect(() => {
    if (!open || !pop) return;
    const menu = pop;
    // Measured without the current nudge, and written once: this effect must
    // not read the state it writes.
    const fit = (): void => {
      const gutter = 8;
      const applied = untrack(() => shift);
      const box = menu.getBoundingClientRect();
      const left = box.left - applied;
      const right = box.right - applied;
      let next = 0;
      if (right > innerWidth - gutter) next = innerWidth - gutter - right;
      if (left + next < gutter) next = gutter - left;
      shift = next;
      room = Math.max(0, innerHeight - box.top - gutter);
    };
    fit();
    addEventListener('resize', fit);
    return () => removeEventListener('resize', fit);
  });

  // A refused pick leaves the clicked radio checked in the DOM; put the group back to what is true.
  async function pick(choice: PresenceChoice): Promise<void> {
    await presence.set(choice);
    for (const input of choices?.querySelectorAll('input') ?? []) input.checked = input.value === presence.status?.status;
  }

  // A native radio group chooses as the arrows move, and each choice here is
  // sent to warframe.market at once, so looking through the options changed
  // what buyers saw. Arrows only move; Space, Enter or a click chooses.
  function radioKey(event: KeyboardEvent): void {
    const radios = [...(choices?.querySelectorAll<HTMLInputElement>('input[type="radio"]') ?? [])];
    const at = radios.indexOf(event.currentTarget as HTMLInputElement);
    if (at < 0) return;
    if (event.key === 'Enter') { event.preventDefault(); radios[at].click(); return; }
    const step = event.key === 'ArrowDown' || event.key === 'ArrowRight' ? 1 : event.key === 'ArrowUp' || event.key === 'ArrowLeft' ? -1 : 0;
    if (!step) return;
    event.preventDefault();
    radios[(at + step + radios.length) % radios.length].focus();
  }
</script>

{#if status}
  <div class="presence">
    <button type="button" class="trigger" data-tone={tone} bind:this={trigger} aria-busy={presence.pending !== null} aria-expanded={open} aria-controls="presence-menu" onclick={() => (open = !open)}>
      <PresenceMark kind={presenceMark(status)} /><span class="word"><span class="current">{presenceWord(status)}</span>{#each sizers as sizer (sizer)}<span class="sizer" aria-hidden="true">{sizer}</span>{/each}</span> <span class="caret" aria-hidden="true">{presence.pending ? '…' : '▾'}</span>
    </button>
    <!-- One reserved slot for whatever sits beside the status, so none of
         them changes the strip's width when it appears. -->
    <span class="aside">
      {#if aside === 'go-online'}
        <button type="button" class="btn primary xs go" title={t('presence.goOnlineHelp')} {@attach busy(() => presence.pending !== null)} onclick={() => void presence.set('ingame').then(() => { if (document.activeElement === document.body) trigger?.focus(); })}>{t('presence.goOnline')}</button>
      {:else if aside === 'auto'}
        <span class="tag auto" title={t('presence.autoHelp')}>{t('presence.auto')}</span>
      {:else if aside === 'retrying'}
        <span class="retry">{t('presence.retrying')}</span>
      {/if}
      <span class="sizer btn primary xs go" aria-hidden="true">{t('presence.goOnline')}</span>
    </span>
    {#if open}
      <div id="presence-menu" class="pop" data-tauri-drag-region="false" role="dialog" aria-label={t('presence.menu')} bind:this={pop} style:translate="{shift}px 0" style:max-height={room == null ? undefined : `${room}px`} {@attach closeOnFocusOut({ trigger: () => trigger, close: () => (open = false) })}>
        <p class="head">{t('presence.buyersSee')}</p>
        <!-- First, because it is why the choices below are off. -->
        {#if problem}<p class="note bad">{problem}</p>{/if}
        <fieldset bind:this={choices} disabled={!usable}>
          <legend class="visually-hidden">{t('presence.status')}</legend>
          {#each PRESENCE_CHOICES as choice (choice)}
            <label class="opt">
              <input type="radio" name="presence-choice" value={choice} checked={status.status === choice} {@attach busy(() => presence.pending !== null)} onkeydown={radioKey} onchange={() => void pick(choice)}>
              <span class="txt"><b><PresenceMark kind={choice} />{presenceLabel(choice)}</b><small>{presenceHint(choice)}</small></span>
            </label>
          {/each}
        </fieldset>
        <div class="keep">
          <span class="k" id="presence-keep-label">{t('presence.keepFor')}</span>
          <div class="ui-segmented xs" role="group" aria-labelledby="presence-keep-label" {@attach roving()}>
            {#each keepChoices as minutes (minutes)}
              <button type="button" aria-pressed={!status.following && status.settings.keepForMinutes === minutes} disabled={status.following} {@attach busy(() => presence.savingSettings)} onclick={() => void presence.saveSettings({ ...status.settings, keepForMinutes: minutes })}>{keepForLabel(minutes)}</button>
            {/each}
          </div>
          {#if status.following}<small>{t('presence.followKeeps')}</small>{/if}
        </div>
        <hr>
        <label class="opt">
          <input type="checkbox" checked={status.settings.followGame} {@attach busy(() => presence.savingSettings)} onchange={(e) => void presence.saveSettings({ ...status.settings, followGame: e.currentTarget.checked })}>
          <span class="txt"><b>{t('presence.follow')}</b><small>{t('presence.followShort', { closed: presenceLabel(status.settings.whenClosed) })}</small></span>
        </label>
        {#if !problem}<p class="now">{presenceLine(status)}</p>{/if}
        {#if status.followPaused}
          <div class="note">{t('presence.pausedNote')} <button type="button" class="btn xs" onclick={() => { trigger?.focus(); void presence.followNow(); }}>{t('presence.followNow')}</button></div>
        {/if}
        {#if presence.error}<p class="note bad" role="alert">{presence.error}</p>{/if}
        {#if onsettings}
          <hr>
          <button type="button" class="more" data-opens-view onclick={() => { open = false; onsettings?.(); }}>{t('presence.settingsLink')}</button>
        {/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .presence { position: relative; display: inline-flex; align-items: center; gap: var(--s2); }
  /* Outlined like Refresh ▾ beside it, so it reads as a menu and not a label. */
  .trigger {
    display: inline-flex; align-items: center; gap: var(--s1); height: var(--ctl-xs); padding: 0 var(--s2);
    font: inherit; font-family: var(--font-ui); font-size: var(--text-caption); text-transform: uppercase; letter-spacing: 0.1em;
    color: var(--fg); background: transparent; border: 1px solid var(--border); border-radius: var(--radius-ctl); cursor: pointer; white-space: nowrap;
  }
  .trigger:hover { border-color: var(--accent); }
  /* Playing while Invisible: the ink action edge, since going online is
     something to do, not a reason to distrust anything. */
  /* The edge is drawn inside the existing padding: widening the trigger here rewrapped the strip. */
  .trigger[data-tone="act"] { border-color: var(--fg); box-shadow: inset 3px 0 0 var(--fg); }
  .trigger[data-tone="bad"] { border-color: var(--bad); }
  .aside { display: inline-grid; align-items: center; justify-items: start; }
  .aside > * { grid-area: 1 / 1; }
  .go { text-transform: uppercase; letter-spacing: 0.1em; font-family: var(--font-ui); white-space: nowrap; }
  .aside .tag { margin-inline-start: 0; }
  .retry { color: var(--muted); }
  .word { display: inline-grid; justify-items: start; }
  .word > * { grid-area: 1 / 1; }
  .sizer { visibility: hidden; }
  /* A pick waiting for warframe.market swaps the caret, so the width holds. */
  .caret { display: inline-block; width: 1ch; text-align: center; }
  .pop {
    position: absolute; top: calc(100% + var(--s2) + 1px); right: 0; z-index: var(--layer-menu);
    display: flex; flex-direction: column; width: min(19rem, calc(100vw - 2rem)); padding: var(--s2) 0;
    font: var(--text-control)/1.35 var(--font-body); text-transform: none; letter-spacing: normal; white-space: normal;
    color: var(--fg); background: var(--panel-2); border: 1px solid var(--fg); box-shadow: var(--shadow-pop);
    overflow-y: auto; overscroll-behavior: contain;
  }
  .head, .k { margin: 0; padding: var(--s1) var(--s3) var(--s2); font: 600 var(--text-caption)/1.3 var(--font-ui); letter-spacing: 0.12em; text-transform: uppercase; color: var(--muted); }
  .k { padding: 0; }
  fieldset { margin: 0; padding: 0; border: 0; min-width: 0; }
  .opt { display: grid; grid-template-columns: auto minmax(0, 1fr); gap: var(--s2); align-items: start; padding: var(--s2) var(--s3); cursor: pointer; }
  .opt:hover { background: var(--panel); }
  fieldset:disabled .opt { cursor: not-allowed; }
  .opt input { margin-top: 2px; }
  .txt { display: flex; flex-direction: column; gap: 2px; min-width: 0; }
  .txt b { display: flex; align-items: center; gap: var(--s2); font-weight: 500; }
  .txt small, .keep small { color: var(--muted); font-size: var(--text-caption); line-height: var(--leading-body); }
  .keep { display: flex; flex-direction: column; gap: var(--s1); padding: var(--s1) var(--s3) var(--s2); }
  hr { width: 100%; margin: var(--s1) 0; border: 0; border-top: 1px var(--rule) var(--hairline); }
  .now { margin: 0; padding: var(--s1) var(--s3); font-size: var(--text-caption); color: var(--muted); }
  .note { margin: var(--s1) var(--s3); padding-left: var(--s3); border-left: 3px solid var(--fg); font-size: var(--text-caption); line-height: var(--leading-body); color: var(--fg); }
  .note.bad { border-left-color: var(--bad); }
  .note .btn { margin-top: var(--s2); }
  .more { padding: var(--s2) var(--s3) var(--s1); text-align: left; font: inherit; font-size: var(--text-caption); color: var(--fg); background: transparent; border: 0; cursor: pointer; }
  .more:hover { text-decoration: underline; }
  .visually-hidden { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
</style>
