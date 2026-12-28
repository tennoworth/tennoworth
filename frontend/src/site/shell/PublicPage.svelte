<script lang="ts">
  import { tableNavigation } from '../../ui/keyboard.svelte';
  import { fitTable } from '../../ui/table-fit';
  import { onMount } from 'svelte';
  import { followSelection, rowGlide, startMotion } from '../../ui/motion';
  import Sparkline from '../../ui/Sparkline.svelte';
  import { per100Ducats, plat } from '../../ui/format';
  import type { PublicData } from '../pages/model';
  import type { PublicMarket } from '../../contracts/data';
  import { replacesMarket } from '../../domain/market';
  import { activityCandidates, decisionAnswer, ducatParts, formatStampUtcTime, partTotal, publicData } from '../pages/model';
  import { itemPath } from '../../features/market/pages';
  import Links from '../pages/Links.svelte';
  import Faq from '../../features/faq/Faq.svelte';
  import ItemHistory from '../pages/ItemHistory.svelte';
  import DecisionSummary from '../pages/DecisionSummary.svelte';
  import FeatureRail from '../showcase/FeatureRail.svelte';
  import { HostedTransport } from '../../adapters/hosted';
  import { loadPublicMarket, revalidatePublicMarket, startHostedMarketRevalidation } from '../../adapters/market';
  import type { ThemeController } from '../../ui/theme';
  import SiteHeader from './SiteHeader.svelte';
  import SiteFooter from './SiteFooter.svelte';
  let { heading, kind, initial, slug = '', published, theme }: { heading: string; kind: string; initial: PublicData; slug?: string; published: string[]; theme?: ThemeController } = $props();
  // The build snapshot is the hydration boundary; replace its comparison atomically.
  // svelte-ignore state_referenced_locally
  let data = $state(initial);
  // Pages about the app or the project quote no prices, so they load no market and state no age for it.
  // svelte-ignore state_referenced_locally
  const priceless = ['desktop', 'troubleshooting', 'support', 'not-found'].includes(kind);
  let status = $state('Dated build snapshot. Enable JavaScript to check for newer prices.');
  let enhanced = $state(false);
  let query = $state('');
  let sort = $state<'cost' | 'name'>('cost');
  // Null until the page runs: the strip then shows the snapshot's age rather than its day.
  let now = $state<number | null>(null);
  const price = (n: number | null | undefined) => n == null ? 'Unavailable' : `${plat(n)}p`;
  const transport = new HostedTransport();
  let candidates = $derived(activityCandidates(data));
  const count = (n: number | null | undefined) => n == null ? '-' : n.toLocaleString('en');
  let item = $derived(data.items.find(i => i.slug === slug));
  let decision = $derived(decisionAnswer(data, slug));
  let rows = $derived(ducatParts(data).filter(i => i.name.toLowerCase().includes(query.toLowerCase())).sort((a,b) => sort === 'cost' ? a.price! / a.ducats! - b.price! / b.ducats! : a.name.localeCompare(b.name)).slice(0, 60));
  // The words are readable from the first paint, so nothing covers them on arrival.
  onMount(startMotion);
  let ducatRows = $state<HTMLElement>();
  const glide = rowGlide();
  $effect.pre(() => { void query; void sort; glide.before(ducatRows); });
  $effect(() => { void query; void sort; glide.after(ducatRows); });
  onMount(() => {
    now = Date.now();
    const clock = window.setInterval(() => { now = Date.now(); }, 60_000);
    if (priceless) return () => window.clearInterval(clock);
    enhanced = true;
    status = 'Checking for a newer snapshot…';
    let active = true;
    let latest: PublicMarket | null = null;
    const accept = (market: PublicMarket) => {
      if (!active) return;
      latest = market;
      if (market.platform !== initial.platform) throw new Error('Snapshot platform changed');
      // The notice above already says what the figures are, so a check that
      // finds nothing newer stays quiet.
      if (replacesMarket(data.stamp, market.updated_at, Date.now())) {
        data = publicData(market);
        status = 'Updated to the newer snapshot.';
      } else status = '';
    };
    void loadPublicMarket().then(accept).catch(() => { if (active) status = 'Refresh unavailable. The dated build snapshot remains visible.'; });
    const stop = startHostedMarketRevalidation(async () => {
      try {
        if (!latest) { accept(await loadPublicMarket()); return; }
        const next = await revalidatePublicMarket(latest);
        if (next) accept(next);
      } catch {
        if (active) status = 'Refresh unavailable. The displayed snapshot remains visible with its original date.';
      }
    });
    return () => { active = false; stop(); window.clearInterval(clock); };
  });
</script>
<a class="skip-navigation" href="#public-content">Skip to content</a>
<main data-shell class="landing public-page" id="public-content" tabindex="-1" {@attach followSelection()}>
  <SiteHeader stamp={data.stamp} {now} market={!priceless} support={kind === 'support'} />
  {#if !decision && kind !== 'support'}<Links />{/if}
  <section class="ui-panel public-prose">
    <h1>{heading}</h1>
    {#if decision}<DecisionSummary answer={decision} buildStamp={initial.stamp} {enhanced} />{/if}
    {#if kind === 'not-found'}
      <p>There is no page at this address. The link may be mistyped, or the page may have moved.</p>
      <form class="ui-toolbar public-controls" action="/" method="get" role="search">
        <label>Search the market <input class="ui-input" type="search" name="q" autocomplete="off" /></label>
        <button class="btn primary lg" type="submit">Search</button>
      </form>
      <p>Or choose a selling guide above, or go to the <a href="/">homepage</a>.</p>
    {:else if kind === 'support'}
      <p>TennoWorth is free, has no ads and locks nothing. If it has helped you sell, you can help cover its costs and development. If you’d rather not, nothing changes.</p>
      <div class="ui-toolbar">
        <a class="btn primary lg" href="https://ko-fi.com/prowly" target="_blank" rel="noopener noreferrer">Support on Ko-fi ↗</a>
        <span class="fine">One-off or monthly, any amount. Opens the page of Prowly, who makes TennoWorth.</span>
      </div>
      <h2>What it pays for</h2>
      <p>Development tools, hosting for the site and its market prices, and one developer’s work on fixes, features and Warframe’s patches for Windows, Linux and Steam Deck. A tip buys nothing extra. Everyone gets the same app.</p>
      <p>Paid by mistake, or something went wrong? Message Prowly on Ko-fi or in the <a href="https://discord.gg/rTEsjdk8hy">Discord</a>.</p>
      <h2>Help without paying</h2>
      <ul>
        <li><a href="https://github.com/tennoworth/tennoworth/issues/new/choose">Report a wrong price or a bug</a></li>
        <li><a href="https://github.com/tennoworth/tennoworth/blob/main/docs/translating.md">Translate the app</a></li>
        <li><a href="https://discord.gg/rTEsjdk8hy">Join the Discord</a></li>
      </ul>
    {:else if kind === 'desktop'}
      <p>Find the tradeable items you own that are worth a closer look. TennoWorth ranks your inventory, compares sets and parts, and helps you review your next sale.</p>
      <p>Free and open source for Windows, Linux and Steam Deck. No Overwolf. No TennoWorth account. Your inventory stays on your machine.</p>
      <div class="ui-toolbar downloads" id="download">
        <a class="btn primary lg" href="https://github.com/tennoworth/tennoworth/releases/latest">Windows · .exe</a>
        <a class="btn primary lg" href="https://github.com/tennoworth/tennoworth/releases/latest/download/TennoWorth-x86_64.AppImage">Linux · AppImage</a>
        <span class="fine">Steam Deck: use the Linux AppImage. Setup for each is below.</span>
      </div>
      <h2>From inventory to selling decision</h2>
      <ol><li>Launch Warframe and log in, then open TennoWorth.</li><li>Scan inventory. Review your ranked sell list and keep the items you still need.</li><li>Compare sets, parts and ducat value. Check market activity before choosing a price.</li><li>Optionally sign in to warframe.market in the app to review and manage listings.</li></ol>
      <h2>See the selling workflow</h2>
      <p>Illustrative sample data: these miniatures show the desktop workflow, not your inventory or current market prices. Select a view to explore; your actual results depend on the inventory you scan.</p>
      <FeatureRail title="The app, in miniature" getApp={{ href: '#download', label: '↑ Download' }} />
      <h2>Windows</h2>
      <p>Download the .exe installer from the latest release. The installer is unsigned, so Windows SmartScreen may warn. Check the release checksums and trust information before running it.</p>
      <p><a class="btn primary" href="https://github.com/tennoworth/tennoworth/releases/latest">Download for Windows</a></p>
      <h2>Linux</h2>
      <p>Download the AppImage, make it executable, and launch it. Reading the running game can require an additional ptrace permission step; follow the Linux setup instructions for your system.</p>
      <p><a class="btn primary" href="https://github.com/tennoworth/tennoworth/releases/latest/download/TennoWorth-x86_64.AppImage">Download Linux AppImage</a> <a href="https://github.com/tennoworth/tennoworth#linux">Linux setup and permissions</a></p>
      <h2>Steam Deck</h2>
      <p>The same AppImage runs on Steam Deck. Download it in Desktop Mode and add it to Steam as a non-Steam game, then start it from Gaming Mode. There it opens a controller layout: what to sell now, relic rewards and your warframe.market orders, all on the controller, with Steam’s on-screen keyboard for the sign-in. Switch between Warframe and TennoWorth from the Steam menu.</p>
      <p><a href="https://github.com/tennoworth/tennoworth#steam-deck">Steam Deck setup</a></p>
      <h2>What stays local?</h2>
      <p>The desktop app reads the running game’s memory to obtain short-lived credentials, then requests inventory from Digital Extremes. It does not write game memory or inject gameplay input. Optional warframe.market operations make network requests. Sharing usage, prices or problem codes is off until you choose it, and a report leaves only when you send it.</p>
      <p>No third-party tool can promise freedom from bans. Read the <a href="https://github.com/tennoworth/tennoworth/blob/main/SECURITY.md">security and privacy explanation</a> before scanning. This website has no inventory uploads or visitor analytics.</p>
      <p><a href="/">Try public market search first</a></p>
    {:else if kind !== 'troubleshooting'}
      {#if kind === 'decisions'}
        <p>Start with spare tradeable items you can afford to let go, then compare the price with reported activity. Check whether parts complete a set before listing them separately, and protect anything you still need for crafting.</p>
        <p>This public shortlist shows up to eight priced Prime listings with the most reported volume in the snapshot’s 48-hour window. It is ordered by volume, not your inventory or a prediction of sale speed. A valuable item with little activity may take longer to find a buyer.</p>
      {:else if kind === 'sets'}
        <p>A full Prime set can have a different market price from the sum of its parts. Compare both on the same price basis, then consider how many separate sales you would need and whether buyers are active.</p>
        <p>These examples compare latest daily medians for sets and the required component quantities. A positive gap is a nominal set premium, not guaranteed profit. Medians from separate markets may represent different trading times.</p>
      {:else if kind === 'ducats'}
        <p>Turning a Prime part into ducats gives up its potential platinum value. Compare platinum per 100 ducats: a lower number means less estimated platinum sacrificed for the same ducats.</p>
        <p>Keep crafting copies and anything you still want. This public comparison cannot know your inventory or goals. There is no universal “safe to scrap” threshold.</p>
      {:else}
        <p>Compare {heading}’s dated market median with its longer-term baseline before choosing a listing price. Check current offers and trading activity: a historical median does not guarantee a buyer.</p>
      {/if}
      {#if !decision}<p class="ui-notice">Snapshot <time datetime={data.stamp}>{formatStampUtcTime(data.stamp)}</time> · {data.platform.toUpperCase()}. Latest daily medians from warframe.market, not live orders, so they may be out of date.</p>{/if}
      <p role="status" class={{ empty: !status }}>{status}</p>
      {#if kind === 'decisions'}
        <h2>Most traded Prime items in this snapshot</h2>
        <div class="public-table scroll" {@attach fitTable} {@attach tableNavigation(() => 'Most traded Prime items')}><table class="tw"><thead><tr><th class="l">Item</th><th>Daily median</th><th>Reported volume (48h)</th></tr></thead><tbody>
          {#each candidates as row}<tr><td class="l">{@render itemLink(row.slug)}</td><td class="price">{@render plat_(row.price)}</td><td>{count(row.volume)}</td></tr>{:else}<tr><td class="l" colspan="3">No priced Prime listings have known positive activity in this snapshot.</td></tr>{/each}
        </tbody></table></div>
        <h2>Choose your next selling decision</h2>
        <ol><li><strong>Keep what you need.</strong> This site does not know your inventory, crafting plans or available trades. Start by separating spare copies.</li><li><strong>Compare complete sets.</strong> A nominal premium must account for all required parts. <a href="/guides/sell-prime-sets-or-parts/">Work through a set comparison</a>.</li><li><strong>Price the ducat alternative.</strong> Compare the platinum value you would give up by converting an eligible part. <a href="/tools/ducats-vs-platinum/">Review individual Prime parts</a>.</li><li><strong>Check current offers.</strong> Daily medians describe reported trades; current bids and asks may differ. Choose between waiting for your asking price and accepting an available buyer’s offer.</li><li><strong>Review your selling session.</strong> <a href="/guides/warframe-market-items-not-selling/">Check visibility, presence and pricing</a> when listings are quiet.</li></ol>
        <p>Volume is reported item activity, not a count of distinct buyers or a guarantee of a quick sale. Set and component markets overlap, so do not add their volumes together. Items without a known positive unit price or activity are absent from this shortlist.</p>
      {/if}
      {#if kind === 'sets' || kind === 'item' && data.sets.some(s => s.slug === slug || s.parts.some(p => p.slug === slug))}
        {#each data.sets.filter(s => kind === 'sets' || s.slug === slug || s.parts.some(p => p.slug === slug)) as set}
          <h2 id={decision ? 'set-vs-parts' : undefined}>{set.name}: set versus components</h2>
          <div class="public-table scroll" {@attach fitTable} {@attach tableNavigation(() => `${set.name} price comparison`)}><table class="tw"><thead><tr><th class="l">Item</th><th><abbr title="Quantity">Qty</abbr></th><th><abbr title="Latest daily median, per unit">Unit price</abbr></th></tr></thead><tbody>
            <tr><td class="l">{@render itemLink(set.slug)}{#if decision}{@render orders(set.slug, 'Check set orders')}{/if}</td><td>1 set</td><td class="price">{@render plat_(data.items.find(i => i.slug === set.slug)?.price)}</td></tr>
            {#each set.parts as part}<tr><td class="l">{@render itemLink(part.slug)}{#if decision}{@render orders(part.slug, 'Check part orders')}{/if}</td><td>{part.quantity ?? 'Unknown'}</td><td class="price">{@render plat_(data.items.find(i => i.slug === part.slug)?.price)}</td></tr>{/each}
          </tbody></table></div>
          <!-- The decision summary already states both totals on a set's own page. -->
          {#if !decision}
            {const total = $derived(partTotal(set, data))}
            {const setPrice = $derived(data.items.find(i => i.slug === set.slug)?.price)}
            <p>Required parts total: <strong>{price(total)}</strong>. Set minus parts: <strong>{price(total == null || setPrice == null ? null : setPrice - total)}</strong>.</p>
          {/if}
        {/each}
        <h2>Choose the sale, not just the larger number</h2>
        <p>Separate listings take time and may consume more daily trades. A set premium can disappear before every component sells. Check current orders and activity, protect your crafting copies, and compare only the same platform and item variant.</p>
        <p>A tradeable set is a collection of its required components. Do not craft components expecting the finished equipment to remain tradeable; check each item’s trading requirements in game. <a href="https://forums.warframe.com/announcement/44-trading-guide-faq-tips-guidelines/">Read Digital Extremes’ trading guide</a>.</p>
      {/if}
      {#if kind === 'ducats'}
        <div class="ui-toolbar public-controls"><label>Find a Prime part <input class="ui-input" type="search" disabled={!enhanced} bind:value={query} /></label></div>
        <p>Showing up to 60 priced parts, lowest platinum per 100 ducats first. Platinum per 100 ducats (p/100d) = daily median ÷ ducats × 100. Items without a positive price or ducat value are excluded.</p>
        <div class="public-table scroll" {@attach fitTable} {@attach tableNavigation(() => "Ducat opportunity costs")}><table class="tw"><thead><tr>
          <th class="l" aria-sort={sort === 'name' ? 'ascending' : 'none'}>{@render sortBy('name', 'Prime part')}</th>
          <th aria-sort={sort === 'cost' ? 'ascending' : 'none'} title="Platinum per 100 ducats">{@render sortBy('cost', 'p/100d')}</th>
          <th>Daily median</th>
        </tr></thead><tbody bind:this={ducatRows}>{#each rows as row (row.slug)}<tr><td class="l">{@render itemLink(row.slug)}<span class="sub"><span class="ducat">{row.ducats}</span> ducats</span></td><td class="price">{per100Ducats(row.price! / row.ducats!)}<span class="unit">p</span></td><td>{@render plat_(row.price)}</td></tr>{:else}<tr><td class="l" colspan="3">No priced parts match this search.</td></tr>{/each}</tbody></table></div>
      {/if}
      {#if kind === 'item'}
        <h2>How to read this comparison</h2>
        <p>The latest daily median reflects the latest reported day in the price snapshot. The 90-day baseline summarises daily medians across a longer window; comparing the two gives price context, not a forecast. Reported 48-hour volume helps distinguish a price observation from a market with very little activity.</p>
        {#if item?.price != null && item.baseline != null}
          <p>The latest median of {price(item.price)} is {item.price > item.baseline ? 'above' : item.price < item.baseline ? 'below' : 'equal to'} the 90-day baseline of {price(item.baseline)}. Check current orders before deciding whether that difference is worth acting on.</p>
        {:else}<p>There is not enough comparable price evidence to assess the latest median against the baseline.</p>{/if}
        <h2>Price context</h2>
        <dl><dt>Latest daily median</dt><dd>{price(item?.price)}</dd>
          <dt>Recent daily medians, oldest first</dt>
          <dd class="recent">{#if item?.recent.length}{#if item.recent.length > 1}<Sparkline series={item.recent} width={84} height={20} baseline={item.baseline} title="Recent daily medians, oldest first: {item.recent.map(v => `${plat(v)}p`).join(', ')}" />{/if}<span>{item.recent.map(v => `${plat(v)}p`).join(' · ')}</span>{:else}Unavailable{/if}</dd>
          <dt>90-day median of daily medians</dt><dd>{price(item?.baseline)}</dd><dt>Snapshot volume (48 hours)</dt><dd>{item?.volume == null ? 'Unavailable' : count(item.volume)}</dd><dt>Individual-part ducats</dt><dd>{item?.ducatPart ? item.ducats : 'Unavailable'}</dd></dl>
        <p class="note">The snapshot gives no date for each recent median, so they are not a continuous dated history.</p>
        {#if item?.dated}<ItemHistory {slug} load={() => transport.loadHistory()} />{:else if item}<p>Dated price history is not available for items that trade in tiers, such as relic refinements, fish sizes, crafted or blueprint copies and veiled rivens. The snapshot values above are unchanged.</p>{/if}
        <p><a href="https://warframe.market/items/{slug}" rel="noopener noreferrer">Check current {heading} orders on warframe.market</a></p>
        <p><a href="/guides/sell-prime-sets-or-parts/">How to compare sets and parts</a> · <a href="/tools/ducats-vs-platinum/">Compare ducat opportunity cost</a></p>
      {/if}
      <h2>Make it personal</h2>
      <p>This page compares public prices. <a href="/desktop/">TennoWorth for Windows, Linux and Steam Deck</a> adds your locally scanned inventory so you can review which of these items you actually own.</p>
    {/if}
    {#if kind === 'troubleshooting'}
      <div class="ui-stack selling-article">
        <p>Before lowering your price, check whether buyers can find the listing, whether you can answer them, and whether the price matches the exact item. A quiet listing does not by itself mean the item is worthless.</p>
        <h2>1. Be available when your status says you are</h2>
        <p>Check your own warframe.market status. Use Online in game when you are in the game and ready to respond. A status that does not match your availability can lead buyers to overlook you or messages to go unanswered.</p>
        <p>In TennoWorth, your WFM status is in the desktop status strip and Settings. Following the game is optional; review the setting before relying on it. Pause selling when you cannot handle more messages.</p>
        <h2>2. Check that the listing is visible</h2>
        <p>A hidden listing is not an active public offer. Open My orders in the desktop app or your orders on warframe.market and check its visibility. Make only the listings you can fulfil available; you do not need to offer everything you own at once.</p>
        <h2>3. Compare the same item and variant</h2>
        <p>Check the exact component or set, mod or arcane rank, quantity and platform context. An unranked mod and a maxed mod are different offers. A full set and one component are different products. Do not copy a price from the wrong variant.</p>
        <h2>4. Separate asking prices from completed trades</h2>
        <p>A sell order is an asking price; a buy order is what a buyer offers. A historical median summarizes reported trades and is not a live offer. Compare current orders from available players before choosing your price. The single lowest listing can be unrepresentative.</p>
        <p>In TennoWorth, open My orders and choose Check live. Review the current ask and bid for the exact tier, then choose whether to change your listing. A check does not automatically reprice it. Matching another ask does not guarantee that your item sells next.</p>
        <h2>5. Check activity, not just price</h2>
        <p>An expensive item with little reported activity may take patience. Reported volume is context, not a prediction of your sale time. If your play window is short, compare an available buyer’s bid with your asking price and decide whether the difference is worth waiting for.</p>
        <p><a href="/what-to-sell/">Compare public Prime prices and activity</a> or <a href="/guides/sell-prime-sets-or-parts/">check whether a complete set changes the decision</a>.</p>
        <h2>6. Keep offers you can actually fulfil</h2>
        <p>Remove sold listings, check quantities against your latest inventory and keep crafting copies. If messages arrive faster than you can answer, hide some listings and work through a smaller batch. Check the actual item and total in Warframe before confirming the trade.</p>
        <p><a href="https://forums.warframe.com/announcement/44-trading-guide-faq-tips-guidelines/">Digital Extremes’ trading guide</a> explains the in-game trade. Refer to <a href="https://warframe.market/faq">warframe.market’s current help</a> for marketplace questions.</p>
        <h2>Review the problem with your own inventory</h2>
        <p><a href="/desktop/">TennoWorth for Windows, Linux and Steam Deck</a> brings your locally scanned inventory and listing checks together. You can use the explanations and public comparisons on this site without installing anything or signing in.</p>

      </div>
    {/if}
  </section>
  {#if decision}<Links />{/if}
  {#if kind === 'desktop'}<Faq />{/if}
  <SiteFooter stamp={data.stamp} {theme} />
</main>
<!-- A table price: whole plat with the quiet unit, or "-" when missing. -->
{#snippet plat_(n: number | null | undefined)}{plat(n)}{#if n != null}<span class="unit">p</span>{/if}{/snippet}
{#snippet orders(slug: string, name: string)}<a class="orders" href={`https://warframe.market/items/${slug}`} target="_blank" rel="noopener noreferrer" aria-label={name}>orders ↗</a>{/snippet}
{#snippet sortBy(key: 'cost' | 'name', label: string)}
  <button type="button" class="sort" disabled={!enhanced} onclick={() => (sort = key)}>{label}{#if sort === key}<span class="arrow" aria-hidden="true">↑</span>{/if}</button>
{/snippet}
{#snippet itemLink(value: string)}
  {const name = $derived(data.items.find(i => i.slug === value)?.name ?? value.replaceAll('_', ' '))}
  <a href={published.includes(value) ? itemPath(value) : `https://warframe.market/items/${value}`}>{name}</a>
{/snippet}

<style>
  th button.sort { all: unset; box-sizing: border-box; display: inline-flex; align-items: center; gap: var(--s1); min-height: var(--ctl-xs); cursor: pointer; font: inherit; letter-spacing: inherit; text-transform: inherit; color: inherit; }
  th button.sort:disabled { cursor: default; }
  th button.sort:focus-visible { outline: 2px solid var(--accent); outline-offset: 1px; }
  th[aria-sort="ascending"] { color: var(--fg); }
  .downloads { align-items: center; }
  .fine { color: var(--muted); font-size: var(--text-caption); }
  .recent { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2); }
  .note { color: var(--muted); font-size: var(--text-caption); }
  /* The ducat cost rides under the part's name: three columns fit a phone
     even before the page runs, with the ratio beside the name. */
  td .sub { display: block; color: var(--muted); font-size: var(--text-caption); }
  /* The orders link rides in the name cell, so it stays beside the quantity on a phone. */
  .orders { margin-left: var(--s2); color: var(--muted); font-size: var(--text-caption); }
  /* An empty status keeps its live region but takes no room in the prose. */
  [role="status"].empty { position: absolute; width: 1px; height: 1px; overflow: hidden; clip-path: inset(50%); }
</style>
