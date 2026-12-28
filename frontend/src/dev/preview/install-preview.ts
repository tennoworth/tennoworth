import { NOTIFICATION_CATEGORIES } from '../../contracts/desktop';
import { HostedTransport } from '../../adapters/hosted';
import notesSample from '../../../../tests/fixtures/update-notes/status.json';
import defaults from '../../../../tests/fixtures/pacing.json';
import { loadDomainEvaluator } from './domain-wasm';
import type { DomainRequest } from '../../contracts/generated/domain';
import type { UpdateStatus } from '../../contracts/update';
import type { ComponentStates, ProblemEntry, ProblemHistory } from '../../contracts/diagnostics';
import { previewAdvice } from './advice';
import { SHARING_LEVELS, type SharingLevel, type SharingStatus } from '../../contracts/sharing';
import { previewProtection } from './protection-preview';
import type { ProtectionInventory, ProtectionPlan } from '../../contracts/protection';
import type { Market } from '../../contracts/data';
import { APP_ICON_COLOURS, type PresenceStatus, type PresenceSettings } from '../../contracts/desktop';
import { PRESENCE_CHANGED_EVENT } from '../../contracts/events';
import type { CommunityRivenPrice, RollVote } from '../../contracts/price-reports';

// Players' riven prices for the sample's Acceltra rivens, as the service
// publishes them once five sellers have reported a verdict.
const sampleRivenPrices = (week: string): CommunityRivenPrice[] => [
  { weapon: 'acceltra', verdict: 'sellable', week, complete: true, contributors: 7, sales: 9, p25: 220, median: 260, p75: 340 },
  { weapon: 'acceltra', verdict: 'weak', week, complete: true, contributors: 5, sales: 6, p25: 20, median: 30, p75: 45 },
];
/** The ISO week `days` ago, as the service names it. */
function isoWeek(days: number): string {
  const day = new Date(Date.now() - days * 86_400_000);
  // An ISO week belongs to the year its Thursday falls in.
  day.setUTCDate(day.getUTCDate() + 4 - (day.getUTCDay() || 7));
  const year = day.getUTCFullYear();
  return `${year}-W${String(Math.ceil(((day.getTime() - Date.UTC(year, 0, 1)) / 86_400_000 + 1) / 7)).padStart(2, '0')}`;
}
const NO_TRADES = { sales: 0, purchases: 0, platIn: 0, platOut: 0, net: 0 };
export async function installPreview() {
  const scenario = new URLSearchParams(location.search).get('sample');
  const loadAnnouncements = new HostedTransport().loadAnnouncements;
  // Loaded once; a missing build rejects each calculation with how to build
  // it, while the rest of the preview keeps working.
  const domain = loadDomainEvaluator();
  domain.catch(error => console.error(error));
  let market: Promise<Market> | null = null;
  const previewMarket = () => market ??= fetch('/market.json').then(response => response.json() as Promise<Market>);
  // Started now, so the preview's protection state answers about as
  // promptly as the IPC it stands in for.
  void previewMarket().catch(() => undefined);
  const preview = scenario !== null
    ? (await import('./preview-data')).createPreview(
      scenario || 'populated',
      scenario === 'announcements' ? await loadAnnouncements().catch(() => null) : null,
      scenario === 'large' ? Object.keys((await (await fetch('/market.json')).json()).items).slice(0, 1500) : [],
      { evaluate: domain, market: previewMarket },
    )
    : null;
  let notes: import('../../contracts/update').UpdateNotesStatus = structuredClone(notesSample) as import('../../contracts/update').UpdateNotesStatus;
  // `support-prompt` is a launch that installed an update: notes first, then the
  // prompt, which stays away in November and December.
  notes.auto_show = (scenario?.startsWith('update-notes') || scenario === 'support-prompt') ?? false;
  if (scenario === 'update-notes-single' || scenario === 'update-notes-unknown') {
    notes.releases = notes.releases.slice(0, 1); notes.changes = notes.releases[0].changes;
    notes.previous_version = scenario === 'update-notes-single' ? '0.7.102' : null;
    notes.earlier_version_unknown = scenario === 'update-notes-unknown';
  }
  const noUpdate: UpdateStatus = {
    checked: true,
    outcome: 'not_checked',
    available: false,
    support: 'disabled_test_build',
    current_version: 'preview',
    version: null,
    notes: null,
    linux_requirement: { glibc_required: '2.39', glibc_found: '2.41' },
  };
  // An offered update; with `update-signature` its install fails the way a
  // release signed by a key this install does not trust does.
  const updateOffered = scenario === 'feedback-update-error' || scenario === 'update-signature' || scenario === 'update-download';
  const empties: Record<string, unknown> = {
    wfm_access_status: { revision: 0, reason: '', cooldown_until_ms: 0, queue_count: 0, outstanding: 0, requests: 0, throttles: 0, cache_hits: 0, cache_misses: 0, queue_rejections: 0, mutations_paused: false, restrictions: defaults },
    // `&gaming` previews the layout Steam Gaming Mode opens.
    health: { ok: true, platform: 'linux', app_version: '0.0.0-preview', gaming_mode: new URLSearchParams(location.search).has('gaming') },
    wfm_auth_status: { logged_in: false, unlocked: false },
    update_status: updateOffered ? { ...noUpdate, outcome: 'ok', available: true, support: 'supported', version: 'next-preview' } : noUpdate,
    check_update: updateOffered ? { ...noUpdate, outcome: 'ok', available: true, support: 'supported', version: 'next-preview' } : noUpdate,
    refresh_history: { updated: false, body: null },
    refresh_market: { updated: false, status: 'offline' },
    fetch_orders: { orders: [], unread: [] }, list_watches: [], list_trades: [], list_notifications: [],
    ledger_summary: { all_time: NO_TRADES, last_7_days: NO_TRADES, weeks: [], sold: [] },
    order_verdicts: { evidence: { kind: 'none', gap: 'no_scan' }, orders: {} },
    get_notification_preferences: { popups: true, copy_whisper: false, categories: Object.fromEntries(NOTIFICATION_CATEGORIES.map(k => [k, { enabled: true, native: true, in_game: false }])) },
    latest_watch_offer: null, current_game_notice: null,
    get_overlay_settings: { enabled: false, autoDetect: true, shortcut: 'Ctrl+Shift+O', scale: 1, livePrices: true, showOwned: true, diagnostics: false, ocrLanguage: 'auto' },
    overlay_status: { state: 'disabled', backend: 'x11-window', presentationBackend: 'tauri-window', placement: 'anchored', ocrReady: true, ocrLanguage: 'en' },
    setup_overlay_capture: { state: 'watching', backend: 'x11-window', presentationBackend: 'tauri-window', placement: 'anchored', ocrReady: true, ocrLanguage: 'en' },
  };
  // The automatic-scan status mirrors the stored preferences in the real app
  // (the loop republishes them every tick), so the preview carries the two
  // together rather than letting a stale status contradict the toggle.
  let autoScanSettings = { enabled: false, cadenceMinutes: 30, adoptAutomatically: true };
  // The desktop store keeps settings + the reload-restore snapshot in SQLite
  // via get_setting/set_setting; back those onto localStorage so a seeded
  // browser snapshot round-trips exactly like the real thing.
  let protectionPlan: ProtectionPlan = { reserves: {}, goal: null };
  // `sharing` asks the one-time question; `sharing-error` refuses the save. `sharing-prices` is an
  // install that shares prices alone, `sharing-rivens` one from before riven sales were covered.
  // `sharing-blocked` has damaged records, and `sharing-unsaved` refuses to save a lower level.
  const sharingOn = (level: SharingLevel): SharingStatus => {
    const at = SHARING_LEVELS.indexOf(level);
    return { level, available: true, chosen: true, count: at >= 1, prices: at >= 2, rivens: at >= 2, diagnostics: at >= 3, sent_this_week: 0, blocked: [], unsaved: null };
  };
  let sharing: SharingStatus = scenario === 'sharing-prices' ? { ...sharingOn('prices'), level: null, chosen: false, count: false, sent_this_week: 3 }
    : scenario === 'sharing-rivens' ? { ...sharingOn('prices'), chosen: false, rivens: false, sent_this_week: 12 }
    : scenario === 'sharing-blocked' ? { ...sharingOn('diagnostics'), blocked: ['prices', 'diagnostics'] }
    : scenario === 'sharing-unsaved' ? sharingOn('diagnostics')
    : { ...sharingOn('nothing'), chosen: false, available: scenario?.startsWith('sharing') ?? false };
  // `problem-history` has entries; `problem-history-error` also refuses to delete them.
  const problemSamples: ProblemEntry[] = [
    { hour: new Date(Math.floor(Date.now() / 3_600_000 - 26) * 3_600_000).toISOString(), version: '0.10.110', area: 'storage', code: 'diagnostics_reset', count: 1 },
    { hour: new Date(Math.floor(Date.now() / 3_600_000) * 3_600_000).toISOString(), version: '0.10.111', area: 'scan', code: 'endpoint_rejected', http_status: 403, count: 3 },
  ];
  const componentStates: ComponentStates = {
    scan: scenario?.startsWith('problem-history') ? { state: 'failing', area: 'scan', code: 'endpoint_rejected', http_status: 403 } : { state: 'unknown' },
    definitions: { state: 'working' }, market: { state: 'working' }, update: { state: 'unknown' }, overlay: { state: 'unknown' },
    trades: { state: 'working' }, sign_in: { state: 'unknown' }, presence: { state: 'unknown' }, watches: { state: 'unknown' },
    listings: { state: 'unknown' }, storage: { state: 'working' },
  };
  // `crash` starts as if the last run had crashed.
  let crashNotice = scenario === 'crash';
  const crashSamples: ProblemEntry[] = [
    { ...problemSamples[0]!, area: 'crash', code: 'abnormal_exit' },
    { ...problemSamples[0]!, hour: problemSamples[1]!.hour, area: 'crash', code: 'panic', location: 'rust/tennoworth-desktop/src/services/market/sellables/resolution.rs:128' },
  ];
  let problems: ProblemHistory = { available: true, enabled: true, saved: true, entries: scenario?.startsWith('problem-history') ? problemSamples : scenario === 'crash' ? crashSamples : [] };
  let rollVotes: RollVote[] = [];
  // Trade presence. `&presence=website|closed|unverified|unreachable` opens the
  // other states the status strip and Settings show; the default follows a
  // running game.
  const presenceCase = new URLSearchParams(location.search).get('presence');
  const presenceAt = (minutes: number) => new Date(Date.now() + minutes * 60_000).toISOString();
  let presence: PresenceStatus = {
    // As natively, the status channel is signed in only while the session is open.
    signedIn: preview !== null && !['logged-out', 'locked', 'keyring-unavailable'].includes(scenario ?? ''), connected: presenceCase !== 'unreachable',
    status: 'ingame', statusUntil: presenceAt(10), statusSetAt: presenceAt(-12),
    managed: true, following: true, followPaused: false, gameRunning: true, problem: null, detail: null,
    settings: { followGame: true, whenClosed: 'invisible', keepForMinutes: null },
  };
  if (presenceCase === 'website') presence = { ...presence, status: 'online', statusUntil: presenceAt(58), managed: false, following: false, followPaused: true };
  if (presenceCase === 'closed') presence = { ...presence, status: 'invisible', statusUntil: null, managed: false, gameRunning: false };
  if (presenceCase === 'unverified') presence = { ...presence, status: 'invisible', statusUntil: null, managed: false, gameRunning: false, problem: 'not_verified', detail: 'app.errors.userNotVerified' };
  if (presenceCase === 'unreachable') presence = { ...presence, status: null, statusUntil: null, statusSetAt: null, managed: false, problem: 'unreachable' };
  let keyringSignedOut = false;
  const pushPresence = () => {
    const emit = (globalThis as Record<string, unknown>).__TENNOWORTH_PREVIEW_EMIT__ as ((name: string, payload: unknown) => void) | undefined;
    emit?.(PRESENCE_CHANGED_EVENT, structuredClone(presence));
    return structuredClone(presence);
  };
  const invoke = (cmd: string, args?: Record<string, unknown>) => {
    // Preview has no native crypto: decrypt answers with the fixed plaintext
    // the browser restore spec expects for its passphrase, and export returns a
    // placeholder envelope. No TS crypto copy lives here.
    if (cmd === 'decrypt_snapshot') {
      if (args?.passphrase !== 'review-test-passphrase') {
        return Promise.reject({ code: 'wrong_passphrase_or_modified', message: 'Wrong passphrase, or the file was modified.' });
      }
      return Promise.resolve(JSON.stringify({
        invName: 'One copy restored', ts: 1_780_000_000_000,
        owned: [['primed_flow', { slug: 'primed_flow', name: 'Primed Flow', count: 1, leveled: 0, type: 'RawUpgrades', kept_lvl: null, subtype: null }]],
        nativeSnapshotId: 1,
      }));
    }
    if (cmd === 'encrypt_snapshot') {
      if (String(args?.passphrase ?? '').length < 12) {
        return Promise.reject({ code: 'passphrase_too_short', message: 'Passphrase must be at least 12 characters.' });
      }
      return Promise.resolve({
        format: 'wfminv-encrypted-v1', created: '2026-01-01T00:00:00.000Z',
        kdf: { name: 'PBKDF2', hash: 'SHA-256', iterations: 600000, salt: 'cHJldmlldw==' },
        cipher: { name: 'AES-GCM', iv: 'cHJldmlldw==' },
        ciphertext: 'cHJldmlldw==',
      });
    }
    if (cmd === 'get_announcements') return loadAnnouncements();
    if (cmd === 'presence_status') return Promise.resolve(structuredClone(presence));
    if (cmd === 'set_presence') {
      if (presence.problem === 'not_verified') {
        return Promise.reject({ code: 'presence_not_verified', message: 'warframe.market refused the change: this account is not verified. Verify it on warframe.market, then try again.' });
      }
      const status = args?.status as PresenceStatus['status'];
      const minutes = presence.settings.keepForMinutes;
      presence = {
        ...presence, status, statusSetAt: presenceAt(0),
        statusUntil: status === 'invisible' ? null : presenceAt(minutes ?? 10),
        managed: minutes == null && status !== 'invisible',
        following: false, followPaused: presence.settings.followGame,
      };
      return new Promise(resolve => setTimeout(() => resolve(pushPresence()), 400));
    }
    if (cmd === 'update_presence_settings') {
      const settings = args?.settings as PresenceSettings;
      const resumes = settings.followGame && !presence.settings.followGame && presence.gameRunning;
      presence = { ...presence, settings, following: settings.followGame && !presence.followPaused, followPaused: settings.followGame && presence.followPaused };
      if (resumes) presence = { ...presence, status: 'ingame', managed: true, following: true, followPaused: false };
      pushPresence();
      return Promise.resolve(settings);
    }
    if (cmd === 'follow_game_now') {
      presence = { ...presence, followPaused: false, following: presence.settings.followGame };
      if (presence.settings.followGame && presence.gameRunning) presence = { ...presence, status: 'ingame', managed: true, statusUntil: presenceAt(10) };
      pushPresence();
      return Promise.resolve(null);
    }
    // The preview keeps one look all year; `&season` opts in to the festive one.
    if (cmd === 'get_setting' && args?.key === 'seasonal-look' && !new URLSearchParams(location.search).has('season')) return Promise.resolve('off');
    if (cmd === 'update_notes') return Promise.resolve(structuredClone(notes));
    if (cmd === 'update_notes_can_present') return Promise.resolve(true);
    if (cmd === 'acknowledge_update_notes') { notes.auto_show = false; return Promise.resolve(null); }
    if (cmd === 'sell_advice') return Promise.all([domain, previewMarket()]).then(([evaluate, market]) => previewAdvice(evaluate, market, args?.slugs as string[], scenario !== 'no-history'));
    if (cmd === 'evaluate_domain') return domain.then(evaluate => evaluate(args?.request as DomainRequest));
    if (args?.key === 'routine-checklist') {
      if (cmd === 'get_setting') return Promise.resolve(localStorage.getItem('routine-checklist'));
      if (cmd === 'set_setting') { localStorage.setItem('routine-checklist', String(args.value)); return Promise.resolve(null); }
    }
    // The status channel follows the session, as it does natively.
    if (preview && (cmd === 'unlock_jwt' || cmd === 'wfm_logout') && scenario !== 'keyring-unavailable') {
      return preview(cmd, args).then((result) => { presence = { ...presence, signedIn: cmd === 'unlock_jwt' }; pushPresence(); return result; });
    }
    // `keyring-unavailable`: a saved sign-in whose keyring does not answer.
    if (scenario === 'keyring-unavailable') {
      if (cmd === 'wfm_logout') keyringSignedOut = true;
      if (cmd === 'wfm_auth_status') return Promise.resolve({ logged_in: !keyringSignedOut, unlocked: false });
      const refusal = keyringSignedOut ? { code: 'needs_login', message: 'Sign in to warframe.market.' } : { code: 'needs_unlock', message: 'Opening your saved warframe.market sign-in.' };
      if (cmd === 'fetch_orders') return Promise.reject(refusal);
      if (cmd === 'protection_state' && preview) return preview(cmd, args).then((state) => ({ ...state as object, account: { status: 'failed', error: { ...refusal, category: null, http_status: null } } }));
      if (cmd === 'unlock_jwt') return Promise.reject({ code: 'keyring_unavailable', message: 'Your system keyring didn’t answer (org.freedesktop.secrets was not provided by any .service files).' });
    }
    // `sell-sizes` serves a snapshot whose fish sizes carry their own prices.
    if (preview && cmd === 'cached_market' && scenario === 'sell-sizes') return preview(cmd, args);
    if (preview && ['protection_state', 'save_protection_plan', 'get_keep_copies', 'get_keep_settings', 'get_setting', 'set_setting', 'fetch_orders', 'list_watches', 'list_trades', 'ledger_summary', 'order_verdicts', 'apply_quantity_fix', 'set_trade_reading', 'listing_outcomes', 'set_listing_outcomes', 'set_auto_close', 'get_pending_plan', 'eelog_status', 'riven_comps', 'wfm_auth_status', 'wfm_logout', 'unlock_jwt', 'live_top_prices', 'trade_session_state', 'submit_plan', 'bulk_visibility', 'list_notifications', 'mark_notifications_read', 'clear_notifications', 'get_notification_preferences', 'set_notification_preferences', 'test_notification', 'latest_watch_offer', 'dismiss_watch_offer', 'copy_watch_whisper', 'recheck_watch_offer', 'delete_watch', 'check_watches_now'].includes(cmd)) return preview(cmd, args);
    if (cmd === 'save_protection_plan') {
      if (args?.plan) protectionPlan = JSON.parse(JSON.stringify(args.plan)) as ProtectionPlan;
      if (args?.keepCopies != null) localStorage.setItem('reserve-copies', String(args.keepCopies));
      if (args?.keepRanked != null) localStorage.setItem('reserve-ranked-copies', String(args.keepRanked));
      return Promise.resolve(null);
    }
    if (cmd === 'protection_state') {
      const snapshot = JSON.parse(localStorage.getItem('last-owned-v2') ?? '{"owned":[]}') as { owned: unknown[] };
      return Promise.all([domain, previewMarket()]).then(([evaluate, market]) => previewProtection(evaluate, market, {
        plan: protectionPlan, reserveCopies: Number(localStorage.getItem('reserve-copies') ?? 0), keepRanked: localStorage.getItem('reserve-ranked-copies') === 'true', snapshotId: snapshot.owned.length ? 1 : null,
        orders: protectionPlan.goal ? null : [], ordersError: 'Open the protected-plan sample to preview a pinned goal.',
      }, args?.inventory as ProtectionInventory, (args?.inventory as ProtectionInventory).rows)).then((state) => ({ ...state, account: { status: 'read', orders: [], unread: [] } }));
    }
    if (cmd === 'get_sharing') return Promise.resolve({ ...sharing });
    if (cmd === 'repair_sharing') {
      sharing = { ...sharing, blocked: [] };
      return Promise.resolve({ ...sharing });
    }
    if (cmd === 'include_riven_sales') {
      sharing = { ...sharing, rivens: sharing.prices };
      return Promise.resolve({ ...sharing });
    }
    if (cmd === 'get_roll_votes') return Promise.resolve([...rollVotes]);
    if (cmd === 'send_roll_vote') {
      if (!sharing.prices) return Promise.reject(new Error('Share sale prices in Settings to rate verdicts.'));
      const vote = args?.vote as RollVote;
      rollVotes = [...rollVotes.filter((v) => v.weapon !== vote.weapon), vote];
      return Promise.resolve([...rollVotes]);
    }
    if (cmd === 'community_riven_prices') {
      return Promise.resolve(scenario === 'riven-prices-none' ? [] : sampleRivenPrices(isoWeek(scenario === 'riven-prices-old' ? 70 : 7)));
    }
    if (cmd === 'report_frontend_failure') return Promise.resolve(null);
    if (cmd === 'take_crash_notice') { const crashed = crashNotice; crashNotice = false; return Promise.resolve(crashed); }
    if (cmd === 'component_states') return Promise.resolve(structuredClone(componentStates));
    if (cmd === 'get_diagnostics') return Promise.resolve(structuredClone(problems));
    if (cmd === 'set_diagnostics_enabled' || cmd === 'clear_diagnostics') {
      const enabled = cmd === 'clear_diagnostics' ? problems.enabled : Boolean(args?.enabled);
      const deletes = cmd === 'clear_diagnostics' || !enabled;
      problems = { ...problems, enabled };
      if (deletes && scenario === 'problem-history-error') return Promise.reject({ code: 'internal', message: 'Sample delete failed.' });
      if (deletes) problems = { ...problems, entries: [] };
      return Promise.resolve(structuredClone(problems));
    }
    if (cmd === 'set_sharing_level') {
      if (scenario === 'sharing-error') return Promise.reject(new Error('Sample sharing save failed.'));
      const next = sharingOn(args?.level as SharingLevel);
      if (scenario === 'sharing-unsaved' && next.level !== 'diagnostics') {
        sharing = { ...next, unsaved: { level: args?.level as SharingLevel, survives_restart: next.level !== 'nothing' } };
        return Promise.reject(new Error('Sample sharing save failed.'));
      }
      sharing = { ...next, rivens: next.prices && (sharing.prices ? sharing.rivens : true), sent_this_week: sharing.sent_this_week };
      return Promise.resolve({ ...sharing });
    }
    if (cmd === 'get_setting') return Promise.resolve(localStorage.getItem(String(args?.key)));
    if (cmd === 'set_setting') { localStorage.setItem(String(args?.key), String(args?.value)); return Promise.resolve(null); }
    if (cmd === 'get_keep_copies') return Promise.resolve(Number(localStorage.getItem('reserve-copies') ?? 0));
    if (cmd === 'get_keep_settings') return Promise.resolve({ plan: protectionPlan, keep_copies: Number(localStorage.getItem('reserve-copies') ?? 0), keep_ranked: localStorage.getItem('reserve-ranked-copies') === 'true' });
    if (cmd === 'set_notification_preferences') return Promise.resolve(args?.preferences);
    if (cmd === 'get_auto_scan_settings') return Promise.resolve({ ...autoScanSettings });
    if (cmd === 'update_auto_scan_settings') {
      autoScanSettings = (args?.settings as typeof autoScanSettings) ?? autoScanSettings;
      return Promise.resolve({ ...autoScanSettings });
    }
    if (cmd === 'auto_scan_status') return Promise.resolve({
      ...autoScanSettings, held: false, gameRunning: false, lastScanAt: null, lastError: null, lastFailure: null, nextCheckAt: null, awaitingLoad: false,
    });
    // The download never ends on its own: a browser check drives the bar with
    // __TENNOWORTH_PREVIEW_EMIT__('update-progress', …).
    if (cmd === 'install_update' && scenario === 'update-download') return new Promise(() => {});
    if (cmd === 'install_update' && scenario === 'update-signature') {
      return Promise.reject('Signature verification failed: the update was not signed by a trusted key.');
    }
    if (cmd === 'set_app_icon') {
      return APP_ICON_COLOURS.includes(args?.colour as never)
        ? Promise.resolve({ windowIcon: true })
        : Promise.reject({ code: 'invalid', message: `Unknown app icon colour: ${String(args?.colour)}` });
    }
    if (cmd === 'item_text') {
      return fetch('/item-text.json')
        .then((r) => (r.ok ? r.json() : null))
        .then((body: { items?: Record<string, { description?: string; stats?: string[]; ranks?: string[][]; drain?: number }> } | null) => {
          const entry = body?.items?.[String(args?.slug)];
          return entry ? { description: entry.description ?? null, stats: entry.stats ?? [], ranks: entry.ranks ?? [], drain: entry.drain ?? null } : null;
        })
        .catch(() => null);
    }
    if (cmd === 'copy_text') {
      // Recorded so a browser check can tell the native route from the webview's own.
      (globalThis as Record<string, unknown>).__previewCopied = String(args?.text);
      // Also fill the browser clipboard for checks that read it back; WebKit may
      // refuse or never settle a write no click started, so it is not awaited.
      try { void navigator.clipboard?.writeText(String(args?.text)).catch(() => {}); } catch { /* best effort */ }
      return Promise.resolve(null);
    }
    if (cmd === 'capture_report_picture') {
      const canvas = document.createElement('canvas');
      canvas.width = innerWidth; canvas.height = innerHeight;
      const ctx = canvas.getContext('2d');
      if (ctx) {
        const style = getComputedStyle(document.documentElement);
        ctx.fillStyle = style.getPropertyValue('--panel').trim() || 'gray';
        ctx.fillRect(0, 0, canvas.width, canvas.height);
        ctx.fillStyle = style.getPropertyValue('--muted').trim() || 'black';
        ctx.font = '20px sans-serif';
        ctx.fillText('Preview: the app sends a picture of its window here.', 40, 60);
      }
      return new Promise((resolve, reject) => canvas.toBlob((blob) => (blob ? blob.arrayBuffer().then(resolve) : reject(new Error('no picture'))), 'image/png'));
    }
    if (cmd === 'copy_report_picture') {
      (globalThis as Record<string, unknown>).__previewReportPicture = String(args?.pngBase64 ?? '').length;
      return Promise.resolve(null);
    }
    if (cmd === 'save_report') {
      (globalThis as Record<string, unknown>).__previewSavedReport = args;
      const folder = '/home/tenno/Documents/TennoWorth/reports';
      const stem = `${String(args?.date)}-report`;
      return Promise.resolve({ folder, picture: args?.pngBase64 ? `${folder}/${stem}.png` : null, text: `${folder}/${stem}.txt` });
    }
    if (cmd === 'send_report') {
      (globalThis as Record<string, unknown>).__previewSentReport = args?.report;
      return Promise.resolve({ status: 204, pictureLeftOut: false });
    }
    if (cmd === 'open_reports') {
      return Promise.resolve({ generated: '2026-12-20T12:00:00Z', items: { arcane_energize: [{ number: 812, opened: '2026-12-18' }] } });
    }
    if (cmd === 'test_notification') return Promise.resolve('Test sent (preview).');
    if (cmd === 'update_overlay_settings') return Promise.resolve(args?.settings ?? null);
    return Promise.resolve(cmd in empties ? empties[cmd] : null);
  };
  const w = globalThis as Record<string, unknown>;
  w.__TAURI_INTERNALS__ = { invoke };
  // Event-driven UI (background-scan results, notifications) is invisible in a
  // preview whose listen() is a no-op. Registering handlers and exposing one
  // emit entry point lets a browser check drive those surfaces, the same way
  // the native app pushes them.
  const handlers = new Map<string, Set<(event: { payload: unknown }) => void>>();
  w.__TENNOWORTH_PREVIEW_EMIT__ = (name: string, payload: unknown) =>
    handlers.get(name)?.forEach((handler) => handler({ payload }));
  w.__TAURI__ = {
    core: { invoke },
    event: {
      listen: (name: string, handler: (event: { payload: unknown }) => void) => {
        const heard = handlers.get(name) ?? new Set();
        handlers.set(name, heard.add(handler));
        return Promise.resolve(() => heard.delete(handler));
      },
    },
  };
}
