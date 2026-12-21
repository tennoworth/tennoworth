<script lang="ts">
  import { busy as pending, focusLater } from '../../ui/keyboard-actions';
  import type { NotificationEntry } from '../../contracts/desktop';
  import { notificationDate, per100Ducats, plat, baroLocation } from '../../ui/format';
  import { announcementSource } from '../../domain/announcements';
  import { formatLocale, t } from '../../i18n/i18n.svelte';
  let { entry, now, busy = false, onopen, onread }: {
    entry: NotificationEntry; now: number; busy?: boolean;
    onopen: () => void; onread: () => void;
  } = $props();

  // Trade and price-watch notifications name another player.
  const PRIVATE = new Set(['trades', 'watches']);
  let date = $derived(notificationDate(entry.created_at, now));
  let content = $derived(entry.content);
  function stamp(raw: string, options: Intl.DateTimeFormatOptions = { dateStyle: 'medium', timeStyle: 'short' }) {
    const parsed = new Date(raw);
    return Number.isFinite(parsed.getTime()) ? parsed.toLocaleString(formatLocale(), options) : t('note.unknown');
  }
</script>

<!-- Trades carry plat and the trade partner, price-watch hits a seller, the
     digest and Baro what the player holds: none of it goes into a report. -->
<article class={['notification-entry', { unread: !entry.read }]} aria-label={entry.title} data-report-private={PRIVATE.has(entry.category) ? '' : undefined}>
  <header class="entry-head">
    <div class="entry-title"><h3>{entry.title}</h3><div class="entry-meta"><span>{t(entry.read ? 'note.read' : 'note.unread')} · {t(`note.cat.${entry.category}`)}</span></div></div>
    <div class="entry-time"><time class="clock" datetime={date.iso}>{date.time}</time><span>{date.label}{date.shortDate ? ` · ${date.shortDate}` : ''}</span></div>
  </header>
  {#if content?.kind === 'announcement'}
    <p class="body">{entry.body}</p>
    <div class="ui-toolbar">
      <span class="evidence">{t(now >= Date.parse(content.ends_at) ? 'note.ended' : 'note.ends')} · {stamp(content.ends_at)}</span>
      {#if announcementSource(content.source_url)}<a href={announcementSource(content.source_url)} target="_blank" rel="noopener noreferrer">{t('note.source')}</a>{/if}
    </div>
  {:else if content?.kind === 'baro'}
    <div class="entry-content">
      <p class="context"><span>{baroLocation(content.location)}</span>{#if content.stock_count !== null}<span>{t('note.stock', { count: content.stock_count })}</span>{/if}<span>{t(now < Date.parse(content.activation) ? 'note.arrives' : 'note.departure')} · {stamp(now < Date.parse(content.activation) ? content.activation : content.expiry, { weekday: 'long', hour: 'numeric', minute: '2-digit' })}</span></p>
      {#if content.stock_count === null}
        <p>{t('note.unverified')}</p>
      {:else if content.value}
        {const value = $derived(content.value)}
        {#if value.best.length}
          <div class="ui-stack best-value">
            <p><strong>{t('note.bestValue')}</strong> · {t(value.prices_stale ? 'note.atStale' : 'note.atSnapshot')}</p>
            <ul class="digest-list">{#each value.best as pick}<li><span>{pick.name}</span><b>{t('note.per100Ducats', { price: per100Ducats(pick.platPerDucat) })}</b></li>{/each}</ul>
            {#if value.more_tradeable > 0}<p class="evidence">{t('note.moreTradeable', { count: value.more_tradeable })}</p>{/if}
            <p class="evidence">{t('note.prices', { time: stamp(value.price_at) })}</p>
            <p class="keeping-note">{t('note.arrivalWarning')}</p>
          </div>
        {/if}
        {#if value.fodder_ducats !== null && value.fodder_items !== null && value.cheap_fodder !== null}
          <dl class="yield-strip">
            <div><dt>{t('note.ducatYield')}</dt><dd>{plat(value.fodder_ducats)}d</dd></div>
            <div><dt>{t('note.ducatCopies')}</dt><dd>{plat(value.fodder_items)}</dd></div>
            <div><dt>{t('note.under4')}</dt><dd>{plat(value.cheap_fodder)}</dd><small>{t(value.prices_stale ? 'note.atStalePrices' : 'note.atSnapshotPrices')}</small></div>
          </dl>
          <p class="keeping-note">{t('note.checkKeep')}</p>
        {:else}<p>{t('note.scanToEstimate')}</p>{/if}
      {/if}
      {#if content.held.length}
        <details class="holding-details"><summary>{t('note.youHold', { count: content.held.length })}</summary><ul class="holding-list">{#each content.held as item}<li>{item}</li>{/each}</ul></details>
      {/if}
      <details class="schedule-details"><summary>{t('note.schedule')}</summary><dl><dt>{t('note.arrival')}</dt><dd>{stamp(content.activation)}</dd><dt>{t('note.departure')}</dt><dd>{stamp(content.expiry)}</dd><dt>{t('note.sourceLabel')}</dt><dd>{content.activation} → {content.expiry}</dd>{#if content.value}<dt>{t('note.pricesLabel')}</dt><dd>{content.value.price_at || t('note.unknown')}</dd>{/if}</dl></details>
    </div>
  {:else if content?.kind === 'digest'}
    <div class="entry-content">
      <ul class="digest-list">{#each content.opportunities as item}<li><span>{item.name} ×{plat(item.quantity)}</span><b>{t('note.each', { price: plat(item.price) })}</b></li>{/each}</ul>
      <p class="keeping-note">{t('note.estimates')}</p>
      <p class="evidence"><span>Inventory · {stamp(content.inventory_at)}</span><span>Prices · {stamp(content.price_at)}</span></p>
      <details class="schedule-details"><summary>{t('note.timestamps')}</summary><dl><dt>{t('note.inventory')}</dt><dd>{content.inventory_at || t('note.unknown')}</dd><dt>{t('note.pricesLabel')}</dt><dd>{content.price_at || t('note.unknown')}</dd></dl></details>
    </div>
  {:else}<p class="body">{entry.body}</p>{/if}
  {#if entry.delivery === 'failed'}<p class="ui-notice" data-tone="bad">{t('note.popupFailed')}</p>{/if}
  {#if entry.delivery === 'pending'}<p class="evidence">{t('note.popupPending')}</p>{/if}
  <div class="ui-toolbar entry-actions">
    <button class="btn" {@attach pending(() => busy)} onclick={onopen}>{t(`note.go.${entry.target}`)}</button>
    {#if !entry.read}<button class="btn ghost" {@attach pending(() => busy)} onclick={() => {
      // The button goes once the entry is read; its row's open action keeps focus.
      const row = document.activeElement?.closest('li');
      onread();
      focusLater(() => row?.querySelector<HTMLElement>('.btn'));
    }}>{t('note.markRead')}</button>{/if}
  </div>
</article>

<style>
  h3, p { margin: 0; }
  .body { white-space: pre-wrap; overflow-wrap: anywhere; line-height: var(--leading-body); }
  .entry-head { display: grid; grid-template-columns: minmax(0, 1fr) auto; align-items: start; gap: var(--s2) var(--s5); }
  .entry-title h3 { font: 600 var(--text-section)/var(--leading-body) var(--font-ui); overflow-wrap: anywhere; }
  .entry-meta { color: var(--muted); font-size: var(--text-caption); }
  .entry-time { text-align: right; color: var(--muted); font-size: var(--text-caption); display: flex; flex-direction: column; gap: var(--s1); }
  .clock { color: var(--fg); font-family: var(--font-mono); font-variant-numeric: tabular-nums; white-space: nowrap; }
  .entry-content { display: flex; flex-direction: column; gap: var(--s2); }
  .entry-content p { line-height: var(--leading-body); }
  .context, .evidence, .keeping-note { color: var(--muted); font-size: var(--text-control); }
  .context, .evidence { display: flex; flex-wrap: wrap; gap: var(--s1) var(--s3); }
  .context span + span { padding-left: var(--s3); border-left: 1px var(--rule) var(--rule-ink); }
  .best-value { gap: var(--s2); }
  .yield-strip { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); border-block: 1px var(--rule) var(--rule-ink); margin: 0; }
  .yield-strip > div { padding: var(--s3) var(--s4); min-width: 0; }
  .yield-strip > div:first-child { padding-left: 0; }
  .yield-strip > div + div { border-left: 1px var(--rule) var(--rule-ink); }
  .yield-strip dt { color: var(--muted); font: 500 var(--text-caption)/var(--leading-body) var(--font-ui); letter-spacing: .08em; text-transform: uppercase; margin-bottom: var(--s1); }
  .yield-strip dd { margin: 0; font: 500 var(--text-metric)/var(--leading-body) var(--font-mono); }
  .yield-strip small { display: block; font: 400 var(--text-caption)/var(--leading-body) var(--font-body); color: var(--muted); }
  .holding-details, .schedule-details { font-size: var(--text-control); }
  summary { min-height: var(--ctl); display: flex; align-items: center; width: fit-content; }
  .holding-list { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: var(--s2) var(--s4); padding: var(--s2) 0 var(--s2) var(--s5); margin: 0; }
  .holding-list li { overflow-wrap: anywhere; }
  .schedule-details dl { display: grid; grid-template-columns: max-content minmax(0, 1fr); gap: var(--s1) var(--s3); margin: var(--s2) 0; }
  .schedule-details dt { color: var(--muted); }
  .schedule-details dd { margin: 0; overflow-wrap: anywhere; }
  .entry-actions { margin-top: var(--s1); }
  .digest-list { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--s1) var(--s5); list-style: none; padding: 0; margin: 0; }
  .digest-list li { display: flex; justify-content: space-between; gap: var(--s3); min-width: 0; }
  .digest-list b { font-weight: 400; font-family: var(--font-mono); white-space: nowrap; font-size: var(--text-control); }
  @media (max-width: 900px) { .holding-list { grid-template-columns: repeat(2, minmax(0, 1fr)); } }
  @media (max-width: 560px) {
    .entry-head { grid-template-columns: minmax(0, 1fr); }
    .entry-time { flex-direction: row; text-align: left; align-items: center; gap: var(--s3); flex-wrap: wrap; }
    .yield-strip { grid-template-columns: minmax(0, 1fr); }
    .yield-strip > div { padding: var(--s2) 0; display: grid; grid-template-columns: minmax(0, 1fr) auto; gap: var(--s1) var(--s3); align-items: baseline; }
    .yield-strip > div + div { border-left: 0; border-top: 1px var(--rule) var(--hairline); }
    .yield-strip dt { margin: 0; }
    .yield-strip small { grid-column: 1 / -1; }
    .holding-list, .digest-list { grid-template-columns: minmax(0, 1fr); }
  }
</style>
