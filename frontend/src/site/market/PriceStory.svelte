<script lang="ts">
  import type { Market } from '../../contracts/data';
  import type { SellBoard } from '../../contracts/generated/domain';
  import { yearViews, type History } from '../../domain/history';
  import { itemPath, pilotItems } from '../../features/market/pages';
  import { formatLocale } from '../../i18n/i18n.svelte';
  import { plat, wfmItemUrl } from '../../ui/format';
  import SlowToSell, { slowWhy } from '../../ui/SlowToSell.svelte';
  import { slowToSell } from '../../domain/slow-to-sell';
  import { hasSparkline } from '../../ui/sparkline';
  import PriceChart from './PriceChart.svelte';
  import { answerText, money, partsSale, type DeskRow } from './desk';

  let { market, board, age, row, history, span, onspan }: {
    market: Market;
    board: SellBoard | null;
    /** How old the prices are, said beside the advice once they are stale. */
    age: string | null;
    row: DeskRow;
    /** Null until the year is asked for; `failed` when it could not be read. */
    history: History | 'loading' | 'failed' | null;
    span: 'week' | 'year';
    onspan: (span: 'week' | 'year') => void;
  } = $props();

  // A snapshot without the board has no advice to give, which is not the same
  // as advice to do nothing.
  const answer = $derived(board ? answerText(board.answers[row.slug], row) : null);
  const parts = $derived(partsSale(market, row));
  const year = $derived.by(() => {
    if (span !== 'year' || !history || typeof history === 'string') return null;
    const series = history.items[row.slug];
    const view = series && yearViews([series])[0];
    return view?.stats && hasSparkline(view.weekly) ? view.weekly : null;
  });
  const week = $derived(hasSparkline(row.medians_7d) ? row.medians_7d! : null);
  const at = (n: number) => `${Math.max(0, Math.min(100, (n - row.low90!) / (row.high90! - row.low90!) * 100))}%`;
  const change = $derived(row.deltaPct != null && Math.abs(row.deltaPct) >= 1 ? `${row.deltaPct > 0 ? '▲' : '▼'}${Math.abs(row.deltaPct).toFixed(0)}%` : null);
</script>

<div class="story">
  <h3>{row.name}{#if row.vault === 'vaulted'}{' '}<span class="tag vaulted">vaulted</span>{:else if row.vault === 'vaulting-soon'}{' '}<span class="tag soon">soon</span>{/if}</h3>
  <p class="now"><strong>{money(row.price)}</strong>{#if row.price != null}<span>likely sale price</span>{/if}</p>
  {#if row.latest != null && row.median90 != null}<p class="parts">{#if change}Sold for {money(row.latest)} lately, usually {money(row.median90)}{' · '}{change}{:else}Usually sells for {money(row.median90)}{/if}</p>{/if}
  {#if slowToSell(row.vol)}<p class="parts"><SlowToSell volume={row.vol} tag />{' '}{slowWhy(row.vol)}</p>{/if}
  {#if answer}<p class={['answer', answer.act]}><strong>{answer.head}</strong> {answer.why}{#if age}{' '}<span class="age">From prices {age}.</span>{/if}</p>{/if}
  {#if row.maxed}<p class="parts">All of this is for an unranked copy.{#if row.maxed.price != null}{' '}At rank {row.maxed.rank} a copy would likely sell for <b>{money(row.maxed.price)}</b>.{/if}</p>{/if}

  {#if week || span === 'year'}
    <div class="chart">
      <div class="ui-segmented" role="group" aria-label="Chart range">
        <button type="button" aria-pressed={span === 'week'} onclick={() => onspan('week')}>7 days</button>
        <button type="button" aria-pressed={span === 'year'} onclick={() => onspan('year')}>1 year</button>
      </div>
      {#key `${row.slug} ${span}`}
        {#if span === 'week' && week}
          <PriceChart series={week} baseline={row.median90} label="Daily medians of the last {week.length} days it traded, oldest first: {week.map(money).join(', ')}. The dotted line is the 90-day median." from="{week.length} traded days ago" to="latest" />
        {:else if year}
          <PriceChart series={year} baseline={row.median90} label="Weekly medians over the last year, from {money(Math.min(...year))} to {money(Math.max(...year))}. The dotted line is the 90-day median." from="a year ago" to="latest" />
        {:else}
          <p class="quiet" role="status">{history === 'loading' ? 'Loading the last year…' : history === 'failed' ? 'The year of prices is unavailable right now.' : 'Too few trades in the last year to draw.'}</p>
        {/if}
      {/key}
    </div>
  {/if}

  {#if row.low90 != null && row.high90 != null && row.latest != null}
    <div class="range" role="img" aria-label="Over 90 days it has sold between {money(row.low90)} and {money(row.high90)}. Its latest daily median is {money(row.latest)}.">
      <span class="cap">Last 90 days, low to high</span>
      <span class="bar">{#if row.median90 != null}<i class="usual" style:left={at(row.median90)}></i>{/if}<i class="here" style:left={at(row.latest)}></i></span>
      <span class="ends"><span>{money(row.low90)}</span><span>{money(row.high90)}</span></span>
    </div>
  {/if}

  <dl>
    <div><dt>Lowest ask</dt><dd>{row.lowSell > 0 ? money(row.lowSell) : '-'}</dd></div>
    <div><dt>Best offer</dt><dd>{row.topBuy > 0 ? money(row.topBuy) : '-'}</dd></div>
    <div><dt>Traded 48h</dt><dd>{row.vol.toLocaleString(formatLocale())}</dd></div>
    <div><dt>Ducats</dt><dd>{row.ducats ?? '-'}</dd></div>
  </dl>

  {#if parts}
    <p class="parts">Sold as separate parts: <b>{money(parts.total)}</b> over {parts.sales} sales{#if parts.total !== row.price}, {plat(Math.abs(parts.total - row.price!))}p {parts.total > row.price! ? 'more' : 'less'} than the set{/if}.</p>
  {/if}
  <p class="go">
    <a class="btn primary lg" href={wfmItemUrl(row.slug)} target="_blank" rel="noopener noreferrer">Check live offers on warframe.market</a>
    {#if pilotItems.includes(row.slug)}<a href={itemPath(row.slug)}>Full price page</a>{/if}
  </p>
</div>

<style>
  .story { display: flex; flex-direction: column; gap: var(--s3); min-width: 0; padding: var(--s4) var(--s5) var(--s5); font-family: var(--font-body); white-space: normal; text-align: left; }
  h3 { margin: 0; font: 600 var(--text-heading)/1.3 var(--font-body); letter-spacing: 0; text-transform: none; color: var(--fg); overflow-wrap: anywhere; }
  p { margin: 0; }
  .now { display: flex; flex-wrap: wrap; align-items: baseline; gap: var(--s1) var(--s3); color: var(--muted); }
  .now strong { font: 600 var(--text-metric-lg)/1.1 var(--font-mono); color: var(--fg); }
  .answer { padding: 2px 0 2px var(--s3); border-left: 3px solid var(--border); line-height: 1.45; color: var(--fg); }
  .answer.sell, .answer.wait { border-left-color: var(--fg); }
  .answer .age { color: var(--warn); }
  .answer.sell strong { color: var(--good); }
  .chart { display: flex; flex-direction: column; gap: var(--s3); min-height: 11rem; }
  .chart .ui-segmented { align-self: flex-start; }
  .quiet { color: var(--muted); }
  .range { display: block; font-size: var(--text-caption); line-height: 1rem; color: var(--muted); }
  .range .cap, .range .bar, .range .ends { display: flex; justify-content: space-between; }
  .range .bar { position: relative; height: 0.5rem; margin: var(--s2) 0; border: 1px solid var(--border); background: var(--panel-2); }
  .range i { position: absolute; }
  .range .usual { top: -3px; bottom: -3px; width: 1px; background: var(--muted); }
  .range .here { top: -5px; bottom: -5px; width: 4px; margin-left: -2px; background: var(--fg); }
  .range .ends, dd { font-family: var(--font-mono); }
  dl { display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); margin: 0; border: 1px solid var(--hairline); }
  dl div { padding: var(--s2) var(--s3); border-right: 1px solid var(--hairline); min-width: 0; }
  dl div:last-child { border-right: 0; }
  dt { font: 500 var(--text-caption)/1rem var(--font-ui); color: var(--muted); }
  dd { margin: 0; font-weight: 600; color: var(--fg); }
  .parts { color: var(--muted); line-height: 1.45; }
  .parts b { font-family: var(--font-mono); color: var(--fg); }
  .go { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2) var(--s4); }
  .go .btn { white-space: normal; height: auto; min-height: var(--ctl-lg); }
  @media (max-width: 48rem) {
    .story { padding: var(--s3) var(--inset) var(--s4); }
    dl { grid-template-columns: 1fr 1fr; }
    dl div:nth-child(2) { border-right: 0; }
    dl div:nth-child(-n + 2) { border-bottom: 1px solid var(--hairline); }
  }
</style>
