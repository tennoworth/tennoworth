<script lang="ts">
  import type { Market } from '../../contracts/data';
  import { calendarEvents, eventKey } from '../../domain/calendar-events';
  import { utcDay } from '../../features/calendar/time';
  import { wordsOf } from '../../features/calendar/wording';

  let { market, now }: { market: Market; now: number } = $props();
  // Only the dates that move prices: Baro's confirmed visit, Prime Resurgence
  // and vaultings. His later visits are projections two weeks apart that would
  // fill the list; the full calendar has them and the missions.
  const next = $derived(calendarEvents(market, null, now)
    .filter(event => (event.kind === 'baro' ? !event.estimate : event.kind === 'resurgence' || event.kind === 'vault') && eventKey(event, now) > now)
    .sort((a, b) => eventKey(a, now) - eventKey(b, now))
    .slice(0, 3));
</script>

<section class="wrap tw" aria-labelledby="coming-title">
  <div class="rail"><h2 id="coming-title">Coming up</h2></div>
  {#if next.length}
    <ul>
      {#each next as event (event.id)}
        {const ends = $derived(event.from <= now)}
        <li>
          <time datetime={new Date(eventKey(event, now)).toISOString()}>{utcDay(eventKey(event, now))}</time>
          <div><b>{wordsOf(event).title}</b>{#if ends}{' '}<span class="tag">ends</span>{/if}{#if event.estimate}{' '}<span class="tag">estimate</span>{/if}<small>{wordsOf(event).detail}</small></div>
        </li>
      {/each}
    </ul>
  {:else}<p>Nothing dated in this snapshot.</p>{/if}
  <div class="line"><a href="#calendar">See the full calendar</a></div>
</section>

<style>
  section { display: flex; flex-direction: column; }
  ul { list-style: none; margin: 0; padding: 0; }
  li { display: grid; grid-template-columns: 6.5rem minmax(0, 1fr); gap: var(--s3); padding: var(--s3) var(--inset); font: 400 var(--text-body)/1.4 var(--font-body); }
  li + li { border-top: 1px var(--rule) var(--hairline); }
  time { font: 600 var(--text-control)/1.6 var(--font-mono); }
  b { font-weight: 500; }
  b:has(+ .tag) { margin-inline-end: var(--s2); }
  .tag { margin-inline-start: 0; }
  .tag + .tag { margin-inline-start: var(--s2); }
  small { display: block; font-size: var(--text-control); color: var(--muted); overflow-wrap: anywhere; }
  p { margin: 0; padding: var(--s3) var(--inset); color: var(--muted); }
  .line { margin-top: auto; }
</style>
