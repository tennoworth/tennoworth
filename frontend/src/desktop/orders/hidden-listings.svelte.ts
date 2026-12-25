// New listings start hidden, and a hidden listing cannot sell. These are the
// account's hidden sell listings the player has not chosen to hide: Sell says
// how many there are until they are shown or kept hidden.
import type { ItemResult } from '../../contracts/data';
import type { OwnOrder } from '../../contracts/generated/desktop';
import type { SettingsStore } from '../../contracts/state-store';
import { t } from '../../i18n/i18n.svelte';

/** Order ids remembered as hidden on purpose, newest kept: far more than an
 *  account lists at once, and ids of closed orders fall off the end. */
const KEPT_MAX = 1000;

export interface HiddenListingsInput {
  /** The account's orders as last read, or null while they are not known. */
  readonly orders: readonly OwnOrder[] | null;
  readonly store: Pick<SettingsStore, 'getSetting' | 'setSetting'>;
  /** Shows these orders to buyers. */
  show(ids: string[]): Promise<ItemResult[]>;
  /** The reason to give for a request that failed; null when the sign-in it
   *  needs is being asked for instead. */
  failed(error: unknown): string | null;
}

export class HiddenListings {
  #input: HiddenListingsInput;
  #kept = $state.raw<ReadonlySet<string>>(new Set());
  #failure = $state.raw<{ ids: ReadonlySet<string>; reason: string } | null>(null);
  busy = $state(false);
  waiting = $derived.by(() => (this.#input.orders ?? []).filter((o) => o.side !== 'buy' && o.visible === false && !this.#kept.has(o.id)));
  /** Why the last attempt left a listing hidden, while it still is. */
  problem = $derived.by(() => (this.waiting.some((o) => this.#failure?.ids.has(o.id)) ? this.#failure!.reason : null));

  constructor(input: HiddenListingsInput) {
    this.#input = input;
    try {
      const saved: unknown = JSON.parse(input.store.getSetting('kept-hidden-listings') ?? '[]');
      if (Array.isArray(saved)) this.#kept = new Set(saved.filter((id): id is string => typeof id === 'string'));
    } catch { /* A malformed value means none were kept hidden. */ }
  }

  /** The player wants these hidden, so nothing brings them up again. */
  keep(ids: readonly string[]): void {
    this.#save([...[...this.#kept].filter((id) => !ids.includes(id)), ...ids]);
  }

  /** Sending more copies of a listing says it is for sale again. */
  sent(results: readonly ItemResult[]): void {
    const ids = new Set(results.filter((r) => r.status === 'ok').map((r) => r.order_id));
    if ([...this.#kept].some((id) => ids.has(id))) this.#save([...this.#kept].filter((id) => !ids.has(id)));
  }

  /** Shows the listings now waiting, and only those. */
  async makeVisible(): Promise<void> {
    const ids = this.waiting.map((o) => o.id);
    if (this.busy || ids.length === 0) return;
    this.busy = true;
    try {
      const results = await this.#input.show(ids);
      const shown = new Set(results.filter((r) => r.status === 'ok').map((r) => r.order_id));
      const left = ids.filter((id) => !shown.has(id));
      const reason = results.find((r) => r.status !== 'ok' && r.message)?.message ?? t('orders.notConfirmed');
      this.#failure = left.length ? { ids: new Set(left), reason } : null;
    } catch (error) {
      const reason = this.#input.failed(error);
      this.#failure = reason === null ? null : { ids: new Set(ids), reason };
    } finally {
      this.busy = false;
    }
  }

  #save(ids: string[]): void {
    this.#kept = new Set(ids.slice(-KEPT_MAX));
    void this.#input.store.setSetting('kept-hidden-listings', JSON.stringify([...this.#kept])).catch((error) => console.warn('Could not save which listings stay hidden', error));
  }
}
