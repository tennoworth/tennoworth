// What was just listed, so the row the user acted on can say so, including
// that new listings start hidden. The fetched orders are the authority: a
// receipt speaks for itself only until a read that began after the send lands.

import type { ItemResult } from '../../contracts/data';
import type { OwnOrder } from '../../contracts/generated/desktop';
import { orderUnitPrice } from '../../domain/order-prices';

/** The account's orders as last fetched. Marks order reads and sends in time. */
export interface FetchedOrders {
  readonly orders: readonly OwnOrder[];
  /** The mark of something that happens now. */
  mark(): number;
  /** The mark up to which `orders` is known to be right for one order: when
   *  the last read began, or the change made here to that order since. */
  asOf(orderId: string | null): number;
}

export interface SentItem {
  slug: string;
  /** Relic refinement or similar variant; tiers of one slug list separately. */
  subtype?: string | null;
  rank?: number | null;
  platinum: number;
  quantity: number;
}

export interface ListingReceipt {
  slug: string;
  subtype: string | null;
  rank: number;
  platinum: number;
  quantity: number;
  /** Created listings start hidden; an updated order keeps whatever WFM had,
   *  which this session does not know. */
  visible: boolean | null;
  action: 'created' | 'updated';
  orderId: string | null;
  at: number;
  /** When the send landed, on the orders' own clock. */
  mark: number;
}

export class ListingReceipts {
  byItem = $state(new Map<string, ListingReceipt>());
  #now: () => number;
  #fetched: FetchedOrders;

  constructor(fetched: FetchedOrders, now: () => number = Date.now) {
    this.#fetched = fetched;
    this.#now = now;
  }

  /** Only confirmed rows become receipts: pending, uncertain and failed rows
   *  are the interrupted-batch banner's job, not a claim that it listed.
   *  Results carry only a slug, so they are matched to what was sent by
   *  position (the native plan answers one result per item, in order), or by
   *  slug when that slug was sent once; never by slug across sibling tiers. */
  record(sent: SentItem[], results: ItemResult[]): void {
    const positional = results.length === sent.length && results.every((r, i) => r.slug === sent[i].slug);
    const once = new Map<string, SentItem | null>();
    for (const item of sent) once.set(item.slug, once.has(item.slug) ? null : item);
    const mark = this.#fetched.mark();
    const next = new Map(this.byItem);
    results.forEach((result, i) => {
      const item = positional ? sent[i] : once.get(result.slug);
      if (result.status !== 'ok' || !item) return;
      const action = result.action === 'updated' ? 'updated' : 'created';
      const receipt: ListingReceipt = {
        slug: item.slug, subtype: item.subtype ?? null, rank: item.rank ?? 0,
        platinum: item.platinum, quantity: item.quantity,
        visible: action === 'created' ? false : null, action,
        orderId: result.order_id ?? null, at: this.#now(), mark,
      };
      next.set(receiptKey(receipt.slug, receipt.subtype, receipt.rank), receipt);
    });
    this.byItem = next;
  }

  /** Marks the orders WFM confirmed as visible. */
  markVisible(results: ItemResult[]): void {
    const shown = new Set(results.filter((r) => r.status === 'ok' && r.order_id).map((r) => r.order_id as string));
    if (shown.size === 0) return;
    const next = new Map(this.byItem);
    for (const [key, receipt] of next) {
      if (receipt.orderId && shown.has(receipt.orderId)) next.set(key, { ...receipt, visible: true });
    }
    this.byItem = next;
  }

  /** After a sign-in or sign-out: only an order the new session reads back,
   *  by its own id, can stand behind a receipt again. */
  accountChanged(): void {
    this.byItem = new Map([...this.byItem].filter(([, receipt]) => receipt.orderId).map(([key, receipt]) => [key, { ...receipt, mark: 0 }]));
  }

  #unconfirmed(receipt: ListingReceipt): boolean {
    return receipt.mark > this.#fetched.asOf(receipt.orderId);
  }

  /** What this session listed for one row, as its order now stands; undefined
   *  once that order is sold, closed or deleted. */
  forRow(slug: string, subtype: string | null | undefined, rank?: number | null): ListingReceipt | undefined {
    const receipt = this.byItem.get(receiptKey(slug, subtype ?? null, rank ?? 0));
    if (!receipt || this.#unconfirmed(receipt)) return receipt;
    const order = this.#fetched.orders.find((o) => receipt.orderId ? o.id === receipt.orderId : isListing(o, receipt.slug, receipt.subtype, receipt.rank));
    return order && { ...receipt, orderId: order.id, platinum: orderUnitPrice(order.platinum, order.per_trade) ?? receipt.platinum, quantity: order.quantity, visible: order.visible };
  }

  /** Copies listed for one row, whoever listed them. */
  listedFor(slug: string, subtype: string | null | undefined, rank?: number | null): number {
    const receipt = this.byItem.get(receiptKey(slug, subtype ?? null, rank ?? 0));
    const fresh = receipt && this.#unconfirmed(receipt) ? receipt : null;
    if (fresh && !fresh.orderId) return fresh.quantity;
    return this.#fetched.orders
      .filter((o) => isListing(o, slug, subtype ?? null, rank ?? 0) && o.id !== fresh?.orderId)
      .reduce((total, o) => total + o.quantity, fresh?.quantity ?? 0);
  }
}

function isListing(order: OwnOrder, slug: string, subtype: string | null, rank: number): boolean {
  return order.side !== 'buy' && order.slug === slug && (order.subtype ?? null) === subtype && (order.rank ?? 0) === rank;
}

function receiptKey(slug: string, subtype: string | null, rank: number): string {
  return `${slug}|${subtype ?? ''}|${rank}`;
}
