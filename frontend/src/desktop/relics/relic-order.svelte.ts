// What the Relics table ranks by: one solo crack, or the whole owned stack
// under each relic's decision. The choice is kept on this device.
import type { SettingsStore } from '../../contracts/state-store';

export type RelicRanking = 'crack' | 'stack';

export class RelicOrder {
  by = $state<RelicRanking>('crack');

  constructor(private store: SettingsStore) {
    if (store.getSetting('relic-order') === 'stack') this.by = 'stack';
  }

  set(by: RelicRanking): void {
    this.by = by;
    void this.store.setSetting('relic-order', by).catch(() => {});
  }
}
