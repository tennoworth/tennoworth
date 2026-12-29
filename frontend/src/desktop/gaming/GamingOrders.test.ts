import { afterEach, expect, it, vi } from 'vitest';
import { ordersRead } from '../../dev/testing/own-orders';
import { cleanup, screen, waitFor } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import GamingOrders from './GamingOrders.svelte';
import OrdersViewHarness from '../../dev/testing/OrdersViewHarness.svelte';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { HealthPrefs } from '../../domain/listing-health';
import type { Market } from '../../contracts/data';
import type { OrderQuantity, OwnOrder, QuantityKind } from '../../contracts/generated/desktop';
import { installTauri, removeTauri } from '../../dev/testing/test-utils';
import { focusNextStep } from './navigator';
import { DesktopCmdError } from '../../contracts/errors';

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
  const transport = { fetchOrders: vi.fn().mockResolvedValue(ordersRead([listing('barrel', 'Barrel'), listing('stock', 'Stock')])), updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(), onsignin: vi.fn(),
  } });
  await screen.findByText(/leave 2 copies/);
  const fix = screen.getByRole('button', { name: /Stock/ });
  expect(fix.hasAttribute('data-pad-default')).toBe(true);
  expect(screen.queryByRole('button', { name: /Barrel/ })).toBeNull();
  const row = screen.getByText('Barrel').closest('.gm-row') as HTMLElement;
  expect(row.tabIndex).toBe(0);
  expect(row.hasAttribute('data-pad-default')).toBe(false);
  expect(row.querySelector('.gm-verb')).toBeNull();

  // A line above the section that is dismissed hands the cursor on.
  row.closest('section')!.parentElement!.classList.add('gm-pane');
  focusNextStep(document.body);
  expect(document.activeElement).toBe(fix);
});

// One listing can need two fixes at once (here a lower price, and a share of
// copies another listing takes): each is its own row, never a duplicate key.
it('lists every issue of one listing as its own row', async () => {
  desktop({ barrel: verdict('over_listed', 1) }, [{ slug: 'barrel', rank: 0, subtype: null, low_sell: 10, top_buy: null, sells: [10, 11, 12], buys: [] }]);
  const transport = { fetchOrders: vi.fn().mockResolvedValue(ordersRead([listing('barrel', 'Barrel')])), updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(), onsignin: vi.fn(),
  } });
  await screen.findByText(/other listings take the same copies/);
  await screen.findByRole('button', { name: /Barrel/ });
  expect(screen.getAllByText('Barrel')).toHaveLength(2);
  // Two rows to act on or read, but one listing that needs a fix.
  expect(screen.getByRole('status').textContent).toContain('1 needs a fix');
});

// With nothing to lower to, keeping fewer is the fix the pad can reach.
it('offers the keep rules on a kept-copies listing with nothing to lower to', async () => {
  desktop({ barrel: verdict('kept', 0) });
  const transport = { fetchOrders: vi.fn().mockResolvedValue(ordersRead([listing('barrel', 'Barrel')])), updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  const onkeeprules = vi.fn();
  render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market, onkeeprules },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(), onsignin: vi.fn(),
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
  const transport = { fetchOrders: vi.fn().mockResolvedValue(ordersRead([listing('barrel', 'Barrel')])), updateOrder: vi.fn(), applyQuantityFix: vi.fn() } as unknown as DesktopCapabilities;
  render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(), onsignin: vi.fn(),
  } });
  await screen.findByText(/check the listing yourself/);
  expect(screen.queryByRole('button', { name: /Barrel/ })).toBeNull();
  // Advice is to check, never a fix the pad can make.
  expect(screen.getByRole('status').textContent).toContain('1 to check');
});

// The pad can reach the keep rules from it, but nothing is sure to need a fix,
// so the cursor starts on a listing that does.
it('opens the keep rules from a listing of kept ranked copies, counted as one to check', async () => {
  desktop({ energize: { ...verdict('kept', 1), certain: false }, barrel: verdict('excess', 1) });
  const onkeeprules = vi.fn();
  const transport = { fetchOrders: vi.fn().mockResolvedValue(ordersRead([{ ...listing('energize', 'Arcane Energize'), rank: 5 }, listing('barrel', 'Barrel')])), updateOrder: vi.fn(), applyQuantityFix: vi.fn() } as unknown as DesktopCapabilities;
  render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, onkeeprules, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(), onsignin: vi.fn(),
  } });
  await screen.findByText(/keep rules leave 1 copy/);
  const row = screen.getByRole('button', { name: /Arcane Energize/ });
  expect(row.hasAttribute('data-pad-default')).toBe(false);
  expect(screen.getByRole('button', { name: /Barrel/ }).hasAttribute('data-pad-default')).toBe(true);
  expect(screen.getByRole('status').textContent).toContain('1 needs a fix');
  row.click();
  expect(onkeeprules).toHaveBeenCalledOnce();
});

// A refresh that fails keeps the orders already loaded and shows the error
// above them, with Retry; only a first load that fails has nothing to keep.
it('keeps the loaded orders when a refresh fails', async () => {
  desktop({});
  const fetchOrders = vi.fn().mockResolvedValueOnce(ordersRead([listing('barrel', 'Barrel')])).mockRejectedValue(new Error('network down'));
  const transport = { fetchOrders, updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  const market = { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market;
  const view = render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, market, sessionEpoch: 0 },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(), onsignin: vi.fn(),
  } });
  await screen.findByText('Barrel');
  await view.rerender({ input: { transport, market, sessionEpoch: 1 } });
  expect((await screen.findByRole('alert')).textContent).toContain("Couldn't refresh orders: network down");
  expect(screen.getByText('Barrel')).toBeTruthy();
  expect(screen.getByRole('button', { name: 'Try again' })).toBeTruthy();
});

it.each([true, false])('tries the saved sign-in once without a dialog, and offers Unlock and Sign in again when it fails (opens: %s)', async (opens) => {
  installTauri(vi.fn(async (cmd: string) => cmd === 'order_verdicts' ? { evidence: { kind: 'watched' }, orders: {}, checked: { count: 0, of: 0 }, watched_until: null } : null), undefined);
  const fetchOrders = vi.fn().mockRejectedValue(new DesktopCmdError('needs_unlock', 'Opening your saved warframe.market sign-in.'));
  const market = { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market;
  const onconnect = vi.fn(); const onsignin = vi.fn();
  const onauthrequired = vi.fn(async () => {
    if (!opens) return;
    fetchOrders.mockResolvedValue(ordersRead([listing('barrel', 'Barrel')]));
    await view.rerender({ input: { transport, market, onauthrequired, sessionEpoch: 1 }, wfmStatus: { logged_in: true, unlocked: true } });
  });
  const transport = { fetchOrders, updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  const view = render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, market, onauthrequired, sessionEpoch: 0 },
    active: true, wfmStatus: { logged_in: true, unlocked: false }, onconnect, onsignin,
  } });
  await waitFor(() => expect(onauthrequired).toHaveBeenCalledWith('needs_unlock'));
  if (opens) {
    await screen.findByText('Barrel');
  } else {
    await screen.findByText('Unlock warframe.market to see your listings.');
    screen.getByRole('button', { name: 'Unlock warframe.market' }).click();
    screen.getByRole('button', { name: 'Sign in again' }).click();
    expect(onconnect).toHaveBeenCalledOnce();
    expect(onsignin).toHaveBeenCalledOnce();
  }
  expect(onauthrequired).toHaveBeenCalledOnce();
});

// The status can still say unlocked when the fetch finds the session locked.
it('trusts the fetch over a stale status, and offers Sign in once the saved sign-in is gone', async () => {
  installTauri(vi.fn(async () => null), undefined);
  const fetchOrders = vi.fn().mockRejectedValue(new DesktopCmdError('needs_unlock', 'Opening your saved warframe.market sign-in.'));
  const transport = { fetchOrders, updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  const market = { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market;
  const view = render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, market, onauthrequired: vi.fn() },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(), onsignin: vi.fn(),
  } });
  await screen.findByText('Unlock warframe.market to see your listings.');
  // The quiet attempt found nothing to open, and native removed the file.
  await view.rerender({ wfmStatus: { logged_in: false, unlocked: false } });
  await screen.findByText('Sign in to warframe.market to see your listings.');
  expect(screen.getByRole('button', { name: 'Sign in to warframe.market' })).toBeTruthy();
});

it('marks Unlock busy while the quiet attempt runs, and holds Sign in again', async () => {
  installTauri(vi.fn(async () => null), undefined);
  const fetchOrders = vi.fn().mockRejectedValue(new DesktopCmdError('needs_unlock', 'Opening your saved warframe.market sign-in.'));
  const transport = { fetchOrders, updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  const market = { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market;
  const onsignin = vi.fn();
  const view = render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, market, onauthrequired: vi.fn() },
    active: true, wfmStatus: { logged_in: true, unlocked: false }, unlocking: true, onconnect: vi.fn(), onsignin,
  } });
  const unlock = await screen.findByRole('button', { name: 'Unlocking…' });
  expect(unlock.getAttribute('aria-busy')).toBe('true');
  screen.getByRole('button', { name: 'Sign in again' }).click();
  expect(onsignin).not.toHaveBeenCalled();
  await view.rerender({ unlocking: false });
  await screen.findByRole('button', { name: 'Unlock warframe.market' });
  screen.getByRole('button', { name: 'Sign in again' }).click();
  expect(onsignin).toHaveBeenCalledOnce();
});

// "All priced well" is a claim about every price, so it waits for a live check
// that answered for each of them.
type Live = 'hang' | 'fail' | ((query: { slug: string; rank: number; subtype: string | null }) => Record<string, unknown>);
function priced(orders: OwnOrder[], first: Live, healthPrefs?: HealthPrefs) {
  const live = { answer: first, calls: 0 };
  let release = () => {};
  installTauri(vi.fn(async (cmd: string, args: { queries: { slug: string; rank: number; subtype: string | null }[] }) => {
    if (cmd === 'order_verdicts') return { evidence: { kind: 'watched' }, orders: Object.fromEntries(orders.map((o) => [o.id, { ...verdict('kept', 3), kind: null }])), checked: { count: orders.length, of: orders.length }, watched_until: null };
    if (cmd !== 'live_top_prices') return null;
    live.calls += 1;
    const { answer } = live;
    if (answer === 'hang') await new Promise<void>((done) => { release = done; });
    if (answer === 'fail') throw new DesktopCmdError('wfm', 'No answer.');
    return args.queries.map((q) => ({ ...q, low_sell: 20, top_buy: null, sells: [20], buys: [], error: null, ...(typeof answer === 'function' ? answer(q) : {}) }));
  }), undefined);
  const transport = { fetchOrders: vi.fn().mockResolvedValue(ordersRead(orders)), updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  const view = render(OrdersViewHarness, { props: { view: GamingOrders,
    input: { transport, healthPrefs, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market },
    active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(), onsignin: vi.fn(),
  } });
  return { live, view, release: () => release() };
}
const heading = () => screen.getByRole('heading', { name: 'Orders' }).parentElement!.textContent!.replace(/\s+/g, ' ').trim();

it('says the prices are being checked until the live check answers, then that they are fine', async () => {
  const { release } = priced([listing('barrel', 'Barrel')], 'hang');
  await screen.findByText(/checking prices…/);
  expect(heading()).toBe('Orders 1 listing · checking prices…');
  release();
  await screen.findByText(/all priced well/);
  expect(heading()).toBe('Orders 1 listing · all priced well');
});

it('says a failed check failed, keeps saying so through the retry, and only then calls prices fine', async () => {
  const { live, release } = priced([listing('barrel', 'Barrel')], 'fail');
  const alert = await screen.findByRole('alert');
  expect(alert.textContent).toContain('Live check failed: No answer.');
  expect(heading()).toBe('Orders 1 listing');
  live.answer = 'hang';
  alert.closest('section')!.parentElement!.classList.add('gm-pane');
  screen.getByRole('button', { name: 'Try again' }).focus();
  document.activeElement!.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  const busy = await screen.findByRole('button', { name: 'Checking… 0/1' });
  expect(document.activeElement).toBe(busy);
  expect(screen.getByRole('alert').textContent).toContain('Live check failed: No answer.');
  expect(heading()).toBe('Orders 1 listing · checking prices…');
  release();
  await screen.findByText(/all priced well/);
  expect(screen.queryByRole('alert')).toBeNull();
  expect(live.calls).toBe(2);
  await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: /Barrel/ })));
});

it('does not call prices fine when the check answered for some listings only', async () => {
  priced([listing('barrel', 'Barrel'), listing('stock', 'Stock')], (q) => q.slug === 'stock' ? { error: 'timed out', low_sell: null, sells: [] } : {});
  expect((await screen.findByRole('alert')).textContent).toContain('Live prices are missing for 1 listing');
  expect(screen.getByRole('button', { name: /Stock/ }).textContent).toContain('live price not read');
  expect(screen.getByRole('button', { name: /Barrel/ }).textContent).not.toContain('live price not read');
  expect(heading()).toBe('Orders 2 listings');
});

it('names a price the player\'s own rule cannot judge instead of calling it fine', async () => {
  priced([listing('barrel', 'Barrel')], () => ({}), { rule: { basis: 'median-90d', offset: 0 }, tolerance: 0, muted: [] });
  await screen.findByText(/1 has no price to compare/);
  expect(heading()).toBe('Orders 1 listing · 1 has no price to compare');
});

it('counts listings without judging their prices when none is for sale', async () => {
  const none = priced([], () => ({}));
  await screen.findByText(/No listings yet/);
  expect(heading()).toBe('Orders 0 listings');
  expect(none.live.calls).toBe(0);
  cleanup();
  priced([{ ...listing('barrel', 'Barrel'), side: 'buy' }], () => ({}));
  await waitFor(() => expect(heading()).toBe('Orders 1 listing'));
});

// An item missing from the catalogue has no market page to read, so asking
// again would never bring a price for it.
it('does not call an item it cannot ask about a failed check, nor a good price', async () => {
  const { live } = priced([listing('barrel', 'Barrel'), { ...listing('new', 'New item'), slug: null }], () => ({}));
  await screen.findByText(/1 has no price to compare/);
  expect(heading()).toBe('Orders 2 listings · 1 has no price to compare');
  expect(screen.queryByRole('alert')).toBeNull();
  expect(live.calls).toBe(1);
  expect(screen.getByRole('button', { name: /New item/ }).textContent).toContain('no price to compare');
  expect(screen.getByRole('button', { name: /Barrel/ }).textContent).not.toContain('no price to compare');
});

it('says a price was not read beside a quantity to fix', async () => {
  const order = listing('stock', 'Stock');
  installTauri(vi.fn(async (cmd: string, args: { queries: object[] }) => {
    if (cmd === 'order_verdicts') return { evidence: { kind: 'watched' }, orders: { [order.id]: verdict('excess', 2) }, checked: { count: 1, of: 1 }, watched_until: null };
    return cmd === 'live_top_prices' ? args.queries.map((q) => ({ ...q, low_sell: null, top_buy: null, sells: [], buys: [], error: 'timed out' })) : null;
  }), undefined);
  const transport = { fetchOrders: vi.fn().mockResolvedValue(ordersRead([order])), updateOrder: vi.fn() } as unknown as DesktopCapabilities;
  render(OrdersViewHarness, { props: { view: GamingOrders, input: { transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market }, active: true, wfmStatus: { logged_in: true, unlocked: true }, onconnect: vi.fn(), onsignin: vi.fn() } });
  await waitFor(() => expect(screen.getByRole('button', { name: /Stock/ }).textContent).toMatch(/live price not read.*Set qty/s));
});
