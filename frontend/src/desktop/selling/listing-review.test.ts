import { afterEach, expect, it, vi } from 'vitest';
import { ordersRead } from '../../dev/testing/own-orders';
import { flushSync } from 'svelte';
import { controllerTestRoot } from '../../dev/testing/controller-test-root.svelte';
import { createListingReview, reviewRow, sessionReviewRows, sessionTradeLine } from './listing-review.svelte';
import { selectSession, type SessionCandidate, type SessionRequest, type SessionRow } from '../../domain/trade-session';
import { computeResults } from '../../domain/filter-engine';
import type { ScoredInventoryFact } from '../../contracts/generated/domain';
import { ListingController } from './controller.svelte';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { DesktopServices } from '../../contracts/services';
import type { ListingCandidate } from '../../contracts/listing';
import type { OwnOrder, OwnOrders } from '../../contracts/generated/desktop';
import type { Market, OwnedRecord, TradeSessionState, PlanResponse, SessionConstraint } from '../../contracts/data';
import clearing from '../../../../tests/fixtures/sell-priority/clearing.json';

function deferred<T>() {
  let resolve!: (value: T) => void;
  return { promise: new Promise<T>(yes => { resolve = yes; }), resolve };
}
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const rows: ListingCandidate[] = [{ slug: 'primed_flow', name: 'Primed Flow', owned: 3, sellable: 3, low_sell: 20, avg_price: 20, clearing_price: 20, inventory_snapshot_id: 1 }];
const sessionRows: ListingCandidate[] = rows.map(row => ({ ...row, session: { snapshot_id: 1, utc_day: 20728, budget: 3 } }));
const state: TradeSessionState = { allowance: { remaining: 3, snapshot_id: 1, utc_day: 20728 }, copies: {}, orders_read: true, listings: 0, bulk_slugs: [] } as unknown as TradeSessionState;
const cleanups: (() => void)[] = [];
afterEach(() => { for (const stop of cleanups.splice(0)) stop(); });

function setup(candidates: ListingCandidate[], port: Partial<DesktopCapabilities> = {}, services: Partial<DesktopServices> = {}, sessionRequest: SessionRequest | null = null) {
  const listing = new ListingController({ getPendingPlan: vi.fn(), resumePendingPlan: vi.fn(), discardPendingPlan: vi.fn(), status: vi.fn(), logout: vi.fn() }, () => {});
  listing.listingOpen = true;
  listing.reviewRowsOverride = candidates;
  listing.reviewSessionRequest = sessionRequest;
  const transport = { fetchOrders: vi.fn().mockResolvedValue(ordersRead([])), submitPlan: vi.fn().mockResolvedValue({ results: [] }), ...port } as DesktopCapabilities;
  let controller!: ReturnType<typeof createListingReview>;
  const stop = controllerTestRoot(() => {
    controller = createListingReview({
      transport, get open() { return listing.listingOpen; }, set open(value) { listing.listingOpen = value; },
      get rows() { return listing.reviewRowsOverride ?? []; }, get sessionEpoch() { return listing.sessionEpoch; }, sendThrough: send => send(),
      get sessionRequest() { return listing.reviewSessionRequest; },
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
  await settle();
  expect(desktopTradeSessionState).toHaveBeenCalledTimes(1);
  listing.listingOpen = false;
  flushSync();
  listing.listingOpen = true;
  flushSync();
  await settle();
  expect(c.ordersReady).toBe(true);
  old.resolve({ ...state, allowance: { ...state.allowance, remaining: 0 } });
  await settle();
  expect(c.sessionRemaining).toBe(3);
  expect(c.plan[0].sellable).toBe(3);
});

it('ignores an old orders response and keeps the reopened review busy until its own response', async () => {
  const old = deferred<OwnOrders>();
  const latest = deferred<OwnOrders>();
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
  old.resolve(ordersRead([]));
  await settle();
  expect(c.ordersReady).toBe(false);
  expect(c.ordersBusy).toBe(true);
  latest.resolve(ordersRead([]));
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

it('starts the rows the Advice column says to wait on left out of a batch, but not one listed alone', () => {
  const held = { ...rows[0], slug: 'ash_prime_set', key: 'ash_prime_set', name: 'Ash Prime Set', row_advice: { act: 'wait' as const, basis: 'calendar' as const, overruled: false } };
  // A dip's Wait holds a row back like the calendar's; a reprint note does not.
  const dip = { ...rows[0], slug: 'dip', key: 'dip', row_advice: { act: 'wait' as const, basis: 'price' as const, overruled: false } };
  const reprint = { ...rows[0], slug: 'reprint', key: 'reprint', row_advice: { act: null, basis: 'calendar' as const, overruled: false } };
  expect(setup([dip, reprint]).c.plan.map(r => [r.slug, r.include, r.held])).toEqual([['dip', false, true], ['reprint', true, false]]);
  const { c } = setup([rows[0], held]);
  expect(c.plan.map(r => [r.slug, r.include, r.held])).toEqual([['primed_flow', true, false], ['ash_prime_set', false, true]]);
  expect(c.selectedCount).toBe(1);
  // Set picks' "List anyway" chose these rows over the advice.
  expect(setup([rows[0], held].map(r => ({ ...r, chosen: true }))).c.plan.map(r => r.include)).toEqual([true, true]);
  const alone = setup([held]).c;
  expect(alone.plan[0]).toMatchObject({ include: true, held: true });
});

// The wrong-item check compares with the price the row was suggested at, so
// one fantasy ask cannot refuse the suggestion, and a typing mistake far under
// it is refused even when a 1p troll is the lowest ask.
it.each(clearing.cases.map(c => [c.name, c] as const))('sends its own suggestion and refuses a price far under it: %s', async (_, c) => {
  const row = { ...rows[0], low_sell: c.low_sell, avg_price: c.avg, clearing_price: c.clearing };
  const { c: review, transport } = setup([row]);
  expect(review.plan[0].platinum).toBe(Math.max(5, Math.ceil(c.clearing)));
  expect(review.review.problems).toEqual([]);
  const third = Math.ceil(Math.ceil(c.clearing) / 3);
  if (third > 5) {
    review.plan[0].platinum = third - 1;
    flushSync();
    expect(review.review.problems).toEqual(['under-reference']);
    review.plan[0].platinum = third;
    flushSync();
    expect(review.review.problems).toEqual([]);
  }
  await review.send();
  // Native reads the reference as whole platinum.
  expect(vi.mocked(transport.submitPlan).mock.calls[0]![0][0]).toMatchObject({ reference_low_sell: Math.ceil(c.clearing) });
});

// Warm Coat on 22 December: it had sold near 45p, but its five cheapest
// sellers average 5.2p, so 5p is the market and not a wrong item.
it('lets a price through that matches a book far under the clearing price', async () => {
  const { c: review, transport } = setup([{ ...rows[0], low_sell: 5, low5_avg: 5.2, sells: 7, avg_price: 45, clearing_price: 45 }]);
  review.plan[0].platinum = 5;
  flushSync();
  expect(review.review.problems).toEqual([]);
  await review.send();
  expect(vi.mocked(transport.submitPlan).mock.calls[0]![0][0]).toMatchObject({ platinum: 5, reference_low_sell: 6 });
});

// One player can make a book of one: its 1p ask is the whole five-ask average.
it('keeps the clearing price as the check when the book is thin or uncounted', () => {
  for (const sells of [1, 2, undefined]) {
    const { c: review } = setup([{ ...rows[0], low_sell: 1, low5_avg: 1, sells, avg_price: 100, clearing_price: 100 }]);
    review.plan[0].platinum = 10;
    flushSync();
    expect(review.review.problems).toEqual(['under-reference']);
  }
});

it('counts a ranked row by its own rank, beside a deep unranked book', () => {
  const tier = { avg: 100, low_sell: 1, low5_avg: 1, vol: 20, sells: 2, median_now: 100, median_90d: 100 };
  const market = { items: { arcane: { ...tier, avg: 5, low_sell: 5, low5_avg: 5, sells: 40, median_now: 5, median_90d: 5, max_rank: 5, ranked: { rank: 5, ...tier } } } } as unknown as Market;
  const owned = new Map<string, OwnedRecord>([['arcane|r5', { slug: 'arcane', name: 'Arcane', type: 'Arcanes', count: 1, kept_lvl: 5, leveled: 0, subtype: null, rank: 5 } as OwnedRecord]]);
  const facts = new Map([['arcane|r5', { key: 'arcane|r5', sellable: 1, clearing_price: 100, sell_score: 50, patience: false, ducats: null, plat_per_100d: null,
    potential_plat: 100, raw_value: 1, medians_7d: [], median_90d: 100, delta_90d_pct: null, timing: 'neutral',
    demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null } } as ScoredInventoryFact]]);
  const [row] = computeResults(owned, market, { minPrice: 0, minOwned: 1, typeFilter: 'all', hideAtLvl: 11, activeTags: new Set(),
    vaultOnly: false, ducatsOnly: false, minVol: 0, minMedian: 0, typesAny: [], sparesOnly: false, adviceOnly: false }, facts);
  expect(row).toMatchObject({ rank: 5, low5_avg: 1, sells: 2 });
  const { c: review } = setup([row!]);
  review.plan[0].platinum = 10;
  flushSync();
  expect(review.review.problems).toEqual(['under-reference']);
});

// Athodai Receiver on 22 December: 21 sales averaging 19.8p, cheapest seller
// 50p, 30p suggested. "Far off the average" argued for asking less.
it('says when the suggestion is well under the cheapest seller, and still sends it', () => {
  const row = { ...rows[0], low_sell: 50, avg_price: 19.8, volume_48h: 21, clearing_price: 29.7 };
  const { c: review } = setup([row]);
  expect(review.plan[0].platinum).toBe(30);
  expect(review.cautionText(0)).toBe('Your price (30p) is well under the lowest ask (50p), while the item sold for 19.8p on average in the last 48h: you may be able to ask for more.');
  const text = (over: Partial<ListingCandidate>) => setup([{ ...row, ...over }]).c.cautionText(0);
  expect(text({ volume_48h: 0 })).toBe('Your price (30p) is well under the lowest ask (50p), while its 90-day median sale is 19.8p: you may be able to ask for more.');
  expect(text({ avg_price: 0 })).toBe('Your price (30p) is well under the lowest ask (50p): you may be able to ask for more.');
  expect(review.review.problems).toEqual([]);
  review.plan[0].include = false;
  flushSync();
  expect(review.cautionText(0)).toBeNull();
});

it('compares a Trade Session row with its cheapest seller, not with its own price', () => {
  const [row] = sessionReviewRows([{ slug: 'x', platinum: 30, quantity: 1, market: { avg: 19.8, vol: 21, low_sell: 50, low5_avg: 52, sells: 6 } } as unknown as SessionRow],
    { snapshotId: 1, session: {} as SessionConstraint });
  expect(row).toMatchObject({ clearing_price: 30, low_sell: 50, low5_avg: 52, sells: 6 });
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

// A send replaces an order's quantity, so the planner starts each row from the
// copies its own listing holds and adds free ones on top. Rows are shaped as
// it makes them: `listed` is that listing, `sellable` the free copies, and the
// limits each part's free copies.
const session = { snapshot_id: 1, utc_day: 20728, budget: 3 };
const order = (slug: string, quantity: number, per_trade = 1): OwnOrder => ({ id: `o-${slug}`, item_id: slug, slug, name: slug, side: 'sell', platinum: 25 * per_trade, quantity, per_trade, visible: true, rank: null, subtype: null });
const offer = (slug: string, quantity: number, limits: Record<string, number>, extra: Partial<ListingCandidate> = {}): ListingCandidate => ({
  slug, name: slug, owned: quantity, sellable: quantity, low_sell: 20, clearing_price: 20, avg_price: 20, inventory_snapshot_id: 1, proposed_quantity: quantity, per_trade: 1, session, component_limits: limits, ...extra,
});
const copies = (free: number | null, listed: number | null, estimated: number) => ({ free, listed, estimated, listed_per_trade: listed ? 1 : null,
  holds: listed == null ? null : estimated, hidden: false, cap: free == null || listed == null ? estimated : free + listed });
const sessionState = (items: Record<string, ReturnType<typeof copies>>, extra: Partial<TradeSessionState> = {}) =>
  ({ ...state, allowance: { ...state.allowance, remaining: 24 }, copies: items, listings: 1, ...extra }) as TradeSessionState;

it('sends a Trade Session row with the copies already on its order', async () => {
  // Owns 3, 2 listed: the plan relists the 2 and adds the 1 left.
  const { c, transport } = setup([offer('primed_flow', 3, { primed_flow: 1 }, { sellable: 1, listed: 2, listed_per_trade: 1 })], { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order('primed_flow', 2)])) });
  await settle();
  expect(c.ordersReady).toBe(true);
  expect(c.plan[0]).toMatchObject({ quantity: 3, sellable: 3, listed: 2 });
  expect(c.allocationProblem).toBeNull();
  // Only the copy the session adds is a new trade and counts in the total.
  expect(c.estimatedTrades).toBe(1);
  expect(c.review.listed_trades).toBe(2);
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

it('pools the copies of a live set order and a live part order with the free parts', async () => {
  // The set takes 2 of part a. 8 of a and 2 of b; one set listed (2 a, 1 b)
  // and 2 of a listed on their own leave a 4 and b 1 free. The plan adds a
  // set and 2 a to the listings.
  const rows = [
    offer('x_set', 2, { a: 4, b: 1 }, { components: { a: 2, b: 1 }, sellable: 1, listed: 1, listed_per_trade: 1 }),
    offer('a', 4, { a: 4 }, { sellable: 2, listed: 2, listed_per_trade: 1 }),
  ];
  const { c, transport } = setup(rows, { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order('x_set', 1), order('a', 2)])) });
  await settle();
  expect(c.plan.map(row => [row.quantity, row.listed])).toEqual([[2, 1], [4, 2]]);
  expect(c.allocationProblem).toBeNull();
  expect(c.estimatedTrades).toBe(3);
  // One more set would take a b nothing holds.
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

// Two items the native planner plans, one with a live listing of 2.
const market = { avg: 20, low_sell: 20, median_now: 20, median_90d: 20, vol: 300, top_buy: 0 } as SessionCandidate['market'];
const candidate = (slug: string, owned: number, sellable: number, listed: number): SessionCandidate => ({
  key: slug, slug, name: slug, owned, sellable, leveled: 0, type: 'Mod', hold: false, bulk: false, supported: true, market, listed, listed_per_trade: listed ? 1 : 0, holds: owned,
});
const planned = (request: SessionRequest) => sessionReviewRows(selectSession(request).rows, { snapshotId: 1, session: { ...session, budget: request.budget } });

it('words the batch\'s trades as the pane words its plan', async () => {
  const request: SessionRequest = { candidates: [candidate('a', 4, 2, 2), candidate('b', 3, 3, 0)], mode: 'per-trade', budget: 8, target: null, remaining: 24, listings: 1 };
  const plan = selectSession(request);
  expect(plan.listed_trades).toBeGreaterThan(0);
  const { c } = setup(planned(request), { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order('a', 2)])) },
    { desktopTradeSessionState: vi.fn().mockResolvedValue(sessionState({ a: copies(2, 2, 4), b: copies(3, 0, 3) })) }, request);
  await settle();
  expect(c.planNote).toBeNull();
  expect(c.tradeLine).toBe(sessionTradeLine(plan.trades, plan.listed_trades, 24));
  expect(c.tradeLine).toBe(`${plan.trades} new trades · ${plan.listed_trades} for copies already listed · 24 left today`);
});

it('plans again when a listing changed under the batch, keeps what was typed on the rest, and sends only on the next click', async () => {
  const request: SessionRequest = { candidates: [candidate('a', 4, 2, 2), candidate('b', 3, 3, 0)], mode: 'per-trade', budget: 8, target: null, remaining: 24, listings: 1 };
  // The listing goes from 2 to 3 on the website before Send.
  const fetchOrders = vi.fn().mockResolvedValueOnce(ordersRead([order('a', 2)])).mockResolvedValue(ordersRead([order('a', 3)]));
  const desktopTradeSessionState = vi.fn().mockResolvedValueOnce(sessionState({ a: copies(2, 2, 4), b: copies(3, 0, 3) }))
    .mockResolvedValue(sessionState({ a: copies(1, 3, 4), b: copies(3, 0, 3) }));
  const { c, transport } = setup(planned(request), { fetchOrders }, { desktopTradeSessionState }, request);
  await settle();
  const b = () => c.plan.find((row) => row.key === 'b')!;
  const a = () => c.plan.find((row) => row.key === 'a')!;
  expect(a()).toMatchObject({ listed: 2 });
  b().platinum = 33;
  flushSync();
  await c.send();
  expect(transport.submitPlan).not.toHaveBeenCalled();
  expect(c.planNote).toBe('A listing changed - plan updated. Check the batch, then send.');
  expect(a()).toMatchObject({ listed: 3, sellable: 4 });
  expect(a().quantity).toBeGreaterThan(3);
  expect(b().platinum).toBe(33);
  expect(c.canSubmit).toBe(true);
  await c.send();
  expect(transport.submitPlan).toHaveBeenCalledWith(expect.arrayContaining([
    expect.objectContaining({ slug: 'a', quantity: a().quantity, reviewed_order: expect.objectContaining({ quantity: 3 }) }),
    expect.objectContaining({ slug: 'b', platinum: 33 }),
  ]));
});

it('plans a batch made while the orders were unread again once they are read', async () => {
  // Unread, the pane planned all 3 estimated copies with nothing listed; 2
  // turn out to be on a live listing, which the row then starts from.
  const request: SessionRequest = { candidates: [candidate('a', 3, 3, 0)], mode: 'per-trade', budget: 8, target: null, remaining: 24, listings: null };
  const { c } = setup(planned(request), { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order('a', 2)])) },
    { desktopTradeSessionState: vi.fn().mockResolvedValue(sessionState({ a: copies(1, 2, 3) })) }, request);
  await settle();
  expect(c.plan[0]).toMatchObject({ listed: 2, quantity: 3, sellable: 3 });
  // Nothing moved: the plan went on estimates until the orders were read.
  expect(c.planNote).toBe('Orders read - plan updated with your live listings.');
  expect(c.estimatedTrades).toBe(1);
  expect(c.review.listed_trades).toBe(2);
  expect(c.canSubmit).toBe(true);
});

it('plans again from the orders the review read when the copies were still counted without them', async () => {
  // The session's copies are still the estimate, but the review read a live
  // listing of 2: the row starts from it, never below it, and adds the one
  // new trade the budget allows.
  const request: SessionRequest = { candidates: [candidate('a', 3, 3, 0)], mode: 'per-trade', budget: 1, target: null, remaining: 24, listings: null };
  const { c } = setup(planned(request), { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order('a', 2)])) },
    { desktopTradeSessionState: vi.fn().mockResolvedValue(sessionState({ a: copies(null, null, 3) }, { orders_read: false, listings: null })) }, request);
  await settle();
  expect(c.plan[0]).toMatchObject({ listed: 2, quantity: 3, sellable: 3 });
  expect(c.review.problems).toEqual([]);
});

it('keeps a row the player left out unchecked when its listing changes and the batch is planned again', async () => {
  const request: SessionRequest = { candidates: [candidate('a', 4, 2, 2), candidate('b', 3, 3, 0)], mode: 'per-trade', budget: 8, target: null, remaining: 24, listings: 1 };
  const fetchOrders = vi.fn().mockResolvedValueOnce(ordersRead([order('a', 2)])).mockResolvedValue(ordersRead([order('a', 1)]));
  const desktopTradeSessionState = vi.fn().mockResolvedValueOnce(sessionState({ a: copies(2, 2, 4), b: copies(3, 0, 3) }))
    .mockResolvedValue(sessionState({ a: copies(2, 1, 4), b: copies(3, 0, 3) }));
  const { c, transport } = setup(planned(request), { fetchOrders }, { desktopTradeSessionState }, request);
  await settle();
  c.plan.find((row) => row.key === 'a')!.include = false;
  flushSync();
  await c.send();
  expect(transport.submitPlan).not.toHaveBeenCalled();
  expect(c.planNote).toBe('A listing changed - plan updated. Check the batch, then send.');
  expect(c.plan.find((row) => row.key === 'a')).toMatchObject({ listed: 1, include: false });
  await c.send();
  expect(transport.submitPlan).toHaveBeenCalledWith([expect.objectContaining({ slug: 'b' })]);
});

it('marks only the row whose copies were traded mid-review as over its copies', async () => {
  const request: SessionRequest = { candidates: [candidate('a', 4, 2, 2), candidate('b', 3, 3, 0)], mode: 'per-trade', budget: 8, target: null, remaining: 24, listings: 1 };
  const desktopTradeSessionState = vi.fn().mockResolvedValueOnce(sessionState({ a: copies(2, 2, 4), b: copies(3, 0, 3) }))
    .mockResolvedValue(sessionState({ a: copies(2, 2, 4), b: copies(1, 0, 1) }));
  const { c } = setup(planned(request), { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order('a', 2)])) }, { desktopTradeSessionState }, request);
  await settle();
  expect(c.canSubmit).toBe(true);
  const b = c.plan.findIndex((row) => row.key === 'b');
  // Two copies of b sell in game; the allowance changes and the review reads the session again.
  expect(await c.refreshSession()).toBe(true);
  flushSync();
  expect(c.plan[b].sellable).toBe(1);
  expect(c.review.row_problems[b]).toContain('over-sellable');
  expect(c.review.row_problems.filter((_, i) => i !== b).flat()).toEqual([]);
  c.plan[b].quantity = 1;
  flushSync();
  expect(c.canSubmit).toBe(true);
});

it('leaves out a row whose own listing sold under it, with one fix, and keeps the rest sendable', async () => {
  // a is listed x2 and holds 4; two copies sell in game from that listing and
  // the order stays at 2, so the account can now list only 1 of it.
  const request: SessionRequest = { candidates: [candidate('a', 4, 2, 2), candidate('b', 3, 3, 0)], mode: 'per-trade', budget: 8, target: null, remaining: 24, listings: 1 };
  const desktopTradeSessionState = vi.fn().mockResolvedValueOnce(sessionState({ a: copies(2, 2, 4), b: copies(3, 0, 3) }))
    .mockResolvedValue(sessionState({ a: { ...copies(0, 2, 2), holds: 1, cap: 1 }, b: copies(3, 0, 3) }));
  const { c } = setup(planned(request), { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order('a', 2)])) }, { desktopTradeSessionState }, request);
  await settle();
  expect(await c.refreshSession()).toBe(true);
  flushSync();
  const a = c.plan.find((row) => row.key === 'a')!;
  expect(a).toMatchObject({ include: false, over_listed: 1 });
  expect(c.review.problems).toEqual([]);
  expect(c.canSubmit).toBe(true);
});

// A send replaces the listing it finds, so it must know them all.
it('sends nothing while one of the account\'s listings cannot be read', async () => {
  const { c, transport } = setup([offer('primed_flow', 3, { primed_flow: 1 }, { sellable: 1, listed: 2, listed_per_trade: 1 })],
    { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order('primed_flow', 2)], [{ id: 'odd', slug: null, name: null }])) });
  await settle();
  expect(c.networkError).toContain("can't read 1 of your listings");
  expect(c.ordersReady).toBe(false);
  expect(transport.submitPlan).not.toHaveBeenCalled();
});

it('relists a mod sold as its regular card, never its Atragraph one', async () => {
  const listing = (subtype: string, quantity: number): OwnOrder => ({ ...order('vitality', quantity), id: `o-${subtype}`, rank: 0, subtype });
  const { c, transport } = setup([offer('vitality', 3, { vitality: 1 }, { sellable: 1, listed: 2, listed_per_trade: 1 })],
    { fetchOrders: vi.fn().mockResolvedValue(ordersRead([listing('atragraph', 1), listing('regular', 2)])) });
  await settle();
  expect(c.canSubmit).toBe(true);
  await c.send();
  expect(transport.submitPlan).toHaveBeenCalledWith([expect.objectContaining({
    slug: 'vitality', quantity: 3, reviewed_order: expect.objectContaining({ state: 'existing', id: 'o-regular', quantity: 2 }),
  })]);
});
