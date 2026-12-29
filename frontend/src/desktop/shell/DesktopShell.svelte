<script lang="ts">
  import { formatLocale, i18n, t } from '../../i18n/i18n.svelte';
  import { richParts } from '../../i18n/message';
import KeyboardNavigation from '../../ui/KeyboardNavigation.svelte';
import KeyLegend from './KeyLegend.svelte';
import NavIcon from './NavIcon.svelte';
import { SidebarLayout, SIDEBAR_MAX } from './sidebar.svelte';
import { createDesktopSession } from './desktop-session.svelte';
import { createSellWorkspace } from '../selling/sell-workspace.svelte';
import StatusStrip from './StatusStrip.svelte';
import FeedbackDialog from '../../features/feedback/FeedbackDialog.svelte';
import PointAndReport from '../../features/report/PointAndReport.svelte';
  import { windowRect } from '../../features/report/report';
import PendingBatchBanner from '../selling/PendingBatchBanner.svelte';
import BaroView from '../baro/BaroView.svelte';
import MarketAnnouncement from '../../features/announcements/MarketAnnouncement.svelte';
import CalendarView from '../../features/calendar/CalendarView.svelte';
import RelicPlannerView from '../relics/RelicPlannerView.svelte';
import { CrackAnyway } from '../relics/crack-anyway.svelte';
import { RelicOrder } from '../relics/relic-order.svelte';
import SetPicksView from '../selling/SetPicksView.svelte';
import { createSetPicks } from '../selling/set-picks.svelte';
import { ActivityLog } from './activity.svelte';
import { ListingReceipts, type ListingReceipt } from '../selling/receipts.svelte';
import { createOrdersController } from '../orders/controller.svelte';
import { HiddenListings } from '../orders/hidden-listings.svelte';
import type { Section } from '../gaming/sections';
import type { ItemResult, PlanResponse, TradeAllowance } from '../../contracts/data';

  import { loadMarket } from '../../adapters/market';
  import { loadCatalogs } from '../../adapters/catalogs';
  import { windowChrome } from '../../adapters/window';
  import ResizeEdges from './ResizeEdges.svelte';
  // The design preview fakes the desktop runtime in a browser tab, which has
  // no transparent window to draw the Linux frame's shadow into.
  const previewWindow = new URLSearchParams(location.search).has('preview-desktop');
  import { isDesktopRuntime } from '../../adapters/runtime';
  import { reportPageFailure } from '../../adapters/page-failures';
  import { affectingCount } from '../../domain/calendar-events';
  import { savedCalendar } from '../../features/calendar/saved';
  import CrashNotice from './CrashNotice.svelte';
  import SkippedPageNotice from './SkippedPageNotice.svelte';
  import { TauriTransport, parseScanPayload } from '../../adapters/desktop';
  import { useDesktopServices } from './desktop-context';
  const { desktopAccessStatus, desktopWfmStatus, desktopWfmLogout, listenForTauriEvent, desktopProtectionState, desktopSaveProtectionPlan, desktopKeepSettings, normalizeInventoryNative } = useDesktopServices();
  import { ProtectionController } from '../selling/protection.svelte';
  import ProtectedPlan from '../selling/ProtectedPlan.svelte';
  import { captureDiagnostics, webviewMajor, type WfmSession } from '../../features/feedback/feedback';
  import { humanError, DesktopCmdError } from '../../contracts/errors';
  import type { OwnOrder } from '../../contracts/generated/desktop';
  import { humanWindow } from '../../ui/format';
  import { decodeChange } from '../../ui/decode';
  import { enterView, followSelection, readFigures, settleMotion, stampReceipts, startMotion, sweepScan, type Figures } from '../../ui/motion';
  import { busy, focusLater } from '../../ui/keyboard-actions';
  
  import { onDestroy, onMount, tick, untrack } from 'svelte';
  import Faq from '../../features/faq/Faq.svelte';
  import { FilterController, type View } from '../selling/filters.svelte';
  import { ListingController, WfmAccessController } from '../selling/controller.svelte';
  import { InventoryController } from '../inventory/controller.svelte';
  import { AutoScanController } from '../inventory/auto-scan.svelte';
  import { AppIconController } from '../settings/app-icon.svelte';
  import { PresenceController } from '../presence/presence.svelte';
  import ListingReviewModal from '../selling/ListingReviewModal.svelte';
  import MyOrdersPanel from '../orders/MyOrdersPanel.svelte';
  import WatchlistPanel from '../watches/WatchlistPanel.svelte';
  import NotificationInbox from '../notifications/NotificationInbox.svelte';
  
import { ALLOWANCE_CHANGED_EVENT, ANNOUNCEMENTS_CHANGED_EVENT } from '../../contracts/events';
  import LedgerPanel from '../ledger/LedgerPanel.svelte';
  import MarketBrowser from '../../features/market/MarketBrowser.svelte';
  import DesktopUpdateBanner from '../updates/DesktopUpdateBanner.svelte';
  import WatchOfferBanner from '../watches/WatchOfferBanner.svelte';
  import { UpdateController } from '../updates/update-controller.svelte';
  import WfmAuthDialogs from '../account/WfmAuthDialogs.svelte';
  import ExportImportDialogs from '../inventory/ExportImportDialogs.svelte';
  import SellPane from '../selling/SellPane.svelte';
  import TradeSessionPane from '../selling/TradeSessionPane.svelte';
  import RivensPanel from '../rivens/RivensPanel.svelte';
  import ThemeSwitcher from '../../ui/ThemeSwitcher.svelte';
  import UpdateNotes from '../updates/UpdateNotes.svelte';
  import ItemArtViewer from '../../ui/ItemArtViewer.svelte';
  import LanguagePicker from './LanguagePicker.svelte';
  import { rewardLanguageFor } from './language-choice';
  import type { LanguageCode } from '../../i18n/languages';
  import SettingsPanel from '../settings/SettingsPanel.svelte';
  import GamingShell from '../gaming/GamingShell.svelte';
  import SharingPrompt from '../settings/SharingPrompt.svelte';
  import SupportPrompt from '../community/SupportPrompt.svelte';
  import NewYearCard from '../seasonal/NewYearCard.svelte';
  import FallingSnow from '../seasonal/FallingSnow.svelte';
  import SeasonalLights from '../seasonal/SeasonalLights.svelte';
  import { inSeason, SeasonalLook } from '../seasonal/season.svelte';
  import { PromptSession } from '../prompts/prompt-session.svelte';
  import { PROMPT_ORDER, SUPPORT_URL } from '../prompts/policies';
  import RoutinesPanel from '../routines/RoutinesPanel.svelte';
  import { RoutineController } from '../routines/controller.svelte';
  import { resolveRivens } from '../../domain/rivens';

  import { buildMetaDrift } from '../../domain/meta-drift';

  import { interruptedBatch, slugName } from '../../domain/listing-plan';

  const APP_COMMIT = __APP_COMMIT__;
  import type { StateStore } from '../../contracts/state-store';
  import type { ListingCandidate } from '../../contracts/listing';
  import { reviewRow, sessionReviewRows } from '../selling/listing-review.svelte';
  import LoadingRows from '../../ui/LoadingRows.svelte';
  import RetryNotice from '../../ui/RetryNotice.svelte';
  import { PricingController } from '../settings/pricing.svelte';
  import { MAX_PLAN_ITEMS } from '../../domain/limits';
  import type { SettingsTarget } from '../settings/sections.svelte';
  import type { ThemeController } from '../../ui/theme';
  import { DisplayController, provideDisplay } from '../../ui/display.svelte';

  import MetaDriftPanel from '../../features/market/MetaDriftPanel.svelte';

  // Desktop (Tauri) vs hosted informational (browser) is decided once at boot.
  // The hosted site is informational only: market data + the desktop showcase,
  // no files. Everything interactive - scan, list, orders, login - lives in the
  // desktop app, driven by the wfm_session commands.
  let updateNotesRef: UpdateNotes;
  // Set only by the inbox's settings link; every other way in opens the top.
  let settingsSection = $state<SettingsTarget | null>(null);
  // Settings people look for by name ("dark mode", "popups") rather than by view.
  const openSettings = (section: NonNullable<typeof settingsSection>) => { settingsSection = section; filters.setView('settings'); };
  let settingsDestinations = $derived([
    { label: t('shell.go.appearance'), keywords: 'dark light theme colour color mode language app icon item pictures visual compact', run: () => openSettings('appearance') },
    { label: t('shell.go.selling'), keywords: 'price rule suggested price offset reprice median lowest ask undercut', run: () => openSettings('selling') },
    { label: t('shell.go.notifications'), keywords: 'popups alerts sounds in game price watches inbox', run: () => openSettings('notifications') },
    { label: t('shell.go.scan'), keywords: 'auto scan cadence rescan', run: () => openSettings('scan') },
    { label: t('shell.go.account'), keywords: 'warframe.market sign in log out status presence online invisible', run: () => openSettings('account') },
    { label: t('shell.go.overlay'), keywords: 'reward screen ocr', run: () => openSettings('overlay') },
    { label: t('shell.go.updates'), keywords: 'update version install what\'s new release', run: () => openSettings('updates') },
    { label: t('shell.go.privacy'), keywords: 'privacy usage statistics price sharing diagnostics telemetry', run: () => openSettings('privacy') },
  ]);

  const notesServices = useDesktopServices();
  const transport = new TauriTransport();
  const marketAccess = new WfmAccessController({ desktopAccessStatus, listenForTauriEvent });
  onMount(() => marketAccess.start());
  // Persistence seam: localStorage in the browser, SQLite-over-IPC in desktop.
  // Selected + primed in main.ts and passed in, so the scalar-setting `$state`
  // initializers below read synchronously with no first-paint flash. Snapshot
  // methods are async. `theme` is the boot-time ThemeController driven by
  // Settings → Appearance.
  let { store, theme, keepCopies }: { store: StateStore; theme: ThemeController; keepCopies: number | null } = $props();
  const updates = untrack(() => new UpdateController(notesServices, store));
  onMount(() => updates.start());
  const filters = untrack(() => new FilterController(store, keepCopies));
  const prompts = untrack(() => new PromptSession(store, PROMPT_ORDER));
  const seasonal = untrack(() => new SeasonalLook(store));
  const routines = untrack(() => new RoutineController(store));
  const sidebar = untrack(() => new SidebarLayout(store));
  let shellElement = $state<HTMLElement>();
  /** A view can open from anywhere, so the list of views follows it, and again
   *  when the window gets shorter; otherwise it stays where the player scrolled it. */
  const showCurrentView = (list: HTMLElement) => {
    void effectiveView;
    const nudge = (before: number, after: number) => (before < 0 ? before : Math.max(after, 0));
    const show = () => {
      const current = list.querySelector('[aria-current="page"]')?.getBoundingClientRect();
      if (!current) return;
      const box = list.getBoundingClientRect();
      const fade = parseFloat(getComputedStyle(list).scrollPaddingBottom) || 0;
      list.scrollTop += nudge(current.top - box.top - fade, current.bottom - box.bottom + fade);
      list.scrollLeft += nudge(current.left - box.left, current.right - box.right);
    };
    show();
    let height = list.clientHeight, frame = 0;
    const settle = () => {
      if (list.clientHeight < height) show();
      height = list.clientHeight;
    };
    const resize = typeof ResizeObserver === 'undefined' ? null : new ResizeObserver(() => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(settle);
    });
    resize?.observe(list);
    return () => { resize?.disconnect(); cancelAnimationFrame(frame); };
  };
  function startResize(event: PointerEvent) {
    if (event.button !== 0 || !shellElement) return;
    event.preventDefault();
    const handle = event.currentTarget as HTMLElement;
    handle.setPointerCapture(event.pointerId);
    const left = shellElement.getBoundingClientRect().left;
    const move = (e: PointerEvent) => sidebar.dragTo(e.clientX - left);
    const end = () => { handle.removeEventListener('pointermove', move); sidebar.save(); };
    handle.addEventListener('pointermove', move);
    handle.addEventListener('lostpointercapture', end, { once: true });
  }
  // On the rail the labels are hidden, so the entry under the pointer or
  // keyboard names itself beside the rail. One tip, fixed to the window, so the
  // scrolling view list cannot clip it.
  let tip = $state<{ text: string; top: number; left: number } | null>(null);
  function showTip(event: Event) {
    if (!sidebar.collapsed || matchMedia('(max-width: 900px)').matches) { tip = null; return; }
    const target = (event.target as Element | null)?.closest<HTMLElement>('.nav-item, .project-link, .feedback-trigger, .rail-toggle');
    if (!target) { tip = null; return; }
    const label = target.querySelector('.label')?.textContent?.trim() ?? target.getAttribute('aria-label') ?? target.textContent?.trim() ?? '';
    const badge = target.querySelector('.badge')?.textContent?.trim();
    const box = target.getBoundingClientRect();
    tip = { text: badge && badge !== '-' ? `${label} · ${badge}` : label, top: box.top + box.height / 2, left: box.right + 6 };
  }
  const hideTip = () => { tip = null; };
  const inventory = untrack(() => new InventoryController(store, transport, { loadMarket, loadCatalogs, normalizeInventory: normalizeInventoryNative }));
  // The Keep editor is the one place that saves what the player keeps; every
  // view's strip then reads the same count.
  const protection = new ProtectionController({ desktopProtectionState, desktopKeepSettings, desktopSaveProtectionPlan: async (plan, copies, ranked) => {
    await desktopSaveProtectionPlan(plan, copies, ranked);
    if (copies !== null) filters.keepSaved(copies);
  } }, {
    // Each holdings read brings the orders it was counted with, so what may be
    // listed and what is listed come from one answer.
    begin: () => orders.begin(), adopt: (read, began) => orders.adopt(read, began), refresh: () => orders.refresh(),
  });
  const listing = new ListingController({ getPendingPlan: () => transport.getPendingPlan(), resumePendingPlan: resumeBatch, discardPendingPlan: () => transport.discardPendingPlan(), status: desktopWfmStatus, logout: desktopWfmLogout }, (code, next) => wfmAuthDialogsRef?.open(code, next));
  const activity = new ActivityLog();
  const workspace = createSellWorkspace({ inventory, filters, protection, listing, services: notesServices, getView: () => effectiveView, getNow: () => session.displayNow });
  let allocationMatches = $derived(workspace.allocationMatches);
  let unknownSlugs = $derived(workspace.unknownSlugs);
  let guidanceUnavailable = $derived(workspace.guidanceUnavailable);
  let listingBlockReason = $derived(workspace.listingBlockReason);
  let listingQuantitiesKnown = $derived(workspace.listingQuantitiesKnown);
  let estimatedGuidance = $derived(workspace.estimatedGuidance);
  let listingActionLabel = $derived(workspace.listingActionLabel);
  let listingAction = $derived(workspace.listingAction);
  // An unresolved goal blocks listing with the orders read fine, so their
  // totals stay; any other estimate means the listings are not known.
  let listingsUnknown = $derived(estimatedGuidance && listingAction !== 'keep');
  let availability = $derived(workspace.availability);
  let guidanceAvailability = $derived(workspace.guidanceAvailability);
  let guidanceOwned = $derived(workspace.guidanceOwned);
  let results = $derived(workspace.results);
  let visibleColumns = $derived(workspace.visibleColumns);
  let presetSort = $derived(workspace.presetSort);
  // Each orders fetch or change re-reads native holdings for the Keep status.
  const refreshHoldings = () => void protection.refresh();
  let filterState = $derived(workspace.filterState);
  let adviceMap = $derived(workspace.adviceMap);
  let calculationError = $derived(workspace.calculationError);
  let calculationPending = $derived(workspace.calculationPending);
  let calculationsReady = $derived(workspace.calculationsReady);
  let listableRows = $derived(workspace.listableRows);
  let setRecos = $derived(workspace.setRecos);
  let availableTags = $derived(workspace.availableTags);
  let availableTypes = $derived(workspace.availableTypes);
  let totalPotential = $derived(workspace.totalPotential);
  let prevSummary = $derived(workspace.prevSummary);
  let sinceScan = $derived(workspace.sinceScan);
  let emptyReason = $derived(workspace.emptyReason);
  let advisorResult = $derived(workspace.advisorResult);
  let defaultFacts = $derived(workspace.defaultFacts);
  let setResult = $derived(workspace.setResult);
  const setPicks = createSetPicks({
    get active() { return visited.has('sets'); }, get epoch() { return workspace.calculationEpoch; }, get market() { return inventory.market; },
    get recos() { return workspace.setRecos; }, get completeSets() { return workspace.completeSets; }, get setsPhase() { return workspace.completeResult.phase; }, get setsError() { return workspace.completeResult.error; }, get sellable() { return workspace.availableOwned; },
    get copies() { return workspace.guidanceAvailability; }, get facts() { return workspace.defaultFacts.value; }, get advice() { return workspace.adviceMap; },
    listedFor: (row) => workspace.listedFor(row),
  }, notesServices);
  let relicResult = $derived(workspace.relicResult);
  let voidTrader = $derived(workspace.voidTrader);
  let ducatStats = $derived(workspace.ducatStats);
  let showBaroCard = $derived(workspace.showBaroCard);
  let baroState = $derived(workspace.baroState);
  // Automatic scanning. The hold is driven by the two places a new snapshot
  // would invalidate work in progress: an open review (it carries price and
  // quantity edits) and the Trade Session view (a batch is tied to the snapshot
  // it was prepared from).
  const autoScan = new AutoScanController({
    settings: transport,
    listen: listenForTauriEvent,
    parse: parseScanPayload,
    adopt: (data, snapshotId) => inventory.adoptScan(data, snapshotId),
    isInteractive: () => listing.listingOpen || effectiveView === 'session',
  });
  // The user's warframe.market status; the native loop pushes every change.
  const presence = new PresenceController({ native: transport, listen: listenForTauriEvent });
  onMount(() => presence.start());
  // The window and tray icon colour; follows the resolved colour mode for 'match'.
  const appIcon = untrack(() => new AppIconController({ store, theme, native: transport }));
  onMount(() => appIcon.start());
  const display = untrack(() => new DisplayController(store));
  const crackAnyway = untrack(() => new CrackAnyway(store));
  const relicOrder = untrack(() => new RelicOrder(store));
  const pricing = untrack(() => new PricingController(store));
  provideDisplay(display);
  // The first launch asks for a language once; the game's own language, from
  // its log, is where the cursor starts. Undefined while that is being read.
  let askLanguage = $state(untrack(() => store.getSetting('app-language') === null));
  let gameLanguage = $state<string | null | undefined>(undefined);
  onMount(() => {
    if (!askLanguage) return;
    notesServices.desktopEelogStatus().then((status) => { gameLanguage = status.game_language ?? null; }, () => { gameLanguage = null; });
  });
  async function changeLanguage(code: LanguageCode) {
    // The same decode the first-run picker plays, so a switch reads the same everywhere.
    const reduced = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
    await decodeChange(document.querySelector('#app'), reduced ? 0 : 420, async () => {
      await i18n.use(code);
      document.documentElement.lang = i18n.tag;
    });
    await store.setSetting('app-language', code);
  }
  async function saveLanguage(code: LanguageCode) {
    await store.setSetting('app-language', code);
    // The reward language is a convenience on top: a failure leaves it following the game.
    try {
      const overlay = await transport.getOverlaySettings();
      const wanted = rewardLanguageFor(code, gameLanguage ?? null);
      if (overlay.ocrLanguage !== wanted) await transport.updateOverlaySettings({ ...overlay, ocrLanguage: wanted });
    } catch (error) {
      console.error(error);
    }
  }
  onMount(() => {
    const stopProtection = protection.start({
      listen: (event, cb) => listenForTauriEvent(event, cb),
      document,
      setInterval: (fn, ms) => window.setInterval(fn, ms),
      clearInterval: id => window.clearInterval(id),
      now: () => Date.now(),
      reviewing: () => listing.listingOpen || effectiveView === 'session',
    });
    const stopAutoScan = autoScan.start();
    void autoScan.load();
    return () => { stopProtection(); stopAutoScan(); protection.destroy(); };
  });
  $effect(() => {
    const owned = inventory.resolved.owned;
    const snapshotId = inventory.nativeSnapshotId;
    untrack(() => void protection.setInventory(owned, snapshotId, inventory.previousOwned));
  });
  // Today's trades left and which items trade in bulk, for the Top picks trade
  // split. A failed read leaves both unknown, which shows no split at all.
  let tradeAllowance = $state<TradeAllowance | null>(null);
  // null = unknown: the list needs an unlocked warframe.market session.
  let bulkSlugs = $state<ReadonlySet<string> | null>(null);
  let allowanceRequest = 0;
  async function refreshAllowance() {
    const current = ++allowanceRequest;
    try {
      const state = await notesServices.desktopTradeSessionState();
      if (current !== allowanceRequest) return;
      tradeAllowance = state?.allowance ?? null;
      bulkSlugs = state?.supported_slugs == null ? null : new Set(state.bulk_slugs);
    } catch {
      if (current === allowanceRequest) { tradeAllowance = null; bulkSlugs = null; }
    }
  }
  onMount(() => listenForTauriEvent(ALLOWANCE_CHANGED_EVENT, () => void refreshAllowance()));
  // Every way into the listing review passes its rows through here.
  const forReview = (row: ListingCandidate) => reviewRow(row, { snapshotId: inventory.nativeSnapshotId, bulkSlugs, listedFor: (r) => workspace.listedFor(r) });
  $effect(() => {
    // A new scan carries a new remaining count; unlocking or locking
    // warframe.market makes bulk status known or unknown.
    void inventory.nativeSnapshotId;
    void listing.wfmStatus?.unlocked;
    untrack(() => void refreshAllowance());
  });
  $effect(() => {
    // The Rust loop keeps the state; this only mirrors whether a listing flow
    // is open, and only when the answer changes.
    const interactive = listing.listingOpen || effectiveView === 'session';
    untrack(() => void autoScan.setInteractive(interactive));
  });
  $effect(() => {
    const interactive = listing.listingOpen || effectiveView === 'session';
    untrack(() => updates.hold(interactive));
  });
  $effect(() => {
    // A scan the app already has on screen makes an offer redundant - adopting
    // it later would swap newer rows back to older ones.
    const shown = inventory.nativeSnapshotId;
    untrack(() => {
      const offered = autoScan.pending?.snapshotId ?? null;
      if (offered != null && shown != null && offered <= shown) autoScan.dismiss();
    });
  });

  let resolvedRivens = $derived(resolveRivens(inventory.ownedRivens, inventory.market));
  
  let hasInventory = $derived(inventory.resolved.owned.size > 0);
  let restoring = $derived(!inventory.restored && !hasInventory);
  // With no scan, saved or new, there is nothing of the player's to price, so
  // the views built on prices neither wait for the market nor stand behind its
  // failure: each shows its own empty state. Calendar shows a failure either
  // way, since its market dates are missing for everyone.
  let marketPending = $derived(!inventory.market && !inventory.marketLoadError && (restoring || hasInventory));
  let marketFailed = $derived(!inventory.market && !!inventory.marketLoadError);
  let marketBlocked = $derived(marketPending || (marketFailed && hasInventory));

  // If the persisted view is unavailable (Baro not visiting, orders on the
  // informational site), fall back to Sell rather than rendering an empty pane.
  let effectiveView = $derived.by<View>(() => {
    if (filters.view === 'baro' && !showBaroCard) return 'sell';
    if (filters.view === 'meta' && !buildMetaDrift(inventory.market) && !marketPending) return 'sell';
    return filters.view;
  });

  // Views visited this session; each stays mounted (hidden) once opened.
  let visited = $state(new Set<View>());
  $effect(() => {
    const view = effectiveView;
    untrack(() => {
      if (resetWorkspace) recoverWorkspace();
      else if (!visited.has(view)) visited = new Set([...visited, view]);
    });
  });
  // Set while a view that could not be drawn has taken down the workspace.
  let resetWorkspace: (() => void) | null = null;
  // Only the view on screen comes back: a broken one hidden behind it would
  // take the workspace down again.
  function recoverWorkspace() {
    const reset = resetWorkspace;
    resetWorkspace = null;
    visited = new Set([effectiveView]);
    reset?.();
  }

  const session = createDesktopSession({ inventory, listing, transport, store: untrack(() => store), services: notesServices, onHistoryRefreshed: () => workspace.reloadHistory() });

  let relicShowAll = $state(false);
  let relicPlan = $derived(relicResult.value);
  // Total + per-category breakdown of paths no catalog could price-match.
  // The number itself is reassurance ("the app saw these and skipped them,
  // your prime junk isn't missing"), the breakdown is hover detail.

  let unresolvedCount = $derived(
    Object.values(inventory.resolved.unresolved).reduce((s, n) => s + n, 0)
  );

  // Everything sellable - no preset/filter applied. The sidebar Sell badge
  // pins to this so it stays stable while filters change.
  let sellableCount = $derived(workspace.sellableCount);
  // When no owned row's copies are placed the count is unknown, not 0. It
  // reads every owned row, not the filtered ones, so a preset cannot turn it
  // into a number.
  let sellableUnknown = $derived(inventory.resolved.owned.size > 0 && [...inventory.resolved.owned.keys()].every((key) => workspace.quantityUnknownKeys.has(key)));
  let unresolvedSummary = $derived(
    Object.entries(inventory.resolved.unresolved)
      .map(([k, v]) => `${k}: ${v}`)
      .join(', ')
  );

  let exportImportRef = $state<{ openExport(): void; pickImport(): void }>();

  let snapshotStamp = $derived(session.snapshotStamp);
  let marketStaleness = $derived(session.marketStaleness);
  let inventoryStaleness = $derived(session.inventoryStaleness);
  let inventoryTimestamp = $derived(session.inventoryTimestamp);
  let inventoryFreshness = $derived(session.inventoryFreshness);
  let baroSurfaceAge = $derived(session.baroSurfaceAge);
  let relicSurfaceAge = $derived(session.relicSurfaceAge);
  let setSurfaceAge = $derived(session.setSurfaceAge);
  let marketFreshness = $derived(session.marketFreshness);
  let wfmLabel = $derived(session.wfmLabel);
  let notesReady = $derived(session.notesReady);
  let desktopPlatform = $derived(session.desktopPlatform);
  let desktopAppVersion = $derived(session.desktopAppVersion);
  let trayHint = $derived(session.trayHint);
  let unreadNotifications = $derived(session.unreadNotifications);
  let displayNow = $derived(session.displayNow);
  let festive = $derived(seasonal.enabled && inSeason(displayNow));
  // The Calendar's own kinds, so the count beside its link matches what it opens.
  let affectingDates = $derived(effectiveView === 'baro' || effectiveView === 'routines' ? affectingCount(inventory.market, inventory.resolved.owned, displayNow, savedCalendar(store, 'desktop').hidden, effectiveView === 'baro') : 0);
  // Bug reports ask for the version, so show it where people look for it.
  let versionLabel = $derived(desktopAppVersion ? `v${desktopAppVersion} · ${APP_COMMIT}` : APP_COMMIT);

  // One classification for the interrupted batch: an item that was never sent
  // and an item whose send outcome is unknown are different work, and the
  // banner has to offer different things for each.
  let batch = $derived(interruptedBatch(listing.pendingPlan));
  let pendingRemaining = $derived(batch?.pending ?? 0);
  let uncertainRemaining = $derived(batch?.uncertain ?? 0);
  let outstanding = $derived(pendingRemaining + uncertainRemaining);
  let ordersToFix = $derived(listing.ordersSummary?.issues ?? 0);
  // The items a saved batch still holds: a new batch must not list them again.
  let waitingSlugs = $derived(new Set((listing.pendingPlan?.items ?? []).filter(item => item.status !== 'ok').map(item => item.slug)));
  let ownedNames = $derived(new Map([...inventory.resolved.owned.values()].map(record => [record.slug, record.name])));
  const nameOf = (slug: string) => ownedNames.get(slug) ?? slugName(slug);

  // Scans report in the strip's activity cell: a user scan from the moment it
  // starts, an automatic one when it lands. Both settle on what changed.
  let scanActivity: number | null = null;
  let lastApplied: number | null = null;
  function scanSummary(): string {
    if (!inventory.previousOwned) return t('shell.scanApplied');
    let added = 0, changed = 0;
    for (const [key, d] of inventory.deltas) {
      if (!inventory.previousOwned.has(key)) added += 1;
      else if (d !== 0) changed += 1;
    }
    return added + changed === 0 ? t('shell.scanNoChanges') : t('shell.scanChanges', { changed, added });
  }
  $effect(() => {
    const pulling = inventory.pullingInventory;
    untrack(() => {
      if (pulling && scanActivity == null) scanActivity = activity.begin(t('shell.scanning'));
      else if (!pulling && scanActivity != null) {
        const id = scanActivity;
        scanActivity = null;
        if (inventory.pullError) activity.finish(id, t(inventory.noTradeables ? 'shell.scanNothing' : 'shell.scanFailed'), 'bad');
        else if (inventory.lastUpdated !== lastApplied) { lastApplied = inventory.lastUpdated; activity.finish(id, scanSummary()); }
        else activity.finish(id, t('shell.scanStopped'));
      }
    });
  });
  $effect(() => {
    // A scan landing outside a user request: the automatic scanner adopting one.
    const updated = inventory.lastUpdated;
    const fromScan = inventory.source === 'scan';
    untrack(() => {
      if (!fromScan || updated == null || updated === lastApplied || inventory.pullingInventory) return;
      lastApplied = updated;
      activity.finish(activity.begin(''), scanSummary());
    });
  });
  // Make visible from the row that was listed, without reopening the review.
  async function showOrders(ids: string[]): Promise<ItemResult[]> {
    const { results } = await activity.track(t('shell.makingVisible'), () => transport.bulkVisibility(ids, true).catch((error) => {
      // A change that failed may still have reached the market.
      if (!needsSignIn(error)) refreshHoldings();
      throw error;
    }), (r) => {
      const count = r.results.filter((x) => x.status === 'ok').length;
      return count > 1 ? t('shell.visibleCount', { count }) : t(count ? 'shell.nowVisible' : 'shell.visibilityUnchanged');
    }, () => t('shell.visibilityUnchanged'));
    madeVisible(results);
    return results;
  }
  /** Before hidden listings are shown: as the account and the scan have them
   *  now, not as they were when the line was drawn. */
  async function recheckOrders(): Promise<void> {
    if (await orders.recheck(() => (hasInventory ? protection.refresh() : orders.refresh()))) return;
    if (orders.phase === 'locked') throw new DesktopCmdError(orders.authCode ?? 'needs_unlock', '');
    throw new Error(t('sell.hiddenUnchecked'));
  }
  const needsSignIn = (error: unknown): error is DesktopCmdError => error instanceof DesktopCmdError && (error.code === 'needs_login' || error.code === 'needs_unlock');
  async function resumeBatch(): Promise<PlanResponse> {
    const before = orders.orders, plan = listing.pendingPlan;
    const response = await transport.resumePendingPlan();
    if (plan) hidden.resumed(before, plan, response?.results ?? []);
    return response;
  }
  /** Asks for the sign-in a refused change needs; else says why it failed. */
  function visibilityFailed(error: unknown): string | null {
    if (needsSignIn(error)) { void wfmAuthDialogsRef?.open(error.code as 'needs_login' | 'needs_unlock'); return null; }
    return humanError(error);
  }
  async function makeReceiptVisible(shown: ListingReceipt): Promise<void> {
    const receipt = receipts.forRow(shown.slug, shown.subtype, shown.rank);
    if (!receipt?.orderId || receipt.orderId !== shown.orderId) return;
    try { await showOrders([receipt.orderId]); } catch (error) { visibilityFailed(error); }
  }
  // Read back either way: an order warframe.market would not show may be gone.
  function madeVisible(results: ItemResult[]): void {
    receipts.markVisible(results);
    orders.confirmVisibility(results, true);
    refreshHoldings();
  }
  function sendSummary(response: PlanResponse): string {
    const ok = response.results.filter((r) => r.status === 'ok');
    const created = ok.filter((r) => r.action !== 'updated').length;
    const updated = ok.length - created;
    const open = response.results.filter((r) => r.status === 'pending' || r.status === 'uncertain_mutation').length;
    if (open > 0) return t('shell.batchInterrupted', { count: open });
    const parts = [created ? t('shell.listedHidden', { count: created }) : '', updated ? t('shell.updated', { count: updated }) : ''].filter(Boolean);
    return parts.join(' · ') || t('shell.nothingListed');
  }

  let wfmAuthDialogsRef = $state<{ open(code: string, next?: string | null): Promise<void>; tryUnlock(): Promise<'unlocked' | 'needs_login' | 'failed'> }>();
  // Gaming Orders: a saved sign-in that cannot open at all has just been
  // removed natively, so the section must offer Sign in, not Unlock.
  let ordersUnlocking = $state(false);
  async function quietUnlockForOrders(code: 'needs_login' | 'needs_unlock') {
    if (code !== 'needs_unlock' || !wfmAuthDialogsRef) return;
    ordersUnlocking = true;
    try {
      if ((await wfmAuthDialogsRef.tryUnlock()) === 'needs_login') listing.wfmStatus = await desktopWfmStatus().catch(() => listing.wfmStatus);
    } finally {
      ordersUnlocking = false;
    }
  }
  // The last sign-in or unlock failure, kept for a bug report after the dialog closes.
  let wfmAuthFailure = $state<unknown>(null);
  async function checkListingRequirements() {
    if (inventory.pullingInventory || protection.loading) return;
    if (workspace.listingAction === 'scan') {
      await inventory.pullInventory();
      await protection.refresh();
    } else if (workspace.listingAction === 'recheck') await protection.refresh();
    else if (workspace.listingAction === 'keep') await openKeepEditor();
    else await connectForListings();
  }
  // The views that draw the keep strip, and so can open its editor.
  const KEEP_VIEWS = new Set<View>(['sell', 'session', 'sets', 'baro']);
  /** Open the Keep editor from anywhere: Gaming Mode has none, so it shows
   *  the desktop layout for now without saving that as the player's choice,
   *  and a view without the keep strip gives way to Sell. */
  // A listing that sells kept copies can also be fixed by keeping fewer,
  // except while the goal does not resolve: no saved rule changes that.
  let keepRulesAction = $derived(protection.state?.goal_unresolved ? undefined : () => void openKeepEditor());
  // Only what is known to be 0: a count or rules that cannot be read may keep
  // something, and a player with rules of their own has found the editor.
  let keepsNothing = $derived(filters.reserveCopies === 0 && !!protection.savedPlan && !protection.savedPlan.goal && !Object.keys(protection.savedPlan.reserves).length);
  async function openKeepEditor(suggestCopies: number | null = null) {
    if (gamingLayout) layoutChoice = 'desktop';
    if (!KEEP_VIEWS.has(effectiveView)) filters.setView('sell');
    await tick();
    protection.requestEdit(suggestCopies);
  }
  async function connectForListings() {
    try {
      const status = await desktopWfmStatus();
      listing.wfmStatus = status;
      if (status.unlocked) await protection.refresh();
      else await wfmAuthDialogsRef?.open(status.logged_in ? 'needs_unlock' : 'needs_login');
    } catch (error) { protection.error = humanError(error); }
  }

  let feedbackRef: FeedbackDialog;
  let statusStripRef = $state<StatusStrip>();
  let feedbackFromMore = false;
  let reportRef = $state<PointAndReport>();
  // The player points at what is wrong and posts it as a GitHub issue; the
  // diagnostics dialog serves Report a bug, where there is nothing to point at.
  function startReport() { void reportRef?.start(); }
  const reportServices = {
    captureReportPicture: async () => {
      if (settleMotion()) await new Promise<void>((painted) => { requestAnimationFrame(() => setTimeout(painted, 20)); setTimeout(painted, 120); });
      return transport.captureReportPicture();
    },
    copyReportPicture: (png: string) => transport.copyReportPicture(png),
    saveReport: (report: Parameters<typeof transport.saveReport>[0]) => transport.saveReport(report),
    sendReport: (report: Parameters<typeof transport.sendReport>[0]) => transport.sendReport(report),
    showSavedReports: () => transport.showSavedReports(),
    openReports: () => transport.openReports(),
    copyText: (text: string) => transport.copyText(text),
    desktopOpenExternalUrl: (url: string) => notesServices.desktopOpenExternalUrl(url),
  };
  const osName = (platform: string | null) => (platform === 'windows' ? 'Windows' : platform === 'linux' ? 'Linux' : null);
  function reportSurface() {
    return { version: `${desktopAppVersion ?? 'Unknown version'} (build ${APP_COMMIT})`, os: osName(desktopPlatform) };
  }
  function reportContext() {
    const state = captureFeedbackState();
    return [
      { key: 'App', value: `${desktopAppVersion ?? 'unknown'} (build ${APP_COMMIT})` },
      { key: 'OS', value: [osName(desktopPlatform) ?? 'unknown', state.webview ? `WebView2 ${state.webview}` : null, state.gamingMode ? 'Gaming Mode' : null].filter(Boolean).join(' · ') },
      { key: 'View', value: state.view },
      { key: 'Market snapshot', value: inventory.market?.updated_at ?? 'not loaded' },
      { key: 'Window', value: `${state.width} × ${state.height} · ${state.theme} theme` },
    ];
  }
  function readDiagnostics() {
    return captureDiagnostics(captureFeedbackState(), {
      operation: () => notesServices.updateDiagnostics(), updateStatus: () => notesServices.updateStatus(),
      componentStates: () => transport.componentStates(), problemHistory: () => transport.getDiagnostics(),
    });
  }
  function reportBug() { feedbackRef.openFeedback(); }

  // A scan clears its last error as it starts, which would unmount the notice
  // and the focused Retry with it. The notice stays as it was until the scan
  // settles; focus then moves on only if the notice has gone.
  let retrying = $state<{ noTradeables: boolean; error: string } | null>(null);
  /** What the last scan left to say, in both layouts: it found nothing to
   *  trade, or it failed. */
  let scanProblem = $derived.by((): { noTradeables: boolean; error: string } | null => retrying
    ?? (inventory.noTradeables && inventory.pullError ? { noTradeables: true, error: inventory.pullError }
      : inventory.error || inventory.pullError ? { noTradeables: false, error: inventory.pullError ?? inventory.error ?? '' } : null));
  function dismissScanProblem(): void { inventory.error = null; inventory.pullError = null; }
  async function retryScan(): Promise<void> {
    if (inventory.pullingInventory) return;
    retrying = scanProblem;
    try {
      await inventory.pullInventory();
    } finally {
      retrying = null;
      focusLater(() => document.querySelector<HTMLElement>('[data-scan-retry]'), { ifDropped: true });
    }
  }
  function captureFeedbackState() {
    const wfmSession: WfmSession = !listing.wfmStatus ? 'unknown' : listing.wfmStatus.unlocked ? 'unlocked' : listing.wfmStatus.logged_in ? 'locked' : 'logged_out';
    const size = windowRect();
    const state = {
      capturedAt: new Date().toISOString(), build: APP_COMMIT, appVersion: desktopAppVersion, platform: desktopPlatform,
      view: showWorkspace ? effectiveView : 'landing', phase: inventory.phase,
      scanning: inventory.pullingInventory, scanError: inventory.errorFailure ?? inventory.pullFailure,
      autoScan: autoScan.status, wfmSession, wfmError: wfmAuthFailure,
      marketLoaded: !!inventory.market, marketError: inventory.marketFailure,
      theme: document.documentElement.dataset.mode ?? 'unknown', width: size.w, height: size.h,
      gamingMode: session.gamingMode, webview: webviewMajor(navigator.userAgent),
    };
    return state;
  }

  // Prompts measure use from the first launch with an inventory, and stay out
  // of trading, where they would compete with the task.
  let crashOutcome = $state<'waiting' | 'none' | 'offered'>('waiting');
  let crashActive = $derived(inventory.restored && !listing.listingOpen && effectiveView !== 'session');
  let promptsActive = $derived(hasInventory && crashOutcome === 'none' && !listing.listingOpen && effectiveView !== 'session');
  // The failed view is gone, and so is whatever had focus in it.
  function retryWorkspace() {
    recoverWorkspace();
    void tick().then(() => workspaceElement?.focus());
  }
  $effect(() => { if (hasInventory) untrack(() => prompts.launch()); });
  // Until startup has looked for a saved scan, "no inventory" is unknown, not
  // empty: show the workspace with placeholders, never the first-run page.
  let showWorkspace = $derived(hasInventory || inventory.phase === 'done' || effectiveView !== 'sell' || !inventory.restored);
  // Retaining a pane preserves its table scroll, but all panes share the page
  // scroller. Capture it before hiding the old pane and restore after layout.
  let workspaceElement = $state<HTMLElement>();
  const viewScroll = new Map<View, { top: number; left: number }>();
  let scrollingView: View | null = null;
  let scrollGeneration = 0;
  $effect.pre(() => {
    const view = effectiveView;
    const element = workspaceElement;
    const visible = showWorkspace;
    untrack(() => {
      if (!element || !visible) { scrollingView = null; ++scrollGeneration; return; }
      if (scrollingView === view) return;
      const inside = getComputedStyle(element).overflowY === 'auto';
      if (scrollingView) viewScroll.set(scrollingView, {
        top: inside ? element.scrollTop : window.scrollY,
        left: inside ? element.scrollLeft : window.scrollX,
      });
      scrollingView = view;
      const saved = viewScroll.get(view) ?? { top: 0, left: 0 };
      const generation = ++scrollGeneration;
      void tick().then(() => {
        if (generation !== scrollGeneration || !showWorkspace || effectiveView !== view) return;
        const scroller = getComputedStyle(element).overflowY === 'auto' ? element : window;
        scroller.scrollTo({ ...saved, behavior: 'instant' });
      });
    });
  });

  // Steam Gaming Mode opens the controller layout unless the player chose the
  // desktop one; the choice persists either way.
  let layoutChoice = $state(untrack(() => store.getSetting('layout')));
  let gamingLayout = $derived(layoutChoice === 'gaming' || (layoutChoice == null && session.gamingMode));
  function chooseLayout(layout: 'gaming' | 'desktop') {
    layoutChoice = layout;
    void store.setSetting('layout', layout);
  }
  // One set of orders for the whole app, read as soon as the session can and
  // kept whichever view is open: Sell, the navigation, My orders and Gaming
  // Mode all say what these say.
  let gamingSection = $state<Section>('sell');
  const orders = createOrdersController({
    get transport() { return transport; },
    get market() { return inventory.market; },
    get sessionEpoch() { return listing.sessionEpoch; },
    get accountEpoch() { return listing.accountEpoch; },
    onsession: refreshHoldings,
    onauthrequired: (code) => { if (gamingLayout) void quietUnlockForOrders(code); else void wfmAuthDialogsRef?.open(code); },
    onsummary: (summary) => { listing.ordersSummary = summary; },
    get healthPrefs() { return pricing.healthPrefs; },
    onchanged: refreshHoldings,
    onhidden: (ids) => hidden.keep(ids),
    get onkeeprules() { return keepRulesAction; },
    get active() { return gamingLayout ? gamingSection === 'orders' : effectiveView === 'orders'; },
  }, notesServices);
  onDestroy(() => orders.dispose());
  const receipts = new ListingReceipts(orders);
  const hidden = untrack(() => new HiddenListings({ get orders() { return orders.summary ? orders.orders : null; }, judged: (o) => orders.judged(o), recheck: recheckOrders, store, show: showOrders, failed: visibilityFailed }));
  let ordersBeforeSend: readonly OwnOrder[] = [];
  function openHiddenOrders() { orders.nameFilter = ''; orders.show = 'hidden'; filters.setView('orders'); }
  $effect(() => { if (listing.accountEpoch) untrack(() => receipts.accountChanged()); });
  // A listing just created that no read shows yet is asked for once more when
  // its minute is up, so a row never says Listed on the send's word for longer.
  $effect(() => {
    const at = receipts.askAgainAt;
    if (at == null) return;
    const timer = setTimeout(refreshHoldings, Math.max(at - Date.now(), 0));
    return () => clearTimeout(timer);
  });
  $effect(() => { document.documentElement.dataset.layout = gamingLayout ? 'gaming' : 'desktop'; });

  $effect(() => { if (!gamingLayout) return startMotion(); });
  const entered = new Set<View>();
  $effect(() => {
    const view = effectiveView;
    if (!showWorkspace || gamingLayout || restoring) return;
    untrack(() => {
      const first = !entered.has(view);
      const launch = entered.size === 0;
      entered.add(view);
      if (launch) return;
      void tick().then(() => { if (view === effectiveView) enterView(workspaceElement?.querySelector<HTMLElement>('.view-pane:not([hidden])'), first); });
    });
  });
  // What a scan changed is marked once its quantities are checked and priced:
  // the figures in between are estimates. One that takes too long is old news.
  const SCAN_NEWS_MS = 10_000;
  const SCAN_SETTLE_MS = 150;
  let beforeScan: { figures: Figures; at: number } | null = null;
  let scanSeen = untrack(() => inventory.lastUpdated);
  $effect.pre(() => {
    const updated = inventory.lastUpdated;
    untrack(() => {
      if (updated === scanSeen) return;
      const replaced = scanSeen != null && updated != null && inventory.source === 'scan';
      scanSeen = updated;
      beforeScan = replaced ? { figures: readFigures(shellElement), at: performance.now() } : null;
    });
  });
  // The totals follow the filters, so a filter changed meanwhile ends the comparison.
  $effect.pre(() => { void filterState; untrack(() => { beforeScan = null; }); });
  $effect(() => {
    void inventory.lastUpdated;
    if (!calculationsReady || defaultFacts.phase !== 'done' || protection.loading || !allocationMatches) return;
    if (!untrack(() => beforeScan)) return;
    const timer = setTimeout(() => {
      const before = beforeScan;
      beforeScan = null;
      if (before && performance.now() - before.at < SCAN_NEWS_MS) sweepScan(shellElement, before.figures);
    }, SCAN_SETTLE_MS);
    return () => clearTimeout(timer);
  });
  // The review covers the row it lists, so the stamp waits for it to close.
  let justListed: string[] = [];
  function showReceipts(): void {
    const slugs = justListed;
    justListed = [];
    if (slugs.length) void tick().then(() => stampReceipts(workspaceElement, slugs));
  }
</script>

{#if !gamingLayout}<a class="skip-navigation" href="#workspace" onclick={(event) => { event.preventDefault(); workspaceElement?.focus(); }}>{t('shell.skip')}</a>{/if}

<PointAndReport bind:this={reportRef} services={reportServices} context={reportContext} surface={reportSurface} diagnostics={readDiagnostics} onclosed={() => { if (feedbackFromMore) statusStripRef?.focusMore(); feedbackFromMore = false; }} />
<FeedbackDialog bind:this={feedbackRef} diagnostics={readDiagnostics} {transport} services={notesServices} />

<!-- One gate for the views built on prices: while the market is really on
     its way they hold their place, and a failed load offers the reload. -->
{#snippet marketGate(title: string)}
  <section data-shell class="view-header"><h2 data-shell>{title}</h2></section>
  {@render marketNotice()}
{/snippet}
{#snippet marketNotice()}
  {#if marketFailed}{@render marketRetry()}
  {:else}<LoadingRows framed rows={6} label={restoring ? t('shell.loadingScan') : t('shell.loadingMarket')} />{/if}
{/snippet}
{#snippet marketRetry()}
  <RetryNotice message={inventory.marketLoadError ?? ''} onretry={() => inventory.reloadMarket()} retrying={inventory.marketReloading} label={t('sell.reloadMarket')} busyLabel={t('sell.reloadingMarket')} />
{/snippet}

{#if gamingLayout}
<GamingShell noPicks={workspace.noPicks ?? 'none'} onkeep={() => openKeepEditor()} ondefaultview={() => { if (workspace.noPicks === 'min-owned') filters.minOwned = 1; filters.applyPreset('default'); }}
  ordersIssues={listing.ordersSummary?.issues ?? 0} market={inventory.market} priceRule={pricing.rule} {bulkSlugs} liveListed={(r) => workspace.listedFor(r)} {results} ready={calculationsReady && !calculationError && !workspace.picksPending} pending={!guidanceUnavailable && (workspace.picksPending || (hasInventory && !inventory.market && !inventory.marketLoadError))} {hasInventory} {restoring} canList={listingQuantitiesKnown} blockReason={workspace.listingBlockReason} actionLabel={listingActionLabel} oncheck={() => void checkListingRequirements()} adviceError={filterState.adviceOnly ? null : advisorResult.error} adviceRetrying={advisorResult.phase === 'loading'} historyNote={workspace.historyNote} calculationError={guidanceUnavailable ? null : calculationError} marketLoadError={inventory.marketLoadError} marketReloading={inventory.marketReloading} {marketFreshness} {marketStaleness} onreloadmarket={() => void inventory.reloadMarket()} onretry={() => workspace.calculationEpoch += 1} {tradeAllowance}
  scanning={inventory.pullingInventory} scanText={inventory.lastUpdated ? `${t('gaming.scannedAgo', { age: inventoryStaleness ?? t('orders.unknownTime') })}${inventory.refreshFailed ? ` · ${t('strip.refreshFailed')}` : ''}` : restoring ? t('shell.loadingScan') : t('gaming.notScanned')}
  wfmStatus={listing.wfmStatus} {ordersUnlocking} {autoScan} overlayPort={transport}
  {orders} {hidden} bind:section={gamingSection}
  onlist={(rows) => void listing.openListingFlow(rows ? (Array.isArray(rows) ? rows : [rows]).map(forReview) : null)}
  {scanProblem} onretryscan={retryScan} ondismissscan={dismissScanProblem}
  onscan={() => void inventory.pullInventory()}
  onauth={(code) => wfmAuthDialogsRef?.open(code)}
  onsignout={() => listing.handleWfmLogout()}
  ondesktop={() => chooseLayout('desktop')}
  {filters}
/>
{:else}
<!-- Keep the banner region mounted while navigation or a scan changes the content. -->
<div data-shell data-testid="desktop-mode" class={[showWorkspace ? 'shell' : 'desktop-landing', { 'own-chrome': !showWorkspace && isDesktopRuntime() }]} bind:this={shellElement} {@attach followSelection()} data-season={showWorkspace && festive ? 'winter' : undefined} data-sidebar={showWorkspace && sidebar.collapsed ? 'rail' : undefined} style:--sidebar={showWorkspace ? (sidebar.collapsed ? 'var(--sidebar-rail)' : `${sidebar.width}px`) : undefined}>
  <StatusStrip keyboardTools={firstRunKeyboard} bind:this={statusStripRef} inShell={showWorkspace} {inventory} {listing} {filters} {unresolvedCount} {unresolvedSummary} {inventoryFreshness} {inventoryStaleness} {inventoryTimestamp} {marketFreshness} {marketStaleness} {baroState} {unreadNotifications} {wfmLabel} {projectLinkAnchors} onexport={() => exportImportRef?.openExport()} onimport={() => exportImportRef?.pickImport()} onclear={() => workspace.clear()} onupdates={() => updates.check({ announce: true })} onfeedback={() => { feedbackFromMore = true; startReport(); }} onauth={(code) => wfmAuthDialogsRef?.open(code)} {presence} {activity} chrome={isDesktopRuntime() ? windowChrome : undefined} onpresencesettings={() => { settingsSection = 'account'; filters.setView('settings'); }} />
  {#if isDesktopRuntime() && !/Windows/.test(navigator.userAgent)}<ResizeEdges chrome={windowChrome} inset={!previewWindow} />{/if}
  {#if showWorkspace}
  <aside data-shell class="sidebar" onpointerover={showTip} onpointerleave={hideTip} onfocusin={showTip} onfocusout={hideTip}>
    <nav data-shell aria-label={t('shell.views')} {@attach showCurrentView}>
      <div data-shell class="nav-group">
        <div data-shell class="nav-label">{t('shell.group.trade')}</div>
        <button data-shell type="button" class={['nav-item', { active: effectiveView === 'sell' }]} data-testid="nav-sell" aria-current={effectiveView === 'sell' ? 'page' : undefined} onclick={() => filters.setView('sell')}>
          <NavIcon name="sell" />
          <span data-shell class="label">{t(hasInventory ? estimatedGuidance ? 'shell.nav.opportunities' : 'shell.nav.sell' : 'shell.nav.inventory')}</span>
          <!-- Pinned to the unfiltered sellable count: with a narrow preset
               active (Vaulted on a no-vaulted inventory), a filter-driven
               "Sell 0" reads as "your inventory got wiped". -->
          {#if hasInventory}<span data-shell class="badge">{defaultFacts.phase === 'done' && !guidanceUnavailable && !sellableUnknown ? sellableCount : '-'}</span>{/if}
        </button>
        
          <button data-shell type="button" class={['nav-item', { active: effectiveView === 'session' }]} aria-current={effectiveView === 'session' ? 'page' : undefined} onclick={() => filters.setView('session')}>
          <NavIcon name="session" /><span data-shell class="label">{t('shell.nav.session')}</span></button>
        
          <button data-shell type="button" class={['nav-item', { active: effectiveView === 'sets' }]} aria-current={effectiveView === 'sets' ? 'page' : undefined} onclick={() => filters.setView('sets')}>
          <NavIcon name="sets" />
            <span data-shell class="label">{t('shell.nav.sets')}</span>
            <span data-shell class="badge">{setResult.phase === 'done' ? setRecos.length : '-'}</span>
          </button>
        <!-- Hidden only once the plan is known to be empty, so the nav does not
             shift when relic values arrive after the inventory. -->
        {#if relicPlan.length > 0 || relicResult.phase !== 'done' || relicResult.error}
          <button data-shell type="button" class={['nav-item', { active: effectiveView === 'relics' }]} aria-current={effectiveView === 'relics' ? 'page' : undefined} onclick={() => filters.setView('relics')}>
          <NavIcon name="relics" />
            <span data-shell class="label">{t('shell.nav.relics')}</span>
            <span data-shell class="badge">{relicResult.phase === 'done' ? relicPlan.length : '-'}</span>
          </button>
        {/if}
        <!-- Shown from the scan itself, not once prices arrive, so the nav does
             not shift when the market snapshot lands after the inventory. -->
        {#if resolvedRivens.length > 0 || (inventory.ownedRivens.length > 0 && !inventory.market)}
          <button data-shell type="button" class={['nav-item', { active: effectiveView === 'rivens' }]} aria-current={effectiveView === 'rivens' ? 'page' : undefined} onclick={() => filters.setView('rivens')}>
          <NavIcon name="rivens" />
            <span data-shell class="label">{t('shell.nav.rivens')}</span>
            <span data-shell class="badge">{resolvedRivens.length}</span>
          </button>
        {/if}
        {#if showBaroCard || (hasInventory && !inventory.market && !inventory.marketLoadError)}
          <button data-shell type="button" class={['nav-item baro-nav', { active: effectiveView === 'baro' }]} aria-current={effectiveView === 'baro' ? 'page' : undefined} onclick={() => filters.setView('baro')}>
          <NavIcon name="baro" />
            <span data-shell class="label">{t('shell.nav.baro')}</span>
            {#if baroState?.phase === 'here'}<span data-shell class="badge here">{t('shell.nav.baroHere')}</span>
            {:else if baroState && baroState.phase !== 'unknown'}<span data-shell class="badge when" title={t('shell.nav.baroArrives', { time: humanWindow(baroState.windowMs) })}>{humanWindow(baroState.windowMs).split(' ')[0]}</span>{/if}
          </button>
        {/if}
        <button data-shell type="button" class={['nav-item', { active: effectiveView === 'routines' }]} aria-current={effectiveView === 'routines' ? 'page' : undefined} onclick={() => filters.setView('routines')}>
          <NavIcon name="routines" />
          <span data-shell class="label">{t('shell.nav.routines')}</span>
        </button>
        <button data-shell type="button" class={['nav-item', { active: effectiveView === 'calendar' }]} aria-current={effectiveView === 'calendar' ? 'page' : undefined} onclick={() => filters.setView('calendar')}>
          <NavIcon name="calendar" />
          <span data-shell class="label">{t('shell.nav.calendar')}</span>
        </button>
      </div>

      <div data-shell class="nav-group">
        <div data-shell class="nav-label">{t('shell.group.manage')}</div>
        <button data-shell type="button" class={['nav-item', { active: effectiveView === 'orders' }]} aria-current={effectiveView === 'orders' ? 'page' : undefined} onclick={() => filters.setView('orders')}>
          <NavIcon name="orders" />
          <span data-shell class="label">{t('shell.nav.orders')}</span>
          {#if ordersToFix > 0}<span data-shell class="badge fix" title={t('shell.nav.ordersToFix', { count: ordersToFix })}>{ordersToFix}</span>{/if}{#if outstanding > 0}<span data-shell class="badge fix" title={t('shell.batchInterrupted', { count: outstanding })}>!</span>{/if}
        </button>
        <button data-shell type="button" class={['nav-item', { active: effectiveView === 'watches' }]} aria-current={effectiveView === 'watches' ? 'page' : undefined} onclick={() => filters.setView('watches')}>
          <NavIcon name="watches" />
          <span data-shell class="label">{t('shell.nav.watches')}</span>
        </button>
        <button data-shell type="button" class={['nav-item', { active: effectiveView === 'notifications' }]} aria-current={effectiveView === 'notifications' ? 'page' : undefined} onclick={() => filters.setView('notifications')}>
          <NavIcon name="notifications" />
          <span data-shell class="label">{t('shell.nav.notifications')}</span>{#if unreadNotifications}<span data-shell class="badge unread">{unreadNotifications}</span>{/if}
        </button>
        <button data-shell type="button" class={['nav-item', { active: effectiveView === 'ledger' }]} aria-current={effectiveView === 'ledger' ? 'page' : undefined} onclick={() => filters.setView('ledger')}>
          <NavIcon name="ledger" />
          <span data-shell class="label">{t('shell.nav.ledger')}</span>
        </button>
      </div>

      <div data-shell class="nav-group">
        <div data-shell class="nav-label">{t('shell.group.library')}</div>
        {#if buildMetaDrift(inventory.market) || (hasInventory && !inventory.market && !inventory.marketLoadError)}
          <button data-shell type="button" class={['nav-item', { active: effectiveView === 'meta' }]} aria-current={effectiveView === 'meta' ? 'page' : undefined} onclick={() => filters.setView('meta')}>
          <NavIcon name="meta" />
            <span data-shell class="label">{t('shell.nav.meta')}</span>
          </button>
        {/if}
        <button data-shell type="button" class={['nav-item', { active: effectiveView === 'install' }]} aria-current={effectiveView === 'install' ? 'page' : undefined} onclick={() => filters.setView('install')}>
          <NavIcon name="faq" />
          <span data-shell class="label">{t('shell.nav.faq')}</span>
        </button>
        <button data-shell type="button" class={['nav-item', { active: effectiveView === 'settings' }]} aria-current={effectiveView === 'settings' ? 'page' : undefined} onclick={() => filters.setView('settings')}>
          <NavIcon name="settings" />
          <span data-shell class="label">{t('shell.nav.settings')}</span>
        </button>
      </div>
    </nav>
    <!-- After the views in tab order: it is absolutely placed on the edge, and
         Enter collapsing the sidebar was easy to hit on the way to the views. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
    <div data-shell class="sidebar-resize" role="separator" tabindex="0" aria-orientation="vertical" aria-label={t('shell.sidebarWidth')} aria-valuemin={56} aria-valuemax={SIDEBAR_MAX} aria-valuenow={sidebar.collapsed ? 56 : sidebar.width} aria-valuetext={sidebar.collapsed ? t('shell.iconsOnly') : t('shell.pixels', { count: sidebar.width })} title={t('shell.resizeTitle')}
      onpointerdown={startResize} ondblclick={() => sidebar.toggle()} onkeydown={(e) => { if (sidebar.key(e.key)) e.preventDefault(); }}></div>
  </aside>

  {/if}
  <main id="workspace" tabindex="-1" aria-label={t('shell.currentView')} bind:this={workspaceElement} oncontextmenu={(event) => reportRef?.rowMenu(event)} data-shell class={[showWorkspace ? 'workspace' : 'landing', { 'reading-view': ['install', 'settings'].includes(effectiveView) }]} data-testid={!showWorkspace ? 'desktop-first-run' : undefined}>
    {#if showWorkspace && festive}<SeasonalLights />{/if}
    {@render generalBanners()}
    <svelte:boundary onerror={(_error, reset) => { resetWorkspace = reset; reportPageFailure('render_failed'); }}>
    {#if !showWorkspace}
  {#if !inventory.error && !inventory.pullError}
    <!-- Scanning is the first thing to do here, so it leads; settings, updates
         and feedback live in the header. -->
    <section data-shell class="upsell-lead desktop-hero" aria-labelledby="desktop-hero-title">
      <h2 data-shell id="desktop-hero-title">{t('firstRun.heading')}</h2>
      <p data-shell class="sub">{#each richParts(t('firstRun.pitch')) as part, i (i)}{#if part.tag === 'em'}<em data-shell>{part.text}</em>{:else}{part.text}{/if}{/each}</p>
      <p data-shell class="req">{t('firstRun.requirement')}</p>
      <div data-shell class="desktop-scan-row">
        <button data-shell class="rp-primary" data-testid="desktop-scan" onclick={() => inventory.pullInventory()} {@attach busy(() => inventory.pullingInventory)}>{inventory.pullingInventory ? t('firstRun.scanning') : t('firstRun.scan')}</button>
        <span data-shell class="trust">{t('firstRun.trust')}</span>
      </div>
    </section>
  {/if}
  {@render marketAnnouncement()}
  {#if inventory.market}
    <p data-shell class="lookup-label">{t('firstRun.lookup')}</p>
    <MarketBrowser market={inventory.market} staleness={marketStaleness} freshness={marketFreshness} loadHistory={() => transport.loadHistory()} />
  {/if}
  <Faq />

  <footer data-shell class="sitefoot">
    <span data-shell class="grow">{t('shell.footer')}</span>
    {#if inventory.market?.updated_at}<span data-shell title={t('shell.snapshotTitle')}>{t('shell.snapshot', { time: snapshotStamp })}</span>{/if}
    <a data-shell href="#trust">{t('shell.trust')}</a>
    <span data-shell class="ver" title={t('shell.build', { commit: APP_COMMIT })}>{versionLabel}</span>
    <div data-shell class="foot-theme"><ThemeSwitcher {theme} compact label={t('shell.colourMode')} /></div>
  </footer>
    {:else}
    {@render marketAnnouncement()}
    {#if advisorResult.error && !filterState.adviceOnly && ['sell', 'sets', 'session'].includes(effectiveView)}
      <div class="ui-notice" data-tone="bad" role="status">{t('shell.adviceUnavailable', { error: advisorResult.error })} <button class="btn" {@attach busy(() => advisorResult.phase === 'loading')} onclick={() => workspace.calculationEpoch += 1}>{advisorResult.phase === 'loading' ? t('shell.retryingCalculations') : t('shell.retryCalculations')}</button></div>
    {/if}

    {#if hasInventory && workspace.historyNote && ['sell', 'sets', 'session'].includes(effectiveView)}
      <div class="ui-notice" role="status">{t(workspace.historyNote === 'loading' ? 'shell.historyLoading' : 'shell.historyMissing')}</div>
    {/if}

    <!-- Each view stays mounted once visited and is hidden while another is
         on screen, so a search, a page, a scroll position or a half-written
         draft is still there on return. -->
    {#if effectiveView === 'sell' && restoring}
      <!-- Startup is still looking for the saved scan: hold the Sell layout
           with placeholder rows so the real ones fill in where they will stay. -->
      <div data-shell class="view-pane" data-view="sell">
        <section data-shell class="view-header"><h2 data-shell>{t('shell.sellTitle')}</h2><p data-shell class="lede">{t('sell.lede')}</p></section>
        <section data-shell class="wrap tw"><div data-shell class="rail"><h3 data-shell>{t('table.topPicks')}</h3></div><LoadingRows rows={5} label={t('shell.loadingScan')} /></section>
        <LoadingRows framed rows={8} />
      </div>
    {/if}
    {#if visited.has('sell') && !restoring}
    <div data-shell class="view-pane" data-view="sell" hidden={!(effectiveView === 'sell' && !restoring)}>
      <SellPane noPicks={workspace.noPicks ?? 'none'} keep={keepSection} {hidden} onopenhidden={openHiddenOrders} {receipts} listedCopies={(r) => receipts.listedFor(r, workspace.countedFor(r))} allSellable={defaultFacts.phase === 'done' && !guidanceUnavailable && !sellableUnknown ? sellableCount : null} {tradeAllowance} {bulkSlugs} liveListed={(r) => workspace.listedFor(r)} priceRule={pricing.rule} market={inventory.market} onmakevisible={makeReceiptVisible} onopenorders={() => filters.setView('orders')}
        bind:minPrice={filters.minPrice} bind:minOwned={filters.minOwned} bind:typeFilter={filters.typeFilter} bind:hideAtLvl={filters.hideAtLvl} bind:activeTags={filters.activeTags}
        bind:tableView={workspace.tableView} bind:sort={workspace.sort}
        resolved={inventory.resolved} allocation={allocationMatches ? protection.state : null} {results} deltas={inventory.deltas} {totalPotential}
        prevSummary={listingsUnknown ? null : prevSummary} {sinceScan} ordersSummary={listingsUnknown ? null : listing.ordersSummary}
        picksPending={workspace.picksPending || (hasInventory && !inventory.market && !inventory.marketLoadError)} {marketFreshness} {marketStaleness} marketLoadError={inventory.marketLoadError} marketReloading={inventory.marketReloading} onreloadmarket={() => void inventory.reloadMarket()}
        {listableRows} {availableTags} {availableTypes}
        {visibleColumns} {presetSort} {emptyReason}
        columnsCustomized={filters.columnKey in filters.columnChoice} oncolumnschange={(columns) => filters.setColumns(columns)}
        activePreset={filters.activePreset} {keepsNothing} filtersOpen={filters.filtersOpen}
        sellOnboardingDismissed={filters.sellOnboardingDismissed} keepCopiesNudgeDismissed={filters.keepCopiesNudgeDismissed}
        applyPreset={(name) => filters.applyPreset(name)} toggleFiltersOpen={(event) => filters.toggleFiltersOpen(event)}
        dismissSellOnboarding={() => filters.dismissSellOnboarding()} dismissKeepCopiesNudge={() => filters.dismissKeepCopiesNudge()}
        openListingFlow={(rows) => { if (calculationsReady && !estimatedGuidance) listing.openListingFlow((Array.isArray(rows) ? rows : rows ? [rows] : listableRows).map(forReview)); }}
        onkeep={() => openKeepEditor()} onsuggestkeep={() => openKeepEditor(1)} {estimatedGuidance} oncheckListings={checkListingRequirements} canList={listingQuantitiesKnown} listBlock={listingBlockReason ? { reason: listingBlockReason, account: listingAction === 'listings' && !listing.wfmStatus?.unlocked ? (listing.wfmStatus?.logged_in ? 'locked' : 'signed-out') : null } : null} wfmState={!listing.wfmStatus ? null : listing.wfmStatus.unlocked ? 'unlocked' : listing.wfmStatus.logged_in ? 'locked' : 'signed-out'} {listingActionLabel} unavailableCount={unknownSlugs.size}
        {pendingBanner}
        calculationPending={calculationPending || (hasInventory && !inventory.market && !inventory.marketLoadError)} {calculationError} calculationErrorShown={guidanceUnavailable} onretryCalculation={() => workspace.calculationEpoch += 1}
      />
    </div>
    {/if}
    {#if visited.has('session')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'session')}>
      <TradeSessionPane marketNotice={marketBlocked ? marketNotice : undefined} pending={pendingBanner} batchSaved={!!listing.pendingPlan} {waitingSlugs} active={effectiveView === 'session'} sessionEpoch={listing.sessionEpoch} keep={keepSection} {listingBlockReason} onrecheck={checkListingRequirements} {listingActionLabel} owned={inventory.resolved.owned} market={inventory.market} advice={adviceMap} nativeFacts={workspace.sessionFacts.value} factsPhase={workspace.sessionFacts.phase} factsError={workspace.sessionFacts.error} onretryFacts={() => workspace.calculationEpoch += 1} {availability}
        scanning={inventory.pullingInventory} onscan={async () => { await inventory.pullInventory(); await protection.refresh(); }} onreview={(plan, request, state) => { if (!listingQuantitiesKnown) return; listing.openListingFlow(sessionReviewRows(plan.rows, {
          snapshotId: inventory.nativeSnapshotId, session: { snapshot_id: state.allowance.snapshot_id!, utc_day: state.allowance.utc_day, budget: request.budget },
        }), request); }} />
    </div>
    {/if}
    {#if visited.has('sets')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'sets')}>
      <SetPicksView marketNotice={marketBlocked ? marketNotice : undefined} empty={workspace.noSets} onkeep={() => openKeepEditor()} onscan={() => void inventory.pullInventory()} {inventory} {setSurfaceAge} {keepSection} {guidanceUnavailable} {setResult} setRecos={[...setPicks.recos]} toList={setPicks.toList} {adviceMap} onretry={() => workspace.calculationEpoch += 1}
        picks={setPicks.picks} picksPending={workspace.picksPending || defaultFacts.phase === 'loading' || !setPicks.settled} picksError={defaultFacts.error ?? setPicks.error ?? workspace.heldSetsError}
        canList={listingQuantitiesKnown} blockReason={listingBlockReason} checkLabel={listingActionLabel} oncheck={checkListingRequirements} onlist={(rows) => { if (listingQuantitiesKnown) void listing.openListingFlow(rows.map(forReview)); }} />
    </div>
    {/if}
    {#if visited.has('relics')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'relics')}>
      {#if marketBlocked}{@render marketGate(t('relic.title'))}
      {:else}<RelicPlannerView shown={effectiveView === 'relics'} bind:relicShowAll {relicResult} {relicSurfaceAge} {relicPlan} {crackAnyway} order={relicOrder} onretry={() => workspace.calculationEpoch += 1} />{/if}
    </div>
    {/if}
    {#if visited.has('rivens')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'rivens')}>
      {#if marketBlocked}{@render marketGate(t('riven.title'))}
      {:else}<RivensPanel market={inventory.market} rivens={resolvedRivens} />{/if}
    </div>
    {/if}
    {#if visited.has('baro')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'baro')}>
      <BaroView {inventory} {baroSurfaceAge} {keepSection} {guidanceUnavailable} {voidTrader} {ducatStats} {baroState} {guidanceOwned} {guidanceAvailability} {unknownSlugs} onkeep={() => openKeepEditor()} onopencalendar={() => filters.setView('calendar')} affecting={affectingDates} minOwned={filters.minOwned} onducats={() => { filters.setView('sell'); filters.applyPreset('ducats'); filters.minOwned = 1; }} />
    </div>
    {/if}
    {#if visited.has('routines')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'routines')}>
      <RoutinesPanel routine={routines} market={inventory.market} now={displayNow} onopencalendar={() => filters.setView('calendar')} affecting={affectingDates} />
    </div>
    {/if}
    {#if visited.has('calendar')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'calendar')}>
      {#if marketPending}{@render marketGate(t('cal.title'))}
      {:else}<CalendarView market={inventory.market} owned={inventory.resolved.owned} now={displayNow} loadAnnouncements={notesServices.desktopAnnouncements} {store} surface="desktop" extra={routines.calendarEvents(displayNow)} onopenroutines={() => filters.setView('routines')} marketNotice={marketFailed ? marketRetry : undefined} />{/if}
    </div>
    {/if}
    {#if visited.has('meta')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'meta')}>
      <!-- Offered only while the market loads (see effectiveView); a failed
           load hides the view, so there is nothing to show but the wait. -->
      {#if marketPending}{@render marketGate(t('drift.title'))}
      {:else}<MetaDriftPanel market={inventory.market} />{/if}
    </div>
    {/if}
    {#if visited.has('orders')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'orders')}>
      <MyOrdersPanel
        banner={pendingBanner}
        controller={orders}
        {activity}
        {marketStaleness}
      />
    </div>
    {/if}
    {#if visited.has('watches')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'watches')}>
      <WatchlistPanel market={inventory.market} />
    </div>
    {/if}
    {#if visited.has('notifications')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'notifications')}>
      <!-- Calendar reminders carry the 'routines' target; their button says Open calendar. -->
      <NotificationInbox onopen={(target) => filters.setView(target === 'routines' ? 'calendar' : target)} onsettings={() => { settingsSection = 'notifications'; filters.setView('settings'); }} />
    </div>
    {/if}
    {#if visited.has('ledger')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'ledger')}>
      <LedgerPanel market={inventory.market} />
    </div>
    {/if}
    {#if visited.has('install')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'install')}>
      <section data-shell class="view-header">
        <h2 data-shell>{t('shell.faqTitle')}</h2>
        <p data-shell class="lede">{t('shell.faqLede')}</p>
      </section>
      <Faq />
    </div>
    {/if}
    {#if visited.has('settings')}
    <div data-shell class="view-pane" hidden={!(effectiveView === 'settings')}>
      <SettingsPanel {store} {pricing} active={effectiveView === 'settings'} onlanguage={changeLanguage} {updates} onwhatsnew={() => updateNotesRef?.open()} {theme} {transport} {autoScan} {appIcon} {seasonal} {presence} wfmStatus={listing.wfmStatus} onwfmlogout={() => listing.handleWfmLogout()} onwfmauth={(code) => wfmAuthDialogsRef?.open(code)} ongaminglayout={session.gamingMode ? () => chooseLayout('gaming') : undefined} section={settingsSection} onsectionshown={() => (settingsSection = null)} onfeedback={startReport} />
    </div>
    {/if}

    {/if}
    {#snippet failed()}
      <section data-shell class="ui-notice ui-stack" data-tone="bad" role="alert" data-testid="workspace-failed">
        <strong data-shell>{t('crash.viewTitle')}</strong>
        <p data-shell>{t('crash.viewBody')}</p>
        <div data-shell class="ui-toolbar">
          <button data-shell type="button" class="btn primary" onclick={retryWorkspace}>{t('problems.retry')}</button>
          <button data-shell type="button" class="btn" onclick={reportBug}>{t('shell.reportBug')}</button>
        </div>
      </section>
    {/snippet}
    </svelte:boundary>
    {#if showWorkspace}<KeyLegend search={['sell', 'meta', 'orders', 'watches'].includes(effectiveView)} />{/if}
    {#if showWorkspace && festive}<FallingSnow />{/if}
  </main>
  {#if showWorkspace}
  <!-- After main in source so a narrow window reaches its links at the page
       foot instead of above the first decision; wide windows place it under
       the sidebar. -->
  <!-- The rail tip only repeats each control's own name; the controls inside stay the interaction. -->
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div data-shell class="sfoot" onpointerover={showTip} onpointerleave={hideTip} onfocusin={showTip} onfocusout={hideTip}>
    <button data-shell type="button" class="rail-toggle" aria-label={t(sidebar.collapsed ? 'shell.expandSidebar' : 'shell.collapseSidebar')} aria-expanded={!sidebar.collapsed} onclick={() => { sidebar.toggle(); tip = null; }}>
      <NavIcon name={sidebar.collapsed ? 'expand' : 'collapse'} /><span data-shell class="label">{t('shell.collapse')}</span>
    </button>
    <KeyboardNavigation desktop compact {store} extra={settingsDestinations} />
    <nav data-shell class="project-links" aria-label={t('shell.projectLinks')}>
      {@render projectLinkAnchors()}
    </nav>
    <button data-shell type="button" class="feedback-trigger" onclick={startReport}>
      <svg data-shell viewBox="0 0 24 24" aria-hidden="true"><path data-shell d="M4 4h16v12H9l-5 4V4Z" /><path data-shell d="M8 8h8M8 12h5" /></svg>
      <span data-shell class="label">{t('shell.sendFeedback')}</span>
    </button>
    <div data-shell class="ver" title={t('shell.build', { commit: APP_COMMIT })} data-testid="app-version">{versionLabel}</div>
  </div>
  {#if tip}<div data-shell class="rail-tip" aria-hidden="true" style:top="{tip.top}px" style:left="{tip.left}px">{tip.text}</div>{/if}
  {/if}
</div>
{/if}

{#snippet keepSection()}
  <ProtectedPlan controller={protection} owned={inventory.resolved.owned} market={inventory.market} onconnect={connectForListings} account={!listing.wfmStatus || listing.wfmStatus.unlocked ? null : listing.wfmStatus.logged_in ? 'locked' : 'signed-out'}
    reserveCopies={filters.reserveCopies}
    unavailableCount={unknownSlugs.size} unavailable={guidanceUnavailable} scanning={inventory.pullingInventory} onscan={() => inventory.pullInventory()} />
  <!-- Only while the listings are what is unchecked: with an unresolved goal
       the goal notice above says what to do, and this would contradict it. -->
  {#if estimatedGuidance && !guidanceUnavailable && listingAction === 'listings'}
    <p class="ui-notice" role="status" aria-label={t('shell.estimated')}>{t('shell.estimatedNote')}</p>
  {/if}
{/snippet}

{#snippet projectLinkAnchors()}
  <a data-shell class="project-link" href="https://github.com/tennoworth/tennoworth" target="_blank" rel="noopener noreferrer">
    <svg data-shell class="brand-mark" viewBox="0 0 24 24" aria-hidden="true">
      <path data-shell d="M12 2.7a9.5 9.5 0 0 0-3 18.5c.5.1.7-.2.7-.5v-1.9c-2.8.6-3.4-1.2-3.4-1.2-.5-1.2-1.1-1.5-1.1-1.5-.9-.6.1-.6.1-.6 1 0 1.6 1 1.6 1 .9 1.6 2.4 1.1 3 .8.1-.7.4-1.1.7-1.3-2.2-.3-4.6-1.1-4.6-4.7 0-1 .4-1.9 1-2.6-.1-.3-.4-1.3.1-2.6 0 0 .8-.3 2.7 1a9.2 9.2 0 0 1 4.9 0c1.9-1.3 2.7-1 2.7-1 .5 1.3.2 2.3.1 2.6.6.7 1 1.6 1 2.6 0 3.7-2.4 4.5-4.6 4.7.4.3.7.9.7 1.8v2.8c0 .4.2.6.7.5A9.5 9.5 0 0 0 12 2.7Z" />
    </svg>
    <span data-shell class="label">GitHub</span>
  </a>
  <a data-shell class="project-link" href="https://discord.gg/rTEsjdk8hy" target="_blank" rel="noopener noreferrer">
    <svg data-shell class="brand-mark" viewBox="0 0 24 24" aria-hidden="true">
      <path data-shell d="M20.317 4.3698a19.7913 19.7913 0 00-4.8851-1.5152.0741.0741 0 00-.0785.0371c-.211.3753-.4447.8648-.6083 1.2495-1.8447-.2762-3.68-.2762-5.4868 0-.1636-.3933-.4058-.8742-.6177-1.2495a.077.077 0 00-.0785-.037 19.7363 19.7363 0 00-4.8852 1.515.0699.0699 0 00-.0321.0277C.5334 9.0458-.319 13.5799.0992 18.0578a.0824.0824 0 00.0312.0561c2.0528 1.5076 4.0413 2.4228 5.9929 3.0294a.0777.0777 0 00.0842-.0276c.4616-.6304.8731-1.2952 1.226-1.9942a.076.076 0 00-.0416-.1057c-.6528-.2476-1.2743-.5495-1.8722-.8923a.077.077 0 01-.0076-.1277c.1258-.0943.2517-.1923.3718-.2914a.0743.0743 0 01.0776-.0105c3.9278 1.7933 8.18 1.7933 12.0614 0a.0739.0739 0 01.0785.0095c.1202.099.246.1981.3728.2924a.077.077 0 01-.0066.1276 12.2986 12.2986 0 01-1.873.8914.0766.0766 0 00-.0407.1067c.3604.698.7719 1.3628 1.225 1.9932a.076.076 0 00.0842.0286c1.961-.6067 3.9495-1.5219 6.0023-3.0294a.077.077 0 00.0313-.0552c.5004-5.177-.8382-9.6739-3.5485-13.6604a.061.061 0 00-.0312-.0286zM8.02 15.3312c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9555-2.4189 2.157-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.9555 2.4189-2.1569 2.4189zm7.9748 0c-1.1825 0-2.1569-1.0857-2.1569-2.419 0-1.3332.9554-2.4189 2.1569-2.4189 1.2108 0 2.1757 1.0952 2.1568 2.419 0 1.3332-.946 2.4189-2.1568 2.4189Z" />
    </svg>
    <span data-shell class="label">Discord</span>
  </a>
  <a data-shell class="project-link" href={SUPPORT_URL} target="_blank" rel="noopener noreferrer">
    <svg data-shell viewBox="0 0 24 24" aria-hidden="true">
      <path data-shell d="M4 7 H17 V16 H6 L4 14 Z M17 9 H19 L21 11 V13 L19 15 H17 M7 10 L10 13 L14 9" />
    </svg>
    <span data-shell class="label">{t('shell.support')}</span>
  </a>
{/snippet}

{#snippet generalBanners()}
  <SkippedPageNotice {filters} />
  {#if marketAccess.message}
    <div class="ui-notice" data-tone="warn" role="status">{marketAccess.message}</div>
  {/if}
  {#if scanProblem?.noTradeables}
    <section data-shell class="ui-notice ui-stack" data-tone="warn" role="status" aria-label={t('shell.noTradeables')}>
      <strong data-shell>{t('shell.noTradeables')}</strong>
      <p data-shell>{scanProblem.error}</p>
      {#if hasInventory}<p data-shell>{t('shell.savedKept')}</p>{/if}
      <div data-shell class="ui-toolbar">
        <button data-shell data-scan-retry class="btn" onclick={retryScan} {@attach busy(() => inventory.pullingInventory)}>{t('shell.scanAgain')}</button>
        <button data-shell class="btn ghost" onclick={() => { dismissScanProblem(); focusLater(); }}>{t('shell.dismissScanNotice')}</button>
      </div>
    </section>
  {:else if scanProblem}
    <section data-shell class="ui-notice ui-stack" data-tone="bad" role="alert" aria-label={t('shell.inventoryUnavailable')}>
      <strong data-shell>{t('shell.refreshFailed')}</strong>
      <p data-shell>{t(hasInventory ? 'shell.showingLast' : 'shell.tryAgain')}</p>
      <details data-shell>
        <summary data-shell>{t('shell.technical')}</summary>
        <p data-shell class="recovery-details">{scanProblem.error}</p>
      </details>
      <div data-shell class="ui-toolbar">
        <button data-shell data-scan-retry class="btn primary" onclick={retryScan} {@attach busy(() => inventory.pullingInventory)}>{t(inventory.pullingInventory ? 'shell.scanning' : 'shell.retryScan')}</button>
        <button data-shell class="btn" onclick={() => updates.check({ announce: true })}>{t('shell.checkUpdates')}</button>
        <button data-shell class="btn" onclick={() => filters.setView('settings')}>{t('shell.nav.settings')}</button>
        <button data-shell class="btn" onclick={reportBug}>{t('shell.reportBug')}</button>
        <button data-shell class="btn ghost" onclick={() => { dismissScanProblem(); focusLater(); }}>{t('shell.dismissScanError')}</button>
      </div>
    </section>
  {/if}
  {#if trayHint}
    <div data-shell class="card ui-panel action-banner general-banner" role="status">
      <div data-shell class="gb-body">
        {t('shell.tray')}
      </div>
      <div data-shell class="gb-actions">
        <button data-shell class="gb-dismiss" aria-label={t('shell.dismiss')} onclick={() => { session.trayHint = false; focusLater(); }}>×</button>
      </div>
    </div>
  {/if}
  {#if autoScan.pending}
    <div data-shell class="card ui-panel action-banner general-banner" role="status">
      <div data-shell class="gb-body">
        {t('shell.autoScanDone', { time: new Date(autoScan.pending.at).toLocaleTimeString(formatLocale()) })}
      </div>
      <div data-shell class="gb-actions">
        <button data-shell class="btn" onclick={() => void autoScan.loadPending()}>{t('shell.loadScan')}</button>
        <button data-shell class="gb-dismiss" aria-label={t('shell.dismiss')} onclick={() => { autoScan.dismiss(); focusLater(); }}>×</button>
      </div>
    </div>
  {/if}
  <WatchOfferBanner onwatches={effectiveView === 'watches' ? undefined : () => filters.setView('watches')} />
  <!-- Kept out of first run and of trading, where it would compete with the task. -->
  <CrashNotice bind:outcome={crashOutcome} active={crashActive} take={() => transport.takeCrashNotice()} onreview={reportBug} />
  <SharingPrompt {transport} session={prompts} active={promptsActive && effectiveView !== 'settings'} onsettings={() => { settingsSection = 'sharing'; filters.setView('settings'); }} />
  <SupportPrompt session={prompts} active={promptsActive} />
    <DesktopUpdateBanner {updates} />
  
{/snippet}

{#snippet marketAnnouncement()}
  <MarketAnnouncement now={displayNow} {store} load={notesServices.desktopAnnouncements} subscribe={(refresh) => listenForTauriEvent(ANNOUNCEMENTS_CHANGED_EVENT, refresh)} />
{/snippet}

{#snippet pendingBanner()}
  <PendingBatchBanner {listing} {marketAccess} {nameOf} onorders={() => filters.setView('orders')} />
{/snippet}

<!-- Desktop only (listing needs wfm-trading's session). onauthrequired fires on
     typed needs_login/needs_unlock rejections. -->
<ListingReviewModal
    {listingBlockReason} currentSnapshotId={inventory.nativeSnapshotId} onrecheck={checkListingRequirements} {listingActionLabel}
  bind:open={listing.listingOpen}
  sessionEpoch={listing.sessionEpoch}
  priceRule={pricing.rule}
  priceTolerance={pricing.healthPrefs.tolerance}
  market={inventory.market}
  rows={listing.reviewRowsOverride ?? listableRows.slice(0, MAX_PLAN_ITEMS).map(forReview)}
  sessionRequest={listing.reviewSessionRequest}
  {transport}
  onauthrequired={(code) => wfmAuthDialogsRef?.open(code, 'list')}
  sendThrough={(send) => { ordersBeforeSend = orders.orders; return activity.track(t('shell.sendingListings'), () => listing.trackSend(send), (response) => sendSummary(response as PlanResponse), () => t('shell.listingFailed')); }}
  onsent={(sent, results) => { receipts.record(sent, results); justListed = results.filter((r) => r.status === 'ok').map((r) => r.slug); hidden.sent(ordersBeforeSend, sent, results); refreshHoldings(); }}
  onvisible={(results) => { madeVisible(results); const shown = results.filter((r) => r.status === 'ok').length; if (shown) activity.finish(activity.begin(''), t('shell.visibleCount', { count: shown })); }}
  onclose={() => { showReceipts(); listing.reviewRowsOverride = null; listing.reviewSessionRequest = null; void protection.refresh(); void listing.refreshPendingPlan(); }}
/>

  <WfmAuthDialogs bind:this={wfmAuthDialogsRef} gaming={gamingLayout} platform={desktopPlatform} onunlocked={(next) => { listing.handleWfmUnlocked(next); }} onautherror={(error) => (wfmAuthFailure = error)} onreport={reportBug} />

<ExportImportDialogs
  bind:this={exportImportRef}
  owned={inventory.resolved.owned}
  rivens={inventory.ownedRivens}
  inventoryName={inventory.inventoryName}
  lastUpdated={inventory.lastUpdated}
  onimport={(result) => inventory.handleImported(result)}
/>

{#if askLanguage && gameLanguage !== undefined}<LanguagePicker {gameLanguage} save={saveLanguage} ondone={() => (askLanguage = false)} />{/if}
<ItemArtViewer loadText={(slug) => transport.itemText(slug)} copy={(text) => transport.copyText(text)} />
<UpdateNotes bind:this={updateNotesRef} services={notesServices} ready={notesReady} blocked={outstanding > 0 || listing.resumePhase !== 'idle' || askLanguage} onautomatic={(state) => prompts.notes(state)} />

{#if !gamingLayout && seasonal.enabled}<NewYearCard session={prompts} active={promptsActive} />{/if}

{#snippet firstRunKeyboard()}<KeyboardNavigation desktop {store} />{/snippet}
