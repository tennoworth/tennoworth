import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/svelte';
import PublicPage from './PublicPage.svelte';
import { publicData } from '../pages/model';
import type { PublicMarket } from '../../contracts/data';

vi.mock('../../adapters/market', () => ({ loadPublicMarket: vi.fn(() => new Promise(() => {})), revalidatePublicMarket: vi.fn(), startHostedMarketRevalidation: vi.fn(() => () => {}) }));

vi.stubGlobal('__APP_COMMIT__', 'fixture');
afterEach(cleanup);

const initial = publicData({
  updated_at: '2026-12-01T00:00:00Z', platform: 'pc', catalog: {},
  items: {
    bo_prime_set: { price_basis: 'unit', median_now: 30, vol: 4, tags: ['prime', 'set'] },
    neo_a2_relic: { price_basis: 'unit', median_now: 4, vol: 6, tags: ['relic', 'neo'] },
  },
} as unknown as PublicMarket);
const page = (slug: string) => render(PublicPage, { props: { heading: slug, kind: 'item', slug, initial, published: [] } });

// history.json holds a tiered item by one tier only, which the page refuses,
// so offering the load there could only end unavailable.
it('offers the dated history only for an item the history holds untiered', () => {
  page('bo_prime_set');
  expect(screen.getByRole('button', { name: 'Load dated history' })).toBeTruthy();
  cleanup();
  page('neo_a2_relic');
  expect(screen.queryByRole('button', { name: 'Load dated history' })).toBeNull();
  expect(screen.getByText(/not available for items that trade in tiers/)).toBeTruthy();
});

// An item the snapshot no longer names has no tier to blame.
it('gives a missing item neither the load nor the tier reason', () => {
  page('gone_item');
  expect(screen.queryByRole('button', { name: 'Load dated history' })).toBeNull();
  expect(screen.queryByText(/trade in tiers/)).toBeNull();
});
