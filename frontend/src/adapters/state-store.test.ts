// @ts-nocheck - vitest fixtures; the store's TS contract is exercised by tsc.
import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import { installTauri, removeTauri } from '../dev/testing/test-utils.js';
import { createStateStore, LocalStorageStateStore, TauriStateStore, LOCAL_SETTING_KEYS, DESKTOP_SNAPSHOT_KEY } from './state-store';
import settingKeys from '../../../tests/fixtures/setting-keys.json';

// TauriStateStore + the desktop sniff read the Tauri globals; install/remove
// them per test so the two modes stay isolated (same pattern as transport.test).
beforeEach(() => {
  localStorage.clear();
  removeTauri();
});
afterEach(() => {
  removeTauri();
  vi.restoreAllMocks();
});

describe('createStateStore selection', () => {
  it('returns the localStorage store in a browser (no Tauri)', () => {
    const s = createStateStore();
    expect(s).toBeInstanceOf(LocalStorageStateStore);
    expect(s.mode).toBe('local');
  });

  it('returns the Tauri store inside the desktop webview', () => {
    installTauri(vi.fn());
    const s = createStateStore();
    expect(s).toBeInstanceOf(TauriStateStore);
    expect(s.mode).toBe('tauri');
  });
});

describe('LocalStorageStateStore - key/shape parity with the pre-store code', () => {
  // These pin the exact localStorage keys and value encodings the SPA has
  // always written. A returning user's data lives under these names; a
  // rename here silently invalidates it, so this is the guard against that.
  const CASES = [
    ['filters-open', 'wfminv:filters-open-v1', '1'],
    ['view', 'wfminv:view-v1', 'relics'],
    ['keep-copies-nudge-dismissed', 'wfminv:keep-copies-nudge-dismissed-v1', '1'],
    ['tray-toast-seen', 'wfminv:tray-toast-seen-v1', '1'],
    ['sell-onboarding-dismissed', 'wfminv:sell-onboarding-dismissed-v1', '1'],
    ['prompts', 'wfminv:prompts-v1', '{"launches":1,"prompts":{}}'],
    ['dismissed-announcements', 'wfminv:dismissed-announcements-v1', '["sample-announcement"]'],
    ['sell-columns', 'wfminv:sell-columns-v1', '{"default":["name","owned"]}'],
    ['routine-checklist', 'wfminv:routine-checklist-v2', '{"version":2}'],
    ['price-rule', 'wfminv:price-rule-v1', '{"basis":"median-90d","offset":1}'],
    ['listing-health', 'wfminv:listing-health-v1', '{"tolerance":2,"muted":["underbid"]}'],
    ['theme.mode', 'wfminv:theme-mode-v1', 'dark'],
    ['app-icon', 'wfminv:app-icon-v1', 'match'],
    ['keyboard', 'wfminv:keyboard-v1', '{"search":"/","help":"?","enabled":true,"navigation":null}'],
    ['calendar', 'wfminv:calendar-v1', '{"view":"board","hidden":["deal"]}'],
    ['display', 'wfminv:display-v1', 'compact'],
    ['sidebar', 'wfminv:sidebar-v1', '{"width":240,"collapsed":true}'],
    ['seasonal-look', 'wfminv:seasonal-look-v1', 'off'],
    ['relic-crack-anyway', 'wfminv:relic-crack-anyway-v1', '["meso_o2_relic"]'],
    ['kept-hidden-listings', 'wfminv:kept-hidden-listings-v1', '["meso_o2_relic"]'],
    ['relic-order', 'wfminv:relic-order-v1', 'stack'],
    ['app-language', 'wfminv:app-language-v1', 'fr'],
    ['settings-collapsed', 'wfminv:settings-collapsed-v1', '["overlay"]'],
    ['layout', 'wfminv:layout-v1', 'gaming'],
    ['auto-update', 'wfminv:auto-update-v1', 'on'],
    ['failed-start', 'wfminv:failed-start-v1', 'meta'],
  ];

  // Drift-proof gate: the fixture and LOCAL_SETTING_KEYS must agree, or the
  // rename-invalidates-user-data protection above has a hole in it.
  it('LOCAL_SETTING_KEYS matches the CASES fixture exactly', () => {
    expect([...CASES.map((c) => c[0])].sort()).toEqual(
      Object.keys(LOCAL_SETTING_KEYS).sort(),
    );
  });

  // The desktop refuses any key outside its allowlist; the same fixture pins
  // that list in rust/tennoworth-desktop/src/commands/settings.rs.
  it('every key the desktop store sends is on the native allowlist', () => {
    expect(Object.keys(LOCAL_SETTING_KEYS).sort()).toEqual([...settingKeys.settings].sort());
    expect([DESKTOP_SNAPSHOT_KEY]).toEqual(settingKeys.snapshots);
  });

  it.each(CASES)('setSetting(%s) writes the historical localStorage key verbatim', async (key, lsKey, value) => {
    const s = new LocalStorageStateStore();
    await s.setSetting(key, value);
    expect(localStorage.getItem(lsKey)).toBe(value);
  });

  // Simulate data an older build left behind.
  it.each(CASES)('getSetting(%s) reads a value written by the old direct-localStorage code', async (key, lsKey, value) => {
    localStorage.setItem(lsKey, value);
    const s = new LocalStorageStateStore();
    await s.hydrate();
    expect(s.getSetting(key)).toBe(value);
  });

  it('getSetting returns null for an unset key (caller applies its default)', () => {
    const s = new LocalStorageStateStore();
    expect(s.getSetting('view')).toBeNull();
  });

  it('setSetting swallows a quota/disabled-storage write failure', async () => {
    const orig = Storage.prototype.setItem;
    Storage.prototype.setItem = () => { throw new DOMException('QuotaExceededError'); };
    try {
      const s = new LocalStorageStateStore();
      await expect(s.setSetting('view', 'sets')).resolves.toBeUndefined();
    } finally {
      Storage.prototype.setItem = orig;
    }
  });

  it('holds no inventory snapshot: the hosted build has no inventory', () => {
    expect('loadSnapshot' in new LocalStorageStateStore()).toBe(false);
  });
});

describe('TauriStateStore - command mapping', () => {
  it('hydrate() reads every scalar setting via get_setting and caches it', async () => {
    const invoke = vi.fn(async (_cmd, args) => {
      const table = {
        'filters-open': '1',
        view: 'baro',
      };
      return table[args.key] ?? null;
    });
    installTauri(invoke);
    const s = new TauriStateStore();
    await s.hydrate();
    expect(invoke).toHaveBeenCalledWith('get_setting', { key: 'filters-open' });
    expect(invoke).toHaveBeenCalledWith('get_setting', { key: 'view' });
    expect(invoke).toHaveBeenCalledWith('get_setting', { key: 'keep-copies-nudge-dismissed' });
    expect(invoke).toHaveBeenCalledWith('get_setting', { key: 'tray-toast-seen' });
    expect(invoke).toHaveBeenCalledWith('get_setting', { key: 'sell-onboarding-dismissed' });
    // getSetting is synchronous after hydrate, served from the cache.
    expect(s.getSetting('filters-open')).toBe('1');
    expect(s.getSetting('view')).toBe('baro');
    expect(s.getSetting('keep-copies-nudge-dismissed')).toBeNull();
    expect(s.getSetting('tray-toast-seen')).toBeNull();
    expect(s.getSetting('sell-onboarding-dismissed')).toBeNull();
  });

  it('hydrate() never rejects - a failing read leaves the key null (default applies)', async () => {
    const invoke = vi.fn().mockRejectedValue('db error');
    installTauri(invoke);
    const s = new TauriStateStore();
    await expect(s.hydrate()).resolves.toBeUndefined();
    expect(s.getSetting('view')).toBeNull();
  });

  it('setSetting invokes set_setting and caches the saved value', async () => {
    const invoke = vi.fn().mockResolvedValue(undefined);
    installTauri(invoke);
    const s = new TauriStateStore();
    await s.setSetting('view', 'relics');
    expect(invoke).toHaveBeenCalledWith('set_setting', { key: 'view', value: 'relics' });
    // Synchronous read reflects the write without another IPC round-trip.
    expect(s.getSetting('view')).toBe('relics');
  });

  it('a failed announcement dismissal preserves the last saved setting', async () => {
    const invoke = vi.fn(async (command) => {
      if (command === 'set_setting') throw new Error('database is locked');
      return '[]';
    });
    installTauri(invoke);
    const s = new TauriStateStore();
    await s.hydrate();
    await expect(s.setSetting('dismissed-announcements', '["sample-message"]')).rejects.toThrow('database is locked');
    expect(s.getSetting('dismissed-announcements')).toBe('[]');
  });

  // One write per save: the row the snapshot replaced is deleted by a
  // native migration, not blanked on every save.
  it('saveSnapshot serializes to the last-owned setting; loadSnapshot deserializes it back', async () => {
    let stored = null;
    const invoke = vi.fn(async (cmd, args) => {
      if (cmd === 'set_setting' && args.key === 'last-owned-v2') { stored = args.value; return; }
      if (cmd === 'get_setting' && args.key === 'last-owned-v2') return stored;
      return null;
    });
    installTauri(invoke);
    const s = new TauriStateStore();
    const owned = new Map([
      ['broken_war|', { count: 3, name: 'Broken War', type: 'Melee', slug: 'broken_war', subtype: null, kept_lvl: null, leveled: 2 }],
    ]);
    await s.saveSnapshot({ invName: 'inv.json', owned });
    expect(typeof stored).toBe('string');
    expect(invoke.mock.calls.map(([cmd]) => cmd)).toEqual(['set_setting']);
    const got = await s.loadSnapshot();
    expect(got.invName).toBe('inv.json');
    expect(got.owned.get('broken_war|').leveled).toBe(2);
  });

  it('loadSnapshot returns null when the setting is unset', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    installTauri(invoke);
    const s = new TauriStateStore();
    expect(await s.loadSnapshot()).toBeNull();
  });

  it('reads a corrupt saved snapshot as none, so the next scan can replace it', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    installTauri(vi.fn(async (cmd, args) => (cmd === 'get_setting' && args.key === 'last-owned-v2' ? '{garbage' : null)));
    await expect(new TauriStateStore().loadSnapshot()).resolves.toBeNull();
    warn.mockRestore();
  });

  it('clearSnapshot writes an empty last-owned value (which deserializes to null)', async () => {
    let stored = 'something';
    const invoke = vi.fn(async (cmd, args) => {
      if (cmd === 'set_setting' && args.key === 'last-owned-v2') { stored = args.value; return; }
      if (cmd === 'get_setting' && args.key === 'last-owned-v2') return stored;
      return null;
    });
    installTauri(invoke);
    const s = new TauriStateStore();
    await s.clearSnapshot();
    expect(stored).toBe('');
    expect(await s.loadSnapshot()).toBeNull();
  });
});

{
  const Store = TauriStateStore;
  it(`${Store.name} preserves a supplied snapshot timestamp across reload`, async () => {
    const data = new Map();
    installTauri(async (command, args) => {
      if (command === 'set_setting') data.set(args.key, args.value);
      if (command === 'get_setting') return data.get(args.key) ?? null;
    });
    const timestamp = Date.UTC(2025, 1, 1);
    await new Store().saveSnapshot({ invName: 'older import', owned: new Map() }, timestamp);
    expect((await new Store().loadSnapshot()).ts).toBe(timestamp);
  });
}
