import { afterEach, expect, it, vi } from 'vitest';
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

// The pad view quoted the rounded clearing price while the review it opens
// lists at the platinum floor, after the player's rule: 3p shown, 5p listed.
it('quotes each pick at the price its listing starts at', () => {
  render(GamingSell, { props: {
    results: [row], market: { items: {} } as unknown as Market, priceRule: { basis: 'lowest-ask', offset: 0 },
    ready: true, hasInventory: true, canList: true, blockReason: null, actionLabel: null, tradeAllowance: null, adviceError: null,
    onlist: vi.fn(), oncheck: vi.fn(), onretryadvice: vi.fn(),
  } });
  expect(screen.getByText('2 × 5p each')).toBeTruthy();
  expect(screen.getByRole('button', { name: /Cheap Mod/ }).textContent).toContain('10p');
});

// Without the advisor, picks include rows it would hold. The desktop layout
// says so with Retry; the pad layout listed them silently.
it('says when hold/sell advice failed and retries it', async () => {
  const onretryadvice = vi.fn();
  render(GamingSell, { props: {
    results: [row], market: { items: {} } as unknown as Market, priceRule: { basis: 'lowest-ask', offset: 0 },
    ready: true, hasInventory: true, canList: true, blockReason: null, actionLabel: null, tradeAllowance: null, adviceError: 'history unavailable',
    onlist: vi.fn(), oncheck: vi.fn(), onretryadvice,
  } });
  expect(screen.getByRole('status').textContent).toContain('Hold/sell advice unavailable: history unavailable');
  await fireEvent.click(screen.getByRole('button', { name: 'Retry calculations' }));
  expect(onretryadvice).toHaveBeenCalledOnce();
});
