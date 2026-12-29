import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { tick } from 'svelte';
import { cleanup, fireEvent, screen } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import GamingShell from './GamingShell.svelte';
import type { SellRow } from '../../contracts/selling';
import type { Market } from '../../contracts/data';
import type { View } from '../selling/filters.svelte';
import { reactiveBox } from '../../dev/testing/controller-test-root.svelte';

// Only Sell matters here; the other panes would each need their own backend.
vi.mock('./GamingRewards.svelte', () => ({ default: () => {} }));
vi.mock('./GamingOrders.svelte', () => ({ default: () => {} }));
vi.mock('./GamingWatches.svelte', () => ({ default: () => {} }));
vi.mock('./GamingLedger.svelte', () => ({ default: () => {} }));
vi.mock('./GamingSetup.svelte', () => ({ default: () => {} }));
vi.mock('./GamingOffer.svelte', () => ({ default: () => {} }));

const row: SellRow = {
  key: 'k1', slug: 'cheap_mod', subtype: null, name: 'Cheap Mod',
  owned: 3, sellable: 2, leveled: 0, type: 'RawUpgrades', kept_lvl: null,
  ducats: null, plat_per_100d: null, avg_price: 3, low_sell: 3, low5_avg: 3, clearing_price: 3,
  top_buy: 2, volume_48h: 40, ratio: 1.4, potential_plat: 6, raw_value: 6,
  sell_score: 45, patience: false, timing: 'peak', medians_7d: [3, 3, 3],
  median_90d: 3, delta_90d_pct: 12, tags: ['peak'], is_augment: false,
  vault_status: 'available',
};

const props = {
  ordersIssues: 0, market: { items: {} } as unknown as Market, priceRule: { basis: 'lowest-ask' as const, offset: 0 }, bulkSlugs: null,
  results: [row], ready: false, pending: true, hasInventory: true, canList: true, blockReason: null, actionLabel: null,
  oncheck: vi.fn(), adviceError: null, adviceRetrying: false, historyNote: null, calculationError: null, marketLoadError: null, marketReloading: false, onreloadmarket: vi.fn(), onretry: vi.fn(),
  tradeAllowance: null, scanning: false, scanText: 'Scanned', wfmStatus: null,
  autoScan: { settings: null, save: vi.fn() } as never,
  overlayPort: {
    getOverlaySettings: () => new Promise<never>(() => {}),
    updateOverlaySettings: () => new Promise<never>(() => {}),
    overlayStatus: () => new Promise<never>(() => {}),
  },
  orders: { phase: 'idle', orders: [], health: [], healthSummary: {}, counts: {} } as never,
  onlist: vi.fn(), onscan: vi.fn(), onauth: vi.fn(), onsignout: vi.fn(), ondesktop: vi.fn(), filters: { skippedView: null },
};

let pads: { connected: boolean; buttons: { pressed: boolean }[]; axes: number[] }[] = [];
beforeEach(() => {
  pads = [];
  Element.prototype.scrollIntoView ??= () => {};
  vi.spyOn(Element.prototype, 'getClientRects').mockReturnValue([new DOMRect(0, 0, 10, 10)] as unknown as DOMRectList);
  vi.spyOn(document, 'hasFocus').mockReturnValue(true);
  Object.defineProperty(navigator, 'getGamepads', { configurable: true, value: () => pads });
});
afterEach(() => { cleanup(); vi.restoreAllMocks(); });

const settle = async () => { await tick(); await Promise.resolve(); await tick(); };
const frame = () => new Promise((done) => requestAnimationFrame(() => done(undefined)));
const pick = () => screen.getByRole('button', { name: /Cheap Mod/ });

// The picks arrive after the first focus: the top pick takes it, so A works.
it('gives the top pick the focus when the picks arrive before the player acts', async () => {
  const { rerender } = render(GamingShell, { props });
  await settle();
  await rerender({ ...props, ready: true, pending: false });
  await settle();
  expect(document.activeElement).toBe(pick());
});

// Any input from the player ends the wait for the top pick: focus they moved,
// or left, is theirs.
it.each([
  ['a key', () => { fireEvent.keyDown(window, { key: 'Shift' }); }],
  ['a pointer', () => { fireEvent.pointerDown(document.querySelector('.gaming')!); }],
  ['the pad', async () => {
    const buttons = Array.from({ length: 16 }, () => ({ pressed: false }));
    buttons[8] = { pressed: true };
    pads = [{ connected: true, buttons, axes: [0, 0] }];
    await frame();
    await frame();
  }],
])('leaves the focus alone once the player has used %s', async (_, act) => {
  const { rerender } = render(GamingShell, { props });
  await settle();
  await act();
  await rerender({ ...props, ready: true, pending: false });
  await settle();
  expect(document.activeElement).not.toBe(pick());
});

// Two section changes in one pad frame queue two first focuses; the earlier
// wait must not outlive the later one and move focus after the player acts.
it('keeps one wait when two sections are shown in one frame', async () => {
  const { rerender } = render(GamingShell, { props });
  await settle();
  const tabs = screen.getAllByRole('tab');
  tabs[3]!.click();
  tabs[0]!.click();
  await settle();
  fireEvent.keyDown(window, { key: 'Shift' });
  await rerender({ ...props, ready: true, pending: false });
  await settle();
  expect(document.activeElement).not.toBe(pick());
});

// The notice stands above the section, so the control nearest to it can act on
// listings the player did not come to: A pressed once too often would keep a
// listing hidden for good, or show it to buyers.
const order = { id: 'o1', slug: 'hidden_mod', name: 'Hidden Mod', quantity: 1, platinum: 5 };
const hidden = { waiting: [order], line: [order], showable: true, busy: false, problem: null, makeVisible: vi.fn(), keep: vi.fn() } as never;
const dismiss = async () => {
  screen.getByRole('button', { name: 'Dismiss' }).focus();
  await fireEvent.click(document.activeElement!);
  await settle();
  await frame(); await frame();
};
const skipped = () => { const filters = reactiveBox<View | null>('meta'); return { get skippedView() { return filters.value; }, set skippedView(view) { filters.value = view; } }; };
it('leaves the skipped-page notice for the next step, never for the hidden listings’ buttons', async () => {
  const heading = () => screen.getByRole('heading', { name: 'Sell now' });

  const view = render(GamingShell, { props: { ...props, ready: true, pending: false, hidden, filters: skipped() } });
  await settle();
  await dismiss();
  expect(document.activeElement).toBe(pick());

  await view.rerender({ results: [], noPicks: 'view', ondefaultview: vi.fn(), filters: skipped() });
  await dismiss();
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Back to Default' }));

  await view.rerender({ noPicks: 'none', filters: skipped() });
  await dismiss();
  expect(screen.getByRole('button', { name: 'Make visible' })).toBeTruthy();
  expect(document.activeElement).toBe(heading());

  // Picks still calculating take the cursor when they come.
  await view.rerender({ results: [row] });
  await settle();
  await frame(); await frame();
  expect(document.activeElement).toBe(pick());
});

// Listing is blocked: the picks can only be read, and the notice says how to
// unblock them.
it('goes to the action that unblocks Sell, not to a pick that cannot be listed', async () => {
  render(GamingShell, { props: { ...props, ready: true, pending: false, hidden, canList: false, blockReason: 'Scan your game first.', actionLabel: 'Scan game', filters: skipped() } });
  await settle();
  await dismiss();
  expect(pick().getAttribute('aria-disabled')).toBe('true');
  expect(document.activeElement).toBe(screen.getByRole('button', { name: /Scan game/ }));
});

it.each([
  ['a failed calculation', { ready: false, calculationError: 'offline' }, /^Retry/],
  ['a market that did not load', { ready: true, results: [], noPicks: 'none' as const, marketLoadError: 'offline' }, /^Reload market/],
  ['failed advice', { ready: true, results: [], noPicks: 'none' as const, adviceError: 'offline' }, /^Retry/],
])('goes to the retry of %s when that is the only way on', async (_, state, name) => {
  render(GamingShell, { props: { ...props, pending: false, hidden, ...state, filters: skipped() } });
  await settle();
  await dismiss();
  expect(document.activeElement).toBe(screen.getByRole('button', { name }));
});

it('leaves the retry of failed advice for the first pick', async () => {
  render(GamingShell, { props: { ...props, ready: true, pending: false, adviceError: 'offline', filters: skipped() } });
  await settle();
  await dismiss();
  expect(document.activeElement).toBe(pick());
});

const failed = { noTradeables: false, error: 'Warframe is not running.' };
const notice = () => screen.queryByTestId('gaming-scan-notice');

// Y scans from any section, so what became of the scan shows on all of them.
it('says on every section that the last scan failed, and why', async () => {
  const view = render(GamingShell, { props: { ...props, ready: true, pending: false } });
  await settle();
  expect(notice()).toBeNull();
  await view.rerender({ scanProblem: failed });
  screen.getAllByRole('tab')[2]!.click();
  await settle();
  expect(screen.getByRole('alert').textContent).toMatch(/couldn’t be refreshed.*last successful inventory.*Warframe is not running\./s);
  await view.rerender({ scanProblem: { noTradeables: true, error: 'Nothing tradeable.' } });
  expect(notice()!.textContent).toMatch(/No tradeable items found.*Nothing tradeable\..*did not replace its quantities/s);
  expect(notice()!.getAttribute('data-tone')).toBeNull();
});

it('keeps the notice and the cursor through a retry, then goes on to the first pick', async () => {
  let settleScan = () => {};
  const onscan = vi.fn();
  const onretryscan = vi.fn(() => new Promise<void>((done) => { settleScan = done; }));
  const view = render(GamingShell, { props: { ...props, ready: true, pending: false, hidden, scanProblem: failed, onretryscan, onscan } });
  await settle();
  screen.getByRole('button', { name: 'Retry scan' }).focus();
  await fireEvent.click(document.activeElement!);
  await view.rerender({ scanning: true });
  const busy = screen.getByRole('button', { name: 'Scanning…' });
  expect(document.activeElement).toBe(busy);
  await fireEvent.click(busy);
  expect(onretryscan).toHaveBeenCalledOnce();
  expect(onscan).not.toHaveBeenCalled();
  await view.rerender({ scanning: false, scanProblem: null });
  settleScan();
  await settle();
  await frame(); await frame();
  expect(document.activeElement).toBe(pick());
});

it('dismisses the scan notice without leaving the cursor on another control’s action', async () => {
  const ondismissscan = vi.fn(async () => { await view.rerender({ scanProblem: null }); });
  const view = render(GamingShell, { props: { ...props, ready: true, pending: false, hidden, scanProblem: failed, ondismissscan } });
  await settle();
  await dismiss();
  expect(ondismissscan).toHaveBeenCalledOnce();
  expect(document.activeElement).toBe(pick());
});
