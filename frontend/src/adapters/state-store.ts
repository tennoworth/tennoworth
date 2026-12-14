import type { SettingsStore, StateStore, SettingKey } from '../contracts/state-store';

import { serializeSnapshot, deserializeSnapshot, type Snapshot, type SaveSnapshotInput } from '../domain/snapshot';
import { isDesktopRuntime, resolveInvoke } from './runtime';

export type { Snapshot, SaveSnapshotInput } from '../domain/snapshot';

// The localStorage key each setting has always used: a returning user's data
// lives under these names. Bump a suffix here (not the SettingKey) when a
// value's shape changes.
export const LOCAL_SETTING_KEYS: Record<SettingKey, string> = {
  'filters-open': 'wfminv:filters-open-v1',
  view: 'wfminv:view-v1',
  'keep-copies-nudge-dismissed': 'wfminv:keep-copies-nudge-dismissed-v1',
  'tray-toast-seen': 'wfminv:tray-toast-seen-v1',
  'sell-onboarding-dismissed': 'wfminv:sell-onboarding-dismissed-v1',
  prompts: 'wfminv:prompts-v1',
  'dismissed-announcements': 'wfminv:dismissed-announcements-v1',
  'sell-columns': 'wfminv:sell-columns-v1',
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

export const DESKTOP_SNAPSHOT_KEY = 'last-owned-v2';

export class LocalStorageStateStore implements SettingsStore {
  readonly mode = 'local' as const;

  async hydrate(): Promise<void> {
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
    }
  }

}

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
      // A corrupt copy is no copy: a scan reads the previous snapshot before
      // writing the new one, so rejecting here would fail every later scan.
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
  }

  async clearSnapshot(): Promise<void> {
    await resolveInvoke()<void>('set_setting', {
      key: DESKTOP_SNAPSHOT_KEY,
      value: '',
    });
  }
}

export function createStateStore(): LocalStorageStateStore | TauriStateStore {
  return isDesktopRuntime() ? new TauriStateStore() : new LocalStorageStateStore();
}
