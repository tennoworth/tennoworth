import { describe, expect, it } from 'vitest';
import type { OwnOrder } from '../../contracts/generated/desktop';
import { ListingReceipts, type FetchedOrders } from './receipts.svelte';

/** The orders as last fetched; `fetch` answers a read that began now. */
function book() {
  let clock = 0;
  const state = { orders: [] as OwnOrder[], asOf: 0, settled: new Map<string, number>() };
  const source: FetchedOrders = {
    get orders() { return state.orders; },
    mark: () => ++clock,
    asOf: (id) => Math.max(state.asOf, state.settled.get(id ?? '') ?? 0),
  };
  return {
    source, begin: () => ++clock,
    land(began: number, orders: OwnOrder[]) { state.orders = orders; state.asOf = began; },
    fetch(orders: OwnOrder[]) { this.land(this.begin(), orders); },
    remove(id: string) { state.orders = state.orders.filter(order => order.id !== id); state.settled.set(id, ++clock); },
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
    expect(receipts.listedFor('lith_a1_relic', 'intact')).toBe(3);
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
    expect(receipts.listedFor('primed_flow', null, 10)).toBe(0);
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
    expect(receipts.listedFor('primed_flow', null, 0)).toBe(2);
  });

  it('then says what the order says', () => {
    const orders = book();
    const receipts = new ListingReceipts(orders.source);
    receipts.record([sentFlow], [okFlow]);
    orders.fetch([order('flow', 'primed_flow', { rank: 0, platinum: 50, quantity: 1, visible: true })]);
    expect(receipts.forRow('primed_flow', null, 0)).toMatchObject({ quantity: 1, platinum: 50, visible: true });
    expect(receipts.listedFor('primed_flow', null, 0)).toBe(1);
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
    const receipts = new ListingReceipts(orders.source);
    receipts.record([sentFlow], [okFlow]);
    orders.fetch([order('other', 'primed_flow', { rank: 10 })]);
    expect(receipts.forRow('primed_flow', null, 0)).toBeUndefined();
    expect(receipts.listedFor('primed_flow', null, 0)).toBe(0);
    expect(receipts.listedFor('primed_flow', null, 10)).toBe(1);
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
    expect(receipts.listedFor('part', null)).toBe(4);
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
