<script lang="ts">
  // Dated price shocks, soonest first. An unvaulting is the most expensive
  // surprise in prime trading and it is announced days ahead in worldState.
  // Rows that touch something the user holds are marked; rows whose reach we
  // cannot determine say so rather than reading as "this doesn't affect you".
  import { buildCalendar, type CalendarItem } from '../../domain/calendar-feed';
  import { glyphFor } from '../../ui/glyphs';
  import type { Market, OwnedRecord } from '../../contracts/data';
  import Glyph from '../../ui/Glyph.svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { feedWords } from './wording';

  let {
    market,
    owned = null,
    now = Date.now(),
  }: {
    market: Market | null;
    owned?: Map<string, OwnedRecord> | null;
    /** Injectable so the row rendering is testable and stable. */
    now?: number;
  } = $props();

  let items = $derived(buildCalendar(market, owned, now));

  const GLYPH: Record<CalendarItem['kind'], Parameters<typeof glyphFor>[0]> = {
    baro: 'ducat',
    vault: 'relic',
    deal: 'credit',
    event: 'unknown',
  };

  /** "in 3d", "in 4h", "18h left" - relative, because every one of these is a
   *  deadline and an absolute date makes the reader do the arithmetic. */
  function when(item: CalendarItem): string {
    const start = Date.parse(item.at);
    if (start > now) {
      const h = Math.round((start - now) / 3_600_000);
      return h >= 24 ? t('feed.inDays', { n: Math.round(h / 24) }) : t('feed.inHours', { n: h });
    }
    const end = item.until ? Date.parse(item.until) : start;
    const h = Math.max(0, Math.round((end - now) / 3_600_000));
    return h >= 24 ? t('feed.daysLeft', { n: Math.round(h / 24) }) : t('feed.hoursLeft', { n: h });
  }
</script>

{#if items.length}
  <section class="wrap tw cal">
    <div class="rail"><h3>{t('feed.title')}</h3></div>
    <div class="calendar-body">
    <ul>
      {#each items as item (item.id ?? item.kind + item.at + JSON.stringify(item.text))}
        {const words = $derived(feedWords(item.text))}
        <li class={{ hot: item.affects.length > 0 && (item.affectsKnown || item.reach === 'partial-hits') }}>
          <span class="when">{when(item)}</span>
          <span class="what">
            <Glyph name={glyphFor(GLYPH[item.kind])} />
            {words.title}
            {#if words.detail}<span class="detail">· {words.detail}</span>{/if}
          </span>
          <span class="hits">
            {#if item.kind === 'event' && item.reach === 'scan'}
              {t('feed.scan')}
            {:else if item.kind === 'event' && item.reach === 'partial-hits'}
              {t('feed.atLeast', { count: item.affects.length })}
            {:else if item.kind === 'event' && item.reach === 'hits'}
              {t('feed.affects', { count: item.affects.length })}
            {:else if item.kind === 'event' && item.reach === 'none'}
              {t('feed.none')}
            {:else if item.kind === 'event' && item.reach === 'unknown'}
              <span class="unknown" title={t('feed.reachRewards')}>{t('feed.reachUnknown')}</span>
            {:else if item.affectsKnown && item.affects.length}
              {t('feed.affects', { count: item.affects.length })}
            {:else if !item.affectsKnown}
              <span class="unknown" title={t('feed.reachInventory')}>{t('feed.reachUnknown')}</span>
            {/if}
            {#if item.stale}<span class="stale"> · {item.dataAgeDays === undefined ? t('feed.ageUnknown') : t('feed.ageDays', { n: item.dataAgeDays })}</span>{/if}
          </span>
        </li>
      {/each}
    </ul>
    </div>
  </section>
{/if}

<style>
  .cal {
    display: flex;
    flex-direction: column;
    gap: var(--s2);
  }
  h3 {
    margin: 0;
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
    display: flex;
    flex-direction: column;
  }
  li {
    display: flex;
    gap: var(--s3);
    align-items: baseline;
    padding: var(--s1) 0;
    border-bottom: 1px solid var(--hairline);
    font-size: var(--text-body);
  }
  li:last-child {
    border-bottom: 0;
  }
  li.hot .what {
    color: var(--fg);
  }
  .when {
    min-width: 5rem;
    color: var(--muted);
    font-variant-numeric: tabular-nums;
    white-space: nowrap;
  }
  .what {
    flex: 1 1 auto;
    display: flex;
    align-items: baseline;
    gap: var(--s1);
    color: var(--muted);
  }
  .what > :global(svg) {
    align-self: center;
  }
  .detail,
  .hits {
    color: var(--muted);
    font-size: var(--text-caption);
  }
  li.hot .hits {
    color: var(--fg);
  }
  .unknown {
    cursor: help;
  }
  .stale {
    color: var(--warn);
  }
  @media (max-width: 42rem) {
    li {
      display: grid;
      grid-template-columns: 4.5rem minmax(0, 1fr);
      column-gap: var(--s2);
    }
    .what {
      min-width: 0;
      flex-wrap: wrap;
    }
    .hits {
      grid-column: 2;
    }
  }
  .calendar-body { padding: var(--s4) var(--inset); }
  .cal { gap: 0; }
</style>
