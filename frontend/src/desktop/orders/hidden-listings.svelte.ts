// New listings start hidden, and a hidden listing cannot sell. These are the
// account's hidden sell listings the player has not chosen to hide: Sell says
// how many there are until they are shown or kept hidden.
import type { ItemResult, PendingPlan } from '../../contracts/data';
import type { OwnOrder } from '../../contracts/generated/desktop';
import type { SettingsStore } from '../../contracts/state-store';
import { confirmedSends, type SentItem } from '../selling/receipts.svelte';
import type { Judged } from './controller.svelte';
import { t } from '../../i18n/i18n.svelte';

/** Order ids remembered as hidden on purpose, newest kept: far more than an
 *  account lists at once, and ids of closed orders fall off the end. */
const KEPT_MAX = 1000;

/** Past this many the line cannot name each one with its price, so it shows
 *  none of them itself. */
export const NAMED_MAX = 3;

const terms = (o: OwnOrder) => [o.quantity, o.platinum, o.per_trade ?? 1, o.rank ?? '', o.subtype ?? ''].join('|');

const copies = (orders: readonly OwnOrder[]) => new Map(orders.map((o) => [o.id, o.quantity]));

export interface HiddenListingsInput {
  /** The account's orders as last read, or null while they are not known. */
  readonly orders: readonly OwnOrder[] | null;
  readonly store: Pick<SettingsStore, 'getSetting' | 'setSetting'>;
  /** What the scan says of a listing. */
  judged(order: OwnOrder): Judged;
  /** Reads the orders and their verdicts again; rejects when it cannot. */
  recheck(): Promise<void>;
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
  #named = $state.raw<readonly OwnOrder[]>([]);
  busy = $state(false);
  /** A listing the scan proves wrong is for My orders to fix, not to show. */
  waiting = $derived.by(() => (this.#input.orders ?? []).filter((o) => o.side !== 'buy' && o.visible === false && !this.#kept.has(o.id) && !['wrong', 'pending'].includes(this.#input.judged(o))));
  /** What the line shows: the listings named at the press while they are being
   *  shown, since a changed one waits for its verdict in between. */
  line = $derived.by(() => (this.busy ? this.#named : this.waiting));
  /** Whether the line names every listing it would show, each checked. */
  showable = $derived.by(() => this.waiting.length > 0 && this.waiting.length <= NAMED_MAX && this.waiting.every((o) => this.#input.judged(o) === 'fine'));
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

  /** Listing more copies than an order had says it is for sale again; a new
   *  price for the same copies does not. `before` is the orders as they stood
   *  when the send was asked for. */
  sent(before: readonly OwnOrder[], sent: readonly SentItem[], results: readonly ItemResult[]): void {
    this.#relisted(copies(before), confirmedSends(sent, results));
  }

  /** The same for a saved batch that was resumed. What it had settled earlier
   *  was said then; an unconfirmed send may have reached the market already, so
   *  it counts against the order it was sent for. */
  resumed(before: readonly OwnOrder[], plan: PendingPlan, results: readonly ItemResult[]): void {
    const listed = copies(before);
    for (const { status, sent_against, reviewed_order } of plan.items) {
      const was = sent_against ?? reviewed_order;
      if (status === 'uncertain_mutation' && was?.state === 'existing') listed.set(was.id, was.quantity);
    }
    this.#relisted(listed, confirmedSends(plan.items, results).filter(({ item }) => item.status !== 'ok'));
  }

  #relisted(listed: ReadonlyMap<string, number>, sends: readonly { item: SentItem; result: ItemResult }[]): void {
    const more = new Set(sends.filter(({ item, result }) => item.quantity > (listed.get(result.order_id ?? '') ?? Infinity)).map(({ result }) => result.order_id));
    if ([...this.#kept].some((id) => more.has(id))) this.#save([...this.#kept].filter((id) => !more.has(id)));
  }

  /** Shows the listings the line names, each only if the read at the press
   *  still finds it as named and the scan has nothing against it. */
  async makeVisible(): Promise<void> {
    if (this.busy || !this.showable) return;
    const named = new Map(this.waiting.map((o) => [o.id, terms(o)]));
    let asked = [...named.keys()];
    this.#named = this.waiting;
    this.busy = true;
    try {
      await this.#input.recheck();
      const still = this.waiting.filter((o) => named.has(o.id));
      asked = still.filter((o) => terms(o) === named.get(o.id) && this.#input.judged(o) === 'fine').map((o) => o.id);
      const changed = still.filter((o) => terms(o) !== named.get(o.id));
      const skipped = still.filter((o) => !asked.includes(o.id)).map((o) => o.id);
      const results = asked.length ? await this.#input.show(asked) : [];
      const shown = new Set(results.filter((r) => r.status === 'ok').map((r) => r.order_id));
      const left = asked.filter((id) => !shown.has(id));
      const reason = left.length ? results.find((r) => r.status !== 'ok' && r.message)?.message ?? t('orders.notConfirmed') : t(changed.length ? 'sell.hiddenChanged' : 'sell.hiddenUnchecked');
      this.#failure = left.length || skipped.length ? { ids: new Set([...left, ...skipped]), reason } : null;
    } catch (error) {
      const reason = this.#input.failed(error);
      this.#failure = reason === null ? null : { ids: new Set(asked), reason };
    } finally {
      this.busy = false;
    }
  }

  #save(ids: string[]): void {
    this.#kept = new Set(ids.slice(-KEPT_MAX));
    void this.#input.store.setSetting('kept-hidden-listings', JSON.stringify([...this.#kept])).catch((error) => console.warn('Could not save which listings stay hidden', error));
  }
}
