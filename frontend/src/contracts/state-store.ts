import type { Snapshot, SaveSnapshotInput } from '../domain/snapshot';


export type SettingKey =
  | 'filters-open'
  | 'view'
  | 'keep-copies-nudge-dismissed'
  | 'tray-toast-seen'
  | 'sell-onboarding-dismissed'
  /** Optional prompt banners' schedule (JSON, desktop/prompts/prompts.ts): first use,
   *  launches, and each prompt's asks. Prompt ids are never reused. */
  | 'prompts'
  | 'dismissed-announcements'
  /** Sell table columns the user picked, per preset (JSON: preset name, or
   *  'custom' when none is active, to an ordered column-key list). */
  | 'sell-columns'
  | 'routine-checklist'
  /** Suggested-price rule (JSON, domain/price-rule.ts): basis + platinum offset. */
  | 'price-rule'
  /** Order health filters (JSON, domain/listing-health.ts): tolerance, muted kinds. */
  | 'listing-health'
  /** `theme.mode` = 'system' | 'light' | 'dark'. public/theme-boot.js reads this key raw before first paint; keep the two in step. */
  | 'theme.mode'
  /** Desktop: the App icon choice, 'blue' | 'match' | 'ink' | 'rag'. Native
   *  keeps the resolved colour it applied in its own `app-icon.applied` row. */
  | 'app-icon'
  /** Calendar view and hidden event kinds (JSON, features/calendar). */
  | 'calendar'
  /** User-selected character shortcuts; keyboard layout data is never persisted. */
  | 'keyboard'
  /** How item lists draw: 'visual' (item art, roomier rows) or 'compact'. */
  | 'display'
  /** Desktop sidebar (JSON: width in px, collapsed to the icon rail). */
  | 'sidebar'
  | 'relic-crack-anyway'
  /** Desktop app language: a code from i18n/languages.ts. Missing means English. */
  | 'app-language'
  /** Desktop Settings sections the user collapsed (JSON list of section ids). */
  | 'settings-collapsed'
  /** Desktop layout: 'gaming' (controller layout) or 'desktop'. Missing means
   *  the controller layout under Steam Gaming Mode and desktop elsewhere. */
  | 'layout'
  /** Desktop: install updates without asking ('on' | 'off'). Missing means off,
   *  so nothing downloads until the user clicks Install update. */
  | 'auto-update';


export interface SettingsStore {
  readonly mode: 'local' | 'tauri';

  /** Must never reject: on a backing-store failure every `getSetting` falls back to its caller default. */
  hydrate(): Promise<void>;

  /** Synchronous after `hydrate()`. `null` = unset (the caller applies its default). */
  getSetting(key: SettingKey): string | null;
  setSetting(key: SettingKey, value: string): Promise<void>;
}

/** The desktop store: settings plus the reload-restore inventory snapshot. Only
 *  the desktop shell holds an inventory, so only it persists one. */
export interface StateStore extends SettingsStore {
  loadSnapshot(): Promise<Snapshot | null>;
  saveSnapshot(input: SaveSnapshotInput, timestamp?: number): Promise<void>;
  clearSnapshot(): Promise<void>;
}
