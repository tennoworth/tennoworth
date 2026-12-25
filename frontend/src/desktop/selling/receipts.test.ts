import { describe, expect, it } from 'vitest';
import type { OwnOrder, UnreadOrder } from '../../contracts/generated/desktop';
import { ListingReceipts, UNSEEN_LISTING_MS, type FetchedOrders } from './receipts.svelte';

/** The orders as last fetched; `fetch` answers a read that began now. */
function book() {
  let clock = 0;
  let wall = 0;
  const state = { orders: [] as OwnOrder[], unread: [] as UnreadOrder[], asOf: 0, readAt: 0, settled: new Map<string, number>(), known: new Set<string>() };
  const source: FetchedOrders = {
    get orders() { return state.orders; },
    mark: () => ++clock,
    get unread() { return state.unread; },
    get readAt() { return state.readAt; },
    known: (id) => state.known.has(id),
    asOf: (id) => Math.max(state.asOf, state.settled.get(id ?? '') ?? 0),
  };
  return {
    source, begin: () => ++clock,
    now: () => wall, wait(ms: number) { wall += ms; },
    land(began: number, orders: OwnOrder[], unread: UnreadOrder[] = []) { Object.assign(state, { orders, unread, asOf: began, readAt: wall }); for (const o of orders) state.known.add(o.id); },
    fetch(orders: OwnOrder[], unread: UnreadOrder[] = []) { this.land(this.begin(), orders, unread); },
    remove(id: string) { state.known.add(id); state.orders = state.orders.filter(order => order.id !== id); state.settled.set(id, ++clock); },
  };
}
const order = (id: string, slug: string, over: Partial<OwnOrder> = {}): OwnOrder => ({ id, item_id: slug, slug, name: slug, platinum: 6, quantity: 1, visible: true, rank: null, subtype: null, side: 'sell', per_trade: null, ...over });
const sentFlow = { slug: 'primed_flow', rank: 0, platinum: 30, quantity: 2 };
const okFlow = { slug: 'primed_flow', status: 'ok' as const, action: 'created' as const, order_id: 'flow' };

describe('ListingReceipts', () => {
  it('records only confirmed rows; created listings start hidden', () => {
    const receipts = new ListingReceipts(book().source, () => 5);
    receipts.record(
      [{ slug: 'a', platinum: 6, quantity: 1 }, { slug: 'b', platinum: 9, quantity: 2 }, { slug: 'c', platinum: 3, quantity: 1 }],
      [
        { slug: 'a', status: 'ok', action: 'created', order_id: 'o-a' },
        { slug: 'b', status: 'ok', action: 'updated', order_id: 'o-b' },
        { slug: 'c', status: 'uncertain_mutation', order_id: null },
      ],
    );
    expect(receipts.forRow('a', null)).toEqual({ slug: 'a', subtype: null, rank: 0, platinum: 6, quantity: 1, visible: false, action: 'created', orderId: 'o-a', at: 5, mark: 1 });
    // An updated order keeps whatever visibility WFM had, which is unknown here.
    expect(receipts.forRow('b', null)).toMatchObject({ visible: null, action: 'updated' });
    // Interrupted rows are the recovery banner's job, not a claim that they listed.
    expect(receipts.forRow('c', null)).toBeUndefined();
  });

  it('marks only the orders WFM confirmed as visible', () => {
    const receipts = new ListingReceipts(book().source);
    receipts.record([{ slug: 'a', platinum: 6, quantity: 1 }, { slug: 'b', platinum: 7, quantity: 1 }],
      [{ slug: 'a', status: 'ok', order_id: 'o-a' }, { slug: 'b', status: 'ok', order_id: 'o-b' }]);
    receipts.markVisible([{ slug: '', status: 'ok', order_id: 'o-a' }, { slug: '', status: 'error', order_id: 'o-b' }]);
    expect(receipts.forRow('a', null)?.visible).toBe(true);
    expect(receipts.forRow('b', null)?.visible).toBe(false);
  });

  it('keeps sibling tiers of one slug apart, and never lends one tier the price of another', () => {
    const receipts = new ListingReceipts(book().source);
    receipts.record(
      [{ slug: 'lith_a1_relic', subtype: 'intact', platinum: 2, quantity: 3 }, { slug: 'lith_a1_relic', subtype: 'radiant', platinum: 20, quantity: 1 }],
      [{ slug: 'lith_a1_relic', status: 'ok', action: 'created', order_id: 'intact' }, { slug: 'lith_a1_relic', status: 'error', order_id: null }],
    );
    expect(receipts.forRow('lith_a1_relic', 'intact')).toMatchObject({ quantity: 3, platinum: 2, orderId: 'intact' });
    expect(receipts.forRow('lith_a1_relic', 'radiant')).toBeUndefined();
    expect(receipts.listedFor({ slug: 'lith_a1_relic', subtype: 'intact' }, null)).toBe(3);
  });

  it('does not guess when results cannot be matched to what was sent', () => {
    const receipts = new ListingReceipts(book().source);
    // A batch-level failure answers once for many items: nothing becomes a receipt.
    receipts.record(
      [{ slug: 'x', subtype: 'intact', platinum: 2, quantity: 1 }, { slug: 'x', subtype: 'radiant', platinum: 9, quantity: 1 }],
      [{ slug: 'x', status: 'ok', order_id: 'o' }],
    );
    expect(receipts.forRow('x', 'intact')).toBeUndefined();
    expect(receipts.forRow('x', 'radiant')).toBeUndefined();
  });
});

describe('ListingReceipts against the fetched orders', () => {
  // Each rank is its own listing on warframe.market.
  it('marks only the rank that was listed', () => {
    const receipts = new ListingReceipts(book().source);
    receipts.record([sentFlow], [okFlow]);
    expect(receipts.forRow('primed_flow', null, 0)).toMatchObject({ quantity: 2 });
    expect(receipts.forRow('primed_flow', null, null)).toMatchObject({ quantity: 2 });
    expect(receipts.forRow('primed_flow', null, 10)).toBeUndefined();
    expect(receipts.listedFor({ slug: 'primed_flow', subtype: null, rank: 10 }, null)).toBe(0);
  });

  it('keeps a fresh receipt until a read that began after the send lands', () => {
    const orders = book();
    orders.fetch([]);
    const receipts = new ListingReceipts(orders.source);
    const slow = orders.begin();
    receipts.record([sentFlow], [okFlow]);
    // That read may have been answered before the send.
    orders.land(slow, []);
    expect(receipts.forRow('primed_flow', null, 0)).toMatchObject({ quantity: 2, platinum: 30, visible: false });
    expect(receipts.listedFor({ slug: 'primed_flow', subtype: null, rank: 0 }, null)).toBe(2);
  });

  it('then says what the order says', () => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source);
    receipts.record([sentFlow], [okFlow]);
    orders.fetch([order('flow', 'primed_flow', { rank: 0, platinum: 50, quantity: 1, visible: true })]);
    expect(receipts.forRow('primed_flow', null, 0)).toMatchObject({ quantity: 1, platinum: 50, visible: true });
    expect(receipts.listedFor({ slug: 'primed_flow', subtype: null, rank: 0 }, null)).toBe(1);
  });

  it('gives the price of one copy for an order sold in lots', () => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source);
    receipts.record([{ slug: 'arcane', platinum: 5, quantity: 12 }], [{ slug: 'arcane', status: 'ok', order_id: 'lot' }]);
    orders.fetch([order('lot', 'arcane', { platinum: 36, per_trade: 6, quantity: 12 })]);
    expect(receipts.forRow('arcane', null)).toMatchObject({ platinum: 6, quantity: 12 });
  });

  // Sold, closed by the app after a trade, or deleted on the website.
  it('drops a receipt whose order is gone, and offers nothing to act on', () => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source, orders.now);
    receipts.record([sentFlow], [okFlow]);
    orders.fetch([order('flow', 'primed_flow', { rank: 0 })]);
    orders.fetch([order('other', 'primed_flow', { rank: 10 })]);
    expect(receipts.forRow('primed_flow', null, 0)).toBeUndefined();
    expect(receipts.listedFor({ slug: 'primed_flow', subtype: null, rank: 0 }, null)).toBe(0);
    expect(receipts.listedFor({ slug: 'primed_flow', subtype: null, rank: 10 }, null)).toBe(1);
  });

  // warframe.market does not say how soon a new listing can be read back.
  it('waits a minute for a created order no read has shown yet, then believes the reads', () => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source, orders.now);
    orders.wait(5);
    receipts.record([sentFlow], [okFlow]);
    expect(receipts.askAgainAt).toBeNull();
    orders.wait(1_000);
    orders.fetch([]);
    expect(receipts.forRow('primed_flow', null, 0)).toMatchObject({ quantity: 2 });
    expect(receipts.listedFor({ slug: 'primed_flow', rank: 0 }, 0)).toBe(2);
    expect(receipts.askAgainAt).toBe(5 + UNSEEN_LISTING_MS);
    orders.wait(UNSEEN_LISTING_MS - 1_000);
    orders.fetch([]);
    expect(receipts.forRow('primed_flow', null, 0)).toBeUndefined();
    expect(receipts.askAgainAt).toBeNull();
  });

  it.each([
    ['deleted or sold by the app', (orders: ReturnType<typeof book>) => { orders.remove('flow'); orders.fetch([]); }, okFlow],
    ['read back once', (orders: ReturnType<typeof book>) => { orders.fetch([order('flow', 'primed_flow', { rank: 0 })]); orders.fetch([]); }, okFlow],
    ['an order that was already open', (orders: ReturnType<typeof book>) => { orders.fetch([]); }, { ...okFlow, action: 'updated' as const }],
  ])('does not wait for one %s', (_, then, result) => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source, orders.now);
    receipts.record([sentFlow], [result]);
    then(orders);
    expect(receipts.forRow('primed_flow', null, 0)).toBeUndefined();
    expect(receipts.askAgainAt).toBeNull();
  });

  // An order this version cannot read is still a listing.
  it.each([
    [{ id: 'flow', slug: 'primed_flow', name: null }, true],
    [{ id: 'flow', slug: null, name: null }, true],
    [{ id: null, slug: 'primed_flow', name: null }, true],
    [{ id: null, slug: null, name: null }, true],
    [{ id: 'other', slug: 'primed_flow', name: null }, false],
    [{ id: null, slug: 'barrel', name: null }, false],
  ])('never calls a listing gone while it may be the unreadable %o', (unread, kept) => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source, orders.now);
    receipts.record([sentFlow], [okFlow]);
    orders.fetch([order('flow', 'primed_flow', { rank: 0 })]);
    orders.fetch([order('b', 'barrel')], [unread]);
    expect(!!receipts.forRow('primed_flow', null, 0)).toBe(kept);
  });

  // Prices and the review count listed copies as holdings do; so does Own.
  it('says what holdings counted, and reads the orders only where holdings could not', () => {
    const orders = book();
    orders.fetch([order('a', 'part', { quantity: 3 })]);
    const receipts = new ListingReceipts(orders.source, orders.now);
    expect(receipts.listedFor({ slug: 'part' }, 2)).toBe(2);
    expect(receipts.listedFor({ slug: 'part' }, 0)).toBe(0);
    expect(receipts.listedFor({ slug: 'part' }, null)).toBe(3);
  });

  it('drops it at once when the order is deleted before any later read', () => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source);
    receipts.record([sentFlow], [okFlow]);
    orders.remove('flow');
    expect(receipts.forRow('primed_flow', null, 0)).toBeUndefined();
  });

  it('counts listings this session never sent, and never a buy order', () => {
    const orders = book();
    orders.fetch([order('a', 'part', { quantity: 3 }), order('b', 'part', { quantity: 1 }), order('bid', 'part', { side: 'buy', quantity: 9 }), order('r', 'part', { subtype: 'radiant' })]);
    const receipts = new ListingReceipts(orders.source);
    expect(receipts.listedFor({ slug: 'part', subtype: null }, null)).toBe(4);
    // A pick still has free copies to list, so it keeps its List button.
    expect(receipts.forRow('part', null)).toBeUndefined();
  });

  // Another account's listings are not this one's.
  it('waits for the next account\'s orders to vouch for a receipt', () => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source);
    receipts.record([sentFlow], [okFlow]);
    receipts.accountChanged();
    expect(receipts.forRow('primed_flow', null, 0)).toBeUndefined();
    orders.fetch([order('theirs', 'primed_flow', { rank: 0 })]);
    expect(receipts.forRow('primed_flow', null, 0)).toBeUndefined();
    orders.fetch([order('flow', 'primed_flow', { rank: 0 })]);
    expect(receipts.forRow('primed_flow', null, 0)).toMatchObject({ orderId: 'flow' });
  });

  it('reads a receipt with no order id by its tier', () => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source);
    receipts.record([sentFlow], [{ slug: 'primed_flow', status: 'ok', order_id: null }]);
    orders.fetch([order('found', 'primed_flow', { rank: 0, visible: false })]);
    expect(receipts.forRow('primed_flow', null, 0)).toMatchObject({ orderId: 'found', visible: false });
  });
});
