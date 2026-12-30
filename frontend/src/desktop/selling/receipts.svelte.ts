// What was just listed, so the row the user acted on can say so, including
// that new listings start hidden. The fetched orders are the authority: a
// receipt speaks for itself only until a read that began after the send lands
// (and a created order gets a minute to show up in one).

import type { ItemResult } from '../../contracts/data';
import type { OwnOrder, UnreadOrder } from '../../contracts/generated/desktop';
import { orderUnitPrice } from '../../domain/order-prices';
import { orderVersion } from '../../domain/order-version';

/** The account's orders as last fetched. Marks order reads and sends in time. */
export interface FetchedOrders {
  readonly orders: readonly OwnOrder[];
  /** Listings the last read could not make out. */
  readonly unread: readonly UnreadOrder[];
  /** When the last read was asked, epoch ms. */
  readonly readAt: number;
  /** Whether a read has shown this order, or the app took it down itself. */
  known(orderId: string): boolean;
  /** The mark of something that happens now. */
  mark(): number;
  /** The mark up to which `orders` is known to be right for one order: when
   *  the last read began, or the change made here to that order since. */
  asOf(orderId: string | null): number;
}

/**
 * How long a listing just created stays listed while no read shows it.
 * warframe.market does not say how soon a new order can be read back, and a
 * List button that returns too early invites the player to list the same copies
 * again. A minute covers the reads that follow a send (at once, and when the
 * review closes); after it the reads are believed.
 */
export const UNSEEN_LISTING_MS = 60_000;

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

/** What was sent beside the market's answer, for the sends it confirmed.
 *  Results carry only a slug, so they are matched by position (the native plan
 *  answers one result per item, in order), or by slug when that slug was sent
 *  once; never by slug across sibling tiers. */
export function confirmedSends<T extends SentItem>(sent: readonly T[], results: readonly ItemResult[]): { item: T; result: ItemResult }[] {
  const positional = results.length === sent.length && results.every((r, i) => r.slug === sent[i].slug);
  const once = new Map<string, T | null>();
  for (const item of sent) once.set(item.slug, once.has(item.slug) ? null : item);
  return results.flatMap((result, i) => {
    const item = positional ? sent[i] : once.get(result.slug);
    return result.status === 'ok' && item ? [{ item, result }] : [];
  });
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
   *  are the interrupted-batch banner's job, not a claim that it listed. */
  record(sent: SentItem[], results: ItemResult[]): void {
    const mark = this.#fetched.mark();
    const next = new Map(this.byItem);
    for (const { item, result } of confirmedSends(sent, results)) {
      const action = result.action === 'updated' ? 'updated' : 'created';
      const receipt: ListingReceipt = {
        slug: item.slug, subtype: item.subtype ?? null, rank: item.rank ?? 0,
        platinum: item.platinum, quantity: item.quantity,
        visible: action === 'created' ? false : null, action,
        orderId: result.order_id ?? null, at: this.#now(), mark,
      };
      next.set(receiptKey(receipt.slug, receipt.subtype, receipt.rank), receipt);
    }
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

  #awaited(receipt: ListingReceipt): boolean {
    return receipt.action === 'created' && receipt.mark > 0 && !!receipt.orderId
      && !this.#fetched.known(receipt.orderId) && this.#fetched.readAt - receipt.at < UNSEEN_LISTING_MS;
  }

  #orderOf(receipt: ListingReceipt): OwnOrder | undefined {
    return this.#fetched.orders.find((o) => receipt.orderId ? o.id === receipt.orderId : isListing(o, receipt.slug, receipt.subtype, receipt.rank));
  }

  /** Whether the send is still the best word on this listing: no later read
   *  has answered for it, or the one that did could not make it out. */
  #vouched(receipt: ListingReceipt): boolean {
    if (this.#unconfirmed(receipt)) return true;
    if (this.#orderOf(receipt)) return false;
    return this.#awaited(receipt) || this.#fetched.unread.some((o) =>
      o.id && receipt.orderId ? o.id === receipt.orderId : receipt.mark > 0 && (!o.slug || o.slug === receipt.slug));
  }

  /** What this session listed for one row, as its order now stands; undefined
   *  once that order is sold, closed or deleted. */
  forRow(slug: string, subtype: string | null | undefined, rank?: number | null): ListingReceipt | undefined {
    const receipt = this.byItem.get(receiptKey(slug, subtype ?? null, rank ?? 0));
    if (!receipt || this.#vouched(receipt)) return receipt;
    const order = this.#orderOf(receipt);
    return order && { ...receipt, orderId: order.id, platinum: orderUnitPrice(order.platinum, order.per_trade) ?? receipt.platinum, quantity: order.quantity, visible: order.visible };
  }

  /** Copies listed for one row, whoever listed them: `counted` by holdings,
   *  as prices and the review count them, or null where they could not (an
   *  imported inventory, a listing that cannot be read), and then the orders
   *  of the same read. */
  listedFor(row: { slug: string; subtype?: string | null; rank?: number | null }, counted: number | null): number {
    const subtype = row.subtype ?? null;
    const rank = row.rank ?? 0;
    const receipt = this.byItem.get(receiptKey(row.slug, subtype, rank));
    if (receipt && this.#vouched(receipt)) return receipt.quantity;
    return counted ?? this.#fetched.orders.filter((o) => isListing(o, row.slug, subtype, rank)).reduce((total, o) => total + o.quantity, 0);
  }

  /** When to read the orders again to settle a created listing no read has
   *  shown, epoch ms; null when none is waiting. */
  get askAgainAt(): number | null {
    const waiting = [...this.byItem.values()].filter((r) => !this.#unconfirmed(r) && !this.#orderOf(r) && this.#awaited(r)).map((r) => r.at + UNSEEN_LISTING_MS);
    return waiting.length ? Math.min(...waiting) : null;
  }
}

function isListing(order: OwnOrder, slug: string, subtype: string | null, rank: number): boolean {
  return order.side !== 'buy' && order.slug === slug && orderVersion(order) === subtype && (order.rank ?? 0) === rank;
}

function receiptKey(slug: string, subtype: string | null, rank: number): string {
  return `${slug}|${subtype ?? ''}|${rank}`;
}
