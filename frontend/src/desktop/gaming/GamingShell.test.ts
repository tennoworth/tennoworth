import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { tick } from 'svelte';
import { cleanup, fireEvent, screen } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import GamingShell from './GamingShell.svelte';
import type { SellRow } from '../../contracts/selling';
import type { Market } from '../../contracts/data';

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
  sell_score: 45, patience: false, crowded: false, timing: 'peak', medians_7d: [3, 3, 3],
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
