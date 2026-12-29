<script lang="ts">
  import { fitTable } from '../../ui/table-fit';
  import Select from '../../ui/Select.svelte';
  import RetryNotice from '../../ui/RetryNotice.svelte';
  import LoadingRows from '../../ui/LoadingRows.svelte';
  import Missing from '../../ui/Missing.svelte';
  import { tableNavigation } from '../../ui/keyboard.svelte';
  import ItemHistory from '../../site/pages/ItemHistory.svelte';
  import DecisionSummary from '../../site/pages/DecisionSummary.svelte';
  import { decisionAnswer } from '../../site/pages/model';
  import KeyboardNavigation from '../../ui/KeyboardNavigation.svelte';
  import MarketAnnouncement from '../../features/announcements/MarketAnnouncement.svelte';
  import announcementCases from '../../../../tests/fixtures/announcements/cases.json';
  import { parseAnnouncements } from '../../domain/announcements';
  import NotificationRow from '../../desktop/notifications/NotificationRow.svelte';
  import baroNotice from '../../../../tests/fixtures/notifications/baro.json';
  import type { NotificationEntry } from '../../contracts/desktop';
  import UsageChart from '../../site/showcase/UsageChart.svelte';
  import Meter from '../../ui/Meter.svelte';
  import usageSample from '../../../../tests/fixtures/usage/daily.json';
  import UpdateNotes from '../../desktop/updates/UpdateNotes.svelte';
  import WfmTokenGuide from '../../desktop/account/WfmTokenGuide.svelte';
  import KeepSample from './KeepSample.svelte';
  import ReviewSample from './ReviewSample.svelte';
  import notesSample from '../../../../tests/fixtures/update-notes/status.json';
  import type { UpdateNotesStatus } from '../../contracts/update';
  import ResultsTable from '../../desktop/selling/ResultsTable.svelte';
  import ItemArtViewer from '../../ui/ItemArtViewer.svelte';
  import type { SellRow, TableSort } from '../../contracts/selling';
  import type { View } from '../../desktop/selling/filters.svelte';
  import PromptBanner from '../../desktop/prompts/PromptBanner.svelte';
  import SharingScale from '../../desktop/settings/SharingScale.svelte';
  import SharingKinds from '../../desktop/settings/SharingKinds.svelte';
  import { SHARING_LEVELS, type SharingLevel } from '../../contracts/sharing';
  import CrashNotice from '../../desktop/shell/CrashNotice.svelte';
  import SkippedPageNotice from '../../desktop/shell/SkippedPageNotice.svelte';
  import { captureDiagnostics } from '../../features/feedback/feedback';
  import PointAndReport from '../../features/report/PointAndReport.svelte';
  import type { SettingsStore } from '../../contracts/state-store';
  import { PromptSession } from '../../desktop/prompts/prompt-session.svelte';
  import AppIconSetting from '../../desktop/settings/AppIconSetting.svelte';
  import { shimmer } from '../../ui/shimmer';
  import { steadyNumber } from '../../ui/steady-number';
  import { AppIconController } from '../../desktop/settings/app-icon.svelte';
  import CalendarLink from '../../features/calendar/CalendarLink.svelte';
  import CalendarView from '../../features/calendar/CalendarView.svelte';
  import type { CalendarEvent } from '../../domain/calendar-events';
  import PresenceSettings from '../../desktop/presence/PresenceSettings.svelte';
  import PresenceMark from '../../desktop/presence/PresenceMark.svelte';
  import { PresenceController } from '../../desktop/presence/presence.svelte';
  import type { PresenceStatus } from '../../contracts/desktop';
  let notesRef = $state<UpdateNotes>();
  let reviewOpen = $state(false);
  let sharingLevel = $state<SharingLevel>('prices');
  const sharingAt = (level: SharingLevel, i = SHARING_LEVELS.indexOf(level)) => ({ level, available: true, chosen: true, count: i >= 1, prices: i >= 2, rivens: i >= 2, diagnostics: i >= 3, sent_this_week: 0, blocked: [], unsaved: null });
  // A fresh, always-due session each time the state is chosen; nothing persists.
  const promptStore: SettingsStore = { mode: 'local', hydrate: async () => {}, getSetting: () => null, setSetting: async () => {} };
  const samplePromptSession = (id = 'styleguide-prompt') => untrack(() => {
    const session = new PromptSession(promptStore, [{ id, delayDays: 0, minLaunches: 1, gapDays: 0, maxAsks: 1 }]);
    session.launch();
    session.notes('none');
    return session;
  });
  // Fictional rows for the production Sell table: sortable header buttons,
  // the shared Column guide, an Advice column with each kind of answer, and an
  // Avg that is the 90-day median.
  const sellRow = (name: string, slug: string, owned: number, low: number, vol: number, score: number, advice: Partial<SellRow> = {}): SellRow => ({
    key: slug, slug, subtype: null, name, owned, sellable: owned, leveled: 0, type: 'Upgrades', kept_lvl: null,
    ducats: null, plat_per_100d: null, avg_price: low + 1, low_sell: low, clearing_price: low, low5_avg: low, top_buy: low - 2,
    volume_48h: vol, ratio: 1, potential_plat: owned * low, raw_value: owned * low, sell_score: score,
    patience: false, timing: 'neutral', medians_7d: [low, low + 1, low], median_90d: low, delta_90d_pct: 0, tags: [],
    is_augment: false, vault_status: 'available', ...advice,
  });
  const sellSample = [
    sellRow('Primed Flow', 'primed_flow', 6, 23, 107, 138, { timing: 'peak', row_advice: { act: 'sell_now', basis: 'price', overruled: false } }),
    sellRow('Arcane Energize', 'arcane_energize', 12, 7, 362, 84, { timing: 'hold', row_advice: { act: 'wait', basis: 'price', overruled: false } }),
    sellRow('Sample Prime Systems', 'sample_prime_systems', 2, 12, 41, 40, { vault_status: 'vaulted', advice: 'hold', advice_cause: { kind: 'post_vault', days: 21 }, advice_reasons: ['vaulted 21 d ago - the post-vault ramp typically runs for months', '30 d move +4%'], row_advice: { act: 'wait', basis: 'calendar', overruled: true } }),
    sellRow('Sample long item name for wrapping', 'sample_long', 4, 4, 4, 18, { timing: 'drop', row_advice: { act: null, basis: 'price', overruled: false } }),
    // No trade in 48 hours: its Avg is the 90-day median, marked and footnoted.
    sellRow('Sample quiet mod', 'sample_quiet', 3, 15, 0, 9, { row_advice: null }),
  ];
  // In the app native orders the rows (market_domain::sell_filter); these
  // fictional rows are reordered here so the sample's headers sort.
  // Sample-only: the comparison is not the app's rule.
  let sellSort = $state<TableSort>({ key: 'sell_score', dir: -1 });
  let sortedSellSample = $derived([...sellSample].sort((a, b) => {
    const av = sellSort.key === 'delta' ? 0 : (a as unknown as Record<string, unknown>)[sellSort.key];
    const bv = sellSort.key === 'delta' ? 0 : (b as unknown as Record<string, unknown>)[sellSort.key];
    if (av == null || bv == null) return av == null ? (bv == null ? 0 : 1) : -1;
    return (typeof av === 'string' ? av.localeCompare(String(bv)) : (av as number) - (bv as number)) * sellSort.dir;
  }));
  // Fictional pilot-set answer for the public decision-summary reference.
  const decisionSample = decisionAnswer({
    stamp: '2026-10-23T14:31:54Z', platform: 'pc',
    items: [
      { slug: 'bo_prime_set', name: 'Bo Prime Set', price: 70, volume: 63, ducats: 90, ducatPart: false, prime: true, baseline: 75, recent: [], dated: true },
      { slug: 'bo_prime_blueprint', name: 'Bo Prime Blueprint', price: 15, volume: 16, ducats: 15, ducatPart: true, prime: true, baseline: 15, recent: [], dated: true },
      { slug: 'bo_prime_handle', name: 'Bo Prime Handle', price: 15, volume: 25, ducats: 45, ducatPart: true, prime: true, baseline: 16.8, recent: [], dated: true },
      { slug: 'bo_prime_ornament', name: 'Bo Prime Ornament', price: 24, volume: 33, ducats: 15, ducatPart: true, prime: true, baseline: 24, recent: [], dated: true },
    ],
    sets: [{ slug: 'bo_prime_set', name: 'Bo Prime', parts: [
      { slug: 'bo_prime_blueprint', quantity: 1 }, { slug: 'bo_prime_handle', quantity: 1 }, { slug: 'bo_prime_ornament', quantity: 2 },
    ] }],
  }, 'bo_prime_set')!;
  const notesServices = { updateNotes: async () => ({ ...notesSample, auto_show: false } as UpdateNotesStatus), acknowledgeUpdateNotes: async () => {}, updateNotesCanPresent: async () => true };
  import { onMount, untrack } from 'svelte';
  import SettingsSection from '../../desktop/settings/SettingsSection.svelte';
  import { applyTheme, systemMode, type Mode } from '../../ui/theme';
  import GamingTabs from '../../desktop/gaming/GamingTabs.svelte';

  let mode = $state<Mode>('dark');
  // The production App icon row over a store and native side that keep nothing.
  const sampleAppIcon = new AppIconController({
    store: { mode: 'local', hydrate: async () => {}, getSetting: () => null, setSetting: async () => {} },
    theme: { get mode() { return mode; }, subscribe: () => () => {} },
    native: { setAppIcon: async () => ({ windowIcon: true }) },
  });
  // Fictional calendar dates, placed relative to now so every view has something ahead.
  const calendarNow = Date.now();
  const calendarAt = (days: number) => new Date(Math.floor(calendarNow / 3_600_000) * 3_600_000 + days * 86_400_000).toISOString().replace(/\.\d{3}Z$/, 'Z');
  const calendarSample = {
    updated_at: calendarAt(0), platform: 'pc', item_count: 0, catalog_count: 0, catalog: {}, items: {},
    baro: { activation: calendarAt(3), expiry: calendarAt(5), location: 'Sample Relay', inventory: [{ item: 'Sample Mod', slug: 'sample_mod', ducats: 300, credits: 100000 }, { item: 'Sample Ornament', ducats: 100, credits: 50000 }, { item: 'Unidentified Relic', unique: '/Lotus/StoreItems/Types/Game/Projections/T3VoidProjectionSampleBronze', ducats: 50, credits: 45000 }], inventory_for: calendarAt(3) },
    calendar: { resurgence_current: { from: calendarAt(-12), to: calendarAt(16), frames: ['sample_prime_set', 'example_prime_set'], sets: ['sample_prime_set', 'example_prime_set', 'sample_blade_prime_set', 'sample_bow_prime_set'], relics: ['sample_s1_relic'] } },
    event_rewards: { goals: { sample: { id: 'sample', source: 'goal' as const, title: 'Sample Operation', starts_at: calendarAt(-6), ends_at: calendarAt(8), completeness: 'partial' as const, groups: [{ kind: 'final' as const, credits: 50000, rewards: [{ unique: '/sample', name: 'Sample Mod', slug: 'sample_mod', quantity: 1 }, { unique: '/other', name: 'Unmatched Reward', quantity: 1 }] }] } } },
    surface_provenance: { 'world.goals': { disposition: 'merged_partial' as const, attempted_at: calendarAt(0), data_fetched_at: calendarAt(-9) } },
    de: {
      vault_rotation: [{ activation: calendarAt(-12), expiry: calendarAt(16), items: ['Powersuits/Sample/SamplePrime', 'Powersuits/Example/ExamplePrime', 'Weapons/Sample/SampleBladePrime', 'Weapons/Sample/SampleBowPrime', 'Types/Game/Projections/T1VoidProjectionSampleBronze'].map((path) => `/Lotus/StoreItems/${path}`) }],
      alerts: [{ id: 'sample-alert', activation: calendarAt(-1), expiry: calendarAt(2), credits: 10000, rewards: [{ item: 'Sample Resource', count: 50000 }] }],
      boosters: [{ activation: calendarAt(1), expiry: calendarAt(4), upgrade: 'GAMEPLAY_PICKUP_AMOUNT', operation: 'MULTIPLY', value: 2 }],
      deals: [{ item: 'Sample Store Item', expiry: calendarAt(1), discount: 40, sale_price: 114 }],
      nightwave: [{ activation: calendarAt(-40), expiry: calendarAt(60), intermission: false }],
    },
  };
  const calendarOwned = new Map(['sample_mod', 'sample_prime_set'].map((slug) => [slug, { slug, count: 1, name: slug, type: '', subtype: null, kept_lvl: null, leveled: 0 }]));
  const calendarRoutines: CalendarEvent[] = [{
    id: 'sample-routine-weekly', kind: 'routine', from: Date.parse(calendarAt(3)), to: null, estimate: false, source: 'routine',
    text: { kind: 'routine', cadence: 'weekly', open: ['Archon Hunt', 'Review Nightwave acts'], total: 3 },
  }];
  const calendarFeed = { version: 1, updated_at: calendarAt(-2), messages: [{ id: 'sample-deadline', title: 'Sample deadline notice', body: 'A fictional change that takes effect at the end of this notice.', source_url: 'https://forums.warframe.com/', starts_at: calendarAt(-2), ends_at: calendarAt(2) }] };
  // The production Trade presence group over a native side that keeps the pick
  // in memory; picking a status pauses following, as it does in the app.
  let samplePresenceStatus: PresenceStatus = {
    signedIn: true, connected: true, status: 'ingame', statusUntil: null, statusSetAt: '2026-10-09T12:02:00Z',
    managed: true, following: true, followPaused: false, gameRunning: true, problem: null, detail: null,
    settings: { followGame: true, whenClosed: 'invisible', keepForMinutes: null },
  };
  const samplePresence = new PresenceController({
    native: {
      presenceStatus: async () => samplePresenceStatus,
      setPresence: async (status) => (samplePresenceStatus = { ...samplePresenceStatus, status, managed: false, following: false, followPaused: true }),
      updatePresenceSettings: async (settings) => settings,
      followGameNow: async () => { samplePresenceStatus = { ...samplePresenceStatus, status: 'ingame', following: true, followPaused: false }; void samplePresence.refresh(); },
    },
    listen: () => () => {},
  });
  void samplePresence.refresh();
  let filter = $state('');
  let notificationRead = $state(false);
  let exampleEnabled = $state(true);
  let exampleShortcut = $state('Ctrl+Shift+O');
  const skippedPage = $state<{ skippedView: View | null }>({ skippedView: 'meta' });
  const DATA_STATES = [{ value: 'populated', label: 'Populated' }, { value: 'empty', label: 'Empty' }, { value: 'loading', label: 'Loading' }, { value: 'error', label: 'Error' }, { value: 'notifications', label: 'Alerts' }, { value: 'estimates', label: 'Estimates' }, { value: 'usage', label: 'Community usage' }, { value: 'meters', label: 'Meters' }, { value: 'updates', label: 'Update notes' }, { value: 'token', label: 'WFM token sign-in' }, { value: 'frame', label: 'View header' }, { value: 'sell', label: 'Sell table' }, { value: 'review', label: 'Listing review' }, { value: 'keep', label: 'Keep editor' }, { value: 'prompt', label: 'Prompt banner' }, { value: 'sharing', label: 'Sharing scale' }, { value: 'crash', label: 'Crash notice' }, { value: 'skipped', label: 'Skipped page' }, { value: 'report', label: 'Point and report' }, { value: 'announcements', label: 'Market announcements' }, { value: 'app-icon', label: 'App icon' }, { value: 'shimmer', label: 'Field shimmer' }, { value: 'presence', label: 'Trade presence' }, { value: 'calendar', label: 'Calendar' }, { value: 'keyboard', label: 'Keyboard navigation' }, { value: 'rails', label: 'Controls on rails' }];
  let dataState = $state('populated');
  let shimmerPulse = $state(0);
  let selected = $state('Fast Cash');
  let quantity = $state<number | undefined>(2);
  let message = $state('');
  let reportRef = $state<PointAndReport>();
  const sampleDiagnostics = () => captureDiagnostics({
    capturedAt: '2026-12-20T12:00:00Z', build: 'styleguide', appVersion: null, platform: null, view: 'styleguide', phase: 'done', scanning: false,
    scanError: { category: 'endpoint_rejected', httpStatus: 403 }, autoScan: null, wfmSession: 'unknown', wfmError: null, marketLoaded: true, marketError: null,
    theme: document.documentElement.dataset.mode ?? 'unknown', width: innerWidth, height: innerHeight, gamingMode: false, webview: null,
  }, {
    operation: () => null,
    updateStatus: async () => { throw new Error('no updater here'); },
    componentStates: async () => { throw new Error('no app here'); },
    problemHistory: async () => ({ available: true, enabled: true, saved: true, entries: [{ hour: '2026-12-20T11:00:00Z', version: '0.10.116', area: 'scan', code: 'endpoint_rejected', http_status: 403, count: 2 }] }),
  });
  const reportSample = {
    async captureReportPicture(): Promise<ArrayBuffer> {
      const canvas = document.createElement('canvas');
      canvas.width = innerWidth; canvas.height = innerHeight;
      const ctx = canvas.getContext('2d');
      if (ctx) {
        const style = getComputedStyle(document.documentElement);
        ctx.fillStyle = style.getPropertyValue('--panel').trim();
        ctx.fillRect(0, 0, canvas.width, canvas.height);
      }
      const blob = await new Promise<Blob | null>((resolve) => canvas.toBlob(resolve, 'image/png'));
      if (!blob) throw new Error('no picture');
      return blob.arrayBuffer();
    },
    async copyReportPicture() { message = 'Sample picture copied. Nothing was posted.'; },
    async saveReport() { return { folder: '/home/tenno/Documents/TennoWorth/reports', picture: '/home/tenno/Documents/TennoWorth/reports/2026-12-20-arcane-energize.png', text: '/home/tenno/Documents/TennoWorth/reports/2026-12-20-arcane-energize.txt' }; },
    async copyText() { message = 'Sample report copied. Nothing was posted.'; },
    async sendReport() { message = 'Nothing was sent from this reference.'; return { status: 204, pictureLeftOut: false }; },
    async showSavedReports() { message = 'The reports folder would open here.'; },
    async openReports() { return { generated: '2026-12-20T12:00:00Z', items: { arcane_energize: [{ number: 812, opened: '2026-12-18' }] } }; },
    async desktopOpenExternalUrl() { message = 'The GitHub issue would open here. Nothing was posted.'; return true; },
  };
  let dialog: HTMLDialogElement;
  let tokenDialog: HTMLDialogElement;
  let swatches = $state<{ token: string; value: string }[]>([]);
  const tokens = ['--bg', '--panel', '--panel-2', '--fg', '--muted', '--border', '--accent', '--good', '--warn', '--bad', '--vault', '--routine', '--row-selected', '--row-selected-hover'];
  const rows = [
    { name: 'Ivara Prime Neuroptics Blueprint', owned: 4, price: 15, note: '2 copies kept · sample inventory' },
    { name: 'Pyrana Prime Set', owned: 30, price: 95, note: 'Existing visible order · sample inventory' },
    { name: 'A deliberately long item identity that must remain readable when the window becomes narrow', owned: 1, price: null, note: 'Price unavailable; not zero' },
  ];
  const modes = ['Fast Cash', 'Plat per Trade', 'Clear Inventory', 'Max Value'];
  let visibleRows = $derived(rows.filter(row => row.name.toLowerCase().includes(filter.toLowerCase())));
  let invalidQuantity = $derived(!Number.isInteger(quantity) || (quantity ?? 0) < 1 || (quantity ?? 0) > 4);

  function pickTheme(next: Mode) {
    mode = next;
    applyTheme(next);
    const styles = getComputedStyle(document.documentElement);
    swatches = tokens.map(token => ({ token, value: styles.getPropertyValue(token).trim() }));
  }

  onMount(() => pickTheme(systemMode()));
</script>

<main class="styleguide ui-stack">
  <header class="ui-stack">
    <div class="ui-toolbar">
      <span class="edition">TennoWorth / Design system v1</span>
      <div class="ui-toolbar" role="group" aria-label="Preview theme">
        {#each ['light', 'dark'] as choice}
          <button class={['btn', { primary: mode === choice }]} aria-pressed={mode === choice} onclick={() => pickTheme(choice as Mode)}>{choice === 'light' ? 'Light' : 'Dark'}</button>
        {/each}
      </div>
      <a class="btn ghost" href="/?preview-desktop&sample=session">Open sample app</a>
    </div>
    <h1>One visual language. Room for the information.</h1>
    <p class="intro">Production styles, exercised with fictional data. Resize this window and try the controls. Nothing here changes inventory, settings, or market orders.</p>
  </header>

  <section class="wrap tw" aria-labelledby="palette-title">
    <div class="rail"><h3 id="palette-title">01 / Paper, ink, and meaning</h3><span class="exp">Values read from the active stylesheet</span></div>
    <div class="swatches">
      {#each swatches as swatch}
        <div class="swatch"><span class="chip" style:background={`var(${swatch.token})`} aria-hidden="true"></span><code>{swatch.token}</code><span class="muted">{swatch.value}</span></div>
      {/each}
    </div>
    <div class="specimens ui-stack">
      <h2>IBM Plex Sans Condensed / clear headings</h2>
      <p>IBM Plex Sans / Long item names, explanations, and important caveats deserve enough space to read.</p>
      <p class="numeric">IBM Plex Mono / 1,250 p · 36 trades · 12:45 UTC</p>
    </div>
  </section>

  <section class="wrap tw" aria-labelledby="controls-title">
    <div class="rail"><h3 id="controls-title">02 / Controls and intent</h3><span class="exp">Tab through to inspect focus; hover to inspect feedback</span></div>
    <div class="specimens ui-stack">
      <div class="ui-toolbar">
        <button class="btn primary lg" onclick={() => dialog.showModal()}>Review sample listing</button>
        <button class="btn" onclick={() => { filter = ''; dataState = 'populated'; message = 'Sample filters reset.'; }}>Reset filters</button>
        <button class="btn ghost" onclick={() => message = 'Secondary action selected. No account request was made.'}>Secondary action</button>
        <button class="btn" disabled>Unavailable</button>
        <button class="btn bad" onclick={() => message = 'Destructive actions need a contextual confirmation before changing data.'}>Destructive action example</button>
      </div>
      <div class="mode-options" role="group" aria-label="Planning intent examples">
        {#each modes as item}
          <button class={['btn', { primary: selected === item }]} aria-pressed={selected === item} onclick={() => selected = item}>{item}</button>
        {/each}
      </div>
      <p class="muted">Reading scale: supporting text, controls and data scale together on wide screens. Selection keeps its fill when hovered; focus adds an outline.</p>
      <div class="interaction-examples"><div class="selected-row-example">✓ Selected row</div><button class="selected-row-example" onclick={() => message = 'Selected row focus example activated.'}>✓ Selected row · Tab here to inspect focus</button></div>
      <p class="muted">Selected: {selected}. These are presentation examples, not the Trade Session planner.</p>
      <div class="fields">
        <label class="ui-field">Filter sample items<input type="text" bind:value={filter} placeholder="Item name" /></label>
        <div class="ui-field"><span>Data state</span><Select label="Data state" value={dataState} options={DATA_STATES} onchange={(next) => (dataState = next)} /></div>
      </div>
      <p role="status" class="muted">{message || 'Controls are ready. No changes made.'}</p>
    </div>
  </section>

  <section class="wrap tw" aria-labelledby="table-title">
    <div class="rail"><h3 id="table-title">03 / Dense data, complete names</h3><span class="exp">The table fits its pane: it narrows, then hides ranked columns and names them</span></div>
    {#if dataState === 'estimates'}
      <div class="specimens ui-stack"><h2>Estimated opportunities</h2><p class="numeric">Known estimated value: 30p</p><p class="ui-notice" data-tone="good">✓ Keep rules applied to this inventory. Existing WFM listings still need checking.</p><p class="ui-notice" data-tone="bad"><strong>! We can’t calculate what you can sell yet</strong> Invalid inventory quantities block sale totals. Scan game again.</p><p class="ui-notice" data-tone="warn">Estimates honor inventory protection. Current WFM listings are not accounted for. Quantities unavailable for 1 item; known totals exclude it.</p><div class="ui-toolbar"><button class="btn" disabled>List on WFM</button><button class="btn primary" onclick={() => message = 'Recheck protection before listing. Imported backups require a game scan; review edits are kept.'}>Recheck protection</button></div></div>
    {:else if dataState === 'loading'}
      <div class="specimens ui-stack"><LoadingRows framed label="Loading sample inventory…" /><p>A value the app does not know: <Missing reason="No sell orders in this snapshot" /> (hover for the reason), and <Missing mark="…" reason="Calculating…" /> while it calculates. Neither is ever 0.</p></div>
    {:else if dataState === 'error'}
      <div class="specimens ui-stack"><div class="ui-toolbar"><strong>Using saved scan</strong><time datetime="2026-09-08T12:00:00Z">As of 8 September 2026, 12:00 UTC · 2d ago</time><span class="bad">Last refresh failed</span></div><p class="ui-notice" data-tone="warn">Alternative outcome: <strong>No tradeable items found.</strong> Showing saved inventory; this scan did not replace its quantities.</p><RetryNotice message="Inventory could not be refreshed. Saved items remain available." label="Retry sample load" onretry={() => { dataState = 'populated'; }} /></div>
    {:else if dataState === 'empty' || visibleRows.length === 0}
      <div class="specimens ui-stack"><h2>{dataState === 'empty' ? 'No inventory yet' : 'No matching items'}</h2><p>{dataState === 'empty' ? 'Scan the game to see owned items. This reference uses sample data only.' : 'Try a shorter name or reset the filter.'}</p><div><button class="btn" onclick={() => { dataState = 'populated'; filter = ''; }}>Show sample inventory</button></div></div>
    {:else}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (Keyboard users must be able to scroll the wide table.) -->
      <div class="scroll" {@attach fitTable} tabindex="0" role="region" aria-label="Sample inventory table">
        <table class="tw fixed reference-table"><thead><tr><th scope="col" class="l">Item</th><th scope="col">Owned</th><th scope="col">Unit price</th><th scope="col" class="l" data-drop="1">Context</th></tr></thead><tbody>
          {#each visibleRows as row}
            <tr><td class="l identity">{row.name}</td><td>{row.owned}</td><td>{row.price === null ? 'Unknown' : `${row.price} p`}</td><td class="reason context">{row.note}</td></tr>
          {/each}
        </tbody></table>
      </div>
    {/if}
    <div class="line">Sample data only · missing prices stay unknown · quantities are not recommendations</div>
  </section>

  {#if dataState === 'announcements'}
    <MarketAnnouncement now={Date.parse(announcementCases[0].now)} load={async () => parseAnnouncements(announcementCases[0].feed)} />
  {/if}

  <section class="wrap tw" aria-labelledby="states-title">
    <div class="rail"><h3 id="states-title">04 / One meaning per colour</h3></div>
    <div class="specimens ui-stack">
      <p>Green is worth acting on or money gained, amber is don't fully trust this, red is something broke, and ink is everything else. A word or shape always carries the meaning; caution is dashed as well as amber.</p>
      <p class="ui-notice" data-tone="good"><strong>Saved.</strong> The sample draft is ready for review.</p>
      <p class="ui-notice" data-tone="warn"><strong>Estimated allowance.</strong> Trades may have happened while monitoring was unavailable. Scan again to confirm the remaining count.</p>
      <p class="ui-notice" data-tone="bad"><strong>Could not refresh prices.</strong> Last known values remain visible; check their age before listing.</p>
      <p class="ui-notice"><strong>Unknown is not zero.</strong> A missing market observation cannot support a price claim.</p>
      <div class="card ui-panel action-banner general-banner"><div class="gb-body"><strong>Update available.</strong> The ink action edge offers a next step; it is not a warning.</div></div>
      <p class="meaning-row"><span class="k">Advice</span><span class="tag advice-sell_now">Sell now</span><span class="tag wait">Wait</span><span class="k">Facts</span><span class="tag vaulted">Vaulted</span><span class="tag soon">Soon</span><span class="tag slow">Slow to sell</span><span class="k">Cautions</span><span class="tag stale">Stale</span></p>
      <div class="edge-rows" role="list" aria-label="Row edges"><p role="listitem" class="action-edge">Pyrana Prime Set · 90p → 55p, above the lowest other ask. A fix the app vouches for takes the ink <code>.action-edge</code>.</p><p role="listitem" class="caution-edge">Saryn Prime Set · may be more than you own. A verdict the app can't vouch for takes the dashed <code>.caution-edge</code>.</p></div>
      <p class="meaning-row"><span class="k">Direction</span><span class="numeric">▲12%</span><span class="numeric">▼8%</span><span class="k">Money</span><span><span class="numeric gain">+45p</span> sold</span><span><span class="numeric">−20p</span> bought</span></p>
    </div>
  </section>
  <section class="wrap tw ui-reading" aria-labelledby="panel-title">
    <div class="rail"><h3 id="panel-title">05 / Aligned preferences</h3></div>
    <div class="ui-setting-row"><div class="ui-setting-copy"><label for="example-enabled">Local recognition example</label><p>Labels and help text share one edge; related controls share another.</p></div><label class="ui-setting-check"><input id="example-enabled" type="checkbox" bind:checked={exampleEnabled} />Enabled</label></div>
    <div class="ui-setting-row"><div class="ui-setting-copy"><label for="example-shortcut">Retry shortcut example</label><p>Resize or change theme while editing. The draft stays in place.</p></div><div class="ui-setting-control"><input id="example-shortcut" class="ui-input" bind:value={exampleShortcut} disabled={!exampleEnabled} /></div></div>
    <div class="ui-panel-footer">These examples do not change desktop preferences.</div>
  </section>
  <div class="ui-reading">
    <SettingsSection id="selling" title="06 / Foldable settings section">
      <div class="ui-setting-row"><div class="ui-setting-copy"><strong>Hide and Show</strong><p>The rail's toggle folds the body away and keeps it mounted, so a draft survives. In Settings the folded set persists; here it lasts for the visit.</p></div></div>
    </SettingsSection>
  </div>
  <footer class="muted">Reference patterns: .btn · .wrap.tw · table.tw · .ui-field · .ui-toolbar · .ui-notice · dialog.cryptobox</footer>
  {#if dataState === 'notifications'}
  <section class="ui-panel ui-stack" aria-label="Notification row reference">
    <h2>Notification history</h2>
    <NotificationRow entry={{ id: 1, category: 'trades', title: 'Sold Pyrana Prime Set for 90p', body: 'Your completed trade is saved in the Ledger. Review My Orders if the listing still needs adjustment.', target: 'orders', created_at: Date.now() / 1000, read: notificationRead, delivery: 'failed' }} now={Date.now()} onread={() => notificationRead = true} onopen={() => notificationRead = true} />
    {#if notificationRead}<div><button class="btn" onclick={() => notificationRead = false}>Mark unread</button></div>{/if}
    <NotificationRow entry={{ id: 2, category: 'baro', title: "Baro Ki'Teer is here", body: baroNotice.expected_body, target: 'baro', created_at: Date.parse(baroNotice.now) / 1000, read: true, delivery: 'inbox_only', content: baroNotice.expected_content } as NotificationEntry} now={Date.now()} onread={() => {}} onopen={() => {}} />
  </section>
  {/if}
  {#if dataState === 'report'}<section class="ui-panel ui-stack" aria-labelledby="report-sample-title" oncontextmenu={(event) => reportRef?.rowMenu(event)}><h2 id="report-sample-title">Point and report</h2><p>Send feedback freezes the window as a picture. Point at a cell, a row or a panel, or right-click a row below; the review drawer shows the cropped picture with other players' names blacked out, what the app knew, an optional Discord name, the private Send and the GitHub hand-off. Nothing is sent or posted from this reference.</p><table class="tw"><thead><tr><th>Item</th><th>Own</th><th>Low ask</th><th data-report-private>Seller</th><th>Vol 48h</th></tr></thead><tbody><tr data-report-item="arcane_energize" data-report-name="Arcane Energize"><td>Arcane Energize</td><td>12</td><td>5p</td><td data-report-private>Sample seller</td><td>355</td></tr><tr data-report-item="caustic_scope" data-report-name="Caustic Scope"><td>Caustic Scope</td><td>3</td><td>9p</td><td data-report-private>Sample seller</td><td>1,540</td></tr></tbody></table><div><button class="btn" onclick={() => reportRef?.start()}>Preview point and report</button></div></section><PointAndReport bind:this={reportRef} services={reportSample} context={() => [{ key: 'App', value: 'styleguide' }, { key: 'Window', value: `${innerWidth} × ${innerHeight}` }]} surface={() => ({ version: 'styleguide', os: null })} diagnostics={sampleDiagnostics} />{/if}
  {#if dataState === 'skipped'}<SkippedPageNotice filters={skippedPage} />{/if}
  {#if dataState === 'crash'}<CrashNotice active take={async () => true} onreview={() => (message = 'Sample report opened.')} />{/if}
  {#if dataState === 'prompt'}<PromptBanner id="styleguide-prompt" session={samplePromptSession()} title="Enjoying the sample?"><p>Optional invitations use the neutral panel, never a toned edge, and say that ignoring them changes nothing. A long explanation wraps beside the actions and stacks above them in narrow windows.</p>{#snippet actions()}<button type="button" class="btn primary" onclick={() => (message = 'Sample prompt accepted.')}>Accept</button><button type="button" class="btn">Learn more</button>{/snippet}</PromptBanner><PromptBanner id="styleguide-stacked-prompt" session={samplePromptSession('styleguide-stacked-prompt')} title="Support the sample" dismissLabel="Not this year" stacked><p>A short yearly note keeps its actions under the text, where reading ends.</p>{#snippet actions()}<button type="button" class="btn primary" onclick={() => (message = 'Sample support opened.')}>Ways to support ↗</button>{/snippet}</PromptBanner>{/if}
  {#if dataState === 'sharing'}<section class="ui-stack"><h2>Sharing scale</h2><p>Each level includes the ones before it. The chosen level is the ink inversion and the included ones keep a filled square. Arrow keys move without choosing; Enter, Space or a click chooses, because a choice here sends data. The list says in full what every kind sends, on or not.</p><SharingScale level={sharingLevel} onchoose={(level) => (sharingLevel = level)} /><SharingKinds status={sharingAt(sharingLevel)} /><h3>Not picked yet</h3><SharingScale level={null} onchoose={(level) => (sharingLevel = level)} /></section>{/if}
  {#if dataState === 'keyboard'}<section class="ui-panel ui-stack" aria-label="Keyboard navigation reference"><h2>Keyboard navigation</h2><p>Open the production help dialog, record a character, resize, and dismiss it. Choices in this reference do not persist.</p><KeyboardNavigation compact /></section>{/if}
  {#if dataState === 'usage'}<UsageChart sample={usageSample} />{/if}
  {#if dataState === 'meters'}<section class="wrap tw ui-reading" aria-labelledby="meters-title"><div class="rail"><h3 id="meters-title">Meters</h3></div><div class="body ui-stack"><p>A share of a whole: the words carry the value and the ink fill only shows the proportion. Nothing judged yet stays an empty track with its reason in words.</p><Meter label="Copies sold" value={9} max={14} text="9 of 14" /><Meter label="Sold in a week" value={4} max={4} text="4 of 4" /><Meter label="Sold in a day" value={0} max={0} text="too recent" /></div></section>{/if}
  {#if dataState === 'shimmer'}<section class="wrap tw ui-reading" aria-labelledby="shimmer-title"><div class="rail"><h3 id="shimmer-title">Field shimmer</h3></div><div class="bar"><span class="lbl">Idle</span><span class="shimmer-field grow" {@attach shimmer(() => ({ mode: 'idle' }))}><input class="input" type="text" aria-label="Idle shimmer sample" placeholder="At rest" /></span></div><div class="bar"><span class="lbl">Live</span><span class="shimmer-field grow" {@attach shimmer(() => ({ mode: 'live', sparks: true }))}><input class="input" type="text" aria-label="Live shimmer sample" placeholder="Waiting for a query" /></span></div><div class="bar"><span class="lbl">Pass</span><span class="shimmer-field grow" {@attach shimmer(() => ({ mode: 'settled', pulse: shimmerPulse }))}><input class="input" type="text" aria-label="Settled shimmer sample" placeholder="Focused from a shortcut" /></span><button class="btn xs" onclick={() => shimmerPulse++}>Run one pass</button></div><div class="body"><p>Idle is the quiet sweep a field shows at rest. Live is the full effect while a focused field waits for input, with sparks in the dark theme only. Pass runs once when a shortcut moves focus. Reduced motion shows the lit edges alone.</p></div></section>{/if}
  {#if dataState === 'rails'}<section class="wrap tw ui-reading" aria-labelledby="rails-title"><div class="rail"><h3 id="rails-title">Controls on a rail</h3><span class="grow"></span><button class="btn xs" onclick={() => message = 'Rail action selected. No account request was made.'}>Rail action</button></div><div class="body"><p>Hover the rail action: a control on a rail takes the rail's own tint and text, never the paper hover or the ink inversion, and Tab gives it a ring in the rail's text colour. Every rail surface is named once in app.css.</p></div></section>
    <section class="wrap tw ui-reading" aria-label="Gaming Mode tabs"><div class="rail" onclickcapture={(event) => { (event.target as HTMLElement).closest('button')?.focus(); }}><GamingTabs section="sell" onshow={() => undefined} /></div><div class="body"><p>Gaming Mode's sections: Sell now is selected, the rail's inversion as in every single-choice group. Click another tab to put the controller cursor on it: a thick outline and the cursor square, never a fill, so where you are never looks like what is chosen. The same cursor marks every pad-focused row and action.</p></div></section>{/if}
  {#if dataState === 'app-icon'}<section class="wrap tw ui-reading" aria-labelledby="app-icon-title"><div class="rail"><h3 id="app-icon-title">App icon setting</h3></div><AppIconSetting appIcon={sampleAppIcon} /></section>{/if}
  {#if dataState === 'calendar'}<CalendarView market={calendarSample} owned={calendarOwned} now={calendarNow} surface="desktop" loadAnnouncements={async () => calendarFeed} extra={calendarRoutines} onopenroutines={() => {}} /><CalendarLink onopen={() => {}} affecting={2} /><CalendarLink onopen={() => {}} />{/if}
  {#if dataState === 'presence'}<section class="wrap tw ui-reading" aria-labelledby="presence-title"><div class="rail"><h3 id="presence-title">Trade presence</h3></div><p class="presence-marks"><span><PresenceMark kind="ingame" />Online in game</span><span><PresenceMark kind="online" />Online</span><span><PresenceMark kind="invisible" />Invisible</span><span><PresenceMark kind="act" />Needs action</span></p><PresenceSettings presence={samplePresence} /></section>{/if}
  {#if dataState === 'frame'}
    <section class="ui-panel public-prose" aria-label="Public selling guide reference">
      <ItemHistory slug="example_prime_part" load={async () => ({ start:'2026-01-01', through:'2026-01-03', days:3, generated_at:'2026-01-04T00:00:00Z', missing_days:['2026-01-02'], items:{example_prime_part:{median:[7,null,8],volume:[2,0,3]}} })} />
      <h2>Public selling guide</h2>
      <p>Compare the same price basis before choosing a sale. These fictional values demonstrate the public page’s reading rhythm.</p>
      <p class="ui-notice">Dated example · PC · Estimates, not live orders. Missing prices remain unavailable.</p>
      <div class="public-table" {@attach tableNavigation(() => 'Guide comparison')}><table class="tw"><thead><tr><th>Item</th><th>Required quantity</th><th>Daily median</th></tr></thead><tbody><tr><td>Example Prime ornament</td><td>2</td><td>7 p</td></tr><tr><td>Unpriced component</td><td>1</td><td>Unavailable</td></tr></tbody></table></div>
    </section>
    <section class="ui-panel public-prose" aria-label="Public decision summary reference">
      <h1>Bo Prime Set</h1>
      <DecisionSummary answer={decisionSample} buildStamp="2026-10-23T14:31:54Z" enhanced={true} />
      <p>The summary is the public answer, not a personal sell plan. The parts total is a quantity-weighted sum of component medians; no per-item observation date is claimed, and the copy text is selectable when the Clipboard API is unavailable.</p>
    </section>
  {/if}
  {#if dataState === 'frame'}<section class="ui-stack"><h2>View header</h2><p>Every task view: the title, a one-line lede beside it, and its totals or primary action beside the context.</p>
    <section class="view-header"><h2>Sell</h2><p class="lede">Items worth listing right now, ranked by priority.</p><div class="vh-end"><div class="ui-totals" role="group" aria-label="Sample totals"><div class="cell"><span class="k">Owned</span><span class="v">5</span></div><div class="cell"><span class="k">Sellable</span><span class="v">3</span><span class="d up">+1</span></div><div class="cell"><span class="k">Stack value</span><span class="v">292<span class="unit">p</span></span></div><div class="cell attn"><span class="k">Needs fixing</span><span class="v">1</span></div></div></div></section>
    <section class="view-header"><h2>My orders</h2><p class="lede">Your active warframe.market listings, fetched live from the desktop app.</p><div class="vh-end"><button class="btn primary" onclick={() => message = 'Check live is the view’s primary action.'}>Check live</button></div></section>
  </section>{/if}
  {#if dataState === 'sell'}<section class="ui-stack"><h2>Sortable analytical table</h2><p>Headers are sort buttons that announce their order; the Column guide explains every visible column. In Visual, an item's picture opens the picture viewer and its name opens warframe.market. An Avg that is the 90-day median (no trade in 48 hours) carries an asterisk in its gutter, and the footnote under the table says what it is.</p><ResultsTable results={sortedSellSample} visibleColumns={['name', 'owned', 'sell_score', 'avg_price', 'low_sell', 'volume_48h', 'advice', 'potential_plat']} bind:sort={sellSort} /><ItemArtViewer loadText={async () => ({ description: 'Reloading drains up to half your Health based on ammo created.', stats: ['+20% Critical Chance and Critical Damage for every 20 Health drained.', 'Capped at 360%.'], ranks: [10, 12, 14, 16, 18, 20].map((pct) => [`+${pct}% Critical Chance and Critical Damage for every 20 Health drained.`, 'Capped at 360%.']), drain: 2 })} /></section>{/if}
  {#if dataState === 'review'}<section class="ui-panel ui-stack"><h2>Listing review</h2><p>A caution keeps Send on: a dashed amber border, described but valid. A value the send would refuse is marked invalid in red, says what would pass, and the footer repeats the first reason beside the disabled Send.</p><div><button class="btn" onclick={() => (reviewOpen = true)}>Preview listing review</button></div></section><ReviewSample bind:open={reviewOpen} />{/if}
  {#if dataState === 'keep'}<section class="ui-panel ui-stack"><h2>Keep editor</h2><p>The one place to set what is kept. Choosing an item adds it to the list at once, at the smallest number that keeps one more copy than is kept without it, or, when every copy owned is already kept, at the most copies a rule can keep; 0 with a note only when leveled copies and set parts take them all; nothing applies until Save keep rules. A rule whose item left the market data stays, with the reason under it and only Remove.</p><KeepSample /></section>{/if}
  {#if dataState === 'updates'}<section class="ui-panel ui-stack"><h2>Changes across installed versions</h2><p>One plain-English summary combines skipped releases, with a version history beneath it.</p><button class="btn" onclick={() => notesRef?.open()}>Preview what’s new</button></section>{/if}
  {#if dataState === 'updates'}<UpdateNotes bind:this={notesRef} services={notesServices} />{/if}
  {#if dataState === 'token'}<section class="ui-panel ui-stack"><h2>Fallback sign-in</h2><p>When the in-app window cannot load warframe.market, the sign-in dialog asks for the browser's session cookie and shows these steps.</p><div><button class="btn" onclick={() => tokenDialog.showModal()}>Preview token sign-in</button></div></section>{/if}
</main>

<dialog class="cryptobox" bind:this={tokenDialog} aria-labelledby="token-title">
  <form method="dialog">
    <header><h3 id="token-title">Sign in to warframe.market</h3><p class="muted">Sample only. Nothing is sent or stored.</p></header>
    <label>Session token<input type="password" autocomplete="off" /></label>
    <WfmTokenGuide />
    <footer><button class="btn ghost" value="cancel" formnovalidate>Cancel</button><button class="btn primary" value="confirm">Save token</button></footer>
  </form>
</dialog>

<dialog class="cryptobox" bind:this={dialog} aria-labelledby="review-title">
  <form method="dialog" onsubmit={() => message = 'Sample review closed. No listing was submitted.'}>
    <header><h3 id="review-title">Review sample listing</h3><p>Ivara Prime Neuroptics Blueprint</p></header>
    <p class="ui-notice" data-tone="warn">Existing visible order: 4 copies → {quantity ?? '—'} copies. This replaces the total; it does not add copies.</p>
    <label class="ui-field">Total quantity<input type="number" {@attach steadyNumber} min="1" max="4" step="1" bind:value={quantity} aria-invalid={invalidQuantity} aria-describedby="quantity-help" /></label>
    <p id="quantity-help" class="muted">{invalidQuantity ? 'Enter a whole quantity from 1 to 4.' : 'Up to 4 safe copies. Resize while editing; your draft stays intact.'}</p>
    <footer><button class="btn" value="cancel" formnovalidate>Cancel</button><button class="btn primary" value="confirm" disabled={invalidQuantity}>Confirm sample</button></footer>
  </form>
</dialog>

<style>
  .interaction-examples { display: grid; gap: var(--s2); }
  .selected-row-example { padding: var(--s2) var(--s3); background: var(--row-selected); box-shadow: inset 3px 0 0 var(--ink-bar); }
  .selected-row-example:hover { background: var(--row-selected-hover); }
  .selected-row-example:focus-visible { outline: 2px solid var(--fg); outline-offset: -2px; }
  .styleguide { max-width: 76rem; margin: 0 auto; padding: var(--s5) var(--gutter); gap: var(--s5); }
  .styleguide > * { flex-shrink: 0; }
  .edition { flex: 1 1 20rem; font: 600 var(--text-caption)/var(--leading-body) var(--font-ui); letter-spacing: .12em; text-transform: uppercase; }
  h1 { margin: 0; font-size: var(--text-dialog-title); line-height: 1.2; font-weight: 600; }
  h2 { margin: 0; font-size: var(--text-heading); font-weight: 600; }
  p { margin: 0; }
  .intro { max-width: 76ch; color: var(--muted); }
  .specimens { padding: var(--inset); }
  .edge-rows { display: grid; gap: var(--s1); }
  .edge-rows > p { margin: 0; padding: var(--s2) var(--s3); border: 1px solid var(--border); background: var(--panel); }
  .meaning-row { display: flex; flex-wrap: wrap; align-items: center; gap: var(--s2); margin: 0; }
  .meaning-row > .k { font: 600 var(--text-caption)/1rem var(--font-ui); letter-spacing: 0.12em; text-transform: uppercase; color: var(--muted); }
  .meaning-row .tag { margin-inline-start: 0; }
  .meaning-row .gain { color: var(--good); }
  .numeric, code { font-family: var(--font-mono); }
  .swatches { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr)); gap: var(--s3); padding: var(--inset); border-bottom: 1px var(--rule) var(--hairline); }
  .swatch { display: grid; grid-template-columns: var(--s6) minmax(0, 1fr); gap: var(--s1) var(--s2); align-items: center; }
  .swatch .muted { grid-column: 2; overflow-wrap: anywhere; }
  .chip { width: var(--s6); height: var(--s6); grid-row: span 2; border: 1px solid var(--border); }
  .fields { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 16rem), 1fr)); gap: var(--s3); }
  .mode-options { display: grid; grid-template-columns: repeat(auto-fit, minmax(min(100%, 12rem), 1fr)); gap: var(--s2); }
  .reference-table { min-width: 44rem; table-layout: fixed; }
  .reference-table th:first-child { width: 42%; }
  .reference-table th:last-child { width: 30%; }
  .reference-table td.identity, .reference-table td.context { white-space: normal; overflow-wrap: anywhere; padding-block: var(--s2); }
  .presence-marks { display: flex; flex-wrap: wrap; gap: var(--s2) var(--s4); margin: 0; padding: var(--s3) var(--inset) 0; font-size: var(--text-caption); color: var(--muted); }
  .presence-marks span { display: inline-flex; align-items: center; gap: var(--s2); }
</style>
