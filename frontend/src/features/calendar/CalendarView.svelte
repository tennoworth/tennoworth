<script lang="ts">
  import { roving } from '../../ui/keyboard-actions';
  // The dated things that move Warframe prices, in three views of one list:
  // Board for "what's next", Month for the familiar grid, Lanes for overlaps.
  import { onMount, setContext, untrack, type Snippet } from 'svelte';
  import { calendarEvents, type CalendarEvent, type EventKind } from '../../domain/calendar-events';
  import { parseAnnouncements } from '../../domain/announcements';
  import type { Market, OwnedRecord } from '../../contracts/data';
  import type { AnnouncementFeed } from '../../contracts/generated/desktop';
  import type { SettingsStore } from '../../contracts/state-store';
  import CalendarBoard from './CalendarBoard.svelte';
  import CalendarMonth from './CalendarMonth.svelte';
  import CalendarLanes from './CalendarLanes.svelte';
  import { t } from '../../i18n/i18n.svelte';
  import LoadingRows from '../../ui/LoadingRows.svelte';
  import { OPEN_ROUTINES, kindLabel, kindsFor } from './kinds';
  import { SAVED_VERSION, savedCalendar, VIEWS, type CalendarViewId } from './saved';

  let { market, owned = null, now, loadAnnouncements, store, surface, heading = 'h2', extra = [], onopenroutines, marketNotice }: {
    market: Market | null;
    owned?: Map<string, OwnedRecord> | null;
    now: number;
    loadAnnouncements?: () => Promise<AnnouncementFeed | null>;
    store?: SettingsStore;
    surface: 'desktop' | 'hosted';
    heading?: 'h2' | 'h3';
    /** Events this surface adds on its own: the desktop's routine resets. */
    extra?: CalendarEvent[];
    onopenroutines?: () => void;
    /** Shown when the market failed to load; the dates that need no market
     *  (notices, routines) still show beneath it. */
    marketNotice?: Snippet;
  } = $props();
  setContext(OPEN_ROUTINES, () => onopenroutines?.());

  const saved = untrack(() => savedCalendar(store, surface));
  let view = $state<CalendarViewId>(saved.view);
  let hidden = $state<EventKind[]>(saved.hidden);
  let feed = $state<AnnouncementFeed | null>(null);
  let feedSettled = $state(untrack(() => !loadAnnouncements));

  function persist() {
    void store?.setSetting('calendar', JSON.stringify(surface === 'desktop' ? { view, hidden, version: SAVED_VERSION } : { view, hidden })).catch(() => { /* The choice still applies until reload. */ });
  }
  function choose(next: CalendarViewId) { view = next; persist(); }
  function toggle(kind: EventKind, on: boolean) {
    hidden = on ? hidden.filter(k => k !== kind) : [...hidden, kind];
    persist();
  }

  onMount(() => {
    let active = true;
    loadAnnouncements?.().then(value => { const parsed = parseAnnouncements(value); if (active && parsed) feed = parsed; })
      // Notices are one source among several; the rest of the calendar stands without them.
      .catch(() => {})
      .finally(() => { if (active) feedSettled = true; });
    return () => { active = false; };
  });

  const all = $derived([...calendarEvents(market, feed, now, owned), ...extra].sort((a, b) => a.from - b.from || a.id.localeCompare(b.id)));
  const kinds = $derived(kindsFor(surface));
  const events = $derived(all.filter(e => !hidden.includes(e.kind)));
  const kindsShown = $derived(kinds.filter(k => !hidden.includes(k)));
</script>

<section class="calendar" aria-labelledby="calendar-title">
  <div class="view-header">
    <svelte:element this={heading} id="calendar-title">{t('cal.title')}</svelte:element>
    <p class="lede">{t(surface === 'desktop' ? 'cal.ledeDesktop' : 'cal.ledeSite')}</p>
    <div class="vh-end">
      <div class="ui-segmented" role="group" aria-label={t('cal.viewChoice')} {@attach roving()}>
        {#each VIEWS as id (id)}<button type="button" aria-pressed={view === id} onclick={() => choose(id)}>{t(`cal.view.${id}`)}</button>{/each}
      </div>
    </div>
  </div>

  <fieldset class="kinds">
    <legend class="sr-only">{t('cal.show')}</legend>
    {#each kinds as kind (kind)}
      <label class="kind" data-kind={kind}><input type="checkbox" checked={!hidden.includes(kind)} onchange={(e) => toggle(kind, e.currentTarget.checked)} />{kindLabel(kind)}</label>
    {/each}
    <span class="hint">{t('cal.dashed')}</span>
  </fieldset>

  {@render marketNotice?.()}
  <!-- Only the notices are awaited: the shell has already waited for a market
       on its way, and the routines need nothing, so this never waits on a
       market that is not coming. -->
  {#if !market && !feed && !feedSettled}
    <LoadingRows framed label={t('cal.loading')} />
  {:else if view === 'board'}
    <CalendarBoard {events} {now} {surface} marketMissing={!market} />
  {:else if view === 'month'}
    <CalendarMonth {events} {now} {surface} />
  {:else}
    <CalendarLanes {events} {now} kinds={kindsShown} {surface} />
  {/if}
</section>

<style>
  .calendar { display: grid; gap: var(--s4); min-width: 0; }
  .kinds { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2); border: 0; margin: 0; padding: 0; min-width: 0; }
  .kind { position: relative; display: inline-flex; align-items: center; gap: var(--s2); min-height: var(--ctl); padding: 0 var(--s3); border: 1px solid var(--border); background: var(--panel); font-size: var(--text-caption); cursor: pointer; user-select: none; -webkit-user-select: none; }
  .kind::before { content: ""; position: absolute; inset: -1px auto -1px -1px; width: 3px; background: var(--k); transform-origin: bottom; }
  .kind:hover { background: var(--hover); border-color: var(--fg); }
  .kind:active { transform: translateY(1px); }
  .kind:has(input:not(:checked)) { background: transparent; border-color: var(--hairline); color: var(--muted); }
  .kind:has(input:not(:checked)):hover { border-color: var(--fg); color: var(--fg); }
  .kind:has(input:not(:checked))::before { transform: scaleY(0); }
  .kind:has(input:focus-visible) { outline: 2px solid var(--accent); outline-offset: 2px; }
  .kind input:focus-visible { outline: 0; }
  @media (forced-colors: none) {
    :global(:root[data-motion]) .kind { transition: background-color 110ms, border-color 110ms, color 110ms; }
    :global(:root[data-motion]) .kind::before { transition: transform 180ms cubic-bezier(0.2, 0.8, 0.2, 1); }
  }
  @media (forced-colors: active) { .kind::before { content: none; } }
  @media (prefers-reduced-motion: reduce) { .kind:active { transform: none; } }
  .hint { color: var(--muted); font-size: var(--text-caption); }
  .sr-only { position: absolute; width: 1px; height: 1px; overflow: hidden; clip: rect(0 0 0 0); white-space: nowrap; }
</style>
