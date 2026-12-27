<script lang="ts">
import Introduction from '../pages/Introduction.svelte';
import SiteHeader from './SiteHeader.svelte';
import SiteFooter from './SiteFooter.svelte';
import { onMount, tick, untrack } from 'svelte';
import { followSelection, startMotion } from '../../ui/motion';
import Guides from '../pages/Guides.svelte';
import ComingUp from '../market/ComingUp.svelte';
import MarketDesk from '../market/MarketDesk.svelte';
import MoreData, { isExtra, type Extra } from '../market/MoreData.svelte';
import { deskRow, money } from '../market/desk';
import { boardRows, buildBrowseIndex, handoffSample } from '../../domain/market-browse';
import SiteReportSheet from '../../features/report/SiteReportSheet.svelte';
import MarketAnnouncement from '../../features/announcements/MarketAnnouncement.svelte';
import DesktopShowcase from '../showcase/DesktopShowcase.svelte';
import RetryNotice from '../../ui/RetryNotice.svelte';
import LoadingRows from '../../ui/LoadingRows.svelte';
import Faq from '../../features/faq/Faq.svelte';
import { loadHomeMarket, revalidateHomeMarket, startHostedMarketRevalidation } from '../../adapters/market';
import { HostedTransport } from '../../adapters/hosted';
import { baroLocation } from '../../ui/format';
import { baroPhase } from '../../domain/baro-board';
import type { ThemeController } from '../../ui/theme';
import type { Market } from '../../contracts/data';
import type { SettingsStore } from '../../contracts/state-store';
let { theme, store }: { theme: ThemeController; store?: SettingsStore } = $props();
const transport = new HostedTransport();
let reportSheet = $state<SiteReportSheet>();
function findReported(typed: string) {
  const slug = market?.catalog?.[typed.replace(/\s+/g, ' ').trim().toLowerCase()];
  const entry = slug ? market?.items[slug] : undefined;
  if (!slug || !entry) return null;
  const shown = document.querySelector<HTMLElement>(`[data-report-item="${CSS.escape(slug)}"]`)?.dataset.reportName;
  return {
    item: { slug, name: shown || typed.replace(/\s+/g, ' ').trim() },
    facts: [
      { key: 'Price', value: money(deskRow(market!, boardRows(market!, index, [slug])[0]!).price) },
      { key: 'Vol 48h', value: entry.vol.toLocaleString('en') },
    ],
  };
}
function reportContext() {
  return [
    { key: 'Page', value: `${location.pathname}${location.search}` },
    { key: 'Market snapshot', value: market?.updated_at ?? 'not loaded' },
    { key: 'Window', value: `${innerWidth} × ${innerHeight} · ${document.documentElement.dataset.mode ?? 'unknown'} theme` },
  ];
}
// Raw: the snapshot is only replaced whole, and deep state proxied every read of it.
let market = $state.raw<Market | null>(null);
// A failed load must say so, rather than dropping silently to the install pitch.
let marketError = $state(false);
let marketAttempt = $state(0);
$effect(() => {
  void marketAttempt;
  let active = true;
  marketError = false;
  loadHomeMarket().then(value => { if (active) market = value; }).catch((error) => { console.error(error); if (active) marketError = true; });
  return () => { active = false; };
});
let voidTrader = $derived.by(() => {
    const b = market?.baro;
    if (!b) return null;
    return { ...b, location: baroLocation(b.location) };
  });
// The clock the countdown and the snapshot's age read. `Date.now()` inside a
// `$derived` is not tracked, so both froze at their first value.
let displayNow = $state(Date.now());
// Only a newer valid snapshot replaces the shown one, so search and other page
// state carry over, and a failed check changes nothing.
const index = $derived(buildBrowseIndex(market));
const sample = $derived(market ? handoffSample(market, index).map(row => ({ ...deskRow(market!, row), owned: row.owned, potential: row.potential })) : []);
// Links to a folded section open it first, from this page or another.
let extra = $state<Extra | null>(null);
let allQuestions = $state(false);
async function reveal(hash: string): Promise<void> {
  const id = decodeURIComponent(hash.slice(1));
  if (!id) return;
  if (isExtra(id)) extra = id;
  if (id === 'trust') allQuestions = true;
  await tick();
  document.getElementById(id)?.scrollIntoView({ block: 'start' });
}
// A link to the hash already in the address changes nothing the page can hear.
function followHash(event: MouseEvent): void {
  if (event.defaultPrevented || event.button || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return;
  const link = (event.target as Element).closest?.('a');
  if (link?.hash && link.origin === location.origin && link.pathname === location.pathname && link.hash === location.hash) void reveal(link.hash);
}
async function showQuestions(): Promise<void> {
  allQuestions = true;
  await tick();
  document.querySelectorAll<HTMLElement>('#faq summary')[1]?.focus();
}
// The sections a link points into render only once the market arrives, after
// the browser's own anchor scroll has given up.
let anchorDone = false;
$effect(() => {
  if (anchorDone || !(market || marketError)) return;
  anchorDone = true;
  untrack(() => void reveal(location.hash));
});
onMount(startMotion);
onMount(() => startHostedMarketRevalidation(async () => {
  if (!market) return;
  const next = await revalidateHomeMarket(market);
  if (next) market = next;
}));
onMount(() => {
    const refreshClock = () => { displayNow = Date.now(); };
    const timer = window.setInterval(() => { if (!document.hidden) refreshClock(); }, 60_000);
    document.addEventListener('visibilitychange', refreshClock);
    window.addEventListener('focus', refreshClock);
    return () => {
      window.clearInterval(timer);
      document.removeEventListener('visibilitychange', refreshClock);
      window.removeEventListener('focus', refreshClock);
    };
  });
let baroState = $derived(voidTrader ? baroPhase(voidTrader.activation, voidTrader.expiry, displayNow) : null);
</script>

<svelte:window onhashchange={() => void reveal(location.hash)} />
<svelte:document onclick={followHash} />

<a class="skip-navigation" href={market ? '#item-search' : '#hosted-content'} onclick={(event) => { event.preventDefault(); (document.querySelector<HTMLElement>('[data-shortcut-search]') ?? document.getElementById('hosted-content'))?.focus(); }}>{market ? 'Skip to item search' : 'Skip to content'}</a>
<main id="hosted-content" tabindex="-1" data-shell class="landing" {@attach followSelection()} oncontextmenu={(e) => reportSheet?.contextmenu(e)} onpointerdown={(e) => reportSheet?.pointerdown(e)} onpointermove={(e) => reportSheet?.pointermove(e)} onpointerup={() => reportSheet?.pointerup()} onpointercancel={() => reportSheet?.pointerup()} onclickcapture={(e) => reportSheet?.click(e)}>
  <SiteHeader home stamp={market?.updated_at ?? null} now={displayNow} loading={!market && !marketError} failed={marketError && !market} baro={baroState} baroPending={!market && !marketError} />
  <Introduction />

  <MarketAnnouncement now={displayNow} {store} load={() => transport.loadAnnouncements()} />

  {#if marketError && !market}
    <RetryNotice message="Couldn't load the market snapshot, so search and the price lists are unavailable right now." onretry={() => (marketAttempt += 1)} />
  {:else if !market}
    <!-- The desk's space is held while the snapshot loads, so the sections below never sit at the top and then drop when it arrives. -->
    <div data-shell class="landing-loading">
      <LoadingRows framed rows={10} label="Loading market prices…" />
    </div>
  {:else}
    <MarketDesk {market} {index} now={displayNow} loadHistory={() => transport.loadHistory()} />
  {/if}
  <!-- Later sections wait for the market, so the page never shows them first. -->
  {#if market || marketError}
    <DesktopShowcase rows={sample} />
    <div class={['pair', { alone: !market }]}>
      {#if market}<ComingUp {market} now={displayNow} />{/if}
      <Guides />
    </div>
    <div class="questions">
      <Faq brief={!allQuestions} />
      {#if !allQuestions}<button type="button" class="btn" onclick={showQuestions}>All questions</button>{/if}
    </div>
    <MoreData {market} now={displayNow} {store} loadAnnouncements={() => transport.loadAnnouncements()} bind:open={extra} />
  {/if}

  <SiteFooter home stamp={market?.updated_at ?? null} {theme} {store} shortcuts onreport={() => reportSheet?.openBlank()} />
  <SiteReportSheet bind:this={reportSheet} context={reportContext} version={`build ${__APP_COMMIT__}`} find={findReported} />
</main>

<style>
  .pair { display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); gap: var(--stack); }
  .pair.alone { grid-template-columns: minmax(0, 1fr); }
  .questions { display: flex; flex-direction: column; align-items: flex-start; gap: var(--s2); }
  .questions > :global(.faq) { box-sizing: border-box; width: 100%; margin: 0; }
  @media (max-width: 48rem) { .pair { grid-template-columns: minmax(0, 1fr); } }
</style>
