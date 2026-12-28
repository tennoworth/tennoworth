import type { SettingsStore } from '../../contracts/state-store';

/** 20 December to 6 January, by the player's own calendar. */
export function inSeason(now: number): boolean {
  const date = new Date(now);
  return date.getMonth() === 11 ? date.getDate() >= 20 : date.getMonth() === 0 && date.getDate() <= 6;
}

export class SeasonalLook {
  enabled = $state(true);
  constructor(private store: SettingsStore) { this.enabled = store.getSetting('seasonal-look') !== 'off'; }
  set(on: boolean): void {
    this.enabled = on;
    void this.store.setSetting('seasonal-look', on ? 'on' : 'off').catch(() => {});
  }
}
