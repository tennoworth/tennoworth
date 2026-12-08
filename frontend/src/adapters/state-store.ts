import type { SettingsStore, StateStore, SettingKey } from '../contracts/state-store';
// State-store abstraction: the SPA's single seam between "persist to
// localStorage" (hosted / `serve` browser build) and "persist to the canonical
// SQLite store over Tauri IPC" (desktop build). Selected ONCE at boot by the
// same runtime sniff the transport uses - see `createStateStore()`.
//
// It covers EXACTLY the state the SPA persists today, no more:
//   - the scalar settings (filters-open, view,
//     keep-copies-nudge-dismissed,
//     tray-toast-seen, sell-onboarding-dismissed, prompts, auto-close-sold,
//     routine-checklist, sell-columns,
//     theme.mode, app-icon, calendar), each a short string;
//   - on desktop, the last-owned inventory snapshot (the reload-restore copy).
//     The hosted build holds no inventory, so its store persists settings only.
//
// The desktop `snapshot` / `snapshot_item` history tables are a separate
// concern - appended by the `scan_inventory` command, not by this store's
// snapshot methods, which persist the display-restore copy. (The old
// `import_snapshot` history bridge went with the file-drop path.)
//
// LocalStorageStateStore is byte-for-byte the pre-store behaviour: the same
// localStorage keys and the same value encodings. TauriStateStore persists the
// snapshot through the shared serializer (serializeSnapshot) into the SQLite
// `setting` table. Native scan identity is local cache metadata.

import { serializeSnapshot, deserializeSnapshot, type Snapshot, type SaveSnapshotInput } from '../domain/snapshot';
import { isDesktopRuntime, resolveInvoke } from './runtime';

export type { Snapshot, SaveSnapshotInput } from '../domain/snapshot';

// The historical localStorage key each setting has always used. Only the
// browser store carries these `wfminv:…-vN` names (so existing data keeps
// loading); the desktop store keys its SQLite `setting` rows off the bare
// SettingKey. Bump a suffix here (not the SettingKey) if a value's shape ever
// changes, exactly as the pre-store code did. Exported so tests can pin the
// full set (and hydrate() below derives its key list from it).
export const LOCAL_SETTING_KEYS: Record<SettingKey, string> = {
  'filters-open': 'wfminv:filters-open-v1',
  view: 'wfminv:view-v1',
  'keep-copies-nudge-dismissed': 'wfminv:keep-copies-nudge-dismissed-v1',
  'tray-toast-seen': 'wfminv:tray-toast-seen-v1',
  'sell-onboarding-dismissed': 'wfminv:sell-onboarding-dismissed-v1',
  prompts: 'wfminv:prompts-v1',
  'dismissed-announcements': 'wfminv:dismissed-announcements-v1',
  'sell-columns': 'wfminv:sell-columns-v1',
  'auto-close-sold': 'wfminv:auto-close-sold-v1',
  'routine-checklist': 'wfminv:routine-checklist-v2',
  'price-rule': 'wfminv:price-rule-v1',
  'listing-health': 'wfminv:listing-health-v1',
  'theme.mode': 'wfminv:theme-mode-v1',
  'app-icon': 'wfminv:app-icon-v1',
  calendar: 'wfminv:calendar-v1',
  keyboard: 'wfminv:keyboard-v1',
  display: 'wfminv:display-v1',
  sidebar: 'wfminv:sidebar-v1',
  'relic-crack-anyway': 'wfminv:relic-crack-anyway-v1',
  'app-language': 'wfminv:app-language-v1',
  'settings-collapsed': 'wfminv:settings-collapsed-v1',
  layout: 'wfminv:layout-v1',
  'auto-update': 'wfminv:auto-update-v1',
};

// The SQLite `setting.key` the desktop store parks the reload-restore snapshot
// under. Distinct from the `snapshot`/`snapshot_item` history tables.
export const DESKTOP_SNAPSHOT_KEY = 'last-owned-v2';
// The key the snapshot used before v2, cleared on every save.
export const LEGACY_SNAPSHOT_KEY = 'last-owned';

/**
 * Hosted / `serve` browser build. Behaviour is verbatim the pre-store code:
 * scalars read/written under their historical localStorage keys, the snapshot
 * round-tripped through storage.ts unchanged. localStorage reads are already
 * synchronous, so `hydrate` is a no-op and `getSetting` reads live.
 */
export class LocalStorageStateStore implements SettingsStore {
  readonly mode = 'local' as const;

  async hydrate(): Promise<void> {
    /* localStorage is synchronous - nothing to prime. */
  }

  getSetting(key: SettingKey): string | null {
    try {
      return localStorage.getItem(LOCAL_SETTING_KEYS[key]);
    } catch {
      return null;
    }
  }

  async setSetting(key: SettingKey, value: string): Promise<void> {
    try {
      localStorage.setItem(LOCAL_SETTING_KEYS[key], value);
    } catch {
      /* quota / disabled storage - match the pre-store best-effort writes. */
    }
  }

}

/**
 * Desktop build. Every method is a native command over Tauri IPC. The
 * scalar settings ride the `setting` KV table (get_setting/set_setting); the
 * reload-restore snapshot rides the same table under DESKTOP_SNAPSHOT_KEY,
 * serialized with the SAME bytes the browser writes.
 */
export class TauriStateStore implements StateStore {
  readonly mode = 'tauri' as const;
  #cache = new Map<SettingKey, string | null>();

  async hydrate(): Promise<void> {
    const invoke = resolveInvoke();
    const keys = Object.keys(LOCAL_SETTING_KEYS) as SettingKey[];
    await Promise.all(
      keys.map(async (key) => {
        try {
          const value = await invoke<string | null>('get_setting', { key });
          this.#cache.set(key, value ?? null);
        } catch {
          // A failed read leaves the key absent → getSetting returns null → the
          // caller's default applies. Booting with defaults beats not booting.
          this.#cache.set(key, null);
        }
      }),
    );
  }

  getSetting(key: SettingKey): string | null {
    return this.#cache.get(key) ?? null;
  }

  async setSetting(key: SettingKey, value: string): Promise<void> {
    await resolveInvoke()<void>('set_setting', { key, value });
    // A failed save must not become a dismissal after the component remounts.
    this.#cache.set(key, value);
  }

  async loadSnapshot(): Promise<Snapshot | null> {
    const raw = await resolveInvoke()<string | null>('get_setting', {
      key: DESKTOP_SNAPSHOT_KEY,
    });
    // A corrupt copy is no copy. Rejecting here failed every later scan too:
    // a scan reads the previous snapshot before writing the new one, so the
    // unreadable value was never replaced.
    try {
      return deserializeSnapshot(raw ?? null);
    } catch (e) {
      console.warn('Could not load inventory snapshot:', e);
      return null;
    }
  }

  async saveSnapshot(input: SaveSnapshotInput, timestamp = Date.now()): Promise<void> {
    await resolveInvoke()<void>('set_setting', {
      key: DESKTOP_SNAPSHOT_KEY,
      value: serializeSnapshot(input, timestamp),
    });
    await resolveInvoke()<void>('set_setting', { key: LEGACY_SNAPSHOT_KEY, value: '' }).catch(() => {});
  }

  async clearSnapshot(): Promise<void> {
    // There is no delete_setting command; an empty value deserializes back to
    // null (deserializeSnapshot treats '' as absent), which is the clear.
    await resolveInvoke()<void>('set_setting', {
      key: DESKTOP_SNAPSHOT_KEY,
      value: '',
    });
  }
}

/**
 * Boot-time store selection - the desktop store inside the Tauri webview, the
 * localStorage store everywhere else. Keyed off the same `__TAURI_INTERNALS__`
 * sniff as the transport so the two seams always agree on which build we're in.
 */
export function createStateStore(): LocalStorageStateStore | TauriStateStore {
  return isDesktopRuntime() ? new TauriStateStore() : new LocalStorageStateStore();
}
