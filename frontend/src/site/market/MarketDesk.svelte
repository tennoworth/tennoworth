<script lang="ts">
  import { onDestroy, tick } from 'svelte';
  import { fromAction } from 'svelte/attachments';
  import { MediaQuery } from 'svelte/reactivity';
  import type { Market } from '../../contracts/data';
  import type { History } from '../../domain/history';
  import { baroStockList, boardRows, searchMatches, topMovers, vaultedTop, type BrowseIndex, type BrowseRow } from '../../domain/market-browse';
  import { stockIsCurrent } from '../../domain/baro-board';
  import { formatLocale } from '../../i18n/i18n.svelte';
  import { ago, marketFreshness, per100Ducats, plat } from '../../ui/format';
  import { keyboard, searchShortcut, tableNavigation } from '../../ui/keyboard.svelte';
  import Pager from '../../ui/Pager.svelte';
  import { pageWindow } from '../../ui/paging';
  import { shimmer, type ShimmerMode } from '../../ui/shimmer';
  import Sparkline from '../../ui/Sparkline.svelte';
  import { hasSparkline } from '../../ui/sparkline';
  import { fitTable } from '../../ui/table-fit';
  import PriceStory from './PriceStory.svelte';
  import { answerText, currentBoard, deskRow, money, type DeskRow } from './desk';

  let { market, index, now, loadHistory }: { market: Market; index: BrowseIndex; now: number; loadHistory: () => Promise<History | null> } = $props();

  // `?q=` holds the search, so Back from an item page restores it. Safari
  // throws past 100 replaceState calls in 10 seconds, hence the delay.
  let query = $state(new URLSearchParams(location.search).get('q') ?? '');
  let urlTimer: ReturnType<typeof setTimeout> | undefined;
  function writeQueryUrl(): void {
    clearTimeout(urlTimer);
    urlTimer = undefined;
    const url = new URL(location.href);
    const next = query.trim() ? query : null;
    if (url.searchParams.get('q') === next) return;
    if (next === null) url.searchParams.delete('q'); else url.searchParams.set('q', next);
    history.replaceState(history.state, '', url);
  }
  onDestroy(() => clearTimeout(urlTimer));

  const TOP = 14;
  const PAGE = 50;
  const LISTS = {
    sell: { title: 'Sell now', about: 'What the app would tell an owner to sell today: 20p or more, at least 100 trades in 48 hours, most platinum traded first.' },
    wait: { title: 'Better to wait', about: 'Low for now, or usually worth more later. Sell these only if you need the platinum today.' },
    rising: { title: 'Rising', about: 'Furthest above their 90-day median, with 20 or more trades in 48 hours.' },
    falling: { title: 'Falling', about: 'Furthest below their 90-day median, with 20 or more trades in 48 hours.' },
    vaulted: { title: 'Vaulted', about: 'No longer drop, so supply is capped. Most valuable first.' },
    baro: { title: 'Baro’s stock', about: 'Best platinum per ducat first.' },
  } as const;
  type List = keyof typeof LISTS;

  const board = $derived(currentBoard(market, now));
  const age = $derived(marketFreshness(market.updated_at, now) === 'stale' ? ago(market.updated_at, now) : null);
  const movers = $derived(topMovers(market, index, { minVol: 20, minPrice: 10, limit: TOP }));
  // What Baro charges, and the ratio from the price the row shows.
  const charges = $derived(new Map(baroStockList(market).flatMap(s => s.slug && s.ducats ? [[s.slug, s.ducats] as const] : [])));
  const perDucat = (row: BrowseRow) => (deskRow(market, row).price ?? 0) / charges.get(row.slug)!;
  const baroRows = $derived(boardRows(market, index, [...charges.keys()]).filter(row => perDucat(row) > 0).sort((a, b) => perDucat(b) - perDucat(a)));
  const lists = $derived.by((): Record<List, BrowseRow[]> => ({
    sell: boardRows(market, index, board?.sell_now ?? []),
    wait: boardRows(market, index, board?.wait ?? []),
    rising: movers.risers,
    falling: movers.fallers,
    vaulted: vaultedTop(market, index, TOP),
    baro: baroRows,
  }));
  const tabs = $derived((Object.keys(LISTS) as List[]).filter(id => lists[id].length));
  let picked = $state<List>('sell');
  const tab = $derived(tabs.includes(picked) ? picked : tabs[0]);

  const searching = $derived(!!query.trim());
  let all = $state(false);
  let page = $state(0);
  const search = $derived(all ? searchMatches(market, index, query, PAGE, page * PAGE) : searchMatches(market, index, query, TOP));
  const total = $derived(searching ? search.total : tab ? lists[tab].length : 0);
  const rows = $derived((searching ? search.rows : tab ? lists[tab].slice(0, all ? undefined : TOP) : []).map(row => deskRow(market, row)));
  const baro = $derived(!searching && tab === 'baro');
  const pastStock = $derived(!stockIsCurrent(market.baro?.inventory_for, market.baro?.activation));
  const caption = $derived(searching ? 'Search results' : tab ? LISTS[tab].title : 'Prices');

  // On a phone the story opens under its row, so nothing is open until a tap.
  const phone = new MediaQuery('(max-width: 48rem)');
  let chosen = $state<string | null>(null);
  const open = $derived(rows.find(row => row.slug === chosen) ?? (phone.current ? undefined : rows[0]));
  // Closing a story above the tapped row must not carry the row off the screen.
  async function toggle(slug: string): Promise<void> {
    const row = table?.querySelector(`tr.item[data-report-item="${CSS.escape(slug)}"]`);
    const top = row?.getBoundingClientRect().top ?? 0;
    chosen = phone.current && chosen === slug ? null : slug;
    if (!phone.current || !row) return;
    await tick();
    scrollBy({ top: row.getBoundingClientRect().top - top, behavior: 'instant' });
  }

  function choose(list: List): void {
    picked = list;
    query = '';
    all = false;
    chosen = null;
    writeQueryUrl();
  }
  function onTabKey(event: KeyboardEvent): void {
    const at = tabs.indexOf(tab!);
    const next = { ArrowRight: (at + 1) % tabs.length, ArrowLeft: (at - 1 + tabs.length) % tabs.length, Home: 0, End: tabs.length - 1 }[event.key];
    if (next === undefined) return;
    event.preventDefault();
    choose(tabs[next]!);
    document.getElementById(`desk-tab-${tabs[next]}`)?.focus();
  }

  let focused = $state(false);
  const sweep = $derived<ShimmerMode>(focused && !searching ? 'live' : 'idle');
  let table = $state<HTMLElement>();
  function onSearchKey(event: KeyboardEvent): void {
    if (event.key !== 'Enter' || event.isComposing || !searching || !rows.length) return;
    event.preventDefault();
    chosen = rows[0]!.slug;
    void tick().then(() => table?.querySelector<HTMLElement>('.pick')?.focus());
  }

  // The whole row is the target for a pointer; the name's button is the one
  // control a keyboard and a screen reader meet.
  const rowClicks = fromAction((node: HTMLElement) => {
    const click = (event: MouseEvent) => {
      const target = event.target as Element;
      const slug = target.closest<HTMLElement>('tr.item')?.dataset.reportItem;
      if (slug && !target.closest('a, button') && !getSelection()?.toString()) void toggle(slug);
    };
    const key = (event: KeyboardEvent) => {
      const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
      const picks = [...node.querySelectorAll<HTMLElement>('.pick')];
      const at = picks.indexOf(event.target as HTMLElement);
      const next = step && at >= 0 ? picks[at + step] : undefined;
      if (!next) return;
      event.preventDefault();
      next.focus();
      if (!phone.current) chosen = next.closest<HTMLElement>('tr')!.dataset.reportItem!;
    };
    node.addEventListener('click', click);
    node.addEventListener('keydown', key);
    return { destroy: () => { node.removeEventListener('click', click); node.removeEventListener('keydown', key); } };
  });

  let span = $state<'week' | 'year'>('week');
  let yearly = $state.raw<History | 'loading' | 'failed' | null>(null);
  async function setSpan(next: 'week' | 'year'): Promise<void> {
    span = next;
    if (next !== 'year' || (yearly && yearly !== 'failed')) return;
    yearly = 'loading';
    yearly = await loadHistory().catch(() => null) ?? 'failed';
  }
</script>

{#snippet story(row: DeskRow)}<PriceStory {market} {board} {age} {row} history={yearly} {span} onspan={setSpan} />{/snippet}

<div class="desk" data-testid="market-desk">
  <div class="find shimmer-field" {@attach shimmer(() => ({ mode: sweep, sparks: true }))}>
    <svg viewBox="0 0 20 20" aria-hidden="true"><circle cx="8.5" cy="8.5" r="5.5" /><path d="m13 13 5 5" /></svg>
    <input
      id="item-search"
      type="text"
      enterkeyhint="search"
      placeholder="Check the price of any item"
      aria-label="Search items"
      autocomplete="off"
      bind:value={query}
      oninput={() => { all = false; page = 0; chosen = null; clearTimeout(urlTimer); urlTimer = setTimeout(writeQueryUrl, 250); }}
      onkeydown={onSearchKey}
      onfocus={() => (focused = true)}
      onblur={() => { focused = false; if (urlTimer) writeQueryUrl(); }}
      {@attach searchShortcut()}
    />
    {#if keyboard.enabled}<kbd aria-hidden="true">{keyboard.search}</kbd>{/if}
  </div>

  <section class="wrap tw board" aria-label="Market prices">
    <div class="tabs" role="tablist" aria-label="Price lists" tabindex="-1" onkeydown={onTabKey}>
      {#each tabs as id (id)}
        <button type="button" role="tab" id="desk-tab-{id}" aria-controls="desk-panel" aria-selected={!searching && tab === id} tabindex={tab === id ? 0 : -1} onclick={() => choose(id)}>{LISTS[id].title}</button>
      {/each}
    </div>
    <div class="split" id="desk-panel" role="tabpanel" aria-label={caption}>
      <div class="list" {@attach rowClicks}>
        {#if rows.length}
          {#key caption}
          <div class="scroll" {@attach fitTable} {@attach tableNavigation(() => `${caption} table`)}>
            <table class="tw" bind:this={table}>
              <thead><tr>
                <th class="l">{searching ? `Item · ${rows.length < total ? `${rows.length} of ` : ''}${total} ${total === 1 ? 'match' : 'matches'}` : 'Item'}</th>
                <th title="Median of the latest day it traded">Price</th>
                {#if baro}<th title="Platinum for every 100 ducats spent">p per 100 d</th>{:else}<th title="Against the 90-day median">vs usual</th>{/if}
                <th data-drop="1" title="Daily medians. The dotted line is the 90-day median">7 days</th>
                {#if baro}<th title="What Baro charges">Ducats</th>{:else}<th data-drop="2" title="Trades completed in the last 48 hours">Traded 48h</th>{/if}
              </tr></thead>
              <tbody>
                {#each rows as row (row.slug)}
                  {const on = $derived(open?.slug === row.slug)}
                  <tr class={['item', { on }]} data-report-item={row.slug} data-report-name={row.name}>
                    <td class="l"><button type="button" class="pick" aria-expanded={phone.current ? on : undefined} aria-current={!phone.current && on ? 'true' : undefined} onclick={() => toggle(row.slug)}>{row.name}</button>{#if row.vault === 'vaulted' && tab !== 'vaulted'}{' '}<span class="tag vaulted">vaulted</span>{:else if row.vault === 'vaulting-soon'}{' '}<span class="tag soon">soon</span>{/if}{#if row.maxed}{' '}<span class="tag">unranked</span>{/if}</td>
                    <td class="price">{plat(row.price)}{#if row.price != null}<span class="unit">p</span>{/if}{#if row.quiet && row.price != null}<span title="90-day median: no trade in the last 48 hours" aria-label="90-day median: no trade in the last 48 hours" role="note">*</span>{/if}</td>
                    <td>{#if baro}{per100Ducats(perDucat(row))}{:else if row.deltaPct != null && Math.abs(row.deltaPct) >= 1}{row.deltaPct > 0 ? '▲' : '▼'}{Math.abs(row.deltaPct).toFixed(0)}%{:else}·{/if}</td>
                    <td>{#if hasSparkline(row.medians_7d)}<Sparkline series={row.medians_7d} baseline={row.median90} />{:else}-{/if}</td>
                    <td>{baro ? charges.get(row.slug) : row.vol.toLocaleString(formatLocale())}</td>
                  </tr>
                  {#if phone.current && on}<tr class="under"><td colspan="5">{@render story(row)}</td></tr>{/if}
                {/each}
              </tbody>
            </table>
          </div>
          {/key}
          {#if rows.some(row => row.quiet)}<div class="line"><span class="exp">* 90-day median: no trade in the last 48 hours</span></div>{/if}
          {#if searching && all}<Pager window={pageWindow(total, page, PAGE)} {total} label="Search result pages" target={table} onpage={(next) => (page = next)} />{/if}
          <div class="line">
            {#if !searching && tab}<span class="exp">{baro && pastStock ? 'Stock from his last visit. ' : ''}{LISTS[tab].about}</span>{/if}
            {#if total > TOP}<button type="button" class="btn xs" aria-expanded={all} onclick={() => { all = !all; page = 0; }}>{all ? `Show top ${TOP}` : `Show all ${total}`}</button>{/if}
          </div>
        {:else}
          <div class="line"><span class="exp">{searching ? `No tradeable item matches “${query.trim()}”. Check the spelling, or try part of the name.` : 'This snapshot has no price lists.'}</span></div>
        {/if}
      </div>
      {#if !phone.current && open}<section class="side" aria-label="Price story">{@render story(open)}</section>{/if}
      <p class="sr-only" role="status">{!phone.current && open && open.slug === chosen ? `${open.name}, ${money(open.price)}. ${board ? answerText(board.answers[open.slug], open).head : ''}` : ''}</p>
    </div>
  </section>
</div>

<style>
  .desk { display: flex; flex-direction: column; gap: var(--s4); min-width: 0; }
  .find { display: flex; align-items: center; gap: var(--s3); min-height: 3.25rem; padding: 0 var(--s4); border: 1px solid var(--fg); background: var(--panel); box-shadow: 6px 6px 0 var(--shadow-offset); }
  .find:focus-within { outline: 2px solid var(--fg); outline-offset: 2px; }
  .find svg { flex: none; width: 1.25rem; height: 1.25rem; fill: none; stroke: var(--muted); stroke-width: 2; }
  .find input[type='text']#item-search { flex: 1; min-width: 0; height: 3rem; border: 0; outline: 0; background: transparent; color: var(--fg); font: 400 var(--text-heading)/1.5 var(--font-body); appearance: none; }
  .find input::placeholder { color: var(--muted); opacity: 1; }
  .find kbd { padding: 0 var(--s2); border: 1px solid var(--border); font: 600 var(--text-caption)/1.375rem var(--font-mono); color: var(--muted); }
  @media (pointer: coarse) { .find kbd { display: none; } }

  .tabs { display: flex; overflow-x: auto; scrollbar-width: none; border-bottom: 1px solid var(--border); background: var(--panel-2); }
  .tabs > button { flex: none; min-height: var(--ctl-lg); padding: 0 var(--inset); border: 0; border-right: 1px solid var(--hairline); background: transparent; color: var(--muted); font: 500 var(--text-control)/1 var(--font-ui); white-space: nowrap; cursor: pointer; }
  .tabs > button:hover { color: var(--fg); background: var(--hover); }
  .tabs > button[aria-selected='true'] { background: var(--ink-bar); color: var(--on-ink); font-weight: 600; }
  .tabs > button:focus-visible { outline: 2px solid var(--accent); outline-offset: -3px; }

  .split { display: grid; grid-template-columns: minmax(0, 7fr) minmax(0, 5fr); }
  .list { display: flex; flex-direction: column; min-width: 0; border-right: 1px solid var(--border); }
  .side { min-width: 0; }
  .sr-only { position: absolute; width: 1px; height: 1px; margin: 0; overflow: hidden; clip-path: inset(50%); white-space: nowrap; }
  .item { cursor: pointer; }
  .item.on td { background-color: var(--row-selected); }
  .item.on td:first-child { box-shadow: inset 4px 0 0 var(--fg); }
  .pick { all: unset; cursor: pointer; font: inherit; color: inherit; white-space: normal; }
  .pick:focus-visible { outline: 2px solid var(--accent); outline-offset: 2px; }
  /* The gap belongs to the name, so a tag that wraps lines up with it. */
  .pick:has(+ .tag) { margin-inline-end: var(--s1); }
  .item .tag { margin-inline-start: 0; }
  .item .tag + .tag { margin-inline-start: var(--s1); }
  .line { display: flex; align-items: center; justify-content: space-between; gap: var(--s3); min-height: var(--rail); padding: var(--s2) var(--inset); border-top: 1px var(--rule) var(--hairline); font-size: var(--text-caption); }
  .line .btn { flex: none; }
  .list > .line:last-child { margin-top: auto; }
  @media (max-width: 48rem) {
    .split { grid-template-columns: minmax(0, 1fr); }
    .list { border-right: 0; }
    .under > td { height: auto; padding: 0; background-color: var(--panel); }
  }
</style>
