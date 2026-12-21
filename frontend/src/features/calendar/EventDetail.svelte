<script lang="ts">
  import { getContext } from 'svelte';
  import type { CalendarEvent } from '../../domain/calendar-events';
  import { OPEN_ROUTINES } from './kinds';
  import { t } from '../../i18n/i18n.svelte';
  import { utcDay, utcTime, localTime } from './time';
  import { wordsOf } from './wording';

  let { event, surface }: { event: CalendarEvent; surface: 'desktop' | 'hosted' } = $props();
  const openRoutines = getContext<(() => void) | undefined>(OPEN_ROUTINES);
</script>

<div class={['detail', { estimate: event.estimate }]} data-kind={event.kind}>
  <p class="when">
    {#if event.to === null}{utcDay(event.from)}, {utcTime(event.from)} UTC <span>{t('cal.yourTime', { time: localTime(event.from) })}</span>
    {:else}{utcDay(event.from)} {utcTime(event.from)} → {utcDay(event.to)} {utcTime(event.to)} UTC{/if}
  </p>
  <p>{wordsOf(event).detail}</p>
  {#if surface === 'desktop' && event.affects}
    <p class="affects">{event.affects.length ? t('cal.youHoldStop', { count: event.affects.length }) : t('cal.noneHeld')}</p>
  {/if}
  <p class="source">
    <span class="who">{t(`cal.source.${event.source}`)}</span>
    {#if event.sourceUrl}<a href={event.sourceUrl} target="_blank" rel="noopener noreferrer">{t('cal.source')}</a>{/if}
    {#if event.estimate}<span>{t('cal.noAdvice')}</span>{/if}
    {#if event.kind === 'routine' && openRoutines}<button type="button" class="btn xs" onclick={openRoutines}>{t('cal.routine.open')}</button>{/if}
  </p>
</div>

<style>
  .detail { display: grid; gap: var(--s1); font-size: var(--text-control); }
  .detail p { margin: 0; overflow-wrap: anywhere; }
  .when { font-family: var(--font-mono); font-size: var(--text-caption); color: var(--muted); }
  .when span { font-family: var(--font-body); }
  .affects { color: var(--fg); font-weight: 600; }
  .source { display: flex; flex-wrap: wrap; gap: var(--s1) var(--s2); align-items: center; font-size: var(--text-caption); color: var(--muted); }
  .who { font: 600 var(--text-caption)/1 var(--font-ui); letter-spacing: .08em; text-transform: uppercase; color: var(--fg); border: 1px solid var(--border); padding: var(--s1); }
</style>
