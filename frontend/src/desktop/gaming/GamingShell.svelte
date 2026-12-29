<script lang="ts">
  import type { NoPicks } from '../selling/sell-workspace.svelte';
  import { SECTIONS, type Section } from './sections';
  import { onMount, tick } from 'svelte';
  import type { FilterController } from '../selling/filters.svelte';
  import SkippedPageNotice from '../shell/SkippedPageNotice.svelte';
  import { t } from '../../i18n/i18n.svelte';
  import { focusNextStep, focusSectionDefault, startNavigator } from './navigator';
  import GamingScanNotice from './GamingScanNotice.svelte';
  import GamingSell from './GamingSell.svelte';
  import GamingRewards from './GamingRewards.svelte';
  import GamingOrders from './GamingOrders.svelte';
  import GamingSetup from './GamingSetup.svelte';
  import GamingOffer from './GamingOffer.svelte';
  import GamingWatches from './GamingWatches.svelte';
  import GamingLedger from './GamingLedger.svelte';
  import GamingTabs from './GamingTabs.svelte';
  import { showItemArt } from '../../ui/item-art-viewer.svelte';
  import type { SellRow } from '../../contracts/selling';
  import type { Market, OverlaySettings, OverlayStatus, TradeAllowance } from '../../contracts/data';
  import type { PriceRule } from '../../domain/price-rule';
  import type { OrdersController } from '../orders/controller.svelte';
  import type { HiddenListings } from '../orders/hidden-listings.svelte';
  import type { Freshness } from '../../ui/format';
  import type { AutoScanController } from '../inventory/auto-scan.svelte';

  /** Sections whose rows name an item, so View opens its details. */
  const WITH_DETAILS: Section[] = ['sell', 'watches', 'ledger'];

  let { ordersIssues, market, priceRule, bulkSlugs, liveListed, results, ready, pending, hasInventory, restoring = false, canList, blockReason, actionLabel, oncheck, adviceError, adviceRetrying, historyNote, calculationError, marketLoadError, marketReloading, marketFreshness, marketStaleness, onreloadmarket, onretry, tradeAllowance, scanning, scanText, scanProblem = null, onretryscan, ondismissscan, wfmStatus, ordersUnlocking = false, autoScan, overlayPort, orders: ordersController, hidden, section = $bindable('sell'), onlist, onscan, onauth, onsignout, ondesktop, noPicks, onkeep, ondefaultview, filters }: {
    filters: Pick<FilterController, 'skippedView'>;
    noPicks?: NoPicks;
    onkeep?: () => void;
    ondefaultview?: () => void;
    results: SellRow[];
    ready: boolean;
    pending: boolean;
    hasInventory: boolean;
    restoring?: boolean;
    canList: boolean;
    /** Listings that need a fix; X offers "Fix all prices" only when some do. */
    ordersIssues: number;
    market: Market | null;
    priceRule: PriceRule;
    bulkSlugs: ReadonlySet<string> | null;
    liveListed?: (row: SellRow) => number;
    blockReason: string | null;
    actionLabel: string | null;
    oncheck: () => void;
    adviceError: string | null;
    adviceRetrying: boolean;
    historyNote: 'loading' | 'missing' | null;
    calculationError: string | null;
    marketLoadError: string | null;
    marketReloading: boolean;
    marketFreshness?: Freshness;
    /** Age of the price snapshot, e.g. "3 d ago"; null when unknown. */
    marketStaleness?: string | null;
    onreloadmarket: () => void;
    onretry: () => void;
    tradeAllowance: TradeAllowance | null;
    scanning: boolean;
    scanText: string;
    /** The last scan failed or found nothing to trade; kept while it is retried. */
    scanProblem?: { noTradeables: boolean; error: string } | null;
    onretryscan?: () => Promise<void>;
    ondismissscan?: () => void;
    wfmStatus: { logged_in: boolean; unlocked: boolean } | null;
    autoScan: AutoScanController;
    overlayPort: {
      getOverlaySettings(): Promise<OverlaySettings>;
      updateOverlaySettings(settings: OverlaySettings): Promise<OverlaySettings>;
      overlayStatus(): Promise<OverlayStatus>;
    };
    orders: OrdersController;
    hidden?: HiddenListings;
    /** The section on screen. */
    section?: Section;
    /** The saved sign-in is being opened quietly for Orders. */
    ordersUnlocking?: boolean;
    onlist: (rows?: SellRow | SellRow[]) => void;
    onscan: () => void;
    onauth: (code: 'needs_login' | 'needs_unlock') => void;
    onsignout: () => Promise<void>;
    ondesktop: () => void;
  } = $props();

  let root = $state<HTMLElement>();
  let sell = $state<{ secondary(): void }>();
  let rewards = $state<{ secondary(): void }>();
  let orders = $state<{ secondary(): void }>();
  // Sell opened Orders on the hidden listings; over once the player leaves.
  let hiddenOnly = $state(false);
  let watches = $state<{ secondary(): void }>();
  let watchCount = $state(0);

  let overlay = $state<OverlaySettings | null>(null);
  let overlayStatus = $state<OverlayStatus | null>(null);
  async function refreshOverlay() {
    try {
      [overlay, overlayStatus] = await Promise.all([overlayPort.getOverlaySettings(), overlayPort.overlayStatus()]);
    } catch (error) { console.error(error); }
  }
  async function setOverlay(enabled: boolean) {
    if (!overlay) return;
    try {
      overlay = await overlayPort.updateOverlaySettings({ ...overlay, enabled });
      overlayStatus = await overlayPort.overlayStatus();
    } catch (error) { console.error(error); }
  }
  const connect = () => onauth(wfmStatus?.logged_in ? 'needs_unlock' : 'needs_login');

  // Waits for the shown section's default control; any input from the player
  // ends the wait.
  let settleFocus = () => {};
  function show(next: Section, onlyHidden = hiddenOnly && next === section) {
    hiddenOnly = onlyHidden;
    section = next;
    void refreshOverlay();
    settleFocus();
    // The new section's default control takes focus, so A works at once. Two
    // shows in one pad frame queue two of these; each ends the wait before it.
    queueMicrotask(() => {
      settleFocus();
      const pane = root?.querySelector<HTMLElement>('.gm-pane:not([hidden])');
      settleFocus = pane ? focusSectionDefault(pane) : () => {};
    });
  }
  function details() {
    const row = document.activeElement instanceof HTMLElement ? document.activeElement.closest<HTMLElement>('[data-item-slug]') : null;
    if (!row || !root?.contains(row) || !row.dataset.itemSlug) return;
    showItemArt({ slug: row.dataset.itemSlug, name: row.dataset.itemName ?? row.dataset.itemSlug, opener: row });
    // The viewer opens on its next render. Copy name takes the focus there
    // instead of Close, so A copies rather than shutting what was just opened.
    requestAnimationFrame(() => document.querySelector<HTMLElement>('dialog.item-art-viewer[open] [data-pad-default]')?.focus({ preventScroll: true }));
  }
  // The notice goes with the cursor on it. The control nearest to it may list
  // every pick, so the cursor goes to the section's next step instead.
  async function leavesNotice(act: () => unknown) {
    await act();
    await tick();
    if (root && document.activeElement === document.body) focusNextStep(root);
  }
  // A scan clears its last failure as it starts; asked for as a retry, the
  // notice stays until the scan settles, wherever it was started from.
  function scan() {
    if (scanning) return;
    if (scanProblem && onretryscan) void leavesNotice(onretryscan);
    else onscan();
  }
  const step = (by: number) => show(SECTIONS[(SECTIONS.indexOf(section) + by + SECTIONS.length) % SECTIONS.length]);

  onMount(() => {
    void refreshOverlay();
    const refresh = () => void refreshOverlay();
    window.addEventListener('focus', refresh);
    // Captured before the navigator acts on the same input, so a section it
    // opens starts a wait of its own.
    const acted = () => settleFocus();
    window.addEventListener('keydown', acted, true);
    root!.addEventListener('pointerdown', acted, true);
    const stop = startNavigator(root!, {
      back: () => { if (section !== 'sell') show('sell'); },
      prev: () => step(-1),
      next: () => step(1),
      menu: () => show('setup'),
      scan,
      secondary: () => ({ sell, rewards, orders, watches, ledger: undefined, setup: undefined })[section]?.secondary(),
      details: () => { if (WITH_DETAILS.includes(section)) details(); },
    }, acted);
    show('sell');
    return () => { stop(); settleFocus(); window.removeEventListener('focus', refresh); window.removeEventListener('keydown', acted, true); root?.removeEventListener('pointerdown', acted, true); };
  });

  let secondaryLabel = $derived(({ sell: !hasInventory ? '' : canList ? t('gaming.listAll') : (actionLabel ?? t('sell.checkListings')), rewards: t('gaming.refresh'), orders: ordersIssues && !hiddenOnly ? t('gaming.fixAll') : '', watches: watchCount ? t('watches.checkNow') : '', ledger: '', setup: '' })[section]);
  // Blank until the sign-in state is read: "not connected" before then would be a guess.
  let wfmText = $derived(!wfmStatus ? '' : !wfmStatus.logged_in ? t('gaming.wfmSignedOut') : wfmStatus.unlocked ? t('gaming.wfmSignedIn') : t('gaming.wfmLocked'));
</script>

<div class="gaming" bind:this={root}>
  <header class="gm-rail">
    <span class="gm-brand" aria-hidden="true"></span>
    <kbd class="gm-key small">LB</kbd>
    <GamingTabs {section} onshow={(next) => show(next)} />
    <kbd class="gm-key small">RB</kbd>
    <p class="gm-status" role="status">{scanning ? t('gaming.scanning') : scanText}{#if wfmText}{' · '}{wfmText}{/if}</p>
  </header>
  <div class="gm-notices"><SkippedPageNotice {filters} gaming ondismissed={() => root && focusNextStep(root)} />{#if scanProblem}<GamingScanNotice problem={scanProblem} {hasInventory} {scanning} onretry={scan} ondismiss={() => void leavesNotice(() => ondismissscan?.())} />{/if}<GamingOffer /></div>
  <main class="gm-body">
    <div class="gm-pane" hidden={section !== 'sell'}><GamingSell bind:this={sell} {hidden} onopenhidden={() => show('orders', true)} {noPicks} {onkeep} {ondefaultview} {results} {market} {priceRule} {bulkSlugs} {liveListed} {ready} {pending} {hasInventory} {restoring} {canList} {blockReason} {actionLabel} {tradeAllowance} {adviceError} {adviceRetrying} {historyNote} {calculationError} {marketLoadError} {marketReloading} {marketFreshness} {marketStaleness} {onreloadmarket} {onlist} {oncheck} {onretry} /></div>
    <div class="gm-pane" hidden={section !== 'rewards'}><GamingRewards bind:this={rewards} settings={overlay} status={overlayStatus} onenable={() => void setOverlay(true)} /></div>
    <div class="gm-pane" hidden={section !== 'orders'}><GamingOrders bind:this={orders} controller={ordersController} active={section === 'orders'} {hidden} {hiddenOnly} onshowall={() => show('orders', false)} {wfmStatus} unlocking={ordersUnlocking} onconnect={connect} onsignin={() => onauth('needs_login')} /></div>
    <div class="gm-pane" hidden={section !== 'watches'}><GamingWatches bind:this={watches} active={section === 'watches'} oncount={(count) => (watchCount = count)} /></div>
    <div class="gm-pane" hidden={section !== 'ledger'}><GamingLedger {market} active={section === 'ledger'} /></div>
    <div class="gm-pane" hidden={section !== 'setup'}>
      <GamingSetup {scanning} {scanText} autoScanOn={autoScan.settings?.enabled ?? null} {overlay} {wfmStatus}
        onscan={scan} onautoscan={(on) => { if (autoScan.settings) void autoScan.save({ ...autoScan.settings, enabled: on }); }}
        onoverlay={(on) => void setOverlay(on)} onconnect={connect} {onsignout} {ondesktop} />
    </div>
  </main>
  <footer class="gm-legend" aria-label={t('gaming.sections')}>
    <span><kbd class="gm-key">A</kbd>{t('gaming.legendSelect')}</span>
    <span><kbd class="gm-key">B</kbd>{t('gaming.legendBack')}</span>
    {#if secondaryLabel}<span><kbd class="gm-key">X</kbd>{secondaryLabel}</span>{/if}
    {#if WITH_DETAILS.includes(section)}<span><kbd class="gm-key" aria-label={t('gaming.viewButton')}><svg class="gm-view" viewBox="0 0 16 16" aria-hidden="true"><rect x="1.5" y="1.5" width="9" height="9" /><rect x="5.5" y="5.5" width="9" height="9" /></svg></kbd>{t('gaming.legendDetails')}</span>{/if}
    <span><kbd class="gm-key">Y</kbd>{t('gaming.legendScan')}</span>
    <span><kbd class="gm-key">LB</kbd><kbd class="gm-key">RB</kbd>{t('gaming.legendSection')}</span>
  </footer>
</div>

<style>
  .gaming {
    display: grid;
    /* The notices row is empty, and takes no height, until there is a hit. */
    grid-template-rows: auto auto 1fr auto;
    height: 100vh;
    background: var(--bg);
    color: var(--fg);
    font-family: var(--font-body);
  }
  .gm-rail {
    display: flex;
    align-items: center;
    gap: var(--s3);
    padding: 0 var(--s4);
    /* Room above and below a tab for the cursor's outline, which reaches 5px
       past it; the window edge would clip it otherwise. */
    min-height: 3.5rem;
    background: var(--rail-bg);
    color: var(--rail-fg);
    border-bottom: 2px solid var(--rail-edge);
  }
  .gm-brand { width: 0.75rem; height: 0.75rem; background: var(--rail-fg); flex: none; }
  .gm-status { margin: 0 0 0 auto; color: var(--rail-muted); font-size: var(--text-caption); text-align: right; }
  .gm-body { overflow: hidden; padding: var(--s4) var(--s5); min-height: 0; }
  .gm-pane { height: 100%; }
  .gm-pane[hidden] { display: none; }
  .gm-legend {
    display: flex;
    flex-wrap: wrap;
    gap: var(--s5);
    padding: var(--s2) var(--s5);
    border-top: 1px solid var(--border);
    background: var(--panel);
    font-family: var(--font-ui);
    font-size: var(--text-control);
  }
  .gm-legend span { display: inline-flex; align-items: center; gap: var(--s2); }

  .gaming :global(.gm-key) {
    display: inline-grid;
    place-items: center;
    min-width: 1.75rem;
    height: 1.75rem;
    padding: 0 var(--s1);
    border: 1px solid currentColor;
    font-family: var(--font-mono);
    font-size: var(--text-caption);
    font-weight: 600;
  }
  .gaming :global(.gm-key.small) { min-width: 1.5rem; height: 1.5rem; }
  /* View's two squares, as the button is printed on a Steam Deck. */
  .gm-view { width: 1rem; height: 1rem; fill: none; stroke: currentColor; stroke-width: 1.5; }
  .gaming :global(.gm-section) { display: flex; flex-direction: column; gap: var(--s3); height: 100%; min-height: 0; }
  .gaming :global(.gm-section > .gm-list) { flex: 1; min-height: 0; }
  .gaming :global(.gm-notice) { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2) var(--s4); padding: var(--s3) var(--s4); border: 1px solid var(--border); background: var(--panel); }
  .gaming :global(.gm-notice[data-tone='bad']) { box-shadow: inset 3px 0 0 var(--bad); }
  .gaming :global(.gm-notice p) { margin: 0; flex: 1 1 20rem; }
  .gaming :global(.gm-head) { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2) var(--s4); }
  .gaming :global(.gm-head h2) { margin: 0; font-family: var(--font-ui); font-size: var(--text-heading); }
  .gaming :global(.gm-head p) { margin: 0; }
  .gaming :global(.gm-head .gm-action) { margin-left: auto; }
  .gaming :global(.gm-list) { list-style: none; margin: 0; padding: 0 var(--s1) var(--s4) 0; overflow-y: auto; display: grid; gap: var(--s2); align-content: start; }
  .gaming :global(.gm-row) {
    display: flex;
    align-items: center;
    gap: var(--s4);
    width: 100%;
    min-height: 3.5rem;
    padding: var(--s2) var(--s4) var(--s2) var(--s5);
    border: 1px solid var(--border);
    background: var(--panel);
    color: var(--fg);
    font: inherit;
    text-align: left;
    cursor: pointer;
  }
  .gaming :global(.gm-row:disabled) { cursor: default; border-style: dotted; }
  /* A blocked pick stays readable and reachable, so the player can still walk
     the picks; its verb is dotted, as a disabled control's edge is. */
  .gaming :global(.gm-row[aria-disabled="true"]) { opacity: 1; cursor: default; }
  .gaming :global(.gm-row[aria-disabled="true"] .gm-verb) { border-style: dotted; }
  .gaming :global(.gm-row.static) { cursor: default; }
  /* A watch that hit is something to act on: the ink action edge. */
  .gaming :global(.gm-row.hit) { box-shadow: inset 3px 0 0 var(--fg); }
  .gaming :global(.gm-main) { display: grid; gap: 0.125rem; flex: 1; min-width: 0; }
  .gaming :global(.gm-name) { font-weight: 600; overflow-wrap: anywhere; }
  .gaming :global(.gm-sub) { color: var(--muted); font-size: var(--text-caption); }
  .gaming :global(.gm-figs) { display: grid; justify-items: end; gap: 0.125rem; }
  .gaming :global(.gm-big) { font-size: var(--text-metric-lg); font-weight: 600; }
  .gaming :global(.gm-big .unit) { font-size: var(--text-caption); font-weight: 400; color: var(--muted); margin-left: 0.125rem; }
  .gaming :global(.gm-verb), .gaming :global(.gm-switch) {
    min-width: 4.5rem;
    padding: var(--s1) var(--s3);
    border: 1px solid var(--border);
    font-family: var(--font-ui);
    text-align: center;
  }
  .gaming :global(.gm-switch.on) { background: var(--ink-bar); color: var(--on-ink); border-color: var(--ink-bar); }
  .gaming :global(.gm-action) {
    display: inline-flex;
    align-items: center;
    gap: var(--s2);
    min-height: 3rem;
    padding: 0 var(--s4);
    border: 1px solid var(--border);
    background: var(--panel);
    color: var(--fg);
    font: inherit;
    font-family: var(--font-ui);
    cursor: pointer;
  }
  .gaming :global(.gm-action.primary) { background: var(--ink-bar); color: var(--on-ink); border-color: var(--ink-bar); }
  .gaming :global(.gm-action[aria-disabled="true"]) { color: var(--muted); cursor: default; }
  .gaming :global(.gm-empty) { display: grid; gap: var(--s3); justify-items: start; align-content: start; max-width: 40rem; padding: var(--s4) 0; }
  .gaming :global(.gm-empty p) { margin: 0; }
  .gaming :global(.gm-cards) { list-style: none; margin: 0; padding: 0; display: grid; grid-template-columns: repeat(4, minmax(0, 1fr)); gap: var(--s3); align-content: start; }
  .gaming :global(.gm-card) { display: grid; gap: var(--s1); align-content: start; min-height: 9rem; padding: var(--s4); border: 1px solid var(--border); background: var(--panel); }
  .gaming :global(.gm-card.best) { border-width: 2px; border-color: var(--fg); }
  .gaming :global(.gm-tags) { display: flex; flex-wrap: wrap; gap: var(--s1); }
  .gaming :global(.gm-tip) { margin: 0; font-size: var(--text-caption); }
</style>
