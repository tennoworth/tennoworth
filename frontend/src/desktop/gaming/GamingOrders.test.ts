import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, screen } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import GamingOrders from './GamingOrders.svelte';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { Market } from '../../contracts/data';
import type { OrderQuantity, OwnOrder, QuantityKind } from '../../contracts/generated/desktop';
import { installTauri, removeTauri } from '../../dev/testing/test-utils';

afterEach(() => { cleanup(); removeTauri(); });

const verdict = (kind: QuantityKind, fits: number): OrderQuantity => ({ kind, listed: 3, fits, scanned: 3, given: 0, unsure: 0, certain: true });
function desktop(orders: Record<string, OrderQuantity>, live: unknown = null) {
  installTauri(vi.fn(async (cmd: string) => cmd === 'order_verdicts' ? { evidence: { kind: 'watched' }, orders, checked: { count: 0, of: 0 }, watched_until: null } : cmd === 'live_top_prices' ? live : null), undefined);
}
const listing = (id: string, name: string): OwnOrder => ({ id, item_id: id, slug: id, name, platinum: 20, quantity: 3, visible: true, rank: null, side: 'sell', per_trade: null, subtype: null });

// A listing that sells only kept copies has no quantity to lower to. On the
// pad it is a row to read, not a button that does nothing on A, and the pad
// starts on a fix it can apply.
it('shows an unfixable kept-copies listing as a row with nothing to press', async () => {
  desktop({ barrel: verdict('kept', 0), stock: verdict('kept', 2) });
  const transport = { fetchOrders: vi.fn().mockResolvedValue([listing('barrel', 'Barrel'), listing('stock', 'Stock')]), updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  render(GamingOrders, { props: {
    input: { transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(),
  } });
  await screen.findByText(/leave 2 copies/);
  const fix = screen.getByRole('button', { name: /Stock/ });
  expect(fix.hasAttribute('data-pad-default')).toBe(true);
  expect(screen.queryByRole('button', { name: /Barrel/ })).toBeNull();
  const row = screen.getByText('Barrel').closest('.gm-row') as HTMLElement;
  expect(row.tabIndex).toBe(0);
  expect(row.hasAttribute('data-pad-default')).toBe(false);
  expect(row.querySelector('.gm-verb')).toBeNull();
});

// One listing can need two fixes at once (here a lower price, and a share of
// copies another listing takes): each is its own row, never a duplicate key.
it('lists every issue of one listing as its own row', async () => {
  desktop({ barrel: verdict('over_listed', 1) }, [{ slug: 'barrel', rank: 0, subtype: null, low_sell: 10, top_buy: null, sells: [10, 11, 12], buys: [] }]);
  const transport = { fetchOrders: vi.fn().mockResolvedValue([listing('barrel', 'Barrel')]), updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  render(GamingOrders, { props: {
    input: { transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(),
  } });
  await screen.findByText(/other listings take the same copies/);
  await screen.findByRole('button', { name: /Barrel/ });
  expect(screen.getAllByText('Barrel')).toHaveLength(2);
});

// With nothing to lower to, keeping fewer is the fix the pad can reach.
it('offers the keep rules on a kept-copies listing with nothing to lower to', async () => {
  desktop({ barrel: verdict('kept', 0) });
  const transport = { fetchOrders: vi.fn().mockResolvedValue([listing('barrel', 'Barrel')]), updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  const onkeeprules = vi.fn();
  render(GamingOrders, { props: {
    input: { transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market, onkeeprules },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(),
  } });
  await screen.findByText(/leave no copy/);
  const row = screen.getByRole('button', { name: /Barrel/ });
  expect(row.textContent).toContain('Keep rules');
  expect(row.hasAttribute('data-pad-default')).toBe(true);
  row.click();
  expect(onkeeprules).toHaveBeenCalledOnce();
  expect(transport.updateOrder).not.toHaveBeenCalled();
});

// On the pad, a verdict the app cannot vouch for is a row to read.
it('shows a verdict the app cannot vouch for as a row with nothing to press', async () => {
  desktop({ barrel: { ...verdict('excess', 1), certain: false } });
  const transport = { fetchOrders: vi.fn().mockResolvedValue([listing('barrel', 'Barrel')]), updateOrder: vi.fn(), applyQuantityFix: vi.fn() } as unknown as DesktopCapabilities;
  render(GamingOrders, { props: {
    input: { transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(),
  } });
  await screen.findByText(/check the listing yourself/);
  expect(screen.queryByRole('button', { name: /Barrel/ })).toBeNull();
  // Advice is to check, never a fix the pad can make.
  expect(screen.getByRole('status').textContent).toContain('1 to check');
});

// A refresh that fails keeps the orders already loaded and shows the error
// above them, with Retry; only a first load that fails has nothing to keep.
it('keeps the loaded orders when a refresh fails', async () => {
  desktop({});
  const fetchOrders = vi.fn().mockResolvedValueOnce([listing('barrel', 'Barrel')]).mockRejectedValue(new Error('network down'));
  const transport = { fetchOrders, updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  const market = { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market;
  const view = render(GamingOrders, { props: {
    input: { transport, market, sessionEpoch: 0 },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(),
  } });
  await screen.findByText('Barrel');
  await view.rerender({ input: { transport, market, sessionEpoch: 1 } });
  expect((await screen.findByRole('alert')).textContent).toContain("Couldn't refresh orders: network down");
  expect(screen.getByText('Barrel')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy();
});
