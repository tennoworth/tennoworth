import larger from '../../../../tests/fixtures/keep-settings/larger-number.json';
import { expect, it, vi } from 'vitest';
import defaults from '../../../../tests/fixtures/pacing.json';
import { type AccessStatus, WFM_ACCESS_EVENT } from '../../contracts/generated/desktop';

import { keepable, ProtectionController, PROTECTION_BACKSTOP_MS, PROTECTION_RETRY_MS, PROTECTION_REVIEW_MS, type ProtectionSchedule, coveredByEvery } from './protection.svelte';
import type { OwnedRecord } from '../../contracts/data';
import type { HoldingsRead } from '../../contracts/protection';

const accessStatus = (): AccessStatus => ({
  revision: 0, reason: '', cooldown_until_ms: 0, queue_count: 0, outstanding: 0,
  requests: 0, throttles: 0, cache_hits: 0, cache_misses: 0, queue_rejections: 0, mutations_paused: false,
  restrictions: { ...defaults },
});

const settle = () => new Promise(resolve => setTimeout(resolve, 0));

const inventory = (count: number) => new Map<string, OwnedRecord>([['part', { slug: 'part', name: 'Part', count, leveled: 0, subtype: null, kept_lvl: null, type: 'MiscItems' }]]);
const allocation = (count: number): HoldingsRead => ({ account: { status: 'read', orders: [], unread: [] }, plan: { reserves: {}, goal: null }, snapshot_id: 1,
  items: { part: { owned: count, protected: 0, estimated: count, listed: 0, available: count } }, issues: [], conflicts: false, rows: {}, protectable: [], unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false, listings_checked: { count: 0, of: 0 }, unchecked_why: null, own_sets: {} });

it('a replacement inventory cannot reuse an outstanding allocation response', async () => {
  let finish!: (value: HoldingsRead) => void;
  const port = { desktopProtectionState: vi.fn().mockImplementationOnce(() => new Promise<HoldingsRead>(resolve => { finish = resolve; })).mockResolvedValue(allocation(1)), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port);
  const old = inventory(6);
  const newer = inventory(1);
  const pending = c.setInventory(old, 1);
  await settle();
  expect(c.matchesInventory(newer, null)).toBe(false);
  await c.setInventory(newer, null);
  finish(allocation(6));
  await pending;
  expect(c.state?.items.part.estimated).toBe(1);
  expect(c.matchesInventory(newer, null)).toBe(true);
  expect(c.matchesInventory(old, 1)).toBe(false);
  expect(port.desktopProtectionState).toHaveBeenLastCalledWith({ snapshot_id: null, rows: [{ key: 'part', slug: 'part', subtype: null, rank: null, count: 1, leveled: 0, in_use: 0 }] });
});

it('malformed quantities invalidate a previous valid allocation and retry restores it', async () => {
  const port = { desktopProtectionState: vi.fn().mockResolvedValue(allocation(2)), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port);
  await c.setInventory(inventory(2), 1);
  const invalid = allocation(2);
  invalid.items.part.estimated = Number.NaN;
  port.desktopProtectionState.mockResolvedValue(invalid);
  await c.refresh();
  expect(c.state).toBeNull();
  expect(c.error).toContain('invalid');
  port.desktopProtectionState.mockResolvedValue(allocation(2));
  await c.refresh();
  expect(c.state?.items.part.estimated).toBe(2);
  expect(c.error).toBeNull();
});

it('keeps a native missing row absent for the shell to mark unavailable', async () => {
  const port = { desktopProtectionState: vi.fn().mockResolvedValue({ ...allocation(0), items: {} }), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port);
  await c.setInventory(inventory(2), null);
  expect(c.state?.items.part).toBeUndefined();
});


it('a failed quantity refresh retains saved keep rules for editing without retaining sale permission', async () => {
  const state = allocation(5);
  state.plan = { reserves: { part: 2 }, goal: null };
  const port = { desktopProtectionState: vi.fn().mockResolvedValueOnce(state).mockRejectedValue(new Error('Inventory quantities are invalid')), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port);
  await c.setInventory(inventory(5), 1);
  await c.refresh();
  expect(c.state).toBeNull();
  expect(c.savedPlan).toEqual({ reserves: { part: 2 }, goal: null });
  expect(c.error).toContain('invalid');
});

function schedule(hidden: boolean) {
  const listeners = new Map<string, (payload?: unknown) => void>();
  const docListeners = new Map<string, () => void>();
  let tick: (() => void) | null = null;
  const state = { now: 0, reviewing: false };
  const doc = {
    hidden,
    addEventListener: vi.fn((type: string, cb: () => void) => { docListeners.set(type, cb); }),
    removeEventListener: vi.fn((type: string) => { docListeners.delete(type); }),
  };
  const env: ProtectionSchedule = {
    listen: vi.fn(<T>(event: string, cb: (payload: T) => void) => { listeners.set(event, payload => cb(payload as T)); return () => { listeners.delete(event); }; }),
    document: doc as unknown as ProtectionSchedule['document'],
    setInterval: vi.fn((fn: () => void, ms: number) => { expect(ms).toBe(PROTECTION_REVIEW_MS); tick = fn; return 7; }),
    clearInterval: vi.fn(() => { tick = null; }),
    now: () => state.now,
    reviewing: () => state.reviewing,
  };
  const advance = (ms: number) => { state.now += ms; tick?.(); };
  return { env, doc, state, listeners, docListeners, advance };
}

it('a save reports a refusal, and a stored one succeeds even when the reread fails', async () => {
  const port = { desktopProtectionState: vi.fn().mockResolvedValue(allocation(1)), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn().mockRejectedValueOnce(new Error('Wait for the current listing operation.')).mockResolvedValue(undefined) };
  const c = new ProtectionController(port);
  await c.setInventory(inventory(1), 1);
  const before = c.savedPlan;
  const plan = { reserves: { part: 1 }, goal: null };
  expect(await c.save(plan, 2, true)).toBe('Wait for the current listing operation.');
  expect(c.savedPlan).toEqual(before);
  expect(c.savedRanked).toBe(false);
  expect(c.error).toBeNull();
  expect(c.state).not.toBeNull();
  port.desktopProtectionState.mockRejectedValue(new Error('offline'));
  expect(await c.save(plan, 2, true)).toBeNull();
  expect(port.desktopSaveProtectionPlan).toHaveBeenLastCalledWith(plan, 2, true);
  expect(c.savedPlan).toEqual(plan);
  expect(c.savedRanked).toBe(true);
  await vi.waitFor(() => expect(c.error).toBe('offline'));
});

// Reading the orders can take minutes while warframe.market is slow, and the
// rules are stored already. Until quantities counted under them arrive,
// nothing may be offered: neither what was shown nor an older read's answer.
it('a save does not wait for the quantities, and offers nothing until they answer', async () => {
  const answers: Array<(state: unknown) => void> = [];
  const port = { desktopProtectionState: vi.fn().mockResolvedValueOnce(allocation(1)).mockImplementation(() => new Promise(resolve => answers.push(resolve))), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn().mockResolvedValue(undefined) };
  const c = new ProtectionController(port);
  await c.setInventory(inventory(1), 1);
  void c.refresh();
  await vi.waitFor(() => expect(answers).toHaveLength(1));
  expect(await c.save({ reserves: { part: 1 }, goal: null }, null, null)).toBeNull();
  expect([c.saving, c.loading, c.state]).toEqual([false, true, null]);
  answers[0]!(allocation(1));
  await vi.waitFor(() => expect(answers).toHaveLength(2));
  expect(c.state).toBeNull();
  answers[1]!(allocation(1));
  await vi.waitFor(() => expect(c.state).not.toBeNull());
  expect(c.loading).toBe(false);
});

async function started(hidden: boolean) {
  const port = { desktopProtectionState: vi.fn().mockResolvedValue(allocation(1)), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port);
  await c.setInventory(inventory(1), 1);
  port.desktopProtectionState.mockClear();
  const s = schedule(hidden);
  const stop = c.start(s.env);
  return { c, port, s, stop };
}

it('native changes refresh the quantities whether or not the window is shown', async () => {
  const { port, s } = await started(true);
  expect([...s.listeners.keys()].sort()).toEqual(['inventory-changed', 'trade-allowance-changed', 'trade-detected', 'wfm-access-changed']);
  for (const [event, cb] of s.listeners) cb(event === WFM_ACCESS_EVENT ? accessStatus() : undefined);
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
});

it('outside a review, a shown window refreshes on the five-minute backstop only', async () => {
  const { port, s } = await started(false);
  s.advance(PROTECTION_REVIEW_MS);
  expect(port.desktopProtectionState).not.toHaveBeenCalled();
  s.advance(PROTECTION_BACKSTOP_MS - PROTECTION_REVIEW_MS);
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
  s.advance(PROTECTION_REVIEW_MS);
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
});

const failed = (code: string): HoldingsRead => ({ ...allocation(1), account: { status: 'failed', error: { code, message: 'no' } } });

// A sale is read back once, right after it; when that read fails the listing it
// closed must not stay on screen until the backstop.
it.each([['wfm', true], ['needs_unlock', false], ['needs_login', false]])('asks again sooner after a read of the orders failed (%s: %s)', async (code, sooner) => {
  const { port, s } = await started(false);
  port.desktopProtectionState.mockResolvedValue(failed(code));
  s.listeners.get('trade-detected')!();
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
  s.advance(PROTECTION_RETRY_MS - PROTECTION_REVIEW_MS);
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
  port.desktopProtectionState.mockResolvedValue(allocation(1));
  s.advance(PROTECTION_REVIEW_MS);
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(sooner ? 2 : 1);
  if (!sooner) return;
  // Read again: back to the backstop.
  s.advance(PROTECTION_RETRY_MS);
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(2);
});

it.each([[false, true], [true, false]])('asks again sooner when neither holdings nor the orders alone could be read (orders read: %s)', async (read, sooner) => {
  const port = { desktopProtectionState: vi.fn().mockResolvedValue(allocation(1)), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port, { begin: () => ({ mark: 1, at: 0 }), adopt: vi.fn(), refresh: vi.fn().mockResolvedValue(read) });
  await c.setInventory(inventory(1), 1);
  const s = schedule(false);
  c.start(s.env);
  port.desktopProtectionState.mockClear().mockRejectedValue(new Error('no database'));
  s.listeners.get('trade-detected')!();
  await settle();
  s.advance(PROTECTION_RETRY_MS);
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(sooner ? 2 : 1);
});

it('hands every read’s orders on, marked from before it was asked, and keeps an unchanged state', async () => {
  let clock = 0;
  const orders = { begin: () => ({ mark: ++clock, at: 0 }), adopt: vi.fn(), refresh: vi.fn().mockResolvedValue(true) };
  const port = { desktopProtectionState: vi.fn().mockResolvedValue(allocation(2)), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port, orders);
  await c.setInventory(inventory(2), 1);
  const state = c.state;
  expect(state).not.toHaveProperty('account');
  const sold = { ...allocation(2), account: { status: 'read' as const, orders: [], unread: [{ id: 'x', slug: null, name: null }] } };
  port.desktopProtectionState.mockResolvedValue(sold);
  await c.refresh();
  expect(orders.adopt.mock.calls).toEqual([[allocation(2).account, { mark: 1, at: 0 }], [sold.account, { mark: 2, at: 0 }]]);
  // Prices and visibility are no part of holdings, so nothing recalculates.
  expect(c.state).toBe(state);
  // Holdings that cannot answer at all still leave the listings readable.
  port.desktopProtectionState.mockRejectedValue(new Error('Inventory quantities are invalid'));
  await c.refresh();
  expect(orders.refresh).toHaveBeenCalledTimes(1);
});

it('the backstop does not read orders while the window is hidden', async () => {
  const { port, s } = await started(true);
  s.advance(PROTECTION_BACKSTOP_MS);
  s.state.reviewing = true;
  s.advance(PROTECTION_REVIEW_MS);
  expect(port.desktopProtectionState).not.toHaveBeenCalled();
});

it('an open review refreshes every tick, so a changed snapshot blocks it', async () => {
  const { port, s } = await started(false);
  s.state.reviewing = true;
  s.advance(PROTECTION_REVIEW_MS);
  await new Promise(resolve => setTimeout(resolve, 0));
  s.advance(PROTECTION_REVIEW_MS);
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(2);
});

it('showing the window again refreshes once', async () => {
  const { port, s } = await started(true);
  s.docListeners.get('visibilitychange')?.();
  expect(port.desktopProtectionState).not.toHaveBeenCalled();
  s.doc.hidden = false;
  s.docListeners.get('visibilitychange')?.();
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
});

it('stopping removes every trigger', async () => {
  const { port, s, stop } = await started(false);
  s.state.reviewing = true;
  stop();
  expect(s.listeners.size).toBe(0);
  expect(s.docListeners.size).toBe(0);
  s.advance(PROTECTION_BACKSTOP_MS);
  expect(port.desktopProtectionState).not.toHaveBeenCalled();
});

it('market traffic cannot recursively schedule quantity reads', async () => {
  const { port, s, c } = await started(false);
  const status = accessStatus();
  const emit = (payload: AccessStatus) => s.listeners.get(WFM_ACCESS_EVENT)?.(payload);
  emit(status);
  await settle();
  port.desktopProtectionState.mockClear();
  for (let i = 1; i <= 150; i++) {
    emit({ ...status, queue_count: Math.min(i, 128), outstanding: 2, requests: i, cache_misses: i, queue_rejections: Math.max(0, i - 128) });
    await settle();
  }
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(0);
  expect(c.loading).toBe(false);
});

it('market policy and cooldown changes still refresh quantities', async () => {
  const { port, s } = await started(false);
  const status = accessStatus();
  const emit = (payload: AccessStatus) => s.listeners.get(WFM_ACCESS_EVENT)?.(payload);
  emit(status);
  await settle();
  port.desktopProtectionState.mockClear();
  emit({ ...status, revision: 1, restrictions: { ...status.restrictions, pause_all: true }, mutations_paused: true });
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
  emit({ ...status, revision: 2 });
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(2);
  emit({ ...status, revision: 2, cooldown_until_ms: 60000 });
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(3);
  emit({ ...status, revision: 2 });
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(4);
});

it('traffic after cooldown expiry refreshes once without feeding the counters back', async () => {
  const { port, s } = await started(false);
  const status = { ...accessStatus(), cooldown_until_ms: 60000 };
  const emit = (payload: AccessStatus) => s.listeners.get(WFM_ACCESS_EVENT)?.(payload);
  emit(status);
  await settle();
  port.desktopProtectionState.mockClear();
  s.state.now = 60000;
  emit({ ...status, requests: 1 });
  await settle();
  emit({ ...status, requests: 2 });
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
});

it('coalesces synchronous refresh events and bounds an in-flight burst to one follow-up', async () => {
  const { c, port, s } = await started(false);
  let finish!: (value: HoldingsRead) => void;
  port.desktopProtectionState.mockImplementationOnce(() => new Promise<HoldingsRead>(resolve => { finish = resolve; }));
  for (const cb of [...s.listeners].filter(([event]) => event !== WFM_ACCESS_EVENT).map(([, cb]) => cb)) cb();
  await settle();
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
  const waits = Array.from({ length: 50 }, () => c.refresh());
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(1);
  finish(allocation(1));
  await Promise.all(waits);
  expect(port.desktopProtectionState).toHaveBeenCalledTimes(2);
  expect(c.loading).toBe(false);
});

it('sends each size of a fish as its own row, and no relics or sets', async () => {
  const port = { desktopProtectionState: vi.fn().mockResolvedValue(allocation(1)), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port);
  const row = (slug: string, subtype: string | null, count: number, leveled = 0): OwnedRecord => ({ slug, name: slug, count, leveled, subtype, kept_lvl: null, type: 'Fish' });
  await c.setInventory(new Map([
    ['glappid|small', row('glappid', 'small', 6)], ['glappid|large', row('glappid', 'large', 2, 1)],
    ['part|', row('part', null, 3)], ['axi_k2_relic|radiant', row('axi_k2_relic', 'radiant', 4)], ['loki_prime_set|', row('loki_prime_set', null, 1)],
  ]), 1);
  expect(port.desktopProtectionState).toHaveBeenLastCalledWith({ snapshot_id: 1, rows: [
    { key: 'glappid|small', slug: 'glappid', subtype: 'small', rank: null, count: 6, leveled: 0, in_use: 0 },
    { key: 'glappid|large', slug: 'glappid', subtype: 'large', rank: null, count: 2, leveled: 1, in_use: 0 },
    { key: 'part|', slug: 'part', subtype: null, rank: null, count: 3, leveled: 0, in_use: 0 },
  ] });
});

it('sends ranked copies per rank, apart from the unranked count', async () => {
  const port = { desktopProtectionState: vi.fn().mockResolvedValue(allocation(1)), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port);
  const row = (count: number, rank?: number, in_use?: number): OwnedRecord => ({ slug: 'arcane', name: 'Arcane', count, leveled: 0, subtype: null, kept_lvl: null, type: 'Arcanes', rank, in_use });
  await c.setInventory(new Map([['arcane|', row(4)], ['arcane||5', row(3, 5, 1)], ['arcane||2', row(1, 2)]]), 1);
  // A rank row without an in-use count is all in use: the scan could not say.
  expect(port.desktopProtectionState).toHaveBeenLastCalledWith({ snapshot_id: 1, rows: [
    { key: 'arcane|', slug: 'arcane', subtype: null, rank: null, count: 4, leveled: 0, in_use: 0 },
    { key: 'arcane||5', slug: 'arcane', subtype: null, rank: 5, count: 3, leveled: 0, in_use: 1 },
    { key: 'arcane||2', slug: 'arcane', subtype: null, rank: 2, count: 1, leveled: 0, in_use: 1 },
  ] });
});


// Without native's answer the Keep editor offers what native would.
const holdingsCases = import.meta.glob('../../../../tests/fixtures/holdings/*.json', { eager: true, import: 'default' }) as Record<string, {
  name: string; input: { rows: Array<{ slug: string; rank?: number | null }>; items: Record<string, unknown>; scan: string }; expect: { protectable: string[] };
}>;
it.each(Object.values(holdingsCases).filter(c => c.input.scan !== 'missing').map(c => [c.name, c] as const))('offers what native can keep: %s', (_, c) => {
  expect(keepable(c.input.rows, c.input)).toEqual(c.expect.protectable);
});

// The scan before is valued by the same listings and keep rules, so native is
// asked about the copies that differ; an item's rows share its copies.
it('sends the previous rows of the items that changed, and none when nothing did', async () => {
  const port = { desktopProtectionState: vi.fn().mockResolvedValue(allocation(1)), desktopKeepSettings: vi.fn(), desktopSaveProtectionPlan: vi.fn() };
  const c = new ProtectionController(port);
  const row = (slug: string, count: number, rank?: number): OwnedRecord => ({ slug, name: slug, count, type: 'Mod', subtype: null, kept_lvl: null, leveled: 0, ...(rank ? { rank, in_use: 0 } : {}) });
  const now = new Map([['flow|', row('flow', 2)], ['flow||10', row('flow', 1, 10)], ['reach|', row('reach', 3)]]);
  const before = new Map([['flow|', row('flow', 4)], ['flow||10', row('flow', 1, 10)], ['reach|', row('reach', 3)], ['gone|', row('gone', 1)]]);
  await c.setInventory(now, 2, before);
  expect(port.desktopProtectionState.mock.lastCall![0].previous.map((sent: { key: string; count: number }) => [sent.key, sent.count])).toEqual([['flow|', 4], ['flow||10', 1], ['gone|', 1]]);
  await c.setInventory(now, 3, new Map(now));
  expect(port.desktopProtectionState.mock.lastCall![0]).not.toHaveProperty('previous');
});

// Native's rule (market_domain::holdings::allocate) tests the same cases.
it.each(larger.cases.map(c => [c.name, c] as const))('knows when a rule changes nothing: %s', (_, c) => {
  expect(coveredByEvery(c.every, c.leveled + c.goal_parts, c.rule)).toBe(c.covered);
});
