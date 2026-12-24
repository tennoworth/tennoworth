<script lang="ts">
import Introduction from '../pages/Introduction.svelte';
import Links from '../pages/Links.svelte';
import { ago, marketFreshness as marketFreshnessBucket, plat } from '../../ui/format';
import SiteHeader from './SiteHeader.svelte';
import SiteFooter from './SiteFooter.svelte';
import { onMount, tick } from 'svelte';
import { followSelection, startMotion } from '../../ui/motion';
import MarketBrowser from '../../features/market/MarketBrowser.svelte';
import SiteReportSheet from '../../features/report/SiteReportSheet.svelte';
import MarketAnnouncement from '../../features/announcements/MarketAnnouncement.svelte';
import DesktopShowcase from '../showcase/DesktopShowcase.svelte';
import RetryNotice from '../../ui/RetryNotice.svelte';
import LoadingRows from '../../ui/LoadingRows.svelte';
import Faq from '../../features/faq/Faq.svelte';
import UsageChart from '../showcase/UsageChart.svelte';
import CalendarView from '../../features/calendar/CalendarView.svelte';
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
      { key: 'Avg', value: `${plat(entry.avg)}p` },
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
// A #calendar, #faq or #trust link points into sections that render only once
// the market arrives, after the browser's own anchor scroll has given up.
let anchorDone = false;
$effect(() => {
  if (anchorDone || !(market || marketError)) return;
  anchorDone = true;
  const id = decodeURIComponent(location.hash.slice(1));
  if (id) void tick().then(() => document.getElementById(id)?.scrollIntoView({ block: 'start' }));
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
let marketStaleness = $derived(ago(market?.updated_at, displayNow));
let marketFreshness = $derived(marketFreshnessBucket(market?.updated_at, displayNow));
</script>

<a class="skip-navigation" href={market ? '#item-search' : '#hosted-content'} onclick={(event) => { event.preventDefault(); (document.querySelector<HTMLElement>('[data-shortcut-search]') ?? document.getElementById('hosted-content'))?.focus(); }}>{market ? 'Skip to item search' : 'Skip to content'}</a>
<main id="hosted-content" tabindex="-1" data-shell class="landing" {@attach followSelection()} oncontextmenu={(e) => reportSheet?.contextmenu(e)} onpointerdown={(e) => reportSheet?.pointerdown(e)} onpointermove={(e) => reportSheet?.pointermove(e)} onpointerup={() => reportSheet?.pointerup()} onpointercancel={() => reportSheet?.pointerup()} onclickcapture={(e) => reportSheet?.click(e)}>
  <SiteHeader home stamp={market?.updated_at ?? null} now={displayNow} loading={!market && !marketError} failed={marketError && !market} baro={baroState} baroPending={!market && !marketError} />
  <!-- One lede line under the strip (the strip's descriptor already says what this is); search is the first control. -->
  <Introduction />

  <MarketAnnouncement now={displayNow} {store} load={() => transport.loadAnnouncements()} />

  
    

    {#if marketError && !market}
      <RetryNotice message="Couldn't load the market snapshot, so search and the price lists are unavailable right now." onretry={() => (marketAttempt += 1)} />
      <DesktopShowcase />
    {:else if !market}
      <!-- The market panels' space is held while the snapshot loads, so the sections below never sit at the top and then drop ~3000px when it arrives. -->
      <div data-shell class="landing-loading">
        <LoadingRows framed rows={10} label="Loading market prices…" />
      </div>
    {:else}
      
        <!-- Hosted: the browser hands the visitor off to the desktop app with
             the same rows completed (DesktopShowcase renders inside the
             browser's flow so it can use the browser's sample rows). -->
        <MarketBrowser market={market} staleness={marketStaleness} freshness={marketFreshness} loadHistory={() => transport.loadHistory()} handoff={handoffPanel} syncUrl />
      
    {/if}
  

  


  {#if market}
    <div data-shell id="calendar" class="hosted-calendar">
      <CalendarView {market} now={displayNow} loadAnnouncements={() => transport.loadAnnouncements()} {store} surface="hosted" />
    </div>
  {/if}
  <!-- Later sections wait for the market, so the page never shows them first. -->
  {#if market || marketError}
    <UsageChart />
    <Faq />
  {/if}

  <Links />
  <SiteFooter home stamp={market?.updated_at ?? null} {theme} {store} shortcuts onreport={() => reportSheet?.openBlank()} />
  <SiteReportSheet bind:this={reportSheet} context={reportContext} version={`build ${__APP_COMMIT__}`} find={findReported} />
</main>

{#snippet handoffPanel(rows: import('svelte').ComponentProps<typeof DesktopShowcase>['rows'])}
  <DesktopShowcase {rows} />
{/snippet}
