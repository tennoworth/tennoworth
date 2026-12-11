import { afterEach, expect, it, vi } from 'vitest';
import { tick } from 'svelte';
import { cleanup, fireEvent, screen } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import GamingSell from './GamingSell.svelte';
import type { SellRow } from '../../contracts/selling';
import type { Market } from '../../contracts/data';

afterEach(cleanup);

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
  results: [row], market: { items: {} } as unknown as Market, priceRule: { basis: 'lowest-ask' as const, offset: 0 },
  ready: true, hasInventory: true, canList: true, blockReason: null, actionLabel: null, tradeAllowance: null, adviceError: null as string | null, calculationError: null as string | null,
  onlist: vi.fn(), oncheck: vi.fn(), onretry: vi.fn(),
};

// The pad view quoted the rounded clearing price while the review it opens
// lists at the platinum floor, after the player's rule: 3p shown, 5p listed.
it('quotes each pick at the price its listing starts at', () => {
  render(GamingSell, { props: {
    results: [row], market: { items: {} } as unknown as Market, priceRule: { basis: 'lowest-ask', offset: 0 },
    ready: true, hasInventory: true, canList: true, blockReason: null, actionLabel: null, tradeAllowance: null, adviceError: null, calculationError: null,
    onlist: vi.fn(), oncheck: vi.fn(), onretry: vi.fn(),
  } });
  expect(screen.getByText('2 × 5p each')).toBeTruthy();
  expect(screen.getByRole('button', { name: /Cheap Mod/ }).textContent).toContain('10p');
});

// Without the advisor, picks include rows it would hold. The desktop layout
// says so with Retry; the pad layout listed them silently.
it('says when hold/sell advice failed and retries it', async () => {
  const onretry = vi.fn();
  render(GamingSell, { props: { ...props, adviceError: 'history unavailable', onretry } });
  expect(screen.getByRole('status').textContent).toContain('Hold/sell advice unavailable: history unavailable');
  await fireEvent.click(screen.getByRole('button', { name: 'Retry calculations' }));
  expect(onretry).toHaveBeenCalledOnce();
});

// With the Hold/sell preset the advice failure is the calculation's own
// error: there are no picks to warn about, and "Working out what sells" would
// never end. The error takes its place, with Retry.
it('shows a failed calculation instead of a wait that never ends', async () => {
  const onretry = vi.fn();
  render(GamingSell, { props: { ...props, ready: false, adviceError: null, calculationError: 'history unavailable', onretry } });
  expect(screen.queryByText('Working out what sells…')).toBeNull();
  expect(screen.queryByText(/Hold\/sell advice unavailable/)).toBeNull();
  expect(screen.getByRole('alert').textContent).toContain('Sale calculations unavailable: history unavailable');
  await fireEvent.click(screen.getByRole('button', { name: 'Retry calculations' }));
  expect(onretry).toHaveBeenCalledOnce();
});

// A opens the top pick. Retry, shown before the picks arrive, can hold the
// focus by then; the picks take it back, and Retry stays one move up.
it('gives the first pick the focus when the picks arrive under the advice notice', async () => {
  const { rerender } = render(GamingSell, { props: { ...props, ready: false, adviceError: 'history unavailable' } });
  const retry = screen.getByRole('button', { name: 'Retry calculations' });
  retry.focus();
  await rerender({ ...props, ready: true, adviceError: 'history unavailable' });
  await tick();
  expect(document.activeElement).toBe(screen.getByRole('button', { name: /Cheap Mod/ }));
  expect(screen.getByRole('button', { name: 'Retry calculations' })).toBeTruthy();
});
