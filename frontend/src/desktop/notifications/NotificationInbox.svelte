<script lang="ts">
  import { busy as pending, focusLater } from '../../ui/keyboard-actions';
  import { useDesktopServices } from '../shell/desktop-context';
  const { desktopNotifications, desktopReadNotifications, desktopClearNotifications, listenForTauriEvent } = useDesktopServices();
  import { onMount } from 'svelte';
  import NotificationRow from './NotificationRow.svelte';
  import { notificationDate } from '../../ui/format';
  import { NOTIFICATIONS_EVENT } from '../../contracts/events';
  import { type NotificationEntry, type NotificationTarget } from '../../contracts/desktop';
  import { humanError } from '../../contracts/errors';
  import { t } from '../../i18n/i18n.svelte';
  import Pager from '../../ui/Pager.svelte';
  import LoadingRows from '../../ui/LoadingRows.svelte';
  import { pageWindow } from '../../ui/paging';
  let { onopen, onsettings }: { onopen: (target: NotificationTarget) => void; onsettings: () => void } = $props();
  let entries = $state<NotificationEntry[]>([]);
  let loading = $state(true);
  let error = $state('');
  let loaded = $state(false);
  let busy = $state(false);
  let confirmClear = $state(false);
  let unreadOnly = $state(false);
  let visible = $derived(entries.filter(n => !unreadOnly || !n.read));
  let now = $state(Date.now());
  let unread = $derived(entries.filter(entry => !entry.read).length);
  let page = $state(0);
  let historyEl = $state<HTMLElement>();
  let win = $derived(pageWindow(visible.length, page));
  // Days are grouped within the page, so a day split by a page boundary
  // repeats its heading at the top of the next page.
  let groups = $derived.by(() => {
    const days = new Map<string, { date: ReturnType<typeof notificationDate>; entries: NotificationEntry[] }>();
    for (const entry of visible.slice(win.start, win.end)) {
      const date = notificationDate(entry.created_at, now);
      let group = days.get(date.key);
      if (!group) { group = { date, entries: [] }; days.set(date.key, group); }
      group.entries.push(entry);
    }
    return [...days.values()];
  });
  let request = 0;
  async function load() {
    const current = ++request;
    try { const rows = await desktopNotifications(); if (current === request) { entries = rows; loaded = true; error = ''; } }
    catch (e) { if (current === request) error = humanError(e); }
    finally { if (current === request) loading = false; }
  }
  onMount(() => {
    const stop = listenForTauriEvent(NOTIFICATIONS_EVENT, () => { void load(); });
    void load();
    const timer = setInterval(() => now = Date.now(), 60_000);
    return () => { request++; stop(); clearInterval(timer); };
  });
  async function action(fn: () => Promise<void>) {
    busy = true;
    try { await fn(); await load(); } catch (e) { error = humanError(e); }
    finally { busy = false; }
  }
  function cancelClear() { confirmClear = false; focusLater(() => document.querySelector<HTMLElement>('.clear-history')); }
  async function open(entry: NotificationEntry) {
    await action(() => desktopReadNotifications(entry.id));
    onopen(entry.target);
    focusLater();
  }
  // Once nothing is unread the button disables itself. With Unread only on the
  // list empties and focus goes to the caught-up note; otherwise to the Unread
  // only box beside it, never to Clear history.
  async function markAll() {
    await action(() => desktopReadNotifications());
    focusLater(() => document.querySelector<HTMLElement>('.inbox .caught-up') ?? document.querySelector<HTMLElement>('.inbox .unread-only'), { ifDropped: true });
  }
</script>
<section class="view-header">
  <h2>{t('inbox.title')}</h2>
  <p class="lede">{t('inbox.lede')}</p>
</section>
<section class="ui-panel ui-stack inbox" aria-label={t('inbox.history')} aria-busy={loading || busy}>
  <div class="ui-toolbar inbox-controls">
    <div class="ui-toolbar"><button class="btn" onclick={onsettings}>{t('inbox.settings')}</button>
    <button class="btn" disabled={!entries.some(n => !n.read)} {@attach pending(() => busy)} onclick={markAll}>{t('inbox.markAll')}</button>
    <button class="btn clear-history" disabled={!entries.length} {@attach pending(() => busy)} onclick={() => { confirmClear = true; focusLater(() => document.querySelector<HTMLElement>('.clear-confirm .keep')); }}>{t('inbox.clear')}</button></div>
    <label><input type="checkbox" class="unread-only" bind:checked={unreadOnly} onchange={() => (page = 0)} /> {t('inbox.unreadOnly')}</label>
    {#if loaded}<span class="history-count">{t('inbox.count', { unread, count: entries.length })}</span>{/if}
  </div>
  {#if confirmClear}
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (Escape backs out of the confirmation.) -->
    <div class="ui-notice ui-toolbar clear-confirm" role="group" aria-labelledby="clear-question"
      onkeydown={(event) => { if (event.key === 'Escape') { event.preventDefault(); event.stopPropagation(); cancelClear(); } }}>
      <span id="clear-question">{t('inbox.clearAsk')}</span>
      <button class="btn bad" {@attach pending(() => busy)} onclick={() => action(async () => { await desktopClearNotifications(); confirmClear = false; focusLater(() => document.querySelector<HTMLElement>('.inbox-controls .btn')); })}>{t('inbox.clearConfirm')}</button>
      <button class="btn keep" {@attach pending(() => busy)} onclick={cancelClear}>{t('inbox.cancel')}</button>
    </div>
  {/if}
  {#if error}<div class="ui-notice" data-tone="bad" role="alert">{error} <button class="btn xs" {@attach pending(() => busy)} onclick={load}>{t('inbox.retry')}</button></div>{/if}
  {#if !loaded}{#if loading}<LoadingRows framed label={t('inbox.loading')} />{/if}
  {:else if !visible.length && !error}<p class="caught-up" tabindex="-1">{t(unreadOnly ? 'inbox.caughtUp' : 'inbox.empty')}</p>
  {:else}
    <ol class="history" bind:this={historyEl}>
      {#each groups as group (group.date.key)}
        <li class="notification-day">
          <div class="day-heading"><h3>{group.date.label}</h3><span>{group.date.date}</span></div>
          <ol>
            {#each group.entries as entry (entry.id)}
              <li><NotificationRow {entry} {now} {busy} onopen={() => open(entry)} onread={() => action(() => desktopReadNotifications(entry.id))} /></li>
            {/each}
          </ol>
        </li>
      {/each}
    </ol>
    <Pager window={win} total={visible.length} label={t('inbox.pages')} target={historyEl} onpage={(p) => (page = p)} />
  {/if}
</section>
<style>
  .inbox { padding: 0; gap: 0; }
  .inbox-controls { padding: var(--s4) var(--inset); border-bottom: 1px solid var(--border); }
  .inbox-controls label { margin-left: auto; }
  .history-count { color: var(--muted); font-size: var(--text-control); }
  ol { list-style: none; padding: 0; margin: 0; }
  .day-heading { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--s2) var(--s3); padding: var(--s3) var(--inset); border-bottom: 1px var(--rule) var(--hairline); }
  .day-heading h3 { margin: 0; font: 500 var(--text-caption)/var(--leading-body) var(--font-ui); text-transform: uppercase; letter-spacing: .12em; }
  .day-heading span { color: var(--muted); font-size: var(--text-caption); }
  .inbox > :is(p, .ui-notice) { margin: var(--s4) var(--inset); }
  label { display: flex; align-items: center; gap: var(--s2); min-height: var(--ctl); }
  @media (max-width: 560px) { .inbox-controls label { margin-left: 0; } }
</style>
