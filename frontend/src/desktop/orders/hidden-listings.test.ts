import { expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { reactiveBox } from '../../dev/testing/controller-test-root.svelte';
import { HiddenListings } from './hidden-listings.svelte';
import type { Judged } from './controller.svelte';
import type { ItemResult, PendingPlan } from '../../contracts/data';
import type { OwnOrder } from '../../contracts/generated/desktop';

const order = (id: string, patch: Partial<OwnOrder> = {}): OwnOrder => ({ id, item_id: id, slug: id, name: id, platinum: 20, quantity: 1, visible: false, rank: null, side: 'sell', per_trade: null, subtype: null, ...patch });
const done = (id: string, patch: Partial<ItemResult> = {}): ItemResult => ({ slug: '', status: 'ok', order_id: id, ...patch });

function setup(listed: OwnOrder[] | null, saved: string | null = null) {
  const orders = reactiveBox(listed);
  const verdicts = reactiveBox<Record<string, Judged>>({});
  const row = { saved };
  const store = { getSetting: () => row.saved, setSetting: vi.fn(async (_key: string, value: string) => { row.saved = value; }) };
  const show = vi.fn(async (ids: string[]) => ids.map((id) => done(id)));
  const failed = vi.fn((error: unknown): string | null => String(error));
  const recheck = vi.fn(async () => {});
  const make = () => new HiddenListings({ get orders() { return orders.value; }, judged: (o) => verdicts.value[o.id] ?? 'fine', recheck, store, show, failed });
  return { orders, verdicts, store, show, failed, recheck, make, hidden: make() };
}
const ids = (hidden: HiddenListings) => hidden.waiting.map((o) => o.id);

it('counts hidden sell listings only, and none while the orders are unknown', () => {
  const { hidden, orders } = setup([order('a'), order('seen', { visible: true }), order('unsaid', { visible: null as never }), order('buy', { side: 'buy' })]);
  expect(ids(hidden)).toEqual(['a']);
  orders.value = null;
  flushSync();
  expect(ids(hidden)).toEqual([]);
});

it('remembers what is kept hidden across a restart, until more copies are sent, not a new price', () => {
  const { hidden, make } = setup([order('a'), order('b')]);
  hidden.keep(['a']);
  expect(ids(hidden)).toEqual(['b']);
  const later = make();
  expect(ids(later)).toEqual(['b']);
  const updated = done('a', { slug: 'a', action: 'updated' });
  const before = [order('a', { quantity: 2 })];
  later.sent(before, [{ slug: 'a', platinum: 9, quantity: 3 }], [{ ...updated, status: 'error' }]);
  later.sent(before, [{ slug: 'a', platinum: 9, quantity: 2 }], [updated]);
  later.sent(before, [{ slug: 'a', platinum: 9, quantity: 1 }], [updated]);
  expect(ids(later)).toEqual(['b']);
  later.sent(before, [{ slug: 'a', platinum: 9, quantity: 3 }], [updated]);
  expect(ids(later)).toEqual(['a', 'b']);
  expect(ids(make())).toEqual(['a', 'b']);
});

it.each(['not json', '{"a":1}', '[1,null]'])('takes the unreadable saved value %s as none kept', (saved) => {
  expect(ids(setup([order('a')], saved).hidden)).toEqual(['a']);
});

it('asks only for the orders waiting now, once at a time', async () => {
  const { hidden, orders, show } = setup([order('a'), order('b'), order('kept')]);
  hidden.keep(['kept']);
  orders.value = [order('b'), order('kept')];
  await Promise.all([hidden.makeVisible(), hidden.makeVisible()]);
  expect(show.mock.calls).toEqual([[['b']]]);
  expect(hidden.busy).toBe(false);
});

it('names the same listings from the press until Make visible is done', async () => {
  const { hidden, orders, verdicts, recheck } = setup([order('a'), order('b')]);
  const names = () => hidden.line.map((o) => o.id);
  let read = () => {};
  recheck.mockImplementationOnce(() => new Promise<void>((done) => { read = done; }));
  const pressed = hidden.makeVisible();
  orders.value = [order('a', { quantity: 3 }), order('b', { visible: true })];
  verdicts.value = { a: 'pending' };
  flushSync();
  expect(ids(hidden)).toEqual([]);
  expect(names()).toEqual(['a', 'b']);
  verdicts.value = {};
  read();
  await pressed;
  expect(names()).toEqual(['a']);
});

it('gives the reason while a refused listing is still hidden', async () => {
  const { hidden, orders, show } = setup([order('a'), order('b')]);
  show.mockResolvedValueOnce([done('a'), done('b', { status: 'error', message: 'busy' })]);
  await hidden.makeVisible();
  orders.value = [order('a', { visible: true }), order('b')];
  expect(hidden.problem).toBe('busy');
  orders.value = [order('new')];
  expect(hidden.problem).toBeNull();
});

it('keeps the line plain when the sign-in is being asked for', async () => {
  const { hidden, show, failed } = setup([order('a')]);
  show.mockRejectedValue(new Error('locked'));
  failed.mockReturnValueOnce(null);
  await hidden.makeVisible();
  expect([hidden.problem, hidden.busy, ids(hidden)]).toEqual([null, false, ['a']]);
  await hidden.makeVisible();
  expect(hidden.problem).toContain('locked');
});

it('leaves out listings the scan proves wrong and waits for ones not judged yet', () => {
  const { hidden, verdicts } = setup([order('a'), order('b'), order('c')]);
  verdicts.value = { a: 'wrong', b: 'pending' };
  expect(ids(hidden)).toEqual(['c']);
  expect(hidden.showable).toBe(true);
  verdicts.value = { a: 'unchecked', b: 'unchecked', c: 'unchecked' };
  expect(ids(hidden)).toEqual(['a', 'b', 'c']);
  expect(hidden.showable).toBe(false);
});

it('never shows more than it names', async () => {
  const { hidden, orders, show, recheck } = setup(['a', 'b', 'c', 'd'].map((id) => order(id)));
  expect(hidden.showable).toBe(false);
  await hidden.makeVisible();
  orders.value = orders.value!.slice(0, 3);
  recheck.mockImplementationOnce(async () => { orders.value = [order('a'), order('b', { platinum: 5 }), order('c', { quantity: 9 }), order('new')]; });
  await hidden.makeVisible();
  orders.value = [order('rank', { rank: 5 }), order('variant', { subtype: 'intact' })];
  recheck.mockImplementationOnce(async () => { orders.value = [order('rank', { rank: 0 }), order('variant', { subtype: 'radiant' })]; });
  await hidden.makeVisible();
  expect(show.mock.calls).toEqual([[['a']]]);
});

it('shows nothing when the check at the press fails or finds the listing wrong', async () => {
  const { hidden, verdicts, show, recheck } = setup([order('a')]);
  recheck.mockRejectedValueOnce(new Error('offline'));
  await hidden.makeVisible();
  expect(hidden.problem).toContain('offline');
  recheck.mockImplementationOnce(async () => { verdicts.value = { a: 'wrong' }; });
  await hidden.makeVisible();
  expect(show).not.toHaveBeenCalled();
  expect([hidden.problem, ids(hidden)]).toEqual([null, []]);
});

it('says the check failed, not that the listing changed, when the scan stops vouching for it', async () => {
  const { hidden, verdicts, show, recheck } = setup([order('a')]);
  recheck.mockImplementationOnce(async () => { verdicts.value = { a: 'unchecked' }; });
  await hidden.makeVisible();
  expect(show).not.toHaveBeenCalled();
  expect([hidden.problem, hidden.showable]).toEqual(['your listings could not be checked just now.', false]);
});

it('takes a resumed batch that adds copies as a send, and nothing it had already settled', () => {
  const names = ['more', 'landed', 'same', 'before'];
  const { hidden } = setup(names.map((id) => order(id)));
  hidden.keep(names);
  const item = (slug: string, quantity: number, status: string, was?: number) => ({ slug, platinum: 9, quantity, order_type: 'sell', visible: false, status,
    ...(was ? { sent_against: { state: 'existing', id: slug, platinum: 9, quantity: was, per_trade: null, visible: false } } : {}) });
  const plan = { plan_id: 'p', started_at: '', items: [item('more', 3, 'pending'), item('landed', 3, 'uncertain_mutation', 1), item('same', 1, 'pending'), item('before', 3, 'ok', 1)] } as PendingPlan;
  // The unconfirmed one had reached the market, so the orders on hand already show it.
  const before = [order('more'), order('landed', { quantity: 3 }), order('same'), order('before', { quantity: 1 })];
  hidden.resumed(before, plan, names.map((id) => done(id, { slug: id, action: 'updated' })));
  expect(ids(hidden)).toEqual(['more', 'landed']);
});
