<script lang="ts">
  import { onMount, tick, untrack } from 'svelte';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  import { focusLater } from '../../ui/keyboard-actions';
  import { celebrate } from '../../ui/motion';
  import { SUPPORT_PROMPT, SUPPORT_URL } from '../prompts/policies';
  import type { PromptSession } from '../prompts/prompt-session.svelte';
  import { NewYear } from './new-year.svelte';

  // The greeting carries that year's support note, so a player who sees it
  // here is not asked again by the banner.
  let { session, active }: { session: PromptSession; active: boolean } = $props();
  const newYear = new NewYear();
  let visibility = $state<DocumentVisibilityState>('visible');
  let greeted = $state<number | null>(null);
  let support = $state(false);
  let sky = $state<HTMLCanvasElement>();
  let stop = () => {};
  let closed = $state(false);
  let counting = $derived(greeted === null && !closed ? newYear.left : null);
  let shown = $derived(active && (counting !== null || greeted !== null));
  let year = $derived(greeted ?? new Date().getFullYear() + 1);

  onMount(() => { const end = newYear.start(); return () => { end(); stop(); session.hold(false); }; });
  // A greeting on screen, or waiting for a trade to finish, keeps the banner away.
  $effect(() => { const waiting = (newYear.begun !== null || greeted !== null) && !closed; untrack(() => session.hold(waiting)); });
  // Midnight can pass with the app in the tray. The yearly ask is only used up
  // once the player is at the window.
  const present = () => { if (support) session.seen(); };
  $effect(() => {
    const begun = newYear.begun;
    if (begun === null || !active || visibility !== 'visible') return;
    untrack(() => {
      newYear.begun = null;
      if (closed) return;
      support = session.take(SUPPORT_PROMPT.id);
      greeted = begun;
      if (document.hasFocus()) present();
      void tick().then(() => { if (sky) stop = celebrate(sky); });
    });
  });
  function close(): void {
    present();
    stop();
    greeted = null;
    closed = true;
    focusLater();
  }
</script>

<svelte:document bind:visibilityState={visibility} />
<svelte:window onfocus={present} onpointermove={support ? present : undefined} />

<div class="sr-only" role="status">{#if greeted !== null && active}{t('newYear.title')}{/if}</div>
{#if shown}
  {#if greeted !== null}<canvas class="sky" aria-hidden="true" bind:this={sky}></canvas>{/if}
  <aside class="new-year" aria-label={t('newYear.label')}>
    <header>
      <span>{greeted === null ? t('newYear.eve') : new Date(year, 0, 1).toLocaleDateString(formatLocale(), { day: 'numeric', month: 'long', year: 'numeric' })}</span>
      <button type="button" aria-label={t('shell.dismiss')} onclick={close}>×</button>
    </header>
    <div class="body">
      {#if greeted === null}
        <span class="count">{t('newYear.countdown', { year: String(year), time: `0:${String(counting).padStart(2, '0')}` })}</span>
      {:else}
        <strong>{t('newYear.title')}</strong>
        {#if support}
          <p>{t('newYear.support', { last: String(year - 1), year: String(year) })}</p>
          <div class="actions">
            <a class="btn primary" href={SUPPORT_URL} target="_blank" rel="noopener noreferrer" onclick={close}>{t('support.ways')}</a>
            <button type="button" class="btn ghost" onclick={close}>{t('support.notThisYear')}</button>
          </div>
        {:else}
          <p>{t('newYear.wish', { year: String(year) })}</p>
        {/if}
      {/if}
    </div>
  </aside>
{/if}

<style>
  .new-year {
    position: fixed; right: var(--s5); bottom: calc(var(--s6) + var(--s5)); z-index: var(--layer-popover);
    box-sizing: border-box; width: min(24rem, calc(100vw - 2 * var(--s4)));
    background: var(--panel); border: 1px solid var(--fg); box-shadow: var(--shadow-pop);
  }
  header {
    display: flex; align-items: center; justify-content: space-between; gap: var(--s2);
    min-height: var(--rail); padding: 0 var(--s1) 0 var(--inset); box-sizing: border-box;
    background: var(--rail-bg); color: var(--rail-fg); box-shadow: inset 0 2px 0 var(--rail-edge);
    font: 500 var(--text-caption)/1rem var(--font-ui); letter-spacing: 0.16em; text-transform: uppercase;
  }
  header button { all: unset; box-sizing: border-box; display: grid; place-items: center; width: 24px; height: 24px; cursor: pointer; }
  header button:hover { background: var(--rail-hover); }
  header button:focus-visible { outline: 2px solid var(--rail-fg); outline-offset: -2px; }
  .body { display: grid; justify-items: start; gap: var(--s3); padding: var(--s3) var(--inset); }
  strong, .count { font: 600 var(--text-heading)/1.3 var(--font-ui); }
  .count { font-family: var(--font-mono); font-variant-numeric: tabular-nums; }
  p { margin: 0; line-height: var(--leading-body); }
  .actions { display: flex; flex-wrap: wrap; gap: var(--s2); }
  .sky { position: fixed; inset: 0; z-index: var(--layer-chrome); width: 100%; height: 100%; pointer-events: none; }
  :global(html[data-window-inset]) .sky {
    inset: var(--window-inset-top) var(--window-inset-side) var(--window-inset-bottom);
    width: calc(100% - 2 * var(--window-inset-side)); height: calc(100% - var(--window-inset-top) - var(--window-inset-bottom));
  }
</style>
