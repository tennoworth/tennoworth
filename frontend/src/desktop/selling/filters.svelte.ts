import type { SettingsStore } from '../../contracts/state-store';
import { PRESETS, presetFilterValues, type PresetName } from '../../domain/presets';
import { keepCopies } from '../../domain/limits';
import { failedStartPage } from '../../domain/failed-start';
const VALID_VIEWS: ReadonlySet<View> = new Set(['sell', 'session', 'sets', 'relics', 'rivens', 'baro', 'routines', 'calendar', 'meta', 'orders', 'watches', 'ledger', 'notifications', 'install', 'settings']);
export type View = 'sell' | 'session' | 'sets' | 'relics' | 'rivens' | 'baro' | 'routines' | 'calendar' | 'meta' | 'orders' | 'watches' | 'ledger' | 'notifications' | 'install' | 'settings';
/** A malformed or hand-edited value falls back to the presets' own columns. */
export function parseColumnChoice(raw: string | null): Record<string, string[]> {
  if (!raw) return {};
  try {
    const value: unknown = JSON.parse(raw);
    if (!value || typeof value !== 'object' || Array.isArray(value)) return {};
    return Object.fromEntries(Object.entries(value).filter((entry): entry is [string, string[]] =>
      Array.isArray(entry[1]) && entry[1].length > 0 && entry[1].every((key) => typeof key === 'string')));
  } catch {
    return {};
  }
}
/** Why a keep-copies change was not saved: out of range before the round trip,
 *  or the native refusal (busy with a listing, a failed write). */
export type KeepFailure = { kind: 'range' } | { kind: 'refused'; message: string };
export class FilterController {
  /** `reserveCopies` is the native count, read before mount. */
  constructor(private store: SettingsStore, reserveCopies: number, private saveKeep: (count: number) => Promise<number>) {
    this.reserveCopies = reserveCopies;
    this.filtersOpen = (() => this.store.getSetting('filters-open') === '1')();
    const saved = this.store.getSetting('view') as View | null;
    const stored = saved && VALID_VIEWS.has(saved) ? saved : 'sell';
    this.skippedView = stored !== 'sell' && failedStartPage(this.store) ? stored : null;
    this.view = this.skippedView ? 'sell' : stored;
    this.sellOnboardingDismissed = (() => this.store.getSetting('sell-onboarding-dismissed') === '1')();
    this.keepCopiesNudgeDismissed = (() => this.store.getSetting('keep-copies-nudge-dismissed') === '1')();
    this.columnChoice = parseColumnChoice(this.store.getSetting('sell-columns'));
  }
  minPrice = $state(PRESETS.default.minPrice);
  /** Counts preset presses, so pressing the active preset again restores its sort. */
  presetPresses = $state(0);
  minOwned = $state(1);
  reserveCopies = $state(
    0
  );
  typeFilter = $state('all');
  hideAtLvl = $state(5);
  activeTags = $state<Set<string>>(new Set());
  filtersOpen = $state(false);
  view = $state<View>(
    'sell'
  );
  /** The stored page this start did not open, because the last start failed on it. */
  skippedView = $state<View | null>(null);
  sellOnboardingDismissed = $state(false);
  keepCopiesNudgeDismissed = $state(false);
  activePreset = $state<PresetName | null>('default');
  // Columns the user picked, per preset ('custom' when none is active). A
  // preset without an entry shows its own column set.
  columnChoice = $state<Record<string, string[]>>({});
  get columnKey(): string { return this.activePreset ?? 'custom'; }
  setColumns(columns: string[] | null): void {
    const next = { ...this.columnChoice };
    if (columns) next[this.columnKey] = columns; else delete next[this.columnKey];
    this.columnChoice = next;
    void this.store.setSetting('sell-columns', JSON.stringify(next));
  }
  /** The one writer of the keep-copies count (raw input text or a number). A
   *  refused change leaves the stored and shown count alone. */
  async setReserveCopies(raw: string | number): Promise<KeepFailure | null> {
    const n = keepCopies(raw);
    if (n === null) return { kind: 'range' };
    try {
      this.reserveCopies = await this.saveKeep(n);
      return null;
    } catch (error) {
      return { kind: 'refused', message: error instanceof Error ? error.message : String(error) };
    }
  }
  toggleFiltersOpen(e: Event): void {
    const isOpen = (e.currentTarget as HTMLDetailsElement).open;
    this.filtersOpen = isOpen;
    void this.store.setSetting('filters-open', isOpen ? '1' : '0');
  }
  setView(v: View): void {
    this.view = v;
    void this.store.setSetting('view', v);
  }
  dismissSellOnboarding(): void {
    this.sellOnboardingDismissed = true;
    void this.store.setSetting('sell-onboarding-dismissed', '1');
  }
  dismissKeepCopiesNudge(): void {
    this.keepCopiesNudgeDismissed = true;
    void this.store.setSetting('keep-copies-nudge-dismissed', '1');
  }
  applyPreset(name: PresetName): void {
    const values = presetFilterValues(name);
    this.minPrice = values.minPrice;
    this.hideAtLvl = values.hideAtLvl;
    this.typeFilter = values.typeFilter;
    this.activeTags = values.activeTags;
    this.activePreset = name;
    this.presetPresses += 1;
  }
}
