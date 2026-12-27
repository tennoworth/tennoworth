//! Verification probe, opt-in behind `TENNOWORTH_PROBE=1`: a document-start
//! script (`PROBE_JS`) that records origin / storage / fetch / IPC / CSP-violation
//! behaviour, drives the real scan + listing UI against a synthetic fixture, and
//! exfiltrates evidence via `probe_report` (file + stdout) before auto-exiting.
//! The probe-only commands here all refuse to run unless `TENNOWORTH_PROBE=1`.

use std::collections::BTreeMap;
use std::io::Write;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

use crate::poison::guard;
use wfm_trading::orders::listing::Unlocked;

use crate::contracts::command_error::CmdError;
use crate::services::market::sellables::ScanNotification;
use crate::services::wfm::session::WfmSession;
use crate::shell::tray::{post_scan_surfaces, TrayState};

// A minimal DE inventory: four distinct tradeable-category paths (so
// extract_items -> item_count == 4), three of which resolve to WFM slugs with
// market stats (so the drop flips to the sell view and its Filters
// render). Kept in sync with the categories snapshot::extract_items walks.
const PROBE_FIXTURE: &str = r#"{
  "RawUpgrades": [
    { "ItemType": "/Lotus/Upgrades/Mods/Shotgun/DualStat/AcceleratedBlastMod", "ItemCount": 3 },
    { "ItemType": "/Lotus/Powersuits/Trinity/LinkAugmentCard", "ItemCount": 2 },
    { "ItemType": "/Lotus/Powersuits/Khora/KhoraCrackAugmentCard", "ItemCount": 5 }
  ],
  "MiscItems": [
    { "ItemType": "/Lotus/Types/Items/MiscItems/OrokinCell", "ItemCount": 42 }
  ]
}"#;

const PROBE_JS: &str = r#"(function(){
  var R = { runtag: "__RUNTAG__", steps_ts: new Date().toISOString(), cspViolations: [], consoleErrors: [] };
  var FIXTURE = __FIXTURE__;
  var DOMAIN_CASES = __DOMAIN_CASES__;
  function sameDomainValue(actual, expected) {
    if (typeof expected === 'number') return typeof actual === 'number' && Number.isFinite(actual) && Math.abs(actual - expected) <= 1e-9 * Math.max(1, Math.abs(expected));
    if (actual === expected) return true;
    if (!actual || !expected || typeof actual !== 'object' || typeof expected !== 'object') return false;
    var keys = Object.keys(expected).sort();
    if (JSON.stringify(Object.keys(actual).sort()) !== JSON.stringify(keys)) return false;
    return keys.every(function(key){ return sameDomainValue(actual[key], expected[key]); });
  }
  function count(n) { return Number.isInteger(n) && n >= 0; }
  // Counts the orders fill in are null exactly while the orders are unread.
  function validSessionState(v) {
    if (!v || !v.allowance || !v.copies || typeof v.copies !== 'object' || Array.isArray(v.copies)
        || !Array.isArray(v.bulk_slugs) || typeof v.orders_read !== 'boolean'
        || ['scanned', 'tracked', 'estimated', 'unknown'].indexOf(v.allowance.confidence) < 0
        || !(v.allowance.remaining === null || count(v.allowance.remaining))) return false;
    if (v.orders_read ? !count(v.listings) : v.listings !== null) return false;
    return Object.keys(v.copies).every(function(slug){
      var c = v.copies[slug];
      if (!c || !count(c.estimated) || !count(c.cap) || typeof c.hidden !== 'boolean') return false;
      if (!(c.listed_per_trade === null || count(c.listed_per_trade))) return false;
      return ['free', 'listed', 'holds'].every(function(k){ return v.orders_read ? count(c[k]) : c[k] === null; });
    });
  }
  function checkDomain() {
    R.domainOperations = [];
    return invk('get_usage_preferences').then(function(status){
      if (!status || status.enabled !== false || status.available !== false) throw new Error('Probe usage reporting was not disabled');
      return invk('set_usage_preferences', { enabled: true });
    }).then(function(result){
      if (typeof result !== 'string' || result.indexOf('ERR:') !== 0) throw new Error('Probe allowed usage opt-in');
      return invk('get_setting', { key: 'usage.daily-v1' });
    }).then(function(result){
      if (typeof result !== 'string' || result.indexOf('ERR:') !== 0) throw new Error('Generic settings exposed private usage state');
      return invk('set_setting', { key: 'usage.consent-v1', value: 'true' });
    }).then(function(result){
      if (typeof result !== 'string' || result.indexOf('ERR:') !== 0) throw new Error('Generic settings bypassed usage consent');
      R.usageExcluded = true;
    }).then(function(){
      return invk('update_notes');
    }).then(function(notes){
      if (!notes || notes.auto_show !== false || !Array.isArray(notes.releases) || !notes.releases.length) throw new Error('Installed notes unavailable or probe auto-presentation enabled');
      R.updateNotesVersion = notes.current_version;
      return invk('get_setting', { key: 'update-notes.history-v1' });
    }).then(function(result){
      if (typeof result !== 'string' || result.indexOf('ERR:') !== 0) throw new Error('Generic settings exposed update history');
      return invk('acknowledge_update_notes', { version: '0.0.0' });
    }).then(function(result){
      if (typeof result !== 'string' || result.indexOf('ERR:') !== 0) throw new Error('Stale notes were acknowledged');
      return invk('acknowledge_update_notes', { version: R.updateNotesVersion });
    }).then(function(result){
      if (typeof result === 'string' && result.indexOf('ERR:') === 0) throw new Error('Installed notes acknowledgement failed');
      R.updateNotesVerified = true;
    }).then(function(){
    return DOMAIN_CASES.reduce(function(chain, test){
      return chain.then(function(){ return invk('evaluate_domain', { request: { operation: test.operation, input: test.input } }); })
        .then(function(response){
          if (!response || response.operation !== test.operation || !sameDomainValue(response.result, test.expected)) throw new Error('Domain IPC contract failed: ' + test.operation);
          R.domainOperations.push(test.operation);
        });
    }, Promise.resolve());
    }).then(function(){
      return invk('evaluate_domain', { request: { operation: 'set_recos', input: { owned: [{ slug: 'invalid', name: 'Invalid', count: -1, subtype: null }], market: { items: {} }, limit: 24 } } });
    }).then(function(response){
      R.domainRejectedInvalid = typeof response === 'string' && response.indexOf('ERR:') === 0;
      if (!R.domainRejectedInvalid) throw new Error('Invalid domain quantities were accepted');
    });
  }
  try {
    document.addEventListener('securitypolicyviolation', function(e){
      if (R.cspViolations.length < 20) R.cspViolations.push({ blockedURI: e.blockedURI, violatedDirective: e.violatedDirective, effectiveDirective: e.effectiveDirective, disposition: e.disposition });
    });
  } catch(e){}
  try {
    var origErr = console.error.bind(console);
    console.error = function(){ try { if (R.consoleErrors.length < 20) R.consoleErrors.push(Array.prototype.slice.call(arguments).map(String).join(' ').slice(0,200)); } catch(_){} return origErr.apply(null, arguments); };
  } catch(e){}
  function invokeFn(){
    try {
      if (window.__TAURI__ && window.__TAURI__.core && window.__TAURI__.core.invoke) return window.__TAURI__.core.invoke;
      if (window.__TAURI_INTERNALS__ && window.__TAURI_INTERNALS__.invoke) return window.__TAURI_INTERNALS__.invoke;
    } catch(e){}
    return null;
  }
  function invk(cmd, args){
    var inv = invokeFn();
    if (!inv) return Promise.resolve('NO_INVOKE_FN');
    return inv(cmd, args).catch(function(e){ return 'ERR:'+(e && e.message || e); });
  }
  // Every terminal path funnels through here, so a run asks to exit exactly
  // once and the watchdog can tell "finished" from "stalled in the chain".
  var exitRequested = false;
  function requestExit(){
    if (exitRequested) return;
    exitRequested = true;
    invk('probe_exit');
  }
  // Like invk, but keeps the typed CmdError shape: rejections come back as
  // { ok:false, code, message } so the report can assert auth states.
  var wfmRequestSerial = 0;
  function invkE(cmd, args){
    if (cmd === 'submit_plan' || cmd === 'resume_pending_plan') {
      args = args || {};
      args.requestId = 'probe-' + (++wfmRequestSerial);
    }
    var inv = invokeFn();
    if (!inv) return Promise.resolve('NO_INVOKE_FN');
    return inv(cmd, args).then(
      function(v){ return { ok: true, value: v === undefined ? null : v }; },
      function(e){ return { ok: false, code: e && e.code, category: e && e.category, http_status: e && e.http_status, message: String(e && e.message || e).slice(0, 160) }; }
    );
  }
  function probeFetch(url){
    return fetch(url, { cache:'no-store' }).then(function(r){
      return r.text().then(function(b){ return { ok:r.ok, status:r.status, type:r.type, len:b.length, head:b.slice(0,48) }; });
    }).catch(function(e){ return { error: String(e && e.message || e), name: e && e.name }; });
  }
  // The nav label follows inventory state (Inventory, Opportunities, Sell), so
  // match the item, not its text, or a step lands on another view.
  function openSell(){
    var sell = document.querySelector('[data-testid="nav-sell"]');
    R.sellNavFound = !!sell;
    if (sell) sell.click();
  }
  function delay(ms){ return new Promise(function(res){ setTimeout(res, ms); }); }
  function curWin(){
    try { if (window.__TAURI__ && window.__TAURI__.window && window.__TAURI__.window.getCurrentWindow) return window.__TAURI__.window.getCurrentWindow(); } catch(e){}
    return null;
  }
  // Window close fires CloseRequested, which Rust intercepts (hide to tray), so
  // the window hides and the process survives; show() reshows it.
  function windowLifecycle(){
    var w = curWin();
    if (!w) { R.lifecycle = 'NO_WINDOW_API'; return Promise.resolve(); }
    R.lifecycle = {};
    return w.isVisible().then(function(v){ R.lifecycle.visibleBeforeClose = v; })
      .then(function(){ return w.close(); })
      .then(function(){ return delay(600); })
      .then(function(){ return w.isVisible(); }).then(function(v){ R.lifecycle.visibleAfterClose = v; })
      .then(function(){ return w.show(); })
      .then(function(){ return delay(300); })
      .then(function(){ return w.isVisible(); }).then(function(v){ R.lifecycle.visibleAfterReshow = v; })
      .then(function(){ R.lifecycle.survivedClose = true; })
      .catch(function(e){ R.lifecycle.err = String(e && e.message || e); });
  }
  // Seed an import snapshot directly through `import_snapshot`: source='import'
  // history row + the sell view rendering off it.
  function dropFixture(){
    return invk('import_snapshot', { inventoryJson: FIXTURE }).then(function(v){
      if (typeof v === 'string' && v.indexOf('ERR:') === 0) return v;
      return 'IMPORTED:' + v;
    });
  }
  // The way a player sets what to keep: Filters opens the Keep editor, and
  // Save stores the count.
  function setReserve(){
    var button = function(root, text){ return Array.from(root.querySelectorAll('button')).find(function(b){ return b.textContent.trim() === text; }); };
    var filters = document.querySelector('.filter-disclosure');
    if (filters) filters.open = true;
    var open = filters && button(filters, 'Change what I keep');
    if (!open) return Promise.reject(new Error('Filters does not lead to the Keep editor'));
    var until = function(find, why, tries){
      var found = find();
      if (found) return Promise.resolve(found);
      if (!tries) return Promise.reject(new Error(why));
      return delay(100).then(function(){ return until(find, why, tries - 1); });
    };
    open.click();
    return until(function(){ return document.querySelector('dialog.keep-dialog[open] input[type=number]'); }, 'The Keep editor did not open from Filters', 50).then(function(field){
      var editor = field.closest('dialog');
      Object.getOwnPropertyDescriptor(window.HTMLInputElement.prototype, 'value').set.call(field, '4');
      field.dispatchEvent(new Event('input', { bubbles: true }));
      button(editor, 'Save keep rules').click();
      return until(function(){ return !editor.open; }, 'The Keep editor did not save', 50).then(function(){ filters.open = false; return 'UI'; });
    });
  }
  function run(){
    try {
      R.origin = location.origin;
      R.href = location.href;
      R.protocol = location.protocol;
      R.hasGlobalTauri = typeof window.__TAURI__ !== 'undefined';
      R.hasInternals = typeof window.__TAURI_INTERNALS__ !== 'undefined';
      R.spaTitle = document.title;
      var app = document.querySelector('#app');
      R.appMounted = !!(app && app.childElementCount > 0);
      R.appChildCount = app ? app.childElementCount : -1;
      R.bodyTextLen = (document.body && document.body.innerText || '').length;
      R.desktopBadge = !!document.querySelector('[data-testid="desktop-mode"]');
      R.marketBrowserRendered = !!document.querySelector('.market-browser, [data-testid="market-browser"]');
    } catch(e){ R.envErr = String(e); }
    // Persistence marker chain (webview localStorage - separate from SQLite).
    var marker = R.runtag + '@' + new Date().toISOString();
    try { R.priorMarker = localStorage.getItem('__tennoworth_probe_marker__'); } catch(e){ R.priorMarker = 'ERR:'+e; }
    try { localStorage.setItem('__tennoworth_probe_marker__', marker); R.wroteMarker = marker; } catch(e){ R.wroteMarker='ERR:'+e; }
    // Watchdog: the scenario chain has no overall deadline, so a never-settling
    // promise would otherwise leave the process alive until the step timeout.
    setTimeout(function(){
      if (exitRequested) return;
      try { R.fatal = R.fatal || 'ERR:probe watchdog exceeded 90000ms'; localStorage.setItem('__tennoworth_probe_report__', JSON.stringify(R)); } catch(_){}
      invk('probe_report', { payload: JSON.stringify(R) }).catch(function(){}).then(requestExit);
    }, 90000);
    probeFetch('/market.json')
    .then(function(x){ R.fetchMarket = x; })
    .then(function(){ return probeFetch('/wfstat-catalog.json').then(function(x){ R.fetchCatalog = x; }); })
    .then(checkDomain)
    .then(function(){ return invk('health').then(function(v){ R.invokeHealth = v; }); })
    .then(function(){ return invk('get_announcements').then(function(feed){
      if (!feed || feed.version !== 1 || !Array.isArray(feed.messages)) throw new Error('announcement feed unavailable over native IPC');
      R.announcementsIpc = true;
      return invk('set_setting', { key: 'dismissed-announcements', value: '["probe-message"]' });
    }).then(function(){ return invk('get_setting', { key: 'dismissed-announcements' }); }).then(function(value){
      if (value !== '["probe-message"]') throw new Error('announcement dismissal did not persist');
      R.announcementDismissal = true;
    }); })
    .then(function(){ return invk('trade_session_state').then(function(v){
      if (!validSessionState(v)) throw new Error('Trade Session IPC returned an invalid allowance contract');
      R.tradeSessionIpc = { confidence: v.allowance.confidence, remaining: v.allowance.remaining };
    }); })
    // Update check: endpoint overridden via TENNOWORTH_UPDATE_URL; must resolve
    // to checked with an explicit support state, never reject.
    .then(function(){ return invk('check_update').then(function(v){ R.updateCheck = v; }); })
    .then(function(){ return invk('update_status').then(function(v){ R.updateStatus = v; }); })
    // A fresh profile asks for the app language first; answer it as a player would.
    .then(function(){
      var waited = 0;
      function answer(){
        var picker = document.querySelector('dialog.language-picker');
        if (picker && picker.open) {
          R.languagePicker = 'shown';
          picker.querySelector('button.cta').click();
          return delay(1500);
        }
        if (waited >= 5000) { R.languagePicker = 'absent'; return; }
        waited += 250;
        return delay(250).then(answer);
      }
      return answer();
    })
    .then(function(){
      // The SPA's mount handshake surfaces the banner iff an update is available;
      // an explicit install against a fixture manifest must reject without hurting
      // the app.
      R.updateBannerVisible = !!document.querySelector('[data-testid="update-banner"]');
      if (R.updateCheck && R.updateCheck.available) {
        return invk('install_update').then(function(v){ R.updateInstall = v; });
      }
      R.updateInstall = 'NOT_ATTEMPTED';
    })
    // Market refresh: cache presence before, conditional-GET outcome, then after.
    // Across launches this shows 200 -> cache written, then 304 -> cache kept.
    .then(function(){ return invk('cached_market').then(function(v){ R.cachedMarketBefore = (typeof v === 'string' && v.length > 0); R.cachedMarketBeforeLen = (typeof v === 'string') ? v.length : 0; }); })
    .then(function(){ return invk('refresh_market').then(function(v){ R.marketRefresh = (v && typeof v === 'object') ? { updated: v.updated, updated_at: v.updated_at, etag: v.etag, bodyLen: v.body ? v.body.length : 0 } : v; }); })
    .then(function(){ return invk('cached_market').then(function(v){ R.cachedMarketAfter = (typeof v === 'string' && v.length > 0); R.cachedMarketAfterLen = (typeof v === 'string') ? v.length : 0; return v; }); })
    // Advice on the snapshot the page would show: the cache, else the bundle.
    .then(function(v){ return typeof v === 'string' && v.indexOf('ERR:') !== 0 ? JSON.parse(v) : fetch('/market.json').then(function(r){ return r.json(); }); })
    .then(function(market){
      var slugs = Object.keys(market.calendar.primes).slice(0, 20);
      return invk('sell_advice', { slugs: slugs, snapshot: market.updated_at }).then(function(v){
        R.sellAdvice = v && v.verdicts ? { asked: slugs.length, answered: Object.keys(v.verdicts).length, history: v.history } : v;
      });
    })
    // Cross-restart persistence: the value a PRIOR run wrote.
    .then(function(){ return invk('get_keep_copies').then(function(v){ R.reserveAtStart = v; }); })
    .then(function(){ return invk('list_snapshots', { limit: 50 }).then(function(v){ R.snapshotsAtStart = v; }); })
    // Scan with no game running: drive the REAL scan button. Graceful error
    // banner, and no source='memory' snapshot row is added.
    .then(function(){
      var btn = document.querySelector('[data-testid="desktop-scan"]');
      R.scanButtonFound = !!btn;
      if (!btn) return;
      btn.click();
      return delay(1800).then(function(){
        // The scan failure is the bad inventory notice; its technical details
        // carry the redacted scan message.
        var details = document.querySelector('.ui-notice.ui-stack[data-tone="bad"] .recovery-details');
        R.scanBannerText = details ? (details.textContent || '').trim().slice(0, 300) : null;
      });
    })
    .then(function(){ return invk('list_snapshots', { limit: 50 }).then(function(v){ R.snapshotsAfterScan = v; }); })
    // A real scan with no game running rejects with the fixed category and
    // records the same kind in the problem history, with no HTTP status.
    .then(function(){ return invkE('scan_inventory').then(function(v){
      R.scanRejection = v;
      if (v.ok !== false || v.code !== 'scan_failed' || v.category !== 'game_not_running') {
        throw new Error('scan_inventory rejection did not carry the typed game_not_running category');
      }
      return invk('component_states').then(function(states){
        R.scanComponent = states && states.scan;
        if (!R.scanComponent || R.scanComponent.state !== 'failing' || R.scanComponent.code !== 'game_not_running') {
          throw new Error('scan problem state did not record game_not_running');
        }
      });
    }); })
    // The encrypted backup envelope round-trips through the real native
    // commands on blocking workers, and a wrong passphrase rejects with the
    // fixed code rather than prose.
    .then(function(){ return invkE('encrypt_snapshot', { payloadJson: '{"probe":"backup"}', passphrase: 'probe-passphrase-123' }).then(function(enc){
      R.backupEncrypt = { ok: enc.ok, format: enc.value && enc.value.format };
      if (!enc.ok || !enc.value || enc.value.format !== 'wfminv-encrypted-v1' || typeof enc.value.ciphertext !== 'string') {
        throw new Error('encrypt_snapshot did not return the envelope');
      }
      return invkE('decrypt_snapshot', { blobJson: JSON.stringify(enc.value), passphrase: 'probe-passphrase-123' }).then(function(dec){
        if (!dec.ok || dec.value !== '{"probe":"backup"}') throw new Error('decrypt_snapshot did not round-trip the payload');
        return invkE('decrypt_snapshot', { blobJson: JSON.stringify(enc.value), passphrase: 'wrong-passphrase-123' }).then(function(wrong){
          if (wrong.ok || wrong.code !== 'wrong_passphrase_or_modified') throw new Error('decrypt_snapshot did not reject a wrong passphrase with the fixed code');
          R.backupRoundTrip = true;
        });
      });
    }); })
    // Seed an import snapshot -> source='import' snapshot with item_count == 4.
    .then(function(){ return dropFixture().then(function(v){ R.dropResult = v; return delay(1500); }); })
    .then(function(){ return invk('list_snapshots', { limit: 50 }).then(function(v){ R.snapshotsAfterDrop = v; }); })
    // import_snapshot records history only; deliver the fixture the way a
    // background scan does so the app adopts it or offers it in a banner.
    // A null snapshot id keeps the fixture an unattributed estimate rather than
    // a game scan that could authorize listing.
    .then(function(){
      return invk('plugin:event|emit', { event: 'inventory-scanned', payload: { inventory: typeof FIXTURE === 'string' ? FIXTURE : JSON.stringify(FIXTURE), snapshot_id: null } })
        .then(function(v){ R.scanOfferEmit = v === undefined || v === null ? 'OK' : v; return delay(500); });
    })
    .then(function(){
      var load = Array.from(document.querySelectorAll('button')).find(function(b){ return b.textContent.trim() === 'Load new scan'; });
      R.scanOfferShown = !!load;
      if (load) load.click();
      return delay(1000);
    })
    // Before any inventory the first-run page has no sidebar; navigate once the
    // adopted inventory has brought it in.
    .then(function(){
      openSell();
      if (!R.sellNavFound) throw new Error('Sell navigation is missing after the scan was adopted');
      return delay(500);
    })
    .then(function(){ return invkE('save_protection_plan', { plan: { reserves: { accelerated_blast: 2 }, goal: null } }).then(function(saved){
      if (!saved.ok) throw new Error('Protected plan did not save through native IPC');
      return invk('protection_state', { inventory: { snapshot_id: null, rows: [{ key: 'accelerated_blast|', slug: 'accelerated_blast', count: 3, leveled: 0 }] } }).then(function(state){
        var row = state && state.items && state.items.accelerated_blast;
        if (!row || row.owned !== 3 || row.protected !== 2 || row.available !== null || row.estimated !== 1 || state.snapshot_id !== null || state.plan.reserves.accelerated_blast !== 2) {
          throw new Error('Native protection failed to preserve reserved copies or unknown order coverage');
        }
        R.protectionIpc = { persisted: true, protected: row.protected, available: row.available };
        return invk('protection_state', { inventory: { snapshot_id: R.snapshotsAfterDrop[0].id, rows: [{ key: 'accelerated_blast|', slug: 'accelerated_blast', count: 1, leveled: 0 }] } });
      }).then(function(imported){
        var row = imported && imported.items && imported.items.accelerated_blast;
        if (!row || row.owned !== 1 || row.estimated !== 0 || row.available !== null || imported.snapshot_id !== null) throw new Error('Imported guidance reused native quantities or scan authorization');
        R.protectionIpc.importEstimate = row.estimated;
        return invkE('save_protection_plan', { plan: { reserves: { accelerated_blast: -1 }, goal: null } });
      }).then(function(invalid){
        if (invalid.ok) throw new Error('Native protection accepted a negative reserve');
        return invkE('save_protection_plan', { plan: null, keepCopies: 3, keepRanked: true });
      }).then(function(copies){
        if (!copies.ok) throw new Error('Copies of every item did not save with the keep rules');
        return invk('get_keep_settings');
      }).then(function(saved){
        if (saved.keep_copies !== 3 || saved.keep_ranked !== true || !saved.plan || saved.plan.goal !== null) throw new Error('The keep rules save did not store the copies of every item');
        return invkE('save_protection_plan', { plan: { reserves: {}, goal: null }, keepCopies: 0, keepRanked: false });
      }).then(function(cleared){ if (!cleared.ok) throw new Error('Probe protection cleanup failed'); });
    }); })
    // Rank the imported snapshot x bundled market; clean data dir = deterministic 3-item ranking.
    .then(function(){ return invk('top_sellables', { limit: 5 }).then(function(v){ R.topSellables = v; }); })
    // Post-scan surface path against the latest snapshot (probe-only): records the
    // payload for the tray but no longer notifies, so no scan entry appears.
    .then(function(){ return invk('debug_post_scan').then(function(v){ R.debugNotify = v; }); })
    .then(function(){ return invk('list_notifications').then(function(rows){
      R.notificationInbox = rows;
      if (!Array.isArray(rows)) throw new Error('notification inbox unavailable');
      if (rows.some(function(n){ return n.category === 'scans'; })) throw new Error('a scan notification was produced');
    }); })
    .then(function(){ return invk('get_notification_preferences').then(function(p){
      if (!p.categories.baro.enabled || !p.categories.announcements.enabled || !p.categories.announcements.native || !p.popups) throw new Error('notification defaults missing');
      if (p.categories.scans) throw new Error('removed notification category is still served');
      p.popups = false;
      return invk('set_notification_preferences', { preferences: p }).then(function(){ return invk('get_notification_preferences'); }).then(function(saved){
        if (saved.popups) throw new Error('notification popup pause did not persist');
      });
    }); })
    .then(function(){
      var nav = Array.from(document.querySelectorAll('button')).find(function(b){return b.textContent.trim().indexOf('Notifications') === 0;});
      if (!nav) throw new Error('notification navigation missing');
      nav.click();
      return delay(500).then(function(){
        if (!document.querySelector('[aria-label="Notification history"]')) throw new Error('notification inbox did not render');
        R.notificationUi = true;
        openSell();
        return delay(200);
      });
    })
    // The labels the rebuild actually pushed + stored payload.
    .then(function(){ return invk('tray_state').then(function(v){ R.trayState = v; }); })
    // Set the copies of every item through the Keep editor.
    .then(function(){ return setReserve().then(function(via){ R.reserveSetVia = via; }); })
    .then(function(){ return invk('get_keep_copies').then(function(v){ R.reserveAfterSet = v; if (v !== 4) throw new Error('The Keep editor did not store the copies of every item'); }); })
    // WFM listing session: the full lock-state machine, hermetic (no WFM network -
    // TENNOWORTH_JWT_PATH/TENNOWORTH_PENDING_PATH point at scratch, and every plan
    // item fails validation before any HTTP).
    .then(function(){ R.wfm = {}; return invkE('wfm_access_status').then(function(v){ R.wfm.access = v; }); })
    .then(function(){ return invkE('cancel_plan', { requestId: 'probe-idle-cancel' }).then(function(v){ R.wfm.cancelIdle = v; }); })
    .then(function(){ return invkE('wfm_auth_status').then(function(v){ R.wfm.status0 = v; }); })
    // No login file -> typed needs_login.
    .then(function(){ return invkE('submit_plan', { items: [] }).then(function(v){ R.wfm.planNoLogin = v; }); })
    .then(function(){ return invkE('fetch_orders').then(function(v){ R.wfm.ordersNoLogin = v; if (v.ok || v.code !== 'needs_login') throw new Error('fetch_orders did not require login'); }); })
    // The header's WFM link while logged out -> the login dialog opens. (The Sell
    // CTA only reaches sign-in once a verified game scan exists.)
    .then(function(){
      var link = document.querySelector('[data-testid="wfm-auth-link"]');
      R.wfm.authLinkFound = !!link;
      if (link) link.click();
      return delay(700);
    })
    .then(function(){
      var d = document.querySelector('[data-testid="wfm-login-dialog"]');
      R.wfm.loginDialogOpen = !!(d && d.open);
      if (d && d.open) d.close();
    })
    // Write a REAL encrypted envelope (production encrypt+persist); call sites
    // must then flip to needs_unlock.
    .then(function(){ return invkE('debug_write_login').then(function(v){ R.wfm.wroteLogin = v; }); })
    .then(function(){ return invkE('wfm_auth_status').then(function(v){ R.wfm.status1 = v; }); })
    .then(function(){ return invkE('submit_plan', { items: [] }).then(function(v){ R.wfm.planLocked = v; }); })
    .then(function(){ return invkE('fetch_orders').then(function(v){ R.wfm.ordersLocked = v; if (v.ok || v.code !== 'needs_unlock') throw new Error('fetch_orders did not require unlock'); }); })
    // Seed an unlocked session (probe-only, synthetic bundle - no network).
    .then(function(){ return invkE('debug_seed_unlocked').then(function(v){ R.wfm.seeded = v; if (!v.ok) throw new Error('Native contention probe failed: ' + v.message); }); })
    .then(function(){ return invkE('wfm_auth_status').then(function(v){ R.wfm.status2 = v; }); })
    // Layout in the system webview: WebKitGTK is older than Playwright's WebKit,
    // so only this run can see that class of layout bug.
    .then(function(){
      var btn = Array.from(document.querySelectorAll('button')).find(function(b){ return b.textContent.trim() === 'Column guide'; });
      R.columnGuide = { found: !!btn };
      if (btn) btn.click();
      return delay(300);
    })
    .then(function(){
      var d = document.querySelector('dialog.column-guide');
      if (!d) return;
      var list = d.querySelector('dl'), first = d.querySelector('dt');
      var l = list ? list.getBoundingClientRect() : null, f = first ? first.getBoundingClientRect() : null;
      R.columnGuide.open = d.open;
      R.columnGuide.entries = d.querySelectorAll('dt').length;
      R.columnGuide.dialogHeight = Math.round(d.getBoundingClientRect().height);
      R.columnGuide.listHeight = l ? Math.round(l.height) : 0;
      // The list clips its entries, so an entry is on screen only inside it.
      R.columnGuide.firstEntryVisible = !!(l && f && f.height > 0 && f.top >= l.top && f.bottom <= l.bottom && l.bottom <= window.innerHeight);
      d.close();
    })
    // The adopted inventory is an unattributed estimate, so the Sell view must
    // ask for a game scan instead of offering to list, even with WFM unlocked.
    .then(function(){
      var check = document.querySelector('[data-testid="desktop-list-check"]');
      R.estimateListing = {
        listOffered: !!document.querySelector('[data-testid="desktop-list"]'),
        action: check ? check.textContent.trim() : null,
      };
    })
    // No verified game scan is present, so the snapshot guard rejects this batch before HTTP.
    .then(function(){
      return invkE('submit_plan', { items: [
        { slug: 'ash_prime_set', platinum: 1, quantity: 1, order_type: 'sell', visible: false },
        { slug: 'not_a_real_slug', platinum: 10, quantity: 1, order_type: 'sell', visible: false }
      ]}).then(function(v){ R.wfm.planOffline = v; });
    })
    .then(function(){ return invkE('get_pending_plan').then(function(v){ R.wfm.pendingAfterPlan = v; }); })
    .then(function(){ return invkE('resume_pending_plan').then(function(v){ R.wfm.resumeNoPending = v; }); })
    // A saved batch refuses logout instead of being deleted by it. Whether this
    // refused batch is still saved depends on how the executor settled it.
    .then(function(){ return invkE('get_pending_plan').then(function(saved){
      return invkE('wfm_logout').then(function(v){
        R.wfm.logoutWhileSaved = v;
        if (saved.ok && saved.value && (v.ok || v.code !== 'pending_plan')) throw new Error('logout did not refuse while a listing batch was saved');
      });
    }); })
    .then(function(){ return invkE('discard_pending_plan').then(function(v){ R.wfm.discard = v; if (!v.ok) throw new Error('saved listing batch was not discarded'); }); })
    .then(function(){ return invkE('wfm_logout').then(function(v){ R.wfm.logout = v; if (!v.ok) throw new Error('logout failed with no saved listing batch'); }); })
    .then(function(){ return invkE('wfm_auth_status').then(function(v){ R.wfm.status3 = v; }); })
    // After logout, listing reads and writes must agree on the auth state.
    .then(function(){ return invkE('submit_plan', { items: [] }).then(function(v){ R.wfm.planAfterLogout = v; }); })
    .then(function(){ return invkE('fetch_orders').then(function(v){ R.wfm.ordersAfterLogout = v; if (v.ok || v.code !== R.wfm.planAfterLogout.code) throw new Error('fetch_orders disagreed with listing auth after logout'); }); })
    .then(function(){
      var settings = Array.from(document.querySelectorAll('.sidebar button')).find(function(b){ return b.textContent.trim().indexOf('Settings') === 0; });
      if (!settings) throw new Error('Settings navigation is missing');
      settings.click();
      return delay(300);
    })
    .then(function(){
      var button = Array.from(document.querySelectorAll('.settings button')).find(function(b){ return b.textContent.trim() === 'What’s new'; });
      if (!button) throw new Error('Installed notes entry is missing');
      button.click();
      return delay(1200);
    })
    .then(function(){
      var notes = document.querySelector('dialog.update-notes');
      if (!notes || !notes.open || notes.textContent.indexOf(R.updateNotesVersion) < 0) throw new Error('Installed notes did not open from Settings');
      var done = Array.from(notes.querySelectorAll('button')).find(function(b){ return b.textContent.trim() === 'Got it'; });
      if (!done) throw new Error('Notes dismissal is missing');
      done.click();
      return delay(200);
    })
    .then(function(){
      if (document.querySelector('dialog.update-notes').open) throw new Error('Installed notes did not close');
      R.updateNotesUiVerified = true;
    })
    // Checkpoint the evidence BEFORE the lifecycle test - if close-to-tray were
    // broken and destroyed the window, the final report would never write.
    .then(function(){ return invk('probe_report', { payload: JSON.stringify(R) }); })
    // Close hides to tray (process survives), show reshows.
    .then(function(){ return windowLifecycle(); })
    .then(function(){
      R.done = true;
      var json = JSON.stringify(R);
      try { localStorage.setItem('__tennoworth_probe_report__', json); } catch(e){}
      try { document.title = 'PROBE_DONE ' + R.runtag; } catch(e){}
      var inv = invokeFn();
      if (inv) {
        inv('probe_report', { payload: json }).catch(function(){}).then(function(){
          setTimeout(requestExit, 400);
        });
      }
    })
    .catch(function(e){
      try { R.fatal='ERR:'+(e && e.message || e); localStorage.setItem('__tennoworth_probe_report__', JSON.stringify(R)); } catch(_){}
      invk('probe_report', { payload: JSON.stringify(R) }).catch(function(){}).then(requestExit);
    });
  }
  // Document load can precede asynchronous shell imports and store hydration.
  function startWhenMounted(){
    var deadline = Date.now() + 15000;
    function check(){
      var app = document.querySelector('#app');
      if (app && app.childElementCount > 0) { run(); return; }
      if (Date.now() >= deadline) {
        R.fatal = 'ERR:SPA did not mount within 15000ms';
        invk('probe_report', { payload: JSON.stringify(R) }).then(requestExit);
        return;
      }
      setTimeout(check, 50);
    }
    check();
  }
  if (document.readyState === 'complete') startWhenMounted();
  else window.addEventListener('load', startWhenMounted);
})();"#;

/// Substitute the run tag and JSON-escaped fixture into [`PROBE_JS`], ready to
/// hand to `WebviewWindowBuilder::initialization_script`. serde_json turns the
/// fixture into a quoted, escaped JS string literal.
pub fn build_probe_script(runtag: &str) -> String {
    #[allow(
        clippy::expect_used,
        reason = "the constant string fixture always serializes as a JSON string"
    )]
    let fixture_literal = serde_json::to_string(PROBE_FIXTURE)
        .expect("probe fixture serializes to a JS string literal");
    PROBE_JS
        .replace("__RUNTAG__", runtag)
        .replace("__FIXTURE__", &fixture_literal)
        .replace(
            "__DOMAIN_CASES__",
            include_str!("../../../../tests/fixtures/domain-ipc.json"),
        )
}

/// Probe-only: run the post-scan surface path against whatever the latest
/// snapshot is, so the payload can be asserted without a running game. Gated
/// behind TENNOWORTH_PROBE so a normal build cannot reach it.
#[tauri::command]
pub fn debug_post_scan(app: AppHandle) -> Result<Option<ScanNotification>, String> {
    if !enabled() {
        return Err("debug_post_scan is probe-only".into());
    }
    post_scan_surfaces(&app);
    Ok(*guard(&app.state::<TrayState>().last_notification))
}

/// Probe-only: write a real encrypted login envelope (production encrypt +
/// persist path, key saved beside it) so the hermetic probe can drive the
/// needs_unlock branch without a live WFM login.
#[tauri::command]
pub fn debug_write_login(session: State<'_, Arc<WfmSession>>) -> Result<(), CmdError> {
    if !enabled() {
        return Err(CmdError::internal("debug_write_login is probe-only"));
    }
    // Never write the synthetic envelope over the player's real login file.
    if std::env::var_os("TENNOWORTH_JWT_PATH").is_none() {
        return Err(CmdError::internal(
            "debug_write_login requires TENNOWORTH_JWT_PATH (refusing to touch the real login file)",
        ));
    }
    session.debug_write_login()
}

/// Probe-only: flip the session to unlocked with a synthetic credential bundle
/// (empty catalog, fake JWT) - no network. Listing commands then exercise their
/// offline validation paths.
#[tauri::command]
pub fn debug_seed_unlocked(
    app: AppHandle,
    session: State<'_, Arc<WfmSession>>,
) -> Result<(), CmdError> {
    if !enabled() {
        return Err(CmdError::internal("debug_seed_unlocked is probe-only"));
    }
    session.debug_set_unlocked(Unlocked {
        jwt: "probe.jwt.value".into(),
        username: "probe".into(),
        ingame_name: None,
        platform: "pc".into(),
        catalog: Arc::new(BTreeMap::new()),
        id_to_item: Arc::new(BTreeMap::new()),
    });
    check_trade_contention(&app, &session)
}

fn check_trade_contention(app: &AppHandle, session: &Arc<WfmSession>) -> Result<(), CmdError> {
    use crate::contracts::trading::{LogPosition, TradeEvent, TradeItem};
    use crate::services::trading::order_mutations::OrderMutations;
    use crate::services::trading::trades::{handle_trade, LedgerOutcome};

    let mutations = OrderMutations::new(Arc::clone(session));
    let _reviewed = mutations.begin_only()?;
    let trade = TradeEvent {
        partner: "Contention fixture".into(),
        kind: "sale".into(),
        plat: 12,
        items: vec![TradeItem {
            name: "Fixture item".into(),
            qty: 1,
            direction: "given".into(),
        }],
        log_stamp: None,
    };
    let position = LogPosition {
        session: "probe-contention".into(),
        start: 0,
        end: 1,
        observed_after: 0,
    };
    let recorded = std::time::Instant::now();
    if !matches!(
        handle_trade(app, trade.clone(), position.clone()),
        LedgerOutcome::Recorded
    ) {
        return Err(CmdError::internal("Contended sale was not recorded"));
    }
    let db = app.state::<crate::persistence::Db>();
    let rows = db
        .list_trades(100)
        .map_err(|e| CmdError::internal(e.to_string()))?;
    let sales: Vec<_> = rows.iter().filter(|r| r.partner == trade.partner).collect();
    if sales.len() != 1 || sales.iter().any(|r| r.listing_updated()) {
        return Err(CmdError::internal(
            "Contended sale was duplicated or marked adjusted",
        ));
    }
    // The follow-up waits for the account on its own thread and says the listing
    // was not adjusted only once the wait runs out. The account stays held, so a
    // notice much sooner means the follow-up gave up without waiting.
    let follow_up = |notices: &[crate::contracts::notification::Notification]| {
        notices.iter().any(|n| {
            n.category == "trades"
                && n.target == "orders"
                && n.body.contains("Review My Orders")
                && n.body.contains("was not adjusted")
                && !n.body.contains("Sign in")
                && !n.body.contains("listing updated")
        })
    };
    let list = || {
        db.list_notifications()
            .map_err(|e| CmdError::internal(e.to_string()))
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let notices = loop {
        let notices = list()?;
        if follow_up(&notices) {
            if recorded.elapsed() < std::time::Duration::from_millis(1500) {
                return Err(CmdError::internal(
                    "Contended sale gave up without waiting for the account",
                ));
            }
            break notices;
        }
        if std::time::Instant::now() > deadline {
            return Err(CmdError::internal(
                "Contended sale lacks accurate follow-up",
            ));
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    };
    if !matches!(
        handle_trade(app, trade, position),
        LedgerOutcome::AlreadyKnown
    ) || db
        .list_notifications()
        .map_err(|e| CmdError::internal(e.to_string()))?
        .len()
        != notices.len()
    {
        return Err(CmdError::internal("Acknowledged sale was processed twice"));
    }
    Ok(())
}

/// Every probe-only command checks this: a command is reachable from the webview
/// whether or not the probe script was injected.
pub(crate) fn enabled() -> bool {
    std::env::var("TENNOWORTH_PROBE").ok().as_deref() == Some("1")
}

/// Probe-only: persist the evidence JSON to $TENNOWORTH_PROBE_OUT (and echo it
/// to stdout between markers so it is captured even without file access).
#[tauri::command]
pub fn probe_report(payload: String) -> Result<String, String> {
    if !enabled() {
        return Err("probe_report is probe-only".into());
    }
    // temp_dir() is %TEMP% on Windows and /tmp here; a literal "/tmp" would have
    // put the file at C:\tmp on Windows.
    let out = std::env::var("TENNOWORTH_PROBE_OUT").unwrap_or_else(|_| {
        std::env::temp_dir()
            .join("tennoworth-probe.json")
            .to_string_lossy()
            .into_owned()
    });
    std::fs::write(&out, payload.as_bytes()).map_err(|e| e.to_string())?;
    // Called TWICE by design: once as a checkpoint before the lifecycle test,
    // then at the end. Label the markers so the first match is not mistaken for
    // the whole run; the suffix is additive.
    let kind = if payload.contains("\"done\":true") {
        "FINAL"
    } else {
        "CHECKPOINT"
    };
    let mut so = std::io::stdout();
    let _ = writeln!(so, "PROBE_REPORT_FILE {out}");
    let _ = writeln!(so, "PROBE_REPORT_BEGIN {kind}");
    let _ = writeln!(so, "{payload}");
    let _ = writeln!(so, "PROBE_REPORT_END {kind}");
    let _ = so.flush();
    Ok(out)
}

/// Probe-only: close the app so the restart-persistence check can run two clean
/// launches without a human closing the window.
#[tauri::command]
pub fn probe_exit(app: tauri::AppHandle) -> Result<(), String> {
    if !enabled() {
        return Err("probe_exit is probe-only".into());
    }
    let mut so = std::io::stdout();
    let _ = writeln!(so, "PROBE_EXIT");
    let _ = so.flush();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(300));
        let _ = app.run_on_main_thread(|| {
            #[allow(
                clippy::exit,
                reason = "the smoke harness requests a clean process exit after evidence is flushed"
            )]
            std::process::exit(0);
        });
    });
    Ok(())
}
