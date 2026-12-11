import { afterEach, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { controllerTestRoot } from '../../dev/testing/controller-test-root.svelte';
import { createListingReview, reviewRow } from './listing-review.svelte';
import { ListingController } from './controller.svelte';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { DesktopServices } from '../../contracts/services';
import type { ListingCandidate } from '../../contracts/listing';
import type { OwnOrder } from '../../contracts/generated/desktop';
import type { TradeSessionState, PlanResponse } from '../../contracts/data';

function deferred<T>() {
  let resolve!: (value: T) => void;
  return { promise: new Promise<T>(yes => { resolve = yes; }), resolve };
}
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const rows: ListingCandidate[] = [{ slug: 'primed_flow', name: 'Primed Flow', owned: 3, sellable: 3, low_sell: 20, avg_price: 20, clearing_price: 20, inventory_snapshot_id: 1 }];
const sessionRows: ListingCandidate[] = rows.map(row => ({ ...row, session: { snapshot_id: 1, utc_day: 20728, budget: 3 } }));
const state: TradeSessionState = { allowance: { remaining: 3, snapshot_id: 1, utc_day: 20728 }, quantities: { primed_flow: 3 }, bulk_slugs: [] } as unknown as TradeSessionState;
const cleanups: (() => void)[] = [];
afterEach(() => { for (const stop of cleanups.splice(0)) stop(); });

function setup(candidates: ListingCandidate[], port: Partial<DesktopCapabilities> = {}, services: Partial<DesktopServices> = {}) {
  const listing = new ListingController({ getPendingPlan: vi.fn(), resumePendingPlan: vi.fn(), discardPendingPlan: vi.fn(), status: vi.fn(), logout: vi.fn() }, () => {});
  listing.listingOpen = true;
  listing.reviewRowsOverride = candidates;
  const transport = { fetchOrders: vi.fn().mockResolvedValue([]), submitPlan: vi.fn().mockResolvedValue({ results: [] }), ...port } as DesktopCapabilities;
  let controller!: ReturnType<typeof createListingReview>;
  const stop = controllerTestRoot(() => {
    controller = createListingReview({
      transport, get open() { return listing.listingOpen; }, set open(value) { listing.listingOpen = value; },
      get rows() { return listing.reviewRowsOverride ?? []; }, get sessionEpoch() { return listing.sessionEpoch; }, sendThrough: send => send(),
    }, { desktopAccessStatus: vi.fn(), desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopTradeSessionState: vi.fn().mockResolvedValue(state), ...services });
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  return { c: controller, listing, transport };
}

it('ignores session evidence from a review that was closed and reopened', async () => {
  const old = deferred<TradeSessionState>();
  const desktopTradeSessionState = vi.fn().mockReturnValueOnce(old.promise).mockResolvedValue(state);
  const { c, listing } = setup(sessionRows, {}, { desktopTradeSessionState });
  listing.listingOpen = false;
  flushSync();
  listing.listingOpen = true;
  flushSync();
  await settle();
  expect(c.ordersReady).toBe(true);
  old.resolve({ ...state, quantities: { primed_flow: 0 }, allowance: { ...state.allowance, remaining: 0 } });
  await settle();
  expect(c.sessionRemaining).toBe(3);
  expect(c.plan[0].sellable).toBe(3);
});

it('ignores an old orders response and keeps the reopened review busy until its own response', async () => {
  const old = deferred<OwnOrder[]>();
  const latest = deferred<OwnOrder[]>();
  const fetchOrders = vi.fn().mockReturnValueOnce(old.promise).mockReturnValueOnce(latest.promise);
  const { c, listing } = setup(sessionRows, { fetchOrders });
  await settle();
  expect(fetchOrders).toHaveBeenCalledTimes(1);
  listing.listingOpen = false;
  flushSync();
  listing.listingOpen = true;
  flushSync();
  await settle();
  expect(fetchOrders).toHaveBeenCalledTimes(2);
  expect(c.ordersBusy).toBe(true);
  old.resolve([]);
  await settle();
  expect(c.ordersReady).toBe(false);
  expect(c.ordersBusy).toBe(true);
  latest.resolve([]);
  await settle();
  expect(c.ordersReady).toBe(true);
  expect(c.ordersBusy).toBe(false);
});

it('keeps draft edits when the caller recomputes rows during an open review', () => {
  const { c, listing } = setup(rows);
  c.plan[0].platinum = 37;
  c.plan[0].quantity = 2;
  listing.reviewRowsOverride = rows.map(row => ({ ...row, low_sell: 11 }));
  flushSync();
  expect(c.plan[0].platinum).toBe(37);
  expect(c.plan[0].quantity).toBe(2);
});

it('holds sending busy and prevents a second submission while IPC is pending', async () => {
  const pending = deferred<PlanResponse>();
  const submitPlan = vi.fn(() => pending.promise);
  const { c } = setup(rows, { submitPlan });
  const first = c.send();
  await settle();
  expect(c.phase).toBe('sending');
  const duplicate = c.send();
  await settle();
  expect(submitPlan).toHaveBeenCalledTimes(1);
  pending.resolve({ plan_id: 'batch', results: [] });
  await Promise.all([first, duplicate]);
  expect(c.phase).toBe('results');
  expect(c.validatingSend).toBe(false);
});

const liveQuote = { slug: 'primed_flow', rank: 0, low_sell: 30, top_buy: 25, sells: [30], buys: [25], own_ask: 20 };

it('starts each review without the previous review\'s live prices', async () => {
  const desktopLiveTopPrices = vi.fn().mockResolvedValue([liveQuote]);
  const { c, listing } = setup(rows, {}, { desktopLiveTopPrices });
  await c.checkLivePrices();
  expect(c.liveFor(c.plan[0])).toEqual(liveQuote);
  listing.listingOpen = false;
  flushSync();
  listing.listingOpen = true;
  flushSync();
  expect(c.liveFor(c.plan[0])).toBeUndefined();
  expect(c.liveTop.phase).toBe('idle');
});

it('drops a live check that finishes after its review closed', async () => {
  const old = deferred<unknown[]>();
  const desktopLiveTopPrices = vi.fn().mockReturnValueOnce(old.promise);
  const { c, listing } = setup(rows, {}, { desktopLiveTopPrices });
  const check = c.checkLivePrices();
  listing.listingOpen = false;
  flushSync();
  listing.listingOpen = true;
  flushSync();
  old.resolve([liveQuote]);
  await check;
  expect(c.liveFor(c.plan[0])).toBeUndefined();
  expect(c.liveTop.phase).toBe('idle');
});

it('drops live prices when the WFM session changes during a review', async () => {
  const desktopLiveTopPrices = vi.fn().mockResolvedValue([liveQuote]);
  const { c, listing } = setup(rows, {}, { desktopLiveTopPrices });
  await c.checkLivePrices();
  listing.handleWfmUnlocked(null);
  flushSync();
  expect(c.liveFor(c.plan[0])).toBeUndefined();
  expect(c.plan[0].platinum).toBe(20);
});

it('starts the rows the advisor says to hold left out of a batch, but not one listed alone', () => {
  const held = { ...rows[0], slug: 'ash_prime_set', key: 'ash_prime_set', name: 'Ash Prime Set', advice: 'hold' as const };
  const { c } = setup([rows[0], held]);
  expect(c.plan.map(r => [r.slug, r.include, r.held])).toEqual([['primed_flow', true, false], ['ash_prime_set', false, true]]);
  expect(c.selectedCount).toBe(1);
  const alone = setup([held]).c;
  expect(alone.plan[0]).toMatchObject({ include: true, held: true });
});

it('prepares every row for the review with its snapshot, bulk status and own listed copies', () => {
  const sizes: Record<string, number> = { small: 4 };
  const context = { snapshotId: 7, bulkSlugs: new Set(['arcane_energize']), listedFor: (row: ListingCandidate) => row.slug !== 'arcane_energize' ? 0 : row.subtype ? sizes[row.subtype] ?? 0 : 2 };
  const base = { name: 'X', owned: 5, sellable: 3, low_sell: 10, avg_price: 10, clearing_price: 10 };
  expect(reviewRow({ ...base, slug: 'arcane_energize' }, context)).toMatchObject({ inventory_snapshot_id: 7, bulk: true, listed: 2 });
  expect(reviewRow({ ...base, slug: 'serration' }, context)).toMatchObject({ bulk: false, listed: 0 });
  // A fish size gets its own size's order back (native holdings report it
  // per row), and a set row's copies are its parts'. A Trade Session row does
  // not come through here: its review adds the copies of the order it reads.
  expect(reviewRow({ ...base, slug: 'arcane_energize', subtype: 'small', variant: 'small' }, context).listed).toBe(4);
  expect(reviewRow({ ...base, slug: 'arcane_energize', components: { part: 1 } }, context).listed).toBe(0);
  // Unknown bulk status and snapshot stay unknown rather than guessed.
  expect(reviewRow({ ...base, slug: 'arcane_energize' }, { ...context, snapshotId: null, bulkSlugs: null })).toMatchObject({ inventory_snapshot_id: undefined, bulk: false });
});

// The session offers copies the live orders leave over, and a send replaces an
// order's quantity: sending the offer alone would shrink the listing. Rows are
// shaped as the planner makes them, with limits that already leave out every
// listed copy.
const session = { snapshot_id: 1, utc_day: 20728, budget: 3 };
const order = (slug: string, quantity: number, per_trade = 1): OwnOrder => ({ id: `o-${slug}`, item_id: slug, slug, name: slug, side: 'sell', platinum: 25 * per_trade, quantity, per_trade, visible: true, rank: null, subtype: null });
const offer = (slug: string, quantity: number, limits: Record<string, number>, extra: Partial<ListingCandidate> = {}): ListingCandidate => ({
  slug, name: slug, owned: quantity, sellable: quantity, low_sell: 20, clearing_price: 20, avg_price: 20, inventory_snapshot_id: 1, proposed_quantity: quantity, per_trade: 1, session, component_limits: limits, ...extra,
});
const sessionState = (quantities: Record<string, number>, bulk: string[] = []) => vi.fn().mockResolvedValue({ ...state, quantities, bulk_slugs: bulk });

it('sends a Trade Session row with the copies already on its order', async () => {
  // Owns 3, 2 listed: the session offers the 1 left.
  const { c, transport } = setup([offer('primed_flow', 1, { primed_flow: 1 })], { fetchOrders: vi.fn().mockResolvedValue([order('primed_flow', 2)]) });
  await settle();
  expect(c.ordersReady).toBe(true);
  expect(c.plan[0]).toMatchObject({ quantity: 3, sellable: 3, listed: 2 });
  expect(c.allocationProblem).toBeNull();
  // Only the copy the session adds spends the trade budget and counts in the total.
  expect(c.estimatedTrades).toBe(1);
  expect(c.totalPlat).toBe(c.plan[0].platinum);
  expect(c.canSubmit).toBe(true);
  c.plan[0].quantity = 1;
  flushSync();
  expect(c.canSubmit).toBe(false);
  c.plan[0].quantity = 3;
  flushSync();
  await c.send();
  expect(transport.submitPlan).toHaveBeenCalledWith([expect.objectContaining({
    slug: 'primed_flow', quantity: 3, reviewed_order: expect.objectContaining({ state: 'existing', id: 'o-primed_flow', quantity: 2 }),
  })]);
});

it('returns the copies of a live set order and a live part order to the shared part pool', async () => {
  // The set takes 2 of part a. 8 of a and 2 of b; one set listed (2 a, 1 b)
  // and 2 of a listed on their own leave a 4 and b 1. The session offers a
  // set and 2 spare a.
  const rows = [
    offer('x_set', 1, { a: 4, b: 1 }, { components: { a: 2, b: 1 } }),
    offer('a', 2, { a: 4 }),
  ];
  const { c, transport } = setup(rows, { fetchOrders: vi.fn().mockResolvedValue([order('x_set', 1), order('a', 2)]) }, { desktopTradeSessionState: sessionState({ x_set: 2, a: 8, b: 2 }) });
  await settle();
  expect(c.plan.map(row => [row.quantity, row.listed])).toEqual([[2, 1], [4, 2]]);
  expect(c.allocationProblem).toBeNull();
  expect(c.estimatedTrades).toBe(3);
  // One more set would take a b the set order does not hold.
  c.plan[0].quantity = 3;
  flushSync();
  expect(c.allocationProblem).not.toBeNull();
  c.plan[0].quantity = 2;
  flushSync();
  await c.send();
  expect(transport.submitPlan).toHaveBeenCalledWith([
    expect.objectContaining({ slug: 'x_set', quantity: 2 }),
    expect.objectContaining({ slug: 'a', quantity: 4 }),
  ]);
});

it('keeps a lot the planner chose whole when the order\'s copies are added', async () => {
  // 2 listed one a trade; the session offers 3 more in one lot of 3. 5 does
  // not divide into lots of 3, so the review starts at 3: one lot, the order kept.
  const { c } = setup([offer('arcane_energize', 3, { arcane_energize: 3 }, { per_trade: 3, bulk: true })],
    { fetchOrders: vi.fn().mockResolvedValue([order('arcane_energize', 2)]) },
    { desktopTradeSessionState: sessionState({ arcane_energize: 5 }, ['arcane_energize']) });
  await settle();
  expect(c.plan[0]).toMatchObject({ quantity: 3, listed: 2, per_trade: 3, trimmed: { count: 2, lot: 3, quantity: 3 } });
  expect(c.estimatedTrades).toBe(1);
  expect(c.canSubmit).toBe(true);
});

it('never rounds a quantity the player typed when a later read finds the order changed', async () => {
  // 3 listed, lot 3: the player adds one lot (6). A copy sells before Send,
  // so the order holds 2 and the same 3 added make 5, which is no whole lot.
  const fetchOrders = vi.fn().mockResolvedValueOnce([order('arcane_energize', 3)]).mockResolvedValue([order('arcane_energize', 2)]);
  const { c, transport } = setup([offer('arcane_energize', 3, { arcane_energize: 3 }, { per_trade: 3, bulk: true })],
    { fetchOrders }, { desktopTradeSessionState: sessionState({ arcane_energize: 6 }, ['arcane_energize']) });
  await settle();
  expect(c.plan[0]).toMatchObject({ quantity: 6, listed: 3, trimmed: null });
  c.plan[0].quantity = 6;
  flushSync();
  await c.send();
  expect(c.plan[0]).toMatchObject({ quantity: 5, listed: 2 });
  expect(c.networkError).toContain('Your edits were kept');
  expect(c.estimatedTrades).toBeNull();
  expect(c.canSubmit).toBe(false);
  expect(transport.submitPlan).not.toHaveBeenCalled();
});

it('never rounds a quantity the player typed before the first orders read succeeded', async () => {
  // The read on open fails; the player asks for two lots of 3 (6 of the 6
  // left over). Refresh then finds 2 listed: 8 is no whole lot, and it stays 8.
  const fetchOrders = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValue([order('arcane_energize', 2)]);
  const { c } = setup([offer('arcane_energize', 3, { arcane_energize: 6 }, { per_trade: 3, bulk: true, sellable: 6 })],
    { fetchOrders }, { desktopTradeSessionState: sessionState({ arcane_energize: 8 }, ['arcane_energize']) });
  await settle();
  expect(c.ordersReady).toBe(false);
  c.plan[0].quantity = 6;
  flushSync();
  expect(await c.refreshReviewOrders(false)).toBe(true);
  flushSync();
  expect(c.plan[0]).toMatchObject({ quantity: 8, listed: 2, trimmed: null });
  expect(c.estimatedTrades).toBeNull();
  expect(c.canSubmit).toBe(false);
});

it('does not count the copies of a listing raised after the planner ran twice', async () => {
  // Owns 3, 2 listed: the session offers the 1 left. The player then raises the
  // listing to 3 on the website, so nothing is left to add.
  const fetchOrders = vi.fn().mockResolvedValueOnce([order('primed_flow', 2)]).mockResolvedValue([order('primed_flow', 3)]);
  const { c, transport } = setup([offer('primed_flow', 1, { primed_flow: 1 })], { fetchOrders });
  await settle();
  expect(c.plan[0]).toMatchObject({ quantity: 3, sellable: 3, listed: 2 });
  expect(c.canSubmit).toBe(true);
  expect(await c.refreshReviewOrders(false)).toBe(true);
  flushSync();
  expect(c.plan[0]).toMatchObject({ quantity: 4, sellable: 3, listed: 3 });
  expect(c.allocationProblem).not.toBeNull();
  expect(c.canSubmit).toBe(false);
  await c.send();
  expect(transport.submitPlan).not.toHaveBeenCalled();
});

it('gives the copies back when a raised listing is put back', async () => {
  // Owns 3, 2 listed, the session offers 1. The listing goes to 3 on the
  // website, then back to 2: the planned 3 copies can go out again.
  const fetchOrders = vi.fn().mockResolvedValueOnce([order('primed_flow', 2)])
    .mockResolvedValueOnce([order('primed_flow', 3)]).mockResolvedValue([order('primed_flow', 2)]);
  const { c } = setup([offer('primed_flow', 1, { primed_flow: 1 })], { fetchOrders });
  await settle();
  expect(await c.refreshReviewOrders(false)).toBe(true);
  flushSync();
  expect(c.canSubmit).toBe(false);
  expect(await c.refreshReviewOrders(false)).toBe(true);
  flushSync();
  expect(c.plan[0]).toMatchObject({ quantity: 3, sellable: 3, listed: 2 });
  expect(c.plan[0].component_limits).toEqual({ primed_flow: 1 });
  expect(c.allocationProblem).toBeNull();
  expect(c.canSubmit).toBe(true);
});

it('names no left-out copies for a trim that still leaves the row over its copies', async () => {
  // Lots of 3, 5 copies in the session, 3 offered over 2 listed; the listing
  // is now 4. The 7 copies trimmed to 6 are still over 5, so nothing is trimmed.
  const { c } = setup([offer('arcane_energize', 3, { arcane_energize: 3 }, { per_trade: 3, bulk: true })],
    { fetchOrders: vi.fn().mockResolvedValue([order('arcane_energize', 4)]) },
    { desktopTradeSessionState: sessionState({ arcane_energize: 5 }, ['arcane_energize']) });
  await settle();
  expect(c.plan[0]).toMatchObject({ quantity: 7, sellable: 5, listed: 4, trimmed: null });
  expect(c.canSubmit).toBe(false);
});

it('does not count the copies of a listing raised before the first orders read twice', async () => {
  const { c } = setup([offer('primed_flow', 1, { primed_flow: 1 })], { fetchOrders: vi.fn().mockResolvedValue([order('primed_flow', 3)]) });
  await settle();
  expect(c.plan[0]).toMatchObject({ quantity: 4, sellable: 3, listed: 3 });
  expect(c.plan[0].component_limits).toEqual({ primed_flow: 0 });
  expect(c.allocationProblem).not.toBeNull();
  expect(c.canSubmit).toBe(false);
  // Repricing the listing at its own quantity still goes out.
  c.plan[0].quantity = 3;
  flushSync();
  expect(c.canSubmit).toBe(true);
});
