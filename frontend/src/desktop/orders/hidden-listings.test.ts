import { expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { reactiveBox } from '../../dev/testing/controller-test-root.svelte';
import { HiddenListings } from './hidden-listings.svelte';
import type { ItemResult } from '../../contracts/data';
import type { OwnOrder } from '../../contracts/generated/desktop';

const order = (id: string, patch: Partial<OwnOrder> = {}): OwnOrder => ({ id, item_id: id, slug: id, name: id, platinum: 20, quantity: 1, visible: false, rank: null, side: 'sell', per_trade: null, subtype: null, ...patch });
const done = (id: string, patch: Partial<ItemResult> = {}): ItemResult => ({ slug: '', status: 'ok', order_id: id, ...patch });

function setup(listed: OwnOrder[] | null, saved: string | null = null) {
  const orders = reactiveBox(listed);
  const row = { saved };
  const store = { getSetting: () => row.saved, setSetting: vi.fn(async (_key: string, value: string) => { row.saved = value; }) };
  const show = vi.fn(async (ids: string[]) => ids.map((id) => done(id)));
  const failed = vi.fn((error: unknown): string | null => String(error));
  const make = () => new HiddenListings({ get orders() { return orders.value; }, store, show, failed });
  return { orders, store, show, failed, make, hidden: make() };
}
const ids = (hidden: HiddenListings) => hidden.waiting.map((o) => o.id);

it('counts hidden sell listings only, and none while the orders are unknown', () => {
  const { hidden, orders } = setup([order('a'), order('seen', { visible: true }), order('unsaid', { visible: null as never }), order('buy', { side: 'buy' })]);
  expect(ids(hidden)).toEqual(['a']);
  orders.value = null;
  flushSync();
  expect(ids(hidden)).toEqual([]);
});

it('remembers what is kept hidden across a restart, until more of it is sent', () => {
  const { hidden, make } = setup([order('a'), order('b')]);
  hidden.keep(['a']);
  expect(ids(hidden)).toEqual(['b']);
  const later = make();
  expect(ids(later)).toEqual(['b']);
  later.sent([done('a', { status: 'error' })]);
  expect(ids(later)).toEqual(['b']);
  later.sent([done('a', { action: 'updated' })]);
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
