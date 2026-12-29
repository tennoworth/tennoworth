import { afterEach, expect, it, vi } from 'vitest';
import nativeCases from '../../../../tests/fixtures/order-verdict/cases.json';
import { ordersRead } from '../../dev/testing/own-orders';
import { flushSync } from 'svelte';
import { controllerTestRoot, reactiveBox } from '../../dev/testing/controller-test-root.svelte';
import { createOrdersController } from './controller.svelte';
import { DesktopCmdError } from '../../contracts/errors';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { PriceRule } from '../../domain/price-rule';
import type { HealthPrefs } from '../../domain/listing-health';
import { ALLOWANCE_CHANGED_EVENT, INVENTORY_CHANGED_EVENT, INVENTORY_SCANNED_EVENT, RECORDING_CHANGED_EVENT, TRADE_DETECTED_EVENT, type AccountOrders, type OrderQuantity, type OrderVerdicts, type OwnOrder, type OwnOrders, type UnreadOrder } from '../../contracts/generated/desktop';

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  return { promise: new Promise<T>((yes, no) => { resolve = yes; reject = no; }), resolve, reject };
}
const settle = () => new Promise(resolve => setTimeout(resolve, 0));
const order: OwnOrder = { id: 'one', item_id: 'one', slug: 'primed_flow', name: 'Primed Flow', platinum: 20, quantity: 1, visible: true, rank: 0, side: 'sell', per_trade: null, subtype: null };
const unchecked: OrderVerdicts = { evidence: { kind: 'none', gap: 'no_scan' }, orders: {}, checked: { count: 0, of: 0 }, watched_until: null };
const cleanups: (() => void)[] = [];
afterEach(() => { for (const stop of cleanups.splice(0)) stop(); });

function setup(port: Partial<DesktopCapabilities>) {
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({ transport: { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order])), ...port } as DesktopCapabilities }, {
      desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts: vi.fn().mockResolvedValue(unchecked),
    });
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  return controller;
}

it.each(['success', 'failure'] as const)('ignores a superseded orders %s while keeping the newest response', async outcome => {
  const old = deferred<OwnOrders>();
  const latest = deferred<OwnOrders>();
  const fetchOrders = vi.fn().mockReturnValueOnce(old.promise).mockReturnValueOnce(latest.promise);
  const c = setup({ fetchOrders });
  expect(c.phase).toBe('loading');
  c.loadOrders();
  latest.resolve(ordersRead([{ ...order, id: 'new' }]));
  await settle();
  if (outcome === 'success') old.resolve(ordersRead([{ ...order, id: 'old' }]));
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
  const fetchOrders = vi.fn().mockResolvedValue(ordersRead([order]));
  const active = reactiveBox(true);
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({ transport: { fetchOrders } as unknown as DesktopCapabilities, get active() { return active.value; } }, {
      desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts: vi.fn().mockResolvedValue(unchecked),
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
  const fetchOrders = vi.fn().mockResolvedValueOnce(ordersRead([order])).mockRejectedValue(new DesktopCmdError('needs_login', 'Login required'));
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({ transport: { fetchOrders } as unknown as DesktopCapabilities, onauthrequired: auth, get active() { return active.value; }, get sessionEpoch() { return epoch.value; }, get accountEpoch() { return epoch.value; } }, {
      desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts: vi.fn().mockResolvedValue(unchecked),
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
  // Native answers a locked session without asking the market.
  expect(fetchOrders).toHaveBeenCalledTimes(2);
  // The old session's rows are gone, and returning asks then.
  expect(controller.orders).toEqual([]);
  active.value = true;
  flushSync();
  await settle();
  expect(auth).toHaveBeenCalledWith('needs_login');
});

/** The orders controller off screen, as the shell keeps it from the start. */
function offScreen(port: Record<string, unknown>, orders: Record<string, OrderQuantity> = {}) {
  const active = reactiveBox(false);
  const epoch = reactiveBox(0);
  const account = reactiveBox(0);
  const summaries: unknown[] = [];
  const onauthrequired = vi.fn();
  const onchanged = vi.fn();
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({ transport: port as unknown as DesktopCapabilities, onauthrequired, onchanged, onsummary: (summary) => summaries.push(summary),
      get active() { return active.value; }, get sessionEpoch() { return epoch.value; }, get accountEpoch() { return account.value; } }, {
      desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}),
      desktopOrderVerdicts: vi.fn().mockResolvedValue({ evidence: { kind: 'watched' }, orders, checked: { count: 1, of: 1 }, watched_until: null }),
    });
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  return { c: controller, active, epoch, account, summaries, onauthrequired, onchanged };
}

// Sell and the nav badge say how many listings need a fix before My orders is
// ever opened, as soon as the session can read them.
it('reads the orders off screen once the session unlocks, and never asks for the sign-in itself', async () => {
  const fetchOrders = vi.fn().mockRejectedValueOnce(new DesktopCmdError('needs_unlock', 'Unlock required')).mockResolvedValue(ordersRead([order, { ...order, id: 'bid', side: 'buy' }]));
  const { epoch, summaries, onauthrequired, onchanged } = offScreen({ fetchOrders }, { one: { kind: 'excess', listed: 3, fits: 1, scanned: 1, given: 0, unsure: 0, certain: true } });
  await settle();
  expect(onauthrequired).not.toHaveBeenCalled();
  expect(summaries.at(-1)).toBeNull();
  epoch.value += 1;
  flushSync();
  await settle(); flushSync();
  expect(fetchOrders).toHaveBeenCalledTimes(2);
  expect(summaries.at(-1)).toEqual({ live: 1, issues: 1 });
  // The shell's own reads must not start another round of them.
  expect(onchanged).not.toHaveBeenCalled();
});

// One listing can carry two problems at once; it is one listing to fix.
it('counts the listings that need a fix, not their problems', async () => {
  const found = [{ slug: 'primed_flow', rank: 0, low_sell: 10, top_buy: null, sells: [10, 11, 12], buys: [] }];
  const { controller } = priced([{ ...order, quantity: 3 }], found, null, { basis: 'lowest-ask', offset: 0 }, {}, { one: { kind: 'over_listed', listed: 3, fits: 1, scanned: 3, given: 0, unsure: 0, certain: true } });
  await settle();
  await controller.checkLive(); flushSync();
  expect(controller.health).toHaveLength(2);
  expect(controller.summary).toEqual({ live: 1, issues: 1 });
});

it('does not bring back a listing deleted while an older read was on its way', async () => {
  const slow = deferred<OwnOrders>();
  const fetchOrders = vi.fn().mockResolvedValueOnce(ordersRead([order, { ...order, id: 'two' }])).mockReturnValueOnce(slow.promise).mockResolvedValue(ordersRead([{ ...order, id: 'two' }]));
  const { c } = offScreen({ fetchOrders, deleteOrder: vi.fn().mockResolvedValue(null) });
  await settle();
  const refresh = c.refresh();
  c.confirmId = 'one';
  await c.removeOne(c.orders[0]);
  expect(c.orders.map(row => row.id)).toEqual(['two']);
  slow.resolve(ordersRead([order, { ...order, id: 'two' }]));
  await refresh; await settle();
  expect(c.orders.map(row => row.id)).toEqual(['two']);
  expect(fetchOrders).toHaveBeenCalledTimes(3);
});

it('keeps a price changed while an older read was on its way', async () => {
  const slow = deferred<OwnOrders>();
  const fetchOrders = vi.fn().mockResolvedValueOnce(ordersRead([order])).mockReturnValueOnce(slow.promise).mockResolvedValue(ordersRead([{ ...order, platinum: 45 }]));
  const { c } = offScreen({ fetchOrders, updateOrder: vi.fn().mockResolvedValue({ status: 'ok' }) });
  await settle();
  const refresh = c.refresh();
  c.startEdit(c.orders[0]);
  c.editValue = 45;
  await c.saveEdit(c.orders[0]);
  slow.resolve(ordersRead([order]));
  await refresh; await settle();
  expect(c.orders[0].platinum).toBe(45);
});

// The holdings read answers what may be listed and what is listed at once, so
// the app never holds two pictures of the account.
const wasRead = (orders: OwnOrder[], unread: UnreadOrder[] = []): AccountOrders => ({ status: 'read', ...ordersRead(orders, unread) });

it('takes the orders the holdings read saw, whatever changed in them, without a request of its own', async () => {
  const fetchOrders = vi.fn().mockResolvedValue(ordersRead([order]));
  const { c, onchanged } = offScreen({ fetchOrders });
  await settle();
  c.adopt(wasRead([{ ...order, platinum: 45, visible: false }]), c.begin());
  expect(c.orders).toEqual([expect.objectContaining({ platinum: 45, visible: false })]);
  c.adopt(wasRead([]), c.begin());
  expect(c.orders).toEqual([]);
  expect(fetchOrders).toHaveBeenCalledTimes(1);
  expect(onchanged).not.toHaveBeenCalled();
});

it('ignores a holdings read that began before the orders on hand or a change made here', async () => {
  const { c } = offScreen({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([order])), updateOrder: vi.fn().mockResolvedValue({ status: 'ok' }) });
  await settle();
  const before = c.begin();
  c.adopt(wasRead([{ ...order, platinum: 30 }]), c.begin());
  c.adopt(wasRead([]), before);
  expect(c.orders[0].platinum).toBe(30);
  const asked = c.begin();
  await c.toggleVisible(c.orders[0]);
  c.adopt(wasRead([{ ...order, visible: true }]), asked);
  expect(c.orders[0].visible).toBe(false);
});

it('lets an older load land without undoing a newer holdings read', async () => {
  const slow = deferred<OwnOrders>();
  const { c } = offScreen({ fetchOrders: vi.fn().mockReturnValue(slow.promise) });
  c.adopt(wasRead([{ ...order, platinum: 45 }]), c.begin());
  slow.resolve(ordersRead([order]));
  await settle();
  expect(c.phase).toBe('done');
  expect(c.orders[0].platinum).toBe(45);
});

it('never takes one account’s holdings read for another’s', async () => {
  const { c, epoch, account } = offScreen({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([])) });
  await settle();
  const began = c.begin();
  account.value += 1;
  // Before the change is even drawn, and after.
  c.adopt(wasRead([order]), began);
  expect(c.orders).toEqual([]);
  epoch.value += 1; flushSync(); await settle();
  c.adopt(wasRead([order]), began);
  expect(c.orders).toEqual([]);
});

it('keeps the rows when the holdings read could not reach the market, and locks when the session did', async () => {
  const { c, onauthrequired } = offScreen({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([order])) });
  await settle();
  const before = c.asOf('one');
  const failed = (code: string): AccountOrders => ({ status: 'failed', error: { code, message: 'no' } });
  c.adopt(failed('wfm'), c.begin());
  expect(c.orders.map(row => row.id)).toEqual(['one']);
  expect([c.phase, c.asOf('one')]).toEqual(['done', before]);
  c.adopt(failed('needs_unlock'), c.begin());
  expect([c.phase, c.authCode]).toEqual(['locked', 'needs_unlock']);
  expect(onauthrequired).not.toHaveBeenCalled();
});

it('keeps the listings it can read beside one it cannot, and says how many are missing', async () => {
  const { c } = offScreen({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([order], [{ id: 'odd', slug: 'barrel', name: 'Barrel' }])) });
  await settle();
  expect(c.orders.map(row => row.id)).toEqual(['one']);
  expect(c.unread.map(row => row.id)).toEqual(['odd']);
});

/** The shell's arrangement: a new session is read through holdings. */
function through(active: boolean, fetchOrders = vi.fn().mockResolvedValue(ordersRead([]))) {
  const epoch = reactiveBox(0);
  const shown = reactiveBox(active);
  const onsession = vi.fn();
  const onauthrequired = vi.fn();
  const onchanged = vi.fn();
  let c!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    c = createOrdersController({ transport: { fetchOrders } as unknown as DesktopCapabilities, onsession, onauthrequired, onchanged,
      get active() { return shown.value; }, get sessionEpoch() { return epoch.value; } }, {
      desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts: vi.fn().mockResolvedValue(unchecked),
    });
  });
  cleanups.push(() => { c.dispose(); stop(); });
  flushSync();
  return { c, epoch, shown, onsession, onauthrequired, onchanged, fetchOrders };
}
const refused = (code: string): AccountOrders => ({ status: 'failed', error: { code, message: 'no' } });

it.each([true, false])('reads a new session through holdings, not by itself (on screen: %s)', async active => {
  const { c, epoch, onsession, onchanged, fetchOrders } = through(active);
  expect([onsession.mock.calls.length, c.phase]).toEqual([1, 'loading']);
  c.adopt(wasRead([order]), c.begin());
  expect([c.phase, c.orders.length, c.viewLoads]).toEqual(['done', 1, active ? 1 : 0]);
  // A read asked before the session changed says nothing of the new one.
  const before = c.begin();
  epoch.value += 1; flushSync();
  expect(onsession).toHaveBeenCalledTimes(2);
  c.adopt(wasRead([]), before);
  expect(c.orders).toHaveLength(1);
  c.adopt(wasRead([]), c.begin());
  expect([c.phase, c.orders.length]).toEqual(['done', 0]);
  expect(fetchOrders).not.toHaveBeenCalled();
  expect(onchanged).not.toHaveBeenCalled();
});

it('answers a view waiting for that read as a load of its own would', async () => {
  const { c, shown, onauthrequired, fetchOrders } = through(false);
  shown.value = true; flushSync();
  expect(fetchOrders).not.toHaveBeenCalled();
  c.adopt(refused('needs_unlock'), c.begin());
  expect([c.phase, onauthrequired.mock.calls]).toEqual(['locked', [['needs_unlock']]]);
  const failing = through(true);
  failing.c.adopt(refused('wfm'), failing.c.begin());
  expect([failing.c.phase, failing.c.error]).toEqual(['error', 'no']);
  // Holdings that cannot answer leave the orders to be asked for alone.
  const alone = through(true, vi.fn().mockResolvedValue(ordersRead([order])));
  expect(await alone.c.refresh()).toBe(true);
  expect([alone.c.phase, alone.c.orders.length]).toEqual(['done', 1]);
});

// Gaming Mode checks live prices once for each load of its view, so orders that
// come back by themselves after a failure must count as one.
it.each([true, false])('counts a load that recovers by itself for the view on screen (%s), once', active => {
  const { c } = through(active);
  c.adopt(refused('wfm'), c.begin());
  expect([c.phase, c.viewLoads]).toEqual(['error', 0]);
  c.adopt(wasRead([order]), c.begin());
  expect([c.phase, c.viewLoads]).toEqual(['done', active ? 1 : 0]);
  c.adopt(wasRead([{ ...order, platinum: 45 }]), c.begin());
  c.adopt(refused('wfm'), c.begin());
  c.adopt(wasRead([order]), c.begin());
  expect(c.viewLoads).toBe(active ? 1 : 0);
});

it.each([[new Error('network down'), false], [new DesktopCmdError('needs_unlock', 'Unlock required'), true]])('says when the market could not be reached: %s', async (error, reached) => {
  const { c } = offScreen({ fetchOrders: vi.fn().mockRejectedValue(error) });
  expect(await c.refresh()).toBe(reached);
});

it('takes a listing the app closed for a sale down at once, for good', async () => {
  const handlers = new Map<string, ((payload: unknown) => void)[]>();
  let c!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    c = createOrdersController({ transport: { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order])) } as unknown as DesktopCapabilities, active: false }, {
      desktopLiveTopPrices: vi.fn(), desktopOrderVerdicts: vi.fn().mockResolvedValue(unchecked),
      listenForTauriEvent: ((event: string, fn: (payload: unknown) => void) => { handlers.set(event, [...handlers.get(event) ?? [], fn]); return () => {}; }) as never,
    });
  });
  cleanups.push(() => { c.dispose(); stop(); });
  flushSync();
  await settle();
  expect(c.known('one')).toBe(true);
  expect(c.known('two')).toBe(false);
  const asked = c.begin();
  for (const fn of handlers.get(TRADE_DETECTED_EVENT) ?? []) fn({ adjusted: [['Primed Flow', 0]], closed: ['one', 'two'] });
  expect(c.orders).toEqual([]);
  expect(c.known('two')).toBe(true);
  c.adopt(wasRead([order]), asked);
  expect(c.orders).toEqual([]);
});

it('a background refresh that fails keeps the rows and says nothing', async () => {
  const errors = vi.spyOn(console, 'error');
  const fetchOrders = vi.fn().mockResolvedValueOnce(ordersRead([order])).mockRejectedValue(new Error('network down'));
  const { c, summaries } = offScreen({ fetchOrders });
  await settle();
  const before = c.asOf('one');
  await c.refresh(); flushSync();
  expect(c.orders.map(row => row.id)).toEqual(['one']);
  expect(c.phase).toBe('done');
  expect(c.asOf('one')).toBe(before);
  expect(summaries.at(-1)).toEqual({ live: 1, issues: 0 });
  expect(errors).not.toHaveBeenCalled();
});

it('drops the last account’s listings and totals the moment the account changes', async () => {
  const next = deferred<OwnOrders>();
  const fetchOrders = vi.fn().mockResolvedValueOnce(ordersRead([order])).mockReturnValueOnce(next.promise);
  const { c, epoch, account, summaries } = offScreen({ fetchOrders });
  await settle(); flushSync();
  expect(summaries.at(-1)).toEqual({ live: 1, issues: 0 });
  account.value += 1; epoch.value += 1;
  flushSync();
  expect(c.orders).toEqual([]);
  expect(c.asOf('one')).toBe(0);
  expect(summaries.at(-1)).toBeNull();
});

it('asks for the saved sign-in once per session, then leaves it to the panel', async () => {
  const active = reactiveBox(true);
  const epoch = reactiveBox(0);
  const auth = vi.fn();
  const fetchOrders = vi.fn().mockRejectedValue(new DesktopCmdError('needs_unlock', 'Unlock required'));
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({ transport: { fetchOrders } as unknown as DesktopCapabilities, onauthrequired: auth, get active() { return active.value; }, get sessionEpoch() { return epoch.value; } }, {
      desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts: vi.fn().mockResolvedValue(unchecked),
    });
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  await settle();
  expect(auth).toHaveBeenCalledTimes(1);
  expect(controller.phase).toBe('locked');
  expect(controller.authCode).toBe('needs_unlock');
  // A keyring that will not answer fails the same way on every return and Refresh.
  active.value = false;
  flushSync();
  active.value = true;
  flushSync();
  await settle();
  await controller.loadOrders();
  expect(fetchOrders).toHaveBeenCalledTimes(3);
  expect(auth).toHaveBeenCalledTimes(1);
  // The panel's own buttons still open the dialogs.
  controller.requestAuth();
  controller.requestAuth('needs_login');
  expect(auth.mock.calls.slice(1)).toEqual([['needs_unlock'], ['needs_login']]);
  // A new session (a sign-out, say) may ask once more.
  epoch.value += 1;
  flushSync();
  await settle();
  expect(auth).toHaveBeenCalledTimes(4);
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
      transport: { fetchOrders: async () => ordersRead([{ ...order, id: account }]) } as unknown as DesktopCapabilities,
      get active() { return active.value; },
      get sessionEpoch() { return epoch.value; },
    }, { desktopLiveTopPrices, listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts: vi.fn().mockResolvedValue(unchecked) } as never);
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
  const c = setup({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([{ ...order, per_trade: perTrade }])), updateOrder });
  await settle();
  c.startEdit(c.orders[0]);
  c.editValue = price;
  await c.saveEdit(c.orders[0]);
  expect(updateOrder).toHaveBeenCalledTimes(sent ? 1 : 0);
  if (!sent) expect(c.toasts).toEqual([expect.objectContaining({ kind: 'error', text: expect.stringContaining('minimum for this lot') })]);
});

it.each([12.5, 0, -3, null, Number.NaN, ''])('refuses a price of %s with a reason and sends nothing', async (price) => {
  const updateOrder = vi.fn().mockResolvedValue({ status: 'ok' });
  const c = setup({ updateOrder });
  await settle();
  c.startEdit(c.orders[0]);
  c.editValue = price as number;
  await c.saveEdit(c.orders[0]);
  expect(updateOrder).not.toHaveBeenCalled();
  // The edit stays open, so the player corrects what they typed.
  expect(c.editingId).toBe('one');
  expect(c.toasts).toEqual([expect.objectContaining({ kind: 'error', about: 'one:price', text: 'Enter a whole number of platinum, 5p or more.' })]);
});

function priced(orders: OwnOrder[], quotes: unknown[], market: unknown, rule: PriceRule = { basis: 'low5-avg', offset: 0 }, prefs: Partial<HealthPrefs> = {}, verdicts: Record<string, OrderQuantity> = {}) {
  const updateOrder = vi.fn().mockResolvedValue({ status: 'ok' });
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({
      transport: { fetchOrders: vi.fn().mockResolvedValue(ordersRead(orders)), updateOrder } as unknown as DesktopCapabilities,
      market: market as never,
      healthPrefs: { rule, tolerance: 0, muted: [], ...prefs },
    }, { desktopLiveTopPrices: vi.fn().mockResolvedValue(quotes), listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts: vi.fn().mockResolvedValue({ ...unchecked, ...(Object.keys(verdicts).length ? { evidence: { kind: 'watched' }, orders: verdicts } : {}) }) } as never);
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

// A radiant relic is worth more than the intact one the snapshot prices, and a
// crafted part has a price of its own: neither is judged by the other version.
const relicEntry = { price_basis: 'unit', tags: ['relic'], low5_avg: 21, low20_avg: 22, avg: 20, low_sell: 20, median_now: 20, median_90d: 20, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 30 };
const limbEntry = { price_basis: 'unit', tags: ['weapon'], low5_avg: 9, avg: 8, low_sell: 8, median_now: 8, median_90d: 8, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 9, subtypes: ['crafted', 'blueprint'],
  by_subtype: { blueprint: { low5_avg: 9, avg: 8, low_sell: 8, median_now: 8, median_90d: 8, vol: 40, sells: 9 }, crafted: { low5_avg: 30, avg: 30, low_sell: 30, median_now: 30, median_90d: 30, vol: 9, sells: 9 } } };
const versions = { items: { lith_a1_relic: relicEntry, limb: limbEntry } };
const intact: OwnOrder = { ...order, id: 'intact', slug: 'lith_a1_relic', name: 'Lith A1 Relic', platinum: 40, rank: null, subtype: 'intact' };
const radiant: OwnOrder = { ...intact, id: 'radiant', subtype: 'radiant' };
const crafted: OwnOrder = { ...order, id: 'crafted', slug: 'limb', name: 'Limb', platinum: 30, rank: null, subtype: 'crafted' };
const blueprint: OwnOrder = { ...crafted, id: 'blueprint', subtype: 'blueprint' };

it('hints from the snapshot by the listed version, and not at all without its price', async () => {
  const { controller: c } = priced([intact, radiant, crafted, blueprint], [], versions, { basis: 'lowest-ask', offset: 0 });
  await settle();
  expect(c.drifted.map((row) => [row.id, row.suggested]).sort()).toEqual([['blueprint', 8], ['intact', 20]]);
});

it('keeps the snapshot hint of a listing the live check could not read', async () => {
  const read = { slug: 'lith_a1_relic', rank: 0, subtype: 'intact', low_sell: 40, top_buy: null, sells: [40], buys: [] };
  const unread = { slug: 'limb', rank: 0, subtype: 'blueprint', low_sell: null, top_buy: null, sells: [], buys: [], error: 'timed out' };
  const { controller: c } = priced([intact, blueprint], [read, unread], versions, { basis: 'lowest-ask', offset: 0 });
  await settle();
  expect(c.queue.map((row) => row.id).sort()).toEqual(['blueprint', 'intact']);
  await c.checkLive();
  flushSync();
  expect(c.queue.map((row) => [row.id, row.kind])).toEqual([['blueprint', 'drift']]);
  expect([c.unpriced(blueprint), c.unpriced(intact)]).toEqual(['unread', null]);
  expect(c.issuesCounted).toBe(true);
});

it('counts no issues while neither a scan nor a live price judged a listing', async () => {
  const unread = { slug: 'limb', rank: 0, subtype: 'blueprint', low_sell: null, top_buy: null, sells: [], buys: [], error: 'timed out' };
  const { controller: c } = priced([blueprint], [unread], versions);
  await settle();
  await c.checkLive();
  flushSync();
  expect(c.livePricesMissing).toBe(1);
  expect(c.issuesCounted).toBe(false);
});

it('counts no issues when the only answered listing has no price to judge it by', async () => {
  const quote = { slug: radiant.slug, rank: 0, subtype: 'radiant', low_sell: 40, top_buy: null, sells: [40], buys: [] };
  const { controller: c } = priced([radiant], [quote], versions, { basis: 'median-90d', offset: 0 });
  await settle();
  await c.checkLive();
  flushSync();
  expect(c.pricesUnjudged).toBe(1);
  expect(c.issuesCounted).toBe(false);
});

it('offers no Reprice to another version\'s price after a live check', async () => {
  const quote = (o: OwnOrder) => ({ slug: o.slug, rank: 0, subtype: o.subtype, low_sell: o.platinum, top_buy: null, sells: [o.platinum], buys: [] });
  const { controller: c, updateOrder } = priced([intact, radiant, crafted, blueprint], [intact, radiant, crafted, blueprint].map(quote), versions, { basis: 'median-90d', offset: 0 });
  await settle();
  await c.checkLive();
  flushSync();
  expect(c.health.map((issue) => [issue.id, issue.suggestedLot]).sort()).toEqual([['blueprint', 8], ['intact', 20]]);
  await c.fixAllPrices();
  expect(updateOrder.mock.calls.map(([id]) => id).sort()).toEqual(['blueprint', 'intact']);
});

it('reads the sellers of the listed version beside a price being edited', async () => {
  const crowded = { ...relicEntry, low5_avg: 20, low20_avg: 21, sells: 30 };
  const { controller: c } = priced([intact, radiant], [], { items: { lith_a1_relic: crowded } }, { basis: 'lowest-ask', offset: 0 }, { muted: ['overpriced'] });
  await settle();
  c.startEdit(intact);
  flushSync();
  expect(c.editNote).toContain('20p');
  c.startEdit(radiant);
  flushSync();
  expect(c.editNote).toBeNull();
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

it('never fixes a price under the app\'s minimum, and leaves a listing already there alone', async () => {
  const market = { items: { primed_flow: { price_basis: 'unit', low5_avg: 2, avg: 2, low_sell: 2, median_now: 2, median_90d: 2, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 0 } } };
  const quote = { slug: 'primed_flow', rank: 0, low_sell: 2, top_buy: null, sells: [2, 3], buys: [] };
  const atFloor = priced([{ ...order, platinum: 5 }], [quote], market, { basis: 'lowest-ask', offset: 0 });
  await settle();
  expect(atFloor.controller.drifted).toEqual([]);
  await atFloor.controller.checkLive();
  flushSync();
  expect(atFloor.controller.health).toEqual([]);
  await atFloor.controller.fixAllPrices();
  expect(atFloor.updateOrder).not.toHaveBeenCalled();

  const above = priced([{ ...order, platinum: 20 }], [quote], market, { basis: 'lowest-ask', offset: 0 });
  await settle();
  expect(above.controller.drifted).toEqual([expect.objectContaining({ suggested: 5, floored: true })]);
  expect(above.controller.driftWhy(above.controller.drifted[0]!)).toBe("The last snapshot's clearing price is under this app's 5p minimum, so 5p is as low as your 20p ask can go - a starting point, not a quote.");
  await above.controller.checkLive();
  flushSync();
  expect(above.controller.health).toEqual([expect.objectContaining({ kind: 'overpriced', suggestedLot: 5, floored: true })]);
  expect(above.controller.healthWhy(above.controller.health[0]!)).toBe("Other asks are under this app's 5p minimum (you: 20p). Lower it to 5p, the least this app lists at.");
  await above.controller.fixAllPrices();
  expect(above.updateOrder).toHaveBeenCalledWith('one', { platinum: 5 });
});

it('names the player rule when it, not the book, falls under the app\'s minimum', async () => {
  const market = { items: { primed_flow: { price_basis: 'unit', low5_avg: 5, avg: 5, low_sell: 5, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 0 } } };
  const quote = { slug: 'primed_flow', rank: 0, low_sell: 5, top_buy: null, sells: [5], buys: [] };
  const { controller: c } = priced([{ ...order, platinum: 6 }], [quote], market, { basis: 'lowest-ask', offset: -1 });
  await settle();
  await c.checkLive();
  flushSync();
  expect(c.health).toEqual([expect.objectContaining({ kind: 'overpriced', suggestedLot: 5, floored: true })]);
  expect(c.healthWhy(c.health[0]!)).toMatch(/^Your price rule \(.+\) puts it under this app's 5p minimum, so 5p \(you: 6p\)\.$/);
});

// A price the player's own settings accept is never questioned: the snapshot
// hint judges by the rule, tolerance and checks a live check uses.
it.each<[string, number, PriceRule, Partial<HealthPrefs>]>([
  ['the price the rule sets', 40, { basis: 'median-90d', offset: 10 }, {}],
  ['a price within the tolerance', 60, { basis: 'lowest-ask', offset: 0 }, { tolerance: 40 }],
  ['a check switched off', 60, { basis: 'lowest-ask', offset: 0 }, { muted: ['overpriced'] }],
  ['an underpriced check switched off', 10, { basis: 'lowest-ask', offset: 0 }, { muted: ['underpriced'] }],
])('the snapshot hint accepts %s, as Check live does', async (_, platinum, rule, prefs) => {
  const market = { items: { primed_flow: { price_basis: 'unit', low5_avg: 30, avg: 30, low_sell: 30, median_now: 30, median_90d: 30, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 0 } } };
  const quote = { slug: 'primed_flow', rank: 0, low_sell: 30, top_buy: null, sells: [30, 31], buys: [] };
  const { controller: c } = priced([{ ...order, platinum }], [quote], market, rule, prefs);
  await settle();
  expect(c.drifted).toEqual([]);
  await c.checkLive();
  flushSync();
  expect(c.health).toEqual([]);
});

it('the snapshot hint names the player rule it judged by', async () => {
  const market = { items: { primed_flow: { price_basis: 'unit', low5_avg: 30, avg: 30, low_sell: 30, median_now: 30, median_90d: 30, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 0 } } };
  const { controller: c } = priced([{ ...order, platinum: 80 }], [], market, { basis: 'median-90d', offset: 10 });
  await settle();
  expect(c.drifted).toEqual([expect.objectContaining({ kind: 'overpriced', suggested: 40 })]);
  expect(c.driftWhy(c.drifted[0]!)).toBe("On the last snapshot your price rule (90-day median sale +10p) gives 40p (you: 80p) - a starting point, not a quote.");
  expect(c.driftText(c.drifted[0]!)).toBe('may be above your price rule (50% cut by the snapshot)');
});

// What each listing holds is native (`order_verdicts`); the panel words it,
// offers a fix only where native says one click may make it, and asks native
// to judge again on the current orders before anything changes.
const barrel: OwnOrder = { ...order, id: 'barrel', slug: 'barrel', name: 'Barrel', item_id: 'barrel', quantity: 3, rank: null };
const verdict = (v: Partial<OrderQuantity>): OrderQuantity => ({ kind: 'kept', listed: 3, fits: 1, scanned: 3, given: 0, unsure: 0, certain: true, ...v });
function judged(orders: Record<string, OrderQuantity>, listed: OwnOrder[] = [barrel], port: Record<string, unknown> = {}, clock?: () => number) {
  const handlers = new Map<string, () => void>();
  const transport = {
    fetchOrders: vi.fn().mockResolvedValue(ordersRead(listed)),
    updateOrder: vi.fn().mockResolvedValue({ status: 'ok' }),
    deleteOrder: vi.fn().mockResolvedValue(undefined),
    applyQuantityFix: vi.fn().mockResolvedValue({ order_id: 'barrel', status: 'ok', message: null }),
    ...port,
  };
  const desktopOrderVerdicts = vi.fn().mockResolvedValue({ evidence: { kind: 'watched' }, orders, checked: { count: 0, of: 0 }, watched_until: null } satisfies OrderVerdicts);
  const onchanged = vi.fn();
  const onkeeprules = vi.fn();
  let controller!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    controller = createOrdersController({ transport: transport as unknown as DesktopCapabilities, onchanged, onkeeprules, now: clock }, {
      desktopLiveTopPrices: vi.fn(),
      listenForTauriEvent: vi.fn((event: string, fn: () => void) => { handlers.set(event, fn); return () => handlers.delete(event); }),
      desktopOrderVerdicts,
    } as never);
  });
  cleanups.push(() => { controller.dispose(); stop(); });
  flushSync();
  return { controller, transport, handlers, desktopOrderVerdicts, onchanged, onkeeprules };
}

it.each([[1, true], [0, false]])('flags a listing that sells kept copies (fits %s)', async (fits, fixable) => {
  const { controller, transport, onchanged, onkeeprules } = judged({ barrel: verdict({ fits }) }, [barrel], {
    // Native may keep a different amount, so the orders are read back.
    fetchOrders: vi.fn().mockResolvedValueOnce(ordersRead([barrel])).mockResolvedValue(ordersRead([{ ...barrel, quantity: 2 }])),
  });
  await settle();
  flushSync();
  const [issue] = controller.health;
  expect(controller.health).toEqual([expect.objectContaining({ kind: 'kept-qty', current: 3, suggested: fits, certain: true })]);
  expect(controller.healthSummary.keptQty).toBe(1);
  expect(controller.healthWhy(issue!)).toBe(`Listed ×3, but your keep rules leave ${fits ? '1 copy' : 'no copy'} of it to sell. Lower the listing or keep fewer.`);
  expect(controller.canFix(issue!)).toBe(fixable);
  expect(controller.keepRulesFor(issue!)).toBe(onkeeprules);
  expect(onchanged).toHaveBeenCalledTimes(1);
  controller.armOrFix(issue!);
  await settle();
  expect(transport.applyQuantityFix.mock.calls).toEqual(fixable ? [['barrel', 'kept', 1]] : []);
  expect(transport.updateOrder).not.toHaveBeenCalled();
  if (fixable) {
    expect(controller.orders[0]!.quantity).toBe(2);
    expect(controller.toasts.at(-1)).toEqual(expect.objectContaining({ text: 'Barrel quantity set to 1.' }));
    expect(onchanged.mock.calls.length).toBeGreaterThanOrEqual(2);
  }
});

it.each([
  ['not-owned', 'not_owned', verdict({ kind: 'not_owned', fits: 0, scanned: 0 }), 'Deleted Barrel.'],
  ['excess-qty', 'excess', verdict({ kind: 'excess', fits: 1, scanned: 1 }), 'Barrel quantity set to 1.'],
] as const)('asks native to apply a %s fix', async (kind, wire, v, toast) => {
  const { controller, transport } = judged({ barrel: v });
  await settle();
  flushSync();
  expect(controller.health.map((h) => h.kind)).toEqual([kind]);
  await controller.applyFix(controller.health[0]!);
  expect(transport.applyQuantityFix).toHaveBeenCalledWith('barrel', wire, v.fits);
  expect(transport.deleteOrder).not.toHaveBeenCalled();
  expect(controller.toasts.at(-1)).toEqual(expect.objectContaining({ text: toast }));
});

// A scan the app did not watch through, or watched long ago, says what
// may be off; it never fixes in one click, and the keep rules are no answer.
it.each(['not_owned', 'excess', 'kept', 'over_listed'] as const)('only advises on a %s verdict the app cannot vouch for', async (kind) => {
  const { controller, transport } = judged({ barrel: verdict({ kind, fits: kind === 'not_owned' ? 0 : 1, certain: false }) });
  await settle();
  flushSync();
  const [issue] = controller.health;
  expect(issue).toEqual(expect.objectContaining({ certain: false, fixable: false }));
  expect(controller.uncertain(issue!)).toBe(true);
  expect(controller.canFix(issue!)).toBe(false);
  expect(controller.keepRulesFor(issue!)).toBeNull();
  expect(controller.healthWhy(issue!)).toContain('check the listing yourself');
  controller.armOrFix(issue!);
  await settle();
  expect(transport.applyQuantityFix).not.toHaveBeenCalled();
});

// A rank above 0 is checked against that rank's free copies, as advice.
it('advises on a ranked listing past its rank\'s free copies', async () => {
  const ranked: OwnOrder = { ...barrel, rank: 3 };
  const { controller } = judged({ barrel: verdict({ kind: 'rank_short', fits: 1, certain: false }) }, [ranked]);
  await settle();
  flushSync();
  expect(controller.health).toEqual([expect.objectContaining({ kind: 'rank-short', current: 3, suggested: 1 })]);
  expect(controller.healthSummary.rankShort).toBe(1);
  expect(controller.canFix(controller.health[0]!)).toBe(false);
  expect(controller.healthWhy(controller.health[0]!)).toContain('found 1 free copy at it');
});

// The scan can miss ranked copies, so this is advice; but the keep rules are
// the whole reason, and another scan would say the same.
it('sends a listing of kept ranked copies to the keep rules, not to another scan', async () => {
  const { controller, transport, onkeeprules } = judged({ barrel: verdict({ fits: 1, certain: false }) }, [{ ...barrel, rank: 5 }]);
  await settle();
  flushSync();
  const [issue] = controller.health;
  expect(issue).toEqual(expect.objectContaining({ kind: 'kept-qty', certain: false, fixable: false }));
  expect(controller.healthWhy(issue!)).toBe('Listed ×3, but your keep rules leave 1 copy of it to sell. Lower the listing or keep fewer.');
  expect(controller.keepRulesFor(issue!)).toBe(onkeeprules);
  controller.armOrFix(issue!);
  await settle();
  expect(transport.applyQuantityFix).not.toHaveBeenCalled();
});

it('offers no single cut for listings that share copies', async () => {
  const { controller, transport } = judged({ barrel: verdict({ kind: 'over_listed', fits: 0 }) });
  await settle();
  flushSync();
  const [issue] = controller.health;
  expect(issue!.kind).toBe('over-listed');
  expect(controller.canFix(issue!)).toBe(false);
  expect(controller.healthWhy(issue!)).toBe('Listed ×3, but your other listings take the same copies: beside them this one can hold no copy. Lower this listing or the other one, whichever you would rather sell.');
  controller.armOrFix(issue!);
  await settle();
  expect(transport.applyQuantityFix).not.toHaveBeenCalled();
});

it('leaves the listing and reads the verdicts again when native refuses a changed one', async () => {
  const { controller, transport, desktopOrderVerdicts } = judged({ barrel: verdict({ kind: 'excess', fits: 1, scanned: 1 }) }, [barrel], {
    applyQuantityFix: vi.fn().mockRejectedValue(new DesktopCmdError('verdict_changed', 'This listing or your inventory changed')),
  });
  await settle();
  flushSync();
  desktopOrderVerdicts.mockResolvedValue({ evidence: { kind: 'watched' }, orders: {} });
  await controller.applyFix(controller.health[0]!);
  await settle();
  flushSync();
  expect(transport.applyQuantityFix).toHaveBeenCalledTimes(1);
  expect(controller.toasts.at(-1)).toEqual(expect.objectContaining({ kind: 'error', text: expect.stringContaining('Left Barrel as it is') }));
  expect(desktopOrderVerdicts.mock.calls.length).toBeGreaterThanOrEqual(2);
  expect(controller.health).toEqual([]);
});

// The game can end what the scan vouches for with no inventory event (a log
// gap, an account switch, a recording pause), so the panel asks again.
it.each([ALLOWANCE_CHANGED_EVENT, RECORDING_CHANGED_EVENT, INVENTORY_CHANGED_EVENT])('reads the verdicts again on %s', async (event) => {
  const { controller, handlers, desktopOrderVerdicts } = judged({ barrel: verdict({ kind: 'excess', fits: 1, scanned: 1 }) });
  await settle();
  flushSync();
  expect(controller.health.map((h) => h.kind)).toEqual(['excess-qty']);
  desktopOrderVerdicts.mockResolvedValue({ evidence: { kind: 'unwatched' }, orders: { barrel: verdict({ kind: 'excess', fits: 1, scanned: 1, certain: false }) } });
  handlers.get(event)!();
  await settle();
  flushSync();
  expect(controller.health).toEqual([expect.objectContaining({ kind: 'excess-qty', certain: false })]);
});

// Nothing announces a watched scan turning too old, so the controller asks
// again once it has: the certain verdicts become advice then.
it('reads the verdicts again a second after a watched scan grows too old to vouch for', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval'] });
  try {
    let now = 5_000_000;
    const { desktopOrderVerdicts, handlers } = judged({}, [barrel], {}, () => now);
    const excess = { barrel: verdict({ kind: 'excess', fits: 1, scanned: 1 }) };
    desktopOrderVerdicts.mockResolvedValue({ evidence: { kind: 'watched' }, orders: excess, checked: { count: 1, of: 1 }, watched_until: now + 60_000 });
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(desktopOrderVerdicts).toHaveBeenCalledTimes(1);
    desktopOrderVerdicts.mockResolvedValue({ evidence: { kind: 'watched_old' }, orders: excess, checked: { count: 1, of: 1 }, watched_until: null });
    await vi.advanceTimersByTimeAsync(60_000);
    expect(desktopOrderVerdicts, 'native still vouches for it until the second after').toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(1_000);
    flushSync();
    expect(desktopOrderVerdicts).toHaveBeenCalledTimes(2);
    await vi.advanceTimersByTimeAsync(10 * 86_400_000);
    expect(desktopOrderVerdicts, 'an old scan has no such moment').toHaveBeenCalledTimes(2);
    // A machine that slept past the moment: the timer has not fired, a return asks.
    desktopOrderVerdicts.mockResolvedValue({ evidence: { kind: 'watched' }, orders: excess, checked: { count: 1, of: 1 }, watched_until: now + 60_000 });
    handlers.get(ALLOWANCE_CHANGED_EVENT)!();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(desktopOrderVerdicts).toHaveBeenCalledTimes(3);
    window.dispatchEvent(new Event('focus'));
    await vi.advanceTimersByTimeAsync(0);
    expect(desktopOrderVerdicts, 'not before it').toHaveBeenCalledTimes(3);
    now += 61_000;
    window.dispatchEvent(new Event('focus'));
    await vi.advanceTimersByTimeAsync(0);
    expect(desktopOrderVerdicts).toHaveBeenCalledTimes(4);
    // Slept while focused: no return to hear, the minute check asks.
    handlers.get(ALLOWANCE_CHANGED_EVENT)!();
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(desktopOrderVerdicts).toHaveBeenCalledTimes(5);
    now += 120_000;
    await vi.advanceTimersByTimeAsync(60_000);
    expect(desktopOrderVerdicts).toHaveBeenCalledTimes(6);
  } finally {
    vi.useRealTimers();
  }
});

// An empty verdict map is a listing nobody measured, not one that is fine.
it.each([
  ['no verdicts', unchecked, false, 'no_scan'],
  ['an orders book the app could not place', { evidence: { kind: 'watched' }, orders: {}, checked: { count: 0, of: 0 }, watched_until: null } satisfies OrderVerdicts, false, 'orders_unread'],
  ['a verdict with no kind', { evidence: { kind: 'watched' }, orders: { barrel: verdict({ kind: null, fits: null }) }, checked: { count: 1, of: 1 }, watched_until: null } satisfies OrderVerdicts, true, null],
] as const)('says whether a listing was checked against the scan (%s)', async (_, verdicts, checked, why) => {
  const { controller, desktopOrderVerdicts } = judged({});
  desktopOrderVerdicts.mockResolvedValue(verdicts);
  await settle();
  flushSync();
  expect(controller.health).toEqual([]);
  expect(controller.ownedChecked).toBe(checked);
  expect(controller.uncheckedWhy).toBe(why);
});

it('judges no listing when the verdicts cannot be read, dropping the last ones read', async () => {
  const { controller, handlers, desktopOrderVerdicts } = judged({ barrel: verdict({ kind: 'excess', fits: 1, scanned: 1 }) });
  await settle();
  flushSync();
  expect(controller.health.map((h) => h.kind)).toEqual(['excess-qty']);
  desktopOrderVerdicts.mockRejectedValue(new Error('offline'));
  handlers.get(INVENTORY_SCANNED_EVENT)!();
  await settle();
  flushSync();
  expect(controller.health).toEqual([]);
  expect(controller.ownedChecked).toBe(false);
  expect(controller.uncheckedWhy).toBe('orders_unread');
});

// A listing's verdict can rest on the others (a set and its parts), so an
// edit here reads them again.
it('reads the verdicts again after a listing is deleted', async () => {
  const { controller, desktopOrderVerdicts } = judged({ barrel: verdict({ kind: 'excess', fits: 1, scanned: 1 }) });
  await settle();
  const before = desktopOrderVerdicts.mock.calls.length;
  const listing = controller.orders[0]!;
  await controller.removeOne(listing);
  await controller.removeOne(listing);
  await settle();
  expect(desktopOrderVerdicts.mock.calls.length).toBeGreaterThan(before);
});

it('fades a price over the cap, and a working edit clears only that order’s price error', async () => {
  vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] });
  try {
    const updateOrder = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValue({ status: 'ok' });
    const c = setup({ updateOrder });
    await vi.advanceTimersByTimeAsync(0);
    c.startEdit(c.orders[0]);
    c.editValue = 99_999_999;
    await c.saveEdit(c.orders[0]);
    expect(c.toasts).toEqual([expect.objectContaining({ kind: 'error', about: 'one:price' })]);
    await vi.advanceTimersByTimeAsync(4500);
    expect(c.toasts).toEqual([]);

    c.editValue = 30;
    await c.saveEdit(c.orders[0]);
    expect(c.toasts).toEqual([expect.objectContaining({ kind: 'error', about: 'one:price' })]);
    await c.saveEdit(c.orders[0]);
    expect(c.toasts).toEqual([]);
  } finally {
    vi.useRealTimers();
  }
});

it('keeps a visibility error when the same order’s price is changed', async () => {
  const updateOrder = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValue({ status: 'ok' });
  const c = setup({ updateOrder });
  await settle();
  await c.toggleVisible(c.orders[0]);
  c.startEdit(c.orders[0]);
  c.editValue = 30;
  await c.saveEdit(c.orders[0]);
  expect(c.toasts).toEqual([expect.objectContaining({ kind: 'error', about: 'one:visibility' })]);
  await c.toggleVisible(c.orders[0]);
  expect(c.toasts).toEqual([]);
});

it('reports Fix all failures once, with their count and names', async () => {
  const market = { items: {
    primed_flow: { price_basis: 'unit', low5_avg: 15, avg: 15, low_sell: 15, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 0 },
    arcane_energize: { price_basis: 'unit', low5_avg: 15, avg: 15, low_sell: 15, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 0 },
    vitality: { price_basis: 'unit', low5_avg: 15, avg: 15, low_sell: 15, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 0 },
  } };
  const listings = [
    { ...order, platinum: 18 },
    { ...order, id: 'two', slug: 'arcane_energize', name: 'Arcane Energize', platinum: 18 },
    { ...order, id: 'three', slug: 'vitality', name: 'Vitality', platinum: 18 },
  ];
  const quotes = listings.map((o) => ({ slug: o.slug, rank: 0, low_sell: 15, top_buy: null, sells: [15, 16], buys: [] }));
  const { controller: c, updateOrder } = priced(listings, quotes, market);
  updateOrder.mockImplementation(async (id: string) => (id === 'two' ? { status: 'ok' } : Promise.reject(new Error('rejected'))));
  await settle();
  await c.checkLive();
  flushSync();
  expect(c.health).toHaveLength(3);
  await c.fixAllPrices();
  flushSync();
  const errors = c.toasts.filter((toast) => toast.kind === 'error');
  expect(errors).toEqual([expect.objectContaining({ about: 'fix-all', text: "Couldn't fix 2 of 3 listings: Primed Flow, Vitality. They stay in the Fix column." })]);
  expect(c.health.map((issue) => issue.id).sort()).toEqual(['one', 'three']);

  // Fixing the rows it named one by one clears the summary.
  updateOrder.mockResolvedValue({ status: 'ok' });
  for (const id of ['one', 'three']) {
    await c.applyFix(c.health.find((issue) => issue.id === id)!);
    flushSync();
    expect(c.toasts.some((toast) => toast.kind === 'error')).toBe(id === 'one');
  }
});

it('reports what the player asked to hide, whatever the market answers, and nothing they show', async () => {
  const onhidden = vi.fn();
  let c!: ReturnType<typeof createOrdersController>;
  const rows = [order, { ...order, id: 'two' }];
  const transport = {
    fetchOrders: vi.fn().mockResolvedValue(ordersRead(rows)),
    updateOrder: vi.fn().mockResolvedValue({ status: 'ok' }),
    bulkVisibility: vi.fn().mockResolvedValue({ results: [{ slug: '', status: 'ok', order_id: 'two' }, { slug: '', status: 'error', order_id: 'one' }] }),
  } as unknown as DesktopCapabilities;
  const stop = controllerTestRoot(() => {
    c = createOrdersController({ transport, onhidden }, { desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts: vi.fn().mockResolvedValue(unchecked) });
  });
  cleanups.push(() => { c.dispose(); stop(); });
  flushSync();
  await settle();
  await c.toggleVisible(c.orders[0]);
  await c.toggleVisible(c.orders[0]);
  expect(onhidden.mock.calls).toEqual([[['one']]]);
  await c.bulkSetVisible(false);
  expect(onhidden.mock.calls.slice(1)).toEqual([[['one', 'two']]]);
  vi.mocked(transport.updateOrder).mockRejectedValue(new Error('timed out'));
  await c.toggleVisible(c.orders[0]);
  expect(onhidden.mock.calls.slice(2)).toEqual([[['one']]]);
});

it('judges each listing by the verdict asked for it as it stands', async () => {
  const answers = [deferred<OrderVerdicts>(), deferred<OrderVerdicts>(), deferred<OrderVerdicts>()];
  const desktopOrderVerdicts = vi.fn().mockImplementation(() => answers[desktopOrderVerdicts.mock.calls.length - 1].promise);
  const quantity = (kind: OrderQuantity['kind'], certain: boolean): OrderQuantity => ({ kind, listed: 1, fits: 0, scanned: 0, given: 0, unsure: 0, certain });
  const rows = ['sold', 'maybe', 'fine'].map((id) => ({ ...order, id }));
  let c!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    c = createOrdersController({ transport: { fetchOrders: vi.fn().mockResolvedValue(ordersRead(rows)) } as unknown as DesktopCapabilities }, { desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts });
  });
  cleanups.push(() => { c.dispose(); stop(); });
  flushSync();
  await settle();
  const judged = () => c.orders.map((o) => c.judged(o));
  expect(judged()).toEqual(['pending', 'pending', 'pending']);
  answers[0].resolve({ ...unchecked, evidence: { kind: 'watched' }, orders: { sold: quantity('not_owned', true), maybe: quantity('excess', false), fine: quantity(null, true) } });
  await settle();
  expect(judged()).toEqual(['wrong', 'unchecked', 'fine']);
  // More copies than were judged wait for their own verdict; the rest stand.
  expect(c.judged({ ...rows[2], quantity: 5 })).toBe('pending');

  // A recheck answers once orders and verdicts asked after it are in.
  let settled = false;
  const again = c.recheck(async () => { await c.refresh(); }).then((ok) => { settled = true; return ok; });
  await settle();
  expect(settled).toBe(false);
  answers[1].resolve({ ...unchecked, evidence: { kind: 'watched' }, orders: { sold: quantity(null, false), maybe: quantity(null, false) } });
  expect(await again).toBe(true);
  // One native did not judge is never taken as right.
  expect(judged()).toEqual(['fine', 'fine', 'unchecked']);
  expect(await c.recheck(async () => {})).toBe(false);
  const failing = c.recheck(async () => { await c.refresh(); });
  await settle();
  answers[2].reject(new Error('offline'));
  expect(await failing).toBe(false);
  expect(judged()).toEqual(['unchecked', 'unchecked', 'unchecked']);
});

it.each([
  ['a leveled copy is not a tradeable one', 'wrong'],
  ['keeping 2 of 3 leaves a x3 listing room for 1', 'wrong'],
  // A listing just sent: the scan is good and says nothing against it.
  ['an order created after the walk began, with no book from before it, is not judged', 'fine'],
  ["another account's inventory says nothing", 'unchecked'],
  ['monitoring lost since the scan makes a verdict one to check', 'unchecked'],
  ['a watched scan older than a day makes a verdict one to check', 'unchecked'],
  ["a ranked listing above its rank's copies not in use is advice only", 'unchecked'],
])('judges a native answer: %s', async (name, expected) => {
  const native = nativeCases.cases.find((c) => c.name === name)!;
  const evidence = { ...nativeCases.base, ...native.input }.evidence as OrderVerdicts['evidence'];
  const verdicts = native.expect.orders as Record<string, OrderQuantity>;
  const rows = native.input.orders!.map(({ id, slug, quantity }) => ({ ...order, id, slug, quantity }));
  let c!: ReturnType<typeof createOrdersController>;
  const stop = controllerTestRoot(() => {
    c = createOrdersController({ transport: { fetchOrders: vi.fn().mockResolvedValue(ordersRead(rows)) } as unknown as DesktopCapabilities }, { desktopLiveTopPrices: vi.fn(), listenForTauriEvent: vi.fn(() => () => {}), desktopOrderVerdicts: vi.fn().mockResolvedValue({ ...unchecked, evidence, orders: verdicts }) });
  });
  cleanups.push(() => { c.dispose(); stop(); });
  flushSync();
  await settle();
  expect(c.judged(c.orders[0])).toBe(expected);
});
