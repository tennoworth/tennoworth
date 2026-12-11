import { afterEach, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { controllerTestRoot, reactiveBox } from '../../dev/testing/controller-test-root.svelte';
import { createOrdersController } from './controller.svelte';
import { DesktopCmdError } from '../../contracts/errors';
import type { DesktopCapabilities } from '../../contracts/desktop';
import { ALLOWANCE_CHANGED_EVENT, RECORDING_CHANGED_EVENT, type OwnOrder, type ScanTrades } from '../../contracts/generated/desktop';
import type { Market } from '../../contracts/data';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  return { promise: new Promise<T>((yes, no) => { resolve = yes; reject = no; }), resolve, reject };
}
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const order: OwnOrder = { id: 'one', item_id: 'one', slug: 'primed_flow', name: 'Primed Flow', platinum: 20, quantity: 1, visible: true, rank: 0, side: 'sell', per_trade: null, subtype: null };
const cleanups: (() => void)[] = [];
afterEach(() => { for (const stop of cleanups.splice(0)) stop(); });

function setup(port: Partial<DesktopCapabilities>) {
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({ transport: { fetchOrders: vi.fn().mockResolvedValue([order]), ...port } as DesktopCapabilities }, {
      desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopScanTrades: vi.fn().mockResolvedValue(null),
    });
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  return controller;
}

it.each(['success', 'failure'] as const)('ignores a superseded orders %s while keeping the newest response', async outcome => {
  const old = deferred<OwnOrder[]>();
  const latest = deferred<OwnOrder[]>();
  const fetchOrders = vi.fn().mockReturnValueOnce(old.promise).mockReturnValueOnce(latest.promise);
  const c = setup({ fetchOrders });
  expect(c.phase).toBe('loading');
  c.loadOrders();
  latest.resolve([{ ...order, id: 'new' }]);
  await settle();
  if (outcome === 'success') old.resolve([{ ...order, id: 'old' }]);
  else old.reject(new Error('old request failed'));
  await settle();
  expect(c.orders.map(row => row.id)).toEqual(['new']);
  expect(c.phase).toBe('done');
  expect(c.error).toBeNull();
});

it('holds a row busy through an IPC rejection and retains the confirmed value', async () => {
  const update = deferred<unknown>();
  const c = setup({ updateOrder: vi.fn(() => update.promise) });
  await settle();
  const toggle = c.toggleVisible(c.orders[0]);
  expect(c.busyIds.has('one')).toBe(true);
  update.reject(new Error('offline'));
  await toggle;
  expect(c.busyIds.has('one')).toBe(false);
  expect(c.orders[0].visible).toBe(true);
  expect(c.toasts).toEqual([expect.objectContaining({ kind: 'error', text: "Couldn't toggle: offline" })]);
});

it('holds bulk visibility busy and refuses an overlapping action', async () => {
  const update = deferred<{ results: [] }>();
  const bulkVisibility = vi.fn(() => update.promise);
  const c = setup({ bulkVisibility });
  await settle();
  const first = c.bulkSetVisible(false);
  expect(c.bulkBusy).toBe(true);
  const duplicate = c.bulkSetVisible(false);
  expect(bulkVisibility).toHaveBeenCalledTimes(1);
  update.resolve({ results: [] });
  await Promise.all([first, duplicate]);
  expect(c.bulkBusy).toBe(false);
  expect(c.orders[0].visible).toBe(true);
});

it('refreshes when the orders view comes back on screen, and only then', async () => {
  const fetchOrders = vi.fn().mockResolvedValue([order]);
  const active = reactiveBox(true);
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({ transport: { fetchOrders } as unknown as DesktopCapabilities, get active() { return active.value; } }, {
      desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopScanTrades: vi.fn().mockResolvedValue(null),
    });
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  await settle();
  expect(fetchOrders).toHaveBeenCalledTimes(1);
  active.value = false;
  flushSync();
  expect(fetchOrders).toHaveBeenCalledTimes(1);
  active.value = true;
  flushSync();
  expect(fetchOrders).toHaveBeenCalledTimes(2);
  // The rows already on screen stay while the refresh runs.
  expect(controller.orders.map((row) => row.id)).toEqual(['one']);
});

it('does not ask for sign-in from the hidden orders view after a logout elsewhere', async () => {
  const active = reactiveBox(true);
  const epoch = reactiveBox(0);
  const auth = vi.fn();
  const fetchOrders = vi.fn().mockResolvedValueOnce([order]).mockRejectedValue(new DesktopCmdError('needs_login', 'Login required'));
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({ transport: { fetchOrders } as unknown as DesktopCapabilities, onauthrequired: auth, get active() { return active.value; }, get sessionEpoch() { return epoch.value; } }, {
      desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopScanTrades: vi.fn().mockResolvedValue(null),
    });
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  await settle();
  active.value = false;
  flushSync();
  // Logging out from Settings bumps the session epoch.
  epoch.value += 1;
  flushSync();
  await settle();
  expect(auth).not.toHaveBeenCalled();
  expect(fetchOrders).toHaveBeenCalledTimes(1);
  // The old session's rows are gone, and returning asks then.
  expect(controller.orders).toEqual([]);
  active.value = true;
  flushSync();
  await settle();
  expect(auth).toHaveBeenCalledWith('needs_login');
});

it.each([false, true])('never shows the previous account a live quote after a session change (in flight: %s)', async inFlight => {
  const epoch = reactiveBox(0);
  const active = reactiveBox(true);
  let account = 'account-a';
  const oldQuote = deferred<unknown[]>();
  const quote = { slug: 'primed_flow', rank: 0, low_sell: 99, top_buy: 15, sells: [99], buys: [15], own_ask: 20 };
  const desktopLiveTopPrices = vi.fn(() => inFlight ? oldQuote.promise : Promise.resolve([quote]));
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({
      transport: { fetchOrders: async () => [{ ...order, id: account }] } as unknown as DesktopCapabilities,
      get active() { return active.value; },
      get sessionEpoch() { return epoch.value; },
    }, { desktopLiveTopPrices, listenForTauriEvent: vi.fn(() => () => {}), desktopScanTrades: vi.fn().mockResolvedValue(null) } as never);
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  await settle();
  const check = controller.checkLive();
  if (!inFlight) await check;
  active.value = false; flushSync(); await settle();
  epoch.value += 1; flushSync(); await settle();
  account = 'account-b';
  epoch.value += 1; active.value = true; flushSync(); await settle();
  if (inFlight) { oldQuote.resolve([quote]); await check; await settle(); }
  expect(controller.orders.map(row => row.id)).toEqual(['account-b']);
  expect(controller.liveForOrder(controller.orders[0])).toBeNull();
  expect(controller.liveTop.quotes.size).toBe(0);
  expect(desktopLiveTopPrices).toHaveBeenCalledTimes(1);
});

it.each([
  [null, 4, false],
  [null, 5, true],
  [3, 14, false],
  [3, 15, true],
])('refuses a price edit below the per-unit floor (lot %s, %sp)', async (perTrade, price, sent) => {
  const updateOrder = vi.fn().mockResolvedValue({ status: 'ok' });
  const c = setup({ fetchOrders: vi.fn().mockResolvedValue([{ ...order, per_trade: perTrade }]), updateOrder });
  await settle();
  c.startEdit(c.orders[0]);
  c.editValue = price;
  await c.saveEdit(c.orders[0]);
  expect(updateOrder).toHaveBeenCalledTimes(sent ? 1 : 0);
  if (!sent) expect(c.toasts).toEqual([expect.objectContaining({ kind: 'error', text: expect.stringContaining('minimum for this lot') })]);
});

function priced(orders: OwnOrder[], quotes: unknown[], market: unknown, rule = { basis: 'low5-avg' as const, offset: 0 }) {
  const updateOrder = vi.fn().mockResolvedValue({ status: 'ok' });
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({
      transport: { fetchOrders: vi.fn().mockResolvedValue(orders), updateOrder } as unknown as DesktopCapabilities,
      market: market as never,
      healthPrefs: { rule, tolerance: 0, muted: [] },
    }, { desktopLiveTopPrices: vi.fn().mockResolvedValue(quotes), listenForTauriEvent: vi.fn(() => () => {}), desktopScanTrades: vi.fn().mockResolvedValue(null) } as never);
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  return { controller, updateOrder };
}

it('reprices to a whole-platinum target and the flag clears', async () => {
  const market = { items: { primed_flow: { price_basis: 'unit', low5_avg: 15.4, avg: 16, low_sell: 15, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 0 } } };
  const quote = { slug: 'primed_flow', rank: 0, low_sell: 15, top_buy: null, sells: [15, 16], buys: [] };
  const { controller: c, updateOrder } = priced([{ ...order, platinum: 18 }], [quote], market);
  await settle();
  await c.checkLive();
  flushSync();
  expect(c.health).toEqual([expect.objectContaining({ kind: 'overpriced', suggestedLot: 16 })]);
  await c.applyFix(c.health[0]);
  flushSync();
  expect(updateOrder).toHaveBeenCalledWith('one', { platinum: 16 });
  expect(c.health).toEqual([]);
});

it('judges a ranked listing by its own tier, before and after a live check', async () => {
  const market = { items: { arcane_momentum: { price_basis: 'unit', low5_avg: 3.2, avg: 3, low_sell: 1, top_buy: 0, vol: 6, ratio: 1, buys: 0, sells: 0, median_90d: 2, median_now: 2 } } };
  const momentum: OwnOrder = { ...order, id: 'momentum', slug: 'arcane_momentum', name: 'Arcane Momentum', platinum: 21, rank: 5 };
  const quote = { slug: 'arcane_momentum', rank: 5, low_sell: 20, top_buy: null, sells: [20, 22, 24], buys: [] };
  const { controller: c } = priced([momentum], [quote], market);
  await settle();
  expect(c.drifted).toEqual([]);
  await c.checkLive();
  flushSync();
  expect(c.health).toEqual([]);
});

it('prices a maxed listing from the snapshot max-rank tier, and no other rank', async () => {
  const ranked = { rank: 5, avg: 25, low_sell: 24, low5_avg: 26, low20_avg: 28, top_buy: 15, vol: 12, buys: 3, sells: 9, median_now: 25, median_90d: 25 };
  const market = { items: { arcane_momentum: { price_basis: 'unit', low5_avg: 3.2, avg: 3, low_sell: 1, top_buy: 0, vol: 6, ratio: 1, buys: 0, sells: 0, median_90d: 2, median_now: 2, ranked } } };
  const maxed: OwnOrder = { ...order, id: 'maxed', slug: 'arcane_momentum', name: 'Arcane Momentum', platinum: 18, rank: 5 };
  const partial: OwnOrder = { ...maxed, id: 'partial', platinum: 11, rank: 3 };
  const quotes = [
    { slug: 'arcane_momentum', rank: 5, low_sell: 20, top_buy: null, sells: [20, 22, 24], buys: [] },
    { slug: 'arcane_momentum', rank: 3, low_sell: 10, top_buy: null, sells: [10, 11, 12], buys: [] },
  ];
  const { controller: c } = priced([maxed, partial], quotes, market);
  await settle();
  expect(c.drifted.map((row) => row.id)).toEqual(['maxed']);
  await c.checkLive();
  flushSync();
  expect(c.health).toEqual([expect.objectContaining({ id: 'maxed', kind: 'underpriced', suggestedLot: 26 })]);
});

it('leaves raising an underpriced listing out of Fix all prices', async () => {
  const market = { items: { primed_flow: { price_basis: 'unit', low5_avg: 25, avg: 25, low_sell: 25, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 0 } } };
  const quote = { slug: 'primed_flow', rank: 0, low_sell: 25, top_buy: null, sells: [25], buys: [] };
  const { controller: c, updateOrder } = priced([{ ...order, platinum: 10 }], [quote], market);
  await settle();
  await c.checkLive();
  flushSync();
  expect(c.health).toEqual([expect.objectContaining({ kind: 'underpriced', suggestedLot: 25 })]);
  await c.fixAllPrices();
  expect(updateOrder).not.toHaveBeenCalled();
  await c.applyFix(c.health[0]);
  expect(updateOrder).toHaveBeenCalledWith('one', { platinum: 25 });
});

// Own 3, keep 2, listed 3: the scan holds the copies, so nothing says "more
// than owned", but the listing sells the two kept. Native holdings say how
// many fit (KeptListing.fits); My orders offers to lower it to that.
it.each([[1, true], [0, false]])('flags a listing that sells kept copies (fits %s)', async (fits, fixable) => {
  const barrel: OwnOrder = { ...order, id: 'barrel', slug: 'barrel', name: 'Barrel', item_id: 'barrel', quantity: 3, rank: null };
  const updateOrder = vi.fn().mockResolvedValue({ status: 'ok' });
  // Native may keep more than suggested, so the orders are read back.
  const fetchOrders = vi.fn().mockResolvedValueOnce([barrel]).mockResolvedValue([{ ...barrel, quantity: 2 }]);
  const onchanged = vi.fn();
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({
      transport: { fetchOrders, updateOrder } as unknown as DesktopCapabilities,
      kept: [{ slug: 'barrel', subtype: null, listed: 3, fits, overlisted: false }],
      onchanged,
    }, { desktopLiveTopPrices: vi.fn().mockResolvedValue([{ slug: 'barrel', rank: 0, low_sell: 20, top_buy: null, sells: [20], buys: [] }]), listenForTauriEvent: vi.fn(() => () => {}), desktopScanTrades: vi.fn().mockResolvedValue(null) } as never);
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  await settle();
  await controller.checkLive();
  flushSync();
  expect(controller.health).toEqual([expect.objectContaining({ kind: 'kept-qty', current: 3, suggested: fits })]);
  expect(controller.healthSummary.keptQty).toBe(1);
  expect(controller.healthWhy(controller.health[0]!)).toBe(`Listed ×3, but your keep rules leave ${fits ? '1 copy' : 'no copy'} of it to sell. Lower the listing or keep fewer.`);
  expect(controller.canFix(controller.health[0]!)).toBe(fixable);
  expect(onchanged).toHaveBeenCalledTimes(1);
  controller.armOrFix(controller.health[0]!);
  await settle();
  // The fix asks native to recompute against the current orders.
  expect(updateOrder.mock.calls).toEqual(fixable ? [['barrel', { quantity: 1 }, { kept: true }]] : []);
  if (fixable) {
    expect(controller.orders[0]!.quantity).toBe(2);
    expect(controller.toasts.at(-1)).toEqual(expect.objectContaining({ text: 'Barrel quantity set to 2.' }));
    // The holdings are asked again after the fix and the read-back.
    expect(onchanged.mock.calls.length).toBeGreaterThanOrEqual(3);
  }
});

// A listing with a rank, 0 included, gets no kept verdict: the scan misses
// rank-0 copies kept in Upgrades (5 Serration counted as 2, keep 1, x2).
// Listings that together list more than owned (a set and one of its parts)
// are flagged with no one-click cut: which to lower is the player's call.
it.each([
  ['a rank-0 listing', 0, false, []],
  ['an over-listed listing', null, true, ['over-listed']],
] as const)('judges %s by native holdings', async (_, rank, overlisted, kinds) => {
  const listingOf: OwnOrder = { ...order, id: 'barrel', slug: 'barrel', name: 'Barrel', item_id: 'barrel', quantity: 2, rank };
  const updateOrder = vi.fn().mockResolvedValue({ status: 'ok' });
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({
      transport: { fetchOrders: vi.fn().mockResolvedValue([listingOf]), updateOrder } as unknown as DesktopCapabilities,
      kept: [{ slug: 'barrel', subtype: null, listed: 2, fits: overlisted ? 0 : 1, overlisted }],
    }, { desktopLiveTopPrices: vi.fn().mockResolvedValue([{ slug: 'barrel', rank: rank ?? 0, low_sell: 20, top_buy: null, sells: [20], buys: [] }]), listenForTauriEvent: vi.fn(() => () => {}), desktopScanTrades: vi.fn().mockResolvedValue(null) } as never);
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  await settle();
  await controller.checkLive();
  flushSync();
  expect(controller.health.map((h) => h.kind)).toEqual(kinds);
  for (const h of controller.health) {
    expect(controller.canFix(h)).toBe(false);
    expect(controller.healthWhy(h)).toBe('Listed ×2, but your other listings take the same copies: beside them this one can hold no copy. Lower this listing or the other one, whichever you would rather sell.');
    controller.armOrFix(h);
  }
  await settle();
  expect(updateOrder).not.toHaveBeenCalled();
});

// A scan vouches for "not owned" and "more than owned" only while native says
// it holds. The game can end that with no inventory event (a log gap, an
// account switch, a recording pause, a return to the ship), so the panel asks
// again on those events and once more when the player acts.
const ghost: OwnOrder = { ...order, id: 'ghost', slug: 'nikana_prime_blade', name: 'Nikana Prime Blade', item_id: 'ghost', rank: null, quantity: 1 };
const extra: OwnOrder = { ...order, id: 'extra', slug: 'primed_flow', name: 'Primed Flow', item_id: 'extra', rank: null, quantity: 3 };
function judged(scanTrades: ReturnType<typeof vi.fn>, listed: OwnOrder[] = [ghost, extra]) {
  const handlers = new Map<string, () => void>();
  const transport = {
    fetchOrders: vi.fn().mockResolvedValue(listed),
    updateOrder: vi.fn().mockResolvedValue({ status: 'ok' }),
    deleteOrder: vi.fn().mockResolvedValue(undefined),
  };
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({
      transport: transport as unknown as DesktopCapabilities,
      market: { catalog: {}, items: { nikana_prime_blade: { tags: ['prime', 'component', 'weapon'] }, primed_flow: { tags: ['mod', 'legendary'] }, ayatan_anasa_sculpture: { tags: ['ayatan_sculpture'] } }, set_to_parts: {}, path_to_info: Object.fromEntries(['nikana_prime_blade', 'primed_flow', 'ayatan_anasa_sculpture'].map((slug) => [`/Lotus/${slug}`, { name: slug, slug, category: 'Misc' }])) } as unknown as Market,
      scan: { owned: { 'primed_flow|': 1 }, snapshotId: 1, failed: false, unresolved: 0 },
    }, {
      desktopLiveTopPrices: vi.fn(),
      listenForTauriEvent: vi.fn((event: string, fn: () => void) => { handlers.set(event, fn); return () => handlers.delete(event); }),
      desktopScanTrades: scanTrades,
    } as never);
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  return { controller, transport, handlers };
}
const holds = (): ScanTrades => ({ takenAt: Date.now() - 60_000, traded: [] });

it.each([ALLOWANCE_CHANGED_EVENT, RECORDING_CHANGED_EVENT])('asks again whether the scan holds on %s', async (event) => {
  const scanTrades = vi.fn().mockResolvedValue(holds());
  const { controller, handlers } = judged(scanTrades);
  flushSync();
  await settle();
  expect(controller.health.map((h) => h.kind).sort()).toEqual(['excess-qty', 'not-owned']);
  scanTrades.mockResolvedValue(null);
  handlers.get(event)!();
  await settle();
  expect(controller.health).toEqual([]);
});

it.each(['not-owned', 'excess-qty'] as const)('refuses a %s fix once native says the scan no longer holds', async (kind) => {
  const scanTrades = vi.fn().mockResolvedValue(holds());
  const { controller, transport } = judged(scanTrades);
  flushSync();
  await settle();
  const issue = controller.health.find((h) => h.kind === kind)!;
  // The inventory changed with no event the panel hears.
  scanTrades.mockResolvedValue(null);
  await controller.applyFix(issue);
  expect(transport.deleteOrder).not.toHaveBeenCalled();
  expect(transport.updateOrder).not.toHaveBeenCalled();
  expect(controller.health).toEqual([]);
  expect(controller.toasts.at(-1)).toEqual(expect.objectContaining({ kind: 'error' }));
});

it('applies a not-owned or excess fix while the scan still holds', async () => {
  const { controller, transport } = judged(vi.fn().mockResolvedValue(holds()));
  flushSync();
  await settle();
  await controller.applyFix(controller.health.find((h) => h.kind === 'not-owned')!);
  await controller.applyFix(controller.health.find((h) => h.kind === 'excess-qty')!);
  expect(transport.deleteOrder).toHaveBeenCalledWith('ghost');
  expect(transport.updateOrder).toHaveBeenCalledWith('extra', { quantity: 1 });
});

it('judges no listing the scan cannot see or that was created after it', async () => {
  const sculpture: OwnOrder = { ...ghost, id: 'sculpture', slug: 'ayatan_anasa_sculpture', item_id: 'sculpture' };
  const listedSince: OwnOrder = { ...ghost, id: 'since', created_at: Date.now() };
  const repriced: OwnOrder = { ...ghost, id: 'repriced', created_at: Date.now() - 3_600_000 };
  const { controller } = judged(vi.fn().mockResolvedValue(holds()), [sculpture, listedSince, repriced]);
  flushSync();
  await settle();
  expect(controller.health.map((h) => `${h.id}:${h.kind}`)).toEqual(['repriced:not-owned']);
});
