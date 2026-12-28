<script lang="ts">
  import { ago, humanWindow, marketFreshness } from '../../ui/format';
  import { formatStampUtc } from '../pages/model';
  import { supportPage } from '../../features/market/pages';
  import { closeOnFocusOut } from '../../ui/keyboard-actions';

  // The site's one status strip, on the landing and on every guide page:
  // brand, how old the market is, Baro's countdown where the page knows it,
  // then the site links. On a phone the links fold into one Menu, so the
  // strip stays short and the page starts within the first screen.
  let {
    home = false,
    support = false,
    market = true,
    stamp = null,
    now = null,
    loading = false,
    failed = false,
    baro = null,
    baroPending = false,
  }: {
    /** The landing: its brand is the page heading and its links stay on the page. */
    home?: boolean;
    /** The support page, which its own link then marks as current. */
    support?: boolean;
    /** False on a page that loads no market, which would only show how old the build is. */
    market?: boolean;
    stamp?: string | null;
    /** Null until the page runs, when the strip shows the snapshot's day instead of its age. */
    now?: number | null;
    loading?: boolean;
    /** The snapshot could not be loaded: the cell has no age to show. */
    failed?: boolean;
    baro?: { phase: 'here' | 'incoming' | 'unknown'; windowMs: number | null } | null;
    baroPending?: boolean;
  } = $props();

  let staleness = $derived(now == null ? null : ago(stamp, now));
  let freshness = $derived(now == null ? 'unknown' : marketFreshness(stamp, now));
  let day = $derived(stamp && Number.isFinite(Date.parse(stamp)) ? formatStampUtc(stamp) : null);
  let menu = $state<HTMLDetailsElement>();
  let summary = $state<HTMLElement>();
  const at = (anchor: string) => (home ? '' : '/') + anchor;
  // A link to a section of this page leaves the menu open over it otherwise.
  const closeMenu = () => { if (menu) menu.open = false; };
  // The menu is a native disclosure, so it opens without JavaScript; with it,
  // it closes like every other popover: Escape (focus back on Menu), a click
  // outside, or focus moving away.
  function onKey(event: KeyboardEvent): void {
    if (event.key !== 'Escape' || !menu?.open) return;
    event.preventDefault();
    closeMenu();
    summary?.focus();
  }
  function onPointer(event: PointerEvent): void {
    if (menu?.open && !menu.contains(event.target as Node)) closeMenu();
  }
</script>

<svelte:window onkeydown={onKey} onpointerdown={onPointer} />

<header data-shell class="statusbar site-strip">
  <div data-shell class="brand">
    {#if home}<h1 data-shell>TennoWorth</h1>{:else}<p data-shell class="brand-title"><a href="/">TennoWorth</a></p>{/if}
    {#if !home}<span data-shell class="sub">warframe.market prices, ranked by what actually sells</span>{/if}
  </div>
  {#if market}<div data-shell class="cell market">
    {#if failed}
      <span data-shell class="dot failed" role="img" aria-label="Market data failed to load"></span>
      <span data-shell>Market</span>
      <b data-shell>failed</b>
    {:else if freshness === 'stale'}
      <span data-shell>Market</span>
      <span data-shell class="tag stale">Stale<span class="age"> · {staleness}</span></span>
    {:else}
      <span data-shell class="dot {freshness}" role="img" aria-label="Market data {freshness}"></span>
      <span data-shell>Market</span>
      {#if loading}
        <!-- Placeholders as wide as a typical age, so its arrival does not
             re-wrap the strip and move the page. -->
        <b data-shell class="pending">-</b><span data-shell class="reserve" aria-hidden="true">· aging</span>
      {:else if staleness}
        <b data-shell>{staleness}</b>
        {#if freshness !== 'unknown'}<span data-shell class="word">· {freshness}</span>{/if}
      {:else}
        <b data-shell>{day ?? '-'}</b>
      {/if}
    {/if}
  </div>{/if}
  {#if baro && baro.phase !== 'unknown'}
    <div data-shell class="cell baro">
      <span data-shell class="ducat" aria-hidden="true">⌬</span>
      <span data-shell>{baro.phase === 'here' ? 'Baro leaves in' : 'Baro arrives in'}</span>
      <b data-shell>{humanWindow(baro.windowMs)}</b>
    </div>
  {:else if baroPending}
    <!-- Holds the cell's place while the snapshot loads: the strip re-wrapped
         when it appeared and pushed the page down. -->
    <div data-shell class="cell baro">
      <span data-shell class="ducat" aria-hidden="true">⌬</span>
      <span data-shell>Baro arrives in</span>
      <b data-shell class="pending">-</b>
    </div>
  {/if}
  <span data-shell class="grow"></span>
  <nav data-shell class="cell end site-links" aria-label="Site">{@render links()}</nav>
  <details data-shell class="cell end site-menu" bind:this={menu} {@attach closeOnFocusOut({ trigger: () => summary, close: closeMenu })}>
    <summary data-shell bind:this={summary} aria-label="Site menu">Menu<span aria-hidden="true"> ▾</span></summary>
    <nav data-shell aria-label="Site">{@render links(closeMenu)}</nav>
  </details>
</header>

<!-- In the order the landing runs: the app panel, then the guides, then Questions. -->
{#snippet links(onclick?: () => void)}
  <a data-shell {onclick} href={home ? '#desktop' : '/desktop/'}>Desktop app{home ? ' ↓' : ''}</a>
  <a data-shell {onclick} href={at('#guides')}>Guides</a>
  <a data-shell {onclick} href={at('#faq')}>Questions</a>
  <a data-shell {onclick} class="project-link" href="https://github.com/tennoworth/tennoworth" target="_blank" rel="noopener noreferrer">
    <svg data-shell class="brand-mark" viewBox="0 0 24 24" aria-hidden="true">
      <path data-shell d="M12 2.7a9.5 9.5 0 0 0-3 18.5c.5.1.7-.2.7-.5v-1.9c-2.8.6-3.4-1.2-3.4-1.2-.5-1.2-1.1-1.5-1.1-1.5-.9-.6.1-.6.1-.6 1 0 1.6 1 1.6 1 .9 1.6 2.4 1.1 3 .8.1-.7.4-1.1.7-1.3-2.2-.3-4.6-1.1-4.6-4.7 0-1 .4-1.9 1-2.6-.1-.3-.4-1.3.1-2.6 0 0 .8-.3 2.7 1a9.2 9.2 0 0 1 4.9 0c1.9-1.3 2.7-1 2.7-1 .5 1.3.2 2.3.1 2.6.6.7 1 1.6 1 2.6 0 3.7-2.4 4.5-4.6 4.7.4.3.7.9.7 1.8v2.8c0 .4.2.6.7.5A9.5 9.5 0 0 0 12 2.7Z" />
    </svg>
    <span data-shell>GitHub</span>
  </a>
  <a data-shell {onclick} class="project-link" href={supportPage.path} aria-current={support ? 'page' : undefined}>
    <svg data-shell viewBox="0 0 24 24" aria-hidden="true">
      <path data-shell d="M4 7 H17 V16 H6 L4 14 Z M17 9 H19 L21 11 V13 L19 15 H17 M7 10 L10 13 L14 9" />
    </svg>
    <span data-shell>Support</span>
  </a>
{/snippet}

<style>
  /* "3 d ago" in capitals read as "3D". */
  .tag.stale .age { text-transform: none; letter-spacing: normal; }
  .statusbar .site-menu { display: none; position: relative; }
  .site-menu > summary { cursor: pointer; list-style: none; font: 600 var(--text-caption)/1rem var(--font-ui); letter-spacing: 0.12em; text-transform: uppercase; color: var(--fg); }
  .site-menu > summary::-webkit-details-marker { display: none; }
  /* A menu keeps the trailing ▾, not the disclosure's leading ▸. */
  .site-menu > summary::before { content: none; }
  .site-menu > summary:hover { text-decoration: none; }
  .site-menu > nav {
    position: absolute; right: 0; top: 100%; z-index: var(--layer-menu);
    display: flex; flex-direction: column; align-items: stretch; min-width: 12rem;
    padding: var(--s1) 0; background: var(--panel-2); border: 1px solid var(--fg); box-shadow: var(--shadow-pop);
  }
  .site-menu > nav > a { display: flex; align-items: center; gap: var(--s2); min-height: var(--ctl); margin: 0; padding: 0 var(--s3); color: var(--fg); text-decoration: none; border-bottom: 0; white-space: nowrap; }
  /* The tagline takes only the room the cells leave and ends in an
     ellipsis (design-system.md, "Landing strip tagline"); wrapping, it grew
     the strip by a row and moved the page when the market's age arrived. */
  .brand .sub { white-space: nowrap; min-width: 0; }
  .brand-title { margin: 0; }
  .brand-title a { color: inherit; text-decoration: none; border-bottom: 0; }
  /* A phone keeps two rows: the brand beside the market's age, then Baro
     beside the menu. The tagline gives way; the page's statement says it. */
  @media (max-width: 35rem) {
    .statusbar .site-links, .brand .sub { display: none; }
    .statusbar .site-menu { display: flex; }
    .brand { padding-right: 0; }
    .cell.market { flex: 1 1 auto; border-left: none; }
    /* The placeholder's reserve is for the wide strip; here it wrapped the
       market under the brand until the age arrived, moving the page. */
    .cell.market :is(.word, .reserve) { display: none; }
    .cell.baro { flex: 1 1 auto; border-left: none; border-top: 1px var(--rule) var(--hairline); }
    .site-menu { margin-left: auto; }
    .cell.market ~ .site-menu { border-top: 1px var(--rule) var(--hairline); }
  }
  /* Below a typical phone the brand and the market no longer share a row, so
     Menu moves up beside the brand rather than taking a row of its own. */
  @media (max-width: 23rem) {
    .brand { order: -2; flex: 1 1 auto; }
    .statusbar .cell.market ~ .site-menu { order: -1; border-top: none; }
    .cell.market { border-top: 1px var(--rule) var(--hairline); }
  }
</style>
