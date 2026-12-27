import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, within } from '@testing-library/svelte';
import { DESKTOP_CONTEXT } from '../../contracts/services';
import type { Market, OwnedRecord } from '../../contracts/data';
import BaroBoard from './BaroBoard.svelte';
afterEach(cleanup);
const emptyValue = { rows: [], best: [], moreTradeable: 0, fodderDucats: null, fodderItems: null, cheapFodder: null };
const baroValue = vi.fn().mockResolvedValue(emptyValue);
it('keeps the stock surface usable without inventory and does not invoke planning', async () => {
  const ducatPlan = vi.fn();
  render(BaroBoard, { props: { market: null, baro: null }, context: new Map([[DESKTOP_CONTEXT, { ducatPlan, baroValue }]]) });
  await screen.findByText('What he is selling');
  expect(ducatPlan).not.toHaveBeenCalled();
  expect(screen.queryByRole('alert')).toBeNull();
});
it('does not present failed scrap planning as zero ducat potential', async () => {
  const ducatPlan = vi.fn().mockRejectedValue(new Error('native unavailable'));
  const owned = new Map([['a', { slug: 'a', name: 'A', count: 3 } as OwnedRecord]]);
  render(BaroBoard, { props: { market: null, baro: null, owned }, context: new Map([[DESKTOP_CONTEXT, { ducatPlan, baroValue }]]) });
  expect((await screen.findByRole('alert')).textContent).toContain('Scrap planning unavailable');
  expect(screen.queryByText(/Your spares cover/)).toBeNull();
  expect(screen.queryByRole('meter')).toBeNull();
});

it('meters spare ducats against what the worth-buying stock costs', async () => {
  const baro = {
    activation: '2026-10-02T00:00:00Z', expiry: '2026-10-04T00:00:00Z', location: 'Relay',
    inventory: [{ item: 'Primed Flow', slug: 'primed_flow', ducats: 375 }, { item: 'Primed Cleanse', slug: 'primed_cleanse', ducats: 375 }],
  };
  const rows = baro.inventory.map((r) => ({ ...r, price: 60, baseline: 46, vol: 40, platPerDucat: 0.16, verdict: 'flip' }));
  const ducatPlan = vi.fn().mockResolvedValue({ candidates: [{ slug: 'a', name: 'A', spare: 2, ducats: 30, totalDucats: 60 }], plan: { picks: [], heldBack: [], ducats: 0 } });
  const owned = new Map([['a', { slug: 'a', name: 'A', count: 3 } as OwnedRecord]]);
  render(BaroBoard, { props: { market: null, baro, owned }, context: new Map([[DESKTOP_CONTEXT, { ducatPlan, baroValue: vi.fn().mockResolvedValue({ ...emptyValue, rows }) }]]) });
  const meter = await screen.findByRole('meter', { name: 'Ducats from your spares' });
  expect(meter.getAttribute('aria-valuetext')).toBe('60 of 750');
  expect(meter.getAttribute('aria-valuemax')).toBe('750');
  expect(screen.getByText(/Your spares cover/).textContent).toContain('Your spares cover 0 of them.');
  expect(screen.getByText(/We can.t see your ducat balance/)).toBeTruthy();
});

it('keeps plain rounded prices with a p suffix and missing prices without a suffix', async () => {
  const market = { items: {
    primed_flow: { low_sell: 2499.6, median_90d: 1999.6, vol: 40 },
  } } as unknown as Market;
  const baro = {
    activation: '2026-10-02T00:00:00Z', expiry: '2026-10-04T00:00:00Z', location: 'Relay',
    inventory: [
      { item: 'Primed Flow', slug: 'primed_flow', ducats: 350 },
      { item: 'Cosmetic', ducats: 200 },
    ],
  };
  render(BaroBoard, { props: { market, baro }, context: new Map([[DESKTOP_CONTEXT, { ducatPlan: vi.fn(), baroValue: vi.fn().mockResolvedValue({ ...emptyValue, rows: [
    { ...baro.inventory[0], price: 2499.6, baseline: 1999.6, vol: 40, platPerDucat: 2499.6 / 350, verdict: 'flip' },
    { ...baro.inventory[1], price: null, baseline: null, vol: null, platPerDucat: null, verdict: 'unpriced' },
  ] }) }]]) });
  const priced = await screen.findByRole('row', { name: /Primed Flow/ });
  expect(within(priced).getByText('2500p')).toBeTruthy();
  expect(within(priced).getByText('2000p')).toBeTruthy();
  await fireEvent.click(screen.getByRole('button', { name: /Show 1 more/ }));
  const unpriced = screen.getByRole('row', { name: /Cosmetic/ });
  expect(within(unpriced).getAllByText('-').length).toBeGreaterThanOrEqual(2);
  expect(unpriced.textContent).not.toContain('-p');
});

// Sands of Inaros on 24 December read 22.5p while its one ask was 50p. The
// reason is on the header, and in the Column guide for a player who cannot hover.
it('says what Now and p/100d mean, by hover and by keyboard', async () => {
  const now = 'What one copy would likely sell for now: the lowest ask, checked against recent sales.';
  const per100 = 'Platinum the item sells for per 100 ducats it costs. The list is sorted by this.';
  render(BaroBoard, { props: { market: null, baro: null }, context: new Map([[DESKTOP_CONTEXT, { ducatPlan: vi.fn(), baroValue }]]) });
  expect((await screen.findByRole('columnheader', { name: 'Now' })).getAttribute('title')).toBe(now);
  expect(screen.getByRole('columnheader', { name: 'p/100d' }).getAttribute('title')).toBe(per100);
  const guide = screen.getByRole('button', { name: 'Column guide' });
  guide.focus();
  expect(document.activeElement).toBe(guide);
  const dialog = document.getElementById(document.querySelector('dialog')!.getAttribute('aria-labelledby')!)!.closest('dialog')!;
  expect(dialog.textContent).toContain(now);
  expect(dialog.textContent).toContain(per100);
});

it('shows failed pricing without claiming an empty stock', async () => {
  render(BaroBoard, { props: { market: null, baro: null }, context: new Map([[DESKTOP_CONTEXT, { ducatPlan: vi.fn(), baroValue: vi.fn().mockRejectedValue(new Error('unavailable')) }]]) });
  expect((await screen.findByRole('alert')).textContent).toContain('Stock pricing unavailable');
  expect(screen.queryByText(/No items in the current value filter/)).toBeNull();
});

it('plans the scrap basket once, after the stock is priced', async () => {
  let priced!: (value: typeof emptyValue) => void;
  const value = vi.fn(() => new Promise<typeof emptyValue>((resolve) => { priced = resolve; }));
  const ducatPlan = vi.fn().mockResolvedValue({ candidates: [], plan: { picks: [], heldBack: [] } });
  const owned = new Map([['a', { slug: 'a', name: 'A', count: 3 } as OwnedRecord]]);
  render(BaroBoard, { props: { market: null, baro: null, owned }, context: new Map([[DESKTOP_CONTEXT, { ducatPlan, baroValue: value }]]) });
  await screen.findByText('Pricing Baro’s stock…');
  expect(ducatPlan).not.toHaveBeenCalled();
  priced(emptyValue);
  await vi.waitFor(() => expect(ducatPlan).toHaveBeenCalledTimes(1));
  await new Promise((resolve) => setTimeout(resolve, 20));
  expect(ducatPlan).toHaveBeenCalledTimes(1);
});

it('labels his items that rarely sell as slow to sell, with their own sales', async () => {
  const baro = {
    activation: '2026-10-02T00:00:00Z', expiry: '2026-10-04T00:00:00Z', location: 'Relay',
    inventory: [{ item: 'Sands Of Inaros', slug: 'sands_of_inaros', ducats: 100 }],
  };
  render(BaroBoard, { props: { market: null, baro }, context: new Map([[DESKTOP_CONTEXT, { ducatPlan: vi.fn(), baroValue: vi.fn().mockResolvedValue({ ...emptyValue, rows: [
    { ...baro.inventory[0], price: 18, baseline: 15, vol: 1, platPerDucat: 0.18, verdict: 'thin' },
  ] }) }]]) });
  const row = await screen.findByRole('row', { name: /Sands Of Inaros/ });
  expect(row.querySelector('.tag.slow')!.textContent).toBe('slow to sell: 1 sale in 48 hours. Expect to wait for a buyer, and treat the price as a guess.');
});

it('explains a price at or below its baseline without promising that it recovers', async () => {
  const baro = { activation: '2026-10-02T00:00:00Z', expiry: '2026-10-04T00:00:00Z', location: 'Relay', inventory: [{ item: 'Primed Flow', slug: 'primed_flow', ducats: 350 }] };
  const rows = [{ ...baro.inventory[0], price: 80, baseline: 90, vol: 40, platPerDucat: 0.23, verdict: 'hold' }];
  render(BaroBoard, { props: { market: null, baro }, context: new Map([[DESKTOP_CONTEXT, { ducatPlan: vi.fn(), baroValue: vi.fn().mockResolvedValue({ ...emptyValue, rows }) }]]) });
  const row = await screen.findByRole('row', { name: /Primed Flow/ });
  expect(row.textContent).toContain('a later rise is not certain');
  expect(row.textContent).not.toMatch(/recover/);
});
