import { ordersRead } from '../../dev/testing/own-orders';
import { describe, it, expect, vi } from 'vitest';
import { screen, fireEvent, waitFor, cleanup } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import { afterEach } from 'vitest';
import ListingReviewModal from './ListingReviewModal.svelte';
import { DesktopCmdError } from '../../contracts/errors';
import { type DesktopCapabilities } from '../../contracts/desktop';
import outcomes from '../../../../tests/fixtures/wfm-access/outcomes.json';
import type { ItemResult } from '../../contracts/data';
import type { PlanResponse } from '../../contracts/data';
import { installTauri, removeTauri } from '../../dev/testing/test-utils';
import { MAX_PLAN_ITEMS } from '../../domain/limits';

// globals: false in vitest.config.ts, so testing-library's auto-cleanup
// does not run; unmount between tests or buttons accumulate in the DOM.
afterEach(cleanup);

const rows = [
  { slug: 'accelerated_blast', name: 'Accelerated Blast', owned: 3, sellable: 2, low_sell: 15, avg_price: 20, clearing_price: 18 },
  { slug: 'ash_prime_blueprint', name: 'Ash Prime Blueprint', owned: 1, sellable: 1, low_sell: 40, avg_price: 45, clearing_price: 42 },
];

function makeTransport(overrides: Partial<DesktopCapabilities> = {}) {
  return {
    submitPlan: vi.fn().mockResolvedValue({ plan_id: 'p1', results: [] }),
    bulkVisibility: vi.fn().mockResolvedValue({ results: [] }),
    ...overrides,
  } as unknown as DesktopCapabilities;
}

function openModal(overrides: Record<string, unknown> = {}) {
  return render(ListingReviewModal, {
    props: { open: true, rows, transport: makeTransport(), ...overrides },
  });
}

describe('ListingReviewModal', () => {
  it('names each fish size on its row and its controls, and lists that size', async () => {
    const fish = (subtype: string, clearing: number) => ({ key: `yogwun|${subtype}`, slug: 'yogwun', subtype, variant: subtype, name: 'Yogwun', owned: 2, sellable: 2, low_sell: clearing, avg_price: clearing, clearing_price: clearing });
    const transport = makeTransport();
    openModal({ rows: [fish('small', 6), fish('large', 30)], transport });
    expect(screen.getByLabelText('Price for Yogwun · small, platinum')).toBeTruthy();
    expect((screen.getByLabelText('Price for Yogwun · large, platinum') as HTMLInputElement).value).toBe('30');
    expect(screen.getByLabelText('Include Yogwun · large')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /Send 2 listings/ }));
    await waitFor(() => expect(transport.submitPlan).toHaveBeenCalledWith(
      expect.arrayContaining([
        expect.objectContaining({ slug: 'yogwun', subtype: 'small', platinum: 6 }),
        expect.objectContaining({ slug: 'yogwun', subtype: 'large', platinum: 30 }),
      ]),
    ));
  });

  it('names the ranked spares the player keeps beside the copies in use', () => {
    const ranked = (in_use: number) => ({ slug: 'arcane_energize', name: 'Arcane Energize', rank: 5, in_use, owned: 3, sellable: 1, low_sell: 100, avg_price: 100, clearing_price: 100 });
    openModal({ rows: [ranked(1)] });
    expect([...document.querySelectorAll('.kept-note')].map(note => note.textContent)).toEqual(['1 in use', '1 kept']);
    cleanup();
    openModal({ rows: [ranked(2)] });
    expect([...document.querySelectorAll('.kept-note')].map(note => note.textContent)).toEqual(['2 in use']);
  });

  it('says a row Sell waits on is left out only while it is', async () => {
    const wait = { act: 'wait' as const, basis: 'calendar' as const, overruled: false };
    openModal({ rows: [{ ...rows[0], row_advice: wait }, { ...rows[1], row_advice: wait, chosen: true }] });
    expect(screen.getAllByText('Advice: wait. Left out unless you tick it.')).toHaveLength(1);
    expect(screen.getAllByText('Advice: wait. Ticked, so it will be listed.')).toHaveLength(1);
    await fireEvent.click(screen.getByLabelText('Include Accelerated Blast'));
    expect(screen.queryByText(/Left out unless/)).toBeNull();
    // Listed on its own, a row starts ticked too.
    cleanup();
    openModal({ rows: [{ ...rows[0], row_advice: wait }] });
    expect(screen.getByText('Advice: wait. Ticked, so it will be listed.')).toBeTruthy();
  });

  // One set and five more Links: the review opens at five, says why, and says
  // it plainer once the quantity reaches the set's own copy.
  it('says how many copies a set needs, and when the quantity takes them', async () => {
    const link = { slug: 'akjagara_prime_link', name: 'Akjagara Prime Link', owned: 6, sellable: 6, breaks_set: 1, proposed_quantity: 5, low_sell: 5, avg_price: 5, clearing_price: 5 };
    openModal({ rows: [link] });
    const spare = '1 copy belongs to a set that sells better whole. Listing it breaks the set.';
    const taken = 'This quantity takes 1 copy from a set that sells better whole. Listing it breaks the set.';
    const quantity = screen.getByLabelText(/Quantity for Akjagara Prime Link/) as HTMLInputElement;
    expect(quantity.value).toBe('5');
    expect(screen.getByText(spare)).toBeTruthy();
    expect(document.getElementById(quantity.getAttribute('aria-describedby')!)?.textContent).toBe(spare);
    await fireEvent.input(quantity, { target: { value: '6' } });
    expect(screen.getByText(taken)).toBeTruthy();
    expect(screen.queryByText(spare)).toBeNull();
    cleanup();
    // Two more copies on its own open order: six to list, two of them the sets'.
    openModal({ rows: [{ ...link, sellable: 4, breaks_set: 2, listed: 2, proposed_quantity: 5 }] });
    expect(screen.getByText('This quantity takes 1 copy from a set that sells better whole. Listing it breaks the set.')).toBeTruthy();
    cleanup();
    openModal();
    expect(screen.queryByText(/sells better whole/)).toBeNull();
  });

  // What takes the copy comes first, then what it may earn, then the listing.
  it('keeps every note of one row, in a fixed order', () => {
    openModal({ rows: [{ slug: 'arcane_energize', name: 'Arcane Energize', owned: 9, sellable: 7, listed: 2, bulk: true, breaks_set: 1, proposed_quantity: 9,
      low_sell: 50, avg_price: 20, clearing_price: 20, row_advice: { act: 'wait', basis: 'calendar' } }] });
    const cell = screen.getByText(/takes 1 copy from a set/).closest('td')!;
    const notes = [/^This quantity takes 1 copy/, /^Advice/, /^Lowest ask 50p, sold for about 20p/, /a lot$/, /^2 already listed/];
    const lines = [...cell.querySelectorAll('br + span')].map(line => line.textContent ?? '');
    expect(lines.map((line, i) => notes[i]?.test(line) ? 'ok' : line)).toEqual(notes.map(() => 'ok'));
  });

  // A bulk listing goes out in the lot the Sell pane counted its trades with,
  // not one the order planner picks unseen: 9 copies, 3 a trade.
  it('shows and sends a bulk row in the lot its quantity divides into', async () => {
    const arcane = { slug: 'arcane_energize', name: 'Arcane Energize', owned: 9, sellable: 9, bulk: true, low_sell: 20, avg_price: 20, clearing_price: 20 };
    const transport = makeTransport();
    openModal({ rows: [arcane], transport });
    expect(screen.getByText('3 a trade · 60p a lot')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /Send 1 listing/ }));
    await waitFor(() => expect(transport.submitPlan).toHaveBeenCalledWith([
      expect.objectContaining({ slug: 'arcane_energize', platinum: 20, quantity: 9, per_trade: 3 }),
    ]));
  });

  it('keeps a dear bulk row\'s lot within warframe.market\'s lot limit', async () => {
    const arcane = { slug: 'arcane_energize', name: 'Arcane Energize', owned: 6, sellable: 6, bulk: true, low_sell: 600, avg_price: 600, clearing_price: 600 };
    const transport = makeTransport();
    openModal({ rows: [arcane], transport });
    expect(screen.getByText(/^3 a trade · 1,?800p a lot$/)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /Send 1 listing/ }));
    await waitFor(() => expect(transport.submitPlan).toHaveBeenCalledWith([
      expect.objectContaining({ slug: 'arcane_energize', platinum: 600, quantity: 6, per_trade: 3 }),
    ]));
  });

  // A send replaces the open order's quantity, so starting at the sellable
  // count alone would take the listed copies off the market. The order it
  // replaces is at the row's rank.
  it('keeps copies already on the row\'s own order', async () => {
    const transport = makeTransport();
    openModal({ rows: [{ ...rows[0]!, owned: 5, sellable: 3, listed: 2 }], transport });
    expect(screen.getByText('2 already listed · the listing becomes 5')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /Send 1 listing/ }));
    await waitFor(() => expect(transport.submitPlan).toHaveBeenCalledWith([
      expect.objectContaining({ slug: 'accelerated_blast', quantity: 5, per_trade: undefined }),
    ]));
  });

  it('prefills rows on open with the clearing-price clamp and an enabled Send', () => {
    openModal();
    expect(screen.getByText('Accelerated Blast')).toBeTruthy();
    // clearing price 18, not raw low_sell 15, not avg 20
    expect(screen.getByDisplayValue('18')).toBeTruthy();
    const send = screen.getByRole('button', { name: /Send 2 listings/ }) as HTMLButtonElement;
    expect(send.disabled).toBe(false);
  });

  it('does not offer Send for a price the send would refuse as a likely wrong item', async () => {
    openModal({ rows: [{ ...rows[1], low_sell: 30, clearing_price: 30 }] });
    const send = screen.getByRole('button', { name: /Send 1 listing/ });
    expect((send as HTMLButtonElement).disabled).toBe(false);
    const price = screen.getByLabelText('Price for Ash Prime Blueprint, platinum');
    await fireEvent.input(price, { target: { value: '9' } });
    expect((send as HTMLButtonElement).disabled).toBe(true);
    expect(price.getAttribute('aria-invalid')).toBe('true');
    const why = "Far under what this item goes for in the snapshot (30p), so the send refuses it as a likely wrong item. 10p or more passes.";
    expect(document.getElementById(price.getAttribute('aria-describedby') ?? '')?.textContent).toBe(why);
    expect(price.getAttribute('title')).toBe(why);
    expect(screen.getByText(`Ash Prime Blueprint: ${why}`).classList.contains('refusal')).toBe(true);
    await fireEvent.input(price, { target: { value: '10' } });
    expect((send as HTMLButtonElement).disabled).toBe(false);
    expect(price.getAttribute('aria-invalid')).toBeNull();
  });

  // Athodai Receiver on 22 December: a player who never hovers the price field
  // listed 20p under the cheapest seller without seeing there was a choice.
  it('says in the row when the lowest ask is well over the price, until the price is not', async () => {
    const row = { ...rows[1], low_sell: 50, avg_price: 19.8, volume_48h: 21, clearing_price: 29.7 };
    openModal({ rows: [row] });
    const line = 'Lowest ask 50p, sold for about 20p: you may be able to ask more';
    expect(screen.getByText(line).closest('td')?.textContent).toContain('Ash Prime Blueprint');
    const price = screen.getByLabelText('Price for Ash Prime Blueprint, platinum');
    await fireEvent.input(price, { target: { value: '50' } });
    expect(screen.queryByText(line)).toBeNull();
    cleanup();
    openModal({ rows: [{ ...row, avg_price: 0 }] });
    expect(screen.getByText('Lowest ask 50p: you may be able to ask more')).toBeTruthy();
    cleanup();
    openModal({ rows: [{ ...row, low_sell: 30 }] });
    expect(screen.queryByText(/^Lowest ask/)).toBeNull();
  });

  // Wisp Prime Set on 27 December: 72 sellers, 59p lowest, 60p to 62p after.
  it('names the lowest ask to match only while the price stands above a crowd', async () => {
    const wisp = { slug: 'wisp_prime_set', name: 'Wisp Prime Set', owned: 1, sellable: 1, low_sell: 59, avg_price: 60, clearing_price: 59,
      market: { avg: 60, vol: 265, low_sell: 59, low5_avg: 59.8, low20_avg: 62.2, sells: 72, median_now: 60, median_90d: 60 } };
    const line = '20 or more sellers within 10%: match the lowest ask, 59p, to sell first';
    openModal({ rows: [wisp] });
    const price = screen.getByLabelText('Price for Wisp Prime Set, platinum');
    expect(screen.queryByText(line)).toBeNull();
    await fireEvent.input(price, { target: { value: '62' } });
    expect(screen.getByText(line).closest('td')?.textContent).toContain('Wisp Prime Set');
    expect(price.getAttribute('aria-describedby')).toBe(screen.getByText(line).id);
    // Advice, not a mistake: nothing is marked and Send stays on.
    expect(price.classList.contains('off')).toBe(false);
    expect((screen.getByRole('button', { name: /Send 1 listing/ }) as HTMLButtonElement).disabled).toBe(false);
    for (const value of ['59', '55']) {
      await fireEvent.input(price, { target: { value } });
      expect(screen.queryByText(line)).toBeNull();
    }
    cleanup();
    openModal({ rows: [{ ...wisp, market: { ...wisp.market, sells: 19 } }] });
    await fireEvent.input(screen.getByLabelText('Price for Wisp Prime Set, platinum'), { target: { value: '62' } });
    expect(screen.queryByText(/20 or more sellers/)).toBeNull();
  });

  it('says one thing about the lowest ask, whatever the price rule asks for', async () => {
    const market = { avg: 60, vol: 265, low_sell: 59, low5_avg: 59.8, low20_avg: 62.2, sells: 72, median_now: 60, median_90d: 60 };
    openModal({ rows: [{ slug: 'wisp_prime_set', name: 'Wisp Prime Set', owned: 1, sellable: 1, low_sell: 59, avg_price: 60, clearing_price: 59, market }], priceRule: { basis: 'lowest-ask', offset: 40 } });
    const price = screen.getByLabelText('Price for Wisp Prime Set, platinum');
    await fireEvent.input(price, { target: { value: '62' } });
    expect(screen.getByText('Lowest ask 59p, sold for about 60p: you may be able to ask more')).toBeTruthy();
    expect(screen.queryByText(/20 or more sellers/)).toBeNull();
  });

  it("says why a Trade Session's price can sit under the asks", () => {
    openModal({ rows: [{ ...rows[1], session: { snapshot_id: 1, utc_day: 20774, budget: 3 } }] });
    expect(screen.getByText(/checked against recent sales, so an ask far above them can't pull it up/)).toBeTruthy();
  });

  // Arcane Swindle Helmet opens with both: far off its average, and well
  // under the cheapest seller.
  it('reads two cautions on one price as two sentences', () => {
    openModal({ rows: [{ ...rows[1], low_sell: 599, avg_price: 799, volume_48h: 1, clearing_price: 450 }] });
    expect(screen.getByLabelText('Price for Ash Prime Blueprint, platinum').getAttribute('title')).toBe(
      'More than 30% off the 48h average (799p) - double-check before sending. Your price (450p) is well under the lowest ask (599p), while the item sold for 799p on average in the last 48h: you may be able to ask for more.');
  });

  it('introduces a suggested price as checked against a high ask as well as a low one', () => {
    openModal();
    expect(screen.getByText(/lone troll listing can't drag it down and an ask far above recent sales can't pull it up/)).toBeTruthy();
  });

  // The snapshot gives an item with no trade in 48 hours its 90-day median as
  // its average, and the caution says which one it is.
  it('names the 90-day median for an item with no trade in 48h', async () => {
    // The row's own rank decides: rank 0 trades (market vol 8), the row's
    // max rank had no trade in 48h.
    const row = (vol: number) => ({ ...rows[0], avg_price: 10, volume_48h: vol, market: { vol: 8, avg: 30, low_sell: 15, median_90d: 10 } });
    for (const [vol, text] of [
      [3, 'More than 30% off the 48h average (10p) - double-check before sending'],
      [0, 'More than 30% off the 90-day median (10p); no trade in 48h - double-check before sending'],
    ] as const) {
      openModal({ rows: [row(vol)] });
      const price = screen.getByLabelText('Price for Accelerated Blast, platinum');
      await fireEvent.input(price, { target: { value: '23' } });
      expect(document.getElementById(price.getAttribute('aria-describedby') ?? '')?.textContent).toBe(text);
      cleanup();
    }
  });

  // A price far from the suggestion is a caution, not a refusal: it is
  // described, not marked invalid, and Send stays on.
  it('describes a price far from its suggestion without marking it invalid', async () => {
    openModal({ rows: [rows[0]] });
    const price = screen.getByLabelText('Price for Accelerated Blast, platinum');
    await fireEvent.input(price, { target: { value: '180' } });
    expect(price.getAttribute('aria-invalid')).toBeNull();
    expect(price.classList.contains('off')).toBe(true);
    expect(document.getElementById(price.getAttribute('aria-describedby') ?? '')?.textContent)
      .toBe('More than 30% off the suggested price (18p) - double-check before sending');
    expect((screen.getByRole('button', { name: /Send 1 listing/ }) as HTMLButtonElement).disabled).toBe(false);
  });

  // The rank is the scan row's: the review shows it and sends it as it is,
  // so the send names copies the scan holds at the rank the price is for.
  it('shows the scan row\'s rank without an edit and sends it unchanged', async () => {
    const transport = makeTransport();
    openModal({ rows: [{ ...rows[0], rank: 5, market: { avg: 20, vol: 5, max_rank: 5 } }], transport });
    expect(screen.queryByRole('spinbutton', { name: /Rank/ })).toBeNull();
    expect(screen.queryByRole('columnheader', { name: /Rank/ })).toBeNull();
    expect(screen.getByRole('spinbutton', { name: 'Price for Accelerated Blast · rank 5, platinum' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /Send 1 listing/ }));
    await waitFor(() => expect(transport.submitPlan).toHaveBeenCalledWith([
      expect.objectContaining({ slug: 'accelerated_blast', rank: 5 }),
    ]));
  });

  it('does not offer Send for a scan rank past the item\'s top rank', () => {
    openModal({ rows: [{ ...rows[0], rank: 6, market: { avg: 20, vol: 5, max_rank: 5 } }] });
    expect((screen.getByRole('button', { name: /Send 1 listing/ }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText("Accelerated Blast: Rank 6 is past this item's top rank on warframe.market (5). Leave this row out: its market data changed since it was priced.")).toBeTruthy();
    // The refusal sits on the rank after the name, as its tooltip.
    const rank = screen.getByTitle(/Rank 6 is past/);
    expect(rank.classList.contains('refused')).toBe(true);
    expect(rank.textContent).toContain('rank 6');
  });

  it('names two rows of one item apart by their ranks, and no rank for an unranked item', () => {
    openModal({ rows: [
      { ...rows[0], key: 'accelerated_blast', rank: 0, market: { avg: 20, vol: 5, max_rank: 5 } },
      { ...rows[0], key: 'accelerated_blast|5', rank: 5, market: { avg: 20, vol: 5, max_rank: 5 } },
      { ...rows[1] },
    ] });
    expect(screen.getByRole('checkbox', { name: 'Include Accelerated Blast · rank 0' })).toBeTruthy();
    expect(screen.getByRole('checkbox', { name: 'Include Accelerated Blast · rank 5' })).toBeTruthy();
    expect(screen.getByRole('checkbox', { name: `Include ${rows[1].name}` })).toBeTruthy();
  });

  it('names the batch cap when more rows are selected than one batch takes', () => {
    const many = Array.from({ length: MAX_PLAN_ITEMS + 1 }, (_, i) => ({ ...rows[0], slug: `item_${i}`, key: `item_${i}`, name: `Item ${i}` }));
    openModal({ rows: many });
    expect(screen.getByText(`Batch cap is ${MAX_PLAN_ITEMS} - deselect some.`)).toBeTruthy();
    expect((screen.getByRole('button', { name: /Send \d+ listings/ }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('deselect-all disables Send; select-all re-enables it', async () => {
    openModal();
    await fireEvent.click(screen.getByText('Deselect all'));
    await waitFor(() => {
      const send = screen.getByRole('button', { name: /Send 0 listings/ }) as HTMLButtonElement;
      expect(send.disabled).toBe(true);
    });
    await fireEvent.click(screen.getByText('Select all'));
    await waitFor(() => {
      const send = screen.getByRole('button', { name: /Send 2 listings/ }) as HTMLButtonElement;
      expect(send.disabled).toBe(false);
    });
  });

  it('sends the clamped payload, then bulk-visibility toggles created orders', async () => {
    const transport = makeTransport({
      submitPlan: vi.fn().mockResolvedValue({
        plan_id: 'p1',
        results: [
          { slug: 'accelerated_blast', status: 'ok', action: 'created', order_id: 'abc123' },
          { slug: 'ash_prime_blueprint', status: 'ok', action: 'created', order_id: 'def456' },
        ],
      }),
      bulkVisibility: vi.fn().mockResolvedValue({
        results: [
          { slug: 'accelerated_blast', status: 'ok' },
          { slug: 'ash_prime_blueprint', status: 'ok' },
        ],
      }),
    });
    openModal({ transport });
    await fireEvent.click(screen.getByRole('button', { name: /Send 2 listings/ }));
    await waitFor(() => expect(screen.getByText('2 created')).toBeTruthy());
    // Every sellable copy (3 owned, 1 kept back), not one and not all owned.
    expect(transport.submitPlan).toHaveBeenCalledWith(
      expect.arrayContaining([
        expect.objectContaining({ slug: 'accelerated_blast', platinum: 18, quantity: 2, order_type: 'sell', visible: false }),
        expect.objectContaining({ slug: 'ash_prime_blueprint', platinum: 42 }),
      ]),
    );
    await fireEvent.click(screen.getByRole('button', { name: /Make 2 visible/ }));
    await waitFor(() =>
      expect(transport.bulkVisibility).toHaveBeenCalledWith(['abc123', 'def456'], true),
    );
    await waitFor(() => expect(screen.getByText('2 now visible')).toBeTruthy());
  });

  // A rejected visibility toggle must not end with "buyers can see them now":
  // the call returning is not the change landing.
  it('does not claim the listings are visible when the toggle was not accepted', async () => {
    const transport = makeTransport({
      submitPlan: vi.fn().mockResolvedValue({
        plan_id: 'p1',
        results: [
          { slug: 'accelerated_blast', status: 'ok', action: 'created', order_id: 'abc123' },
          { slug: 'ash_prime_blueprint', status: 'ok', action: 'created', order_id: 'def456' },
        ],
      }),
      bulkVisibility: vi.fn().mockResolvedValue({
        results: [
          { slug: 'accelerated_blast', status: 'error', message: 'WFM said no' },
          { slug: 'ash_prime_blueprint', status: 'pending' },
        ],
      }),
    });
    openModal({ transport });
    await fireEvent.click(screen.getByRole('button', { name: /Send 2 listings/ }));
    await waitFor(() => expect(screen.getByText('2 created')).toBeTruthy());
    await fireEvent.click(screen.getByRole('button', { name: /Make 2 visible/ }));
    await waitFor(() => expect(transport.bulkVisibility).toHaveBeenCalled());
    await waitFor(() => expect(screen.queryByText(/0 now visible/)).toBeTruthy());
    expect(screen.queryByText(/buyers can see them now/)).toBeNull();
  });

  it('routes a needs_login rejection to onauthrequired and returns to review', async () => {
    const onauthrequired = vi.fn();
    const transport = makeTransport({
      submitPlan: vi.fn().mockRejectedValue(new DesktopCmdError('needs_login', 'not signed in')),
    });
    openModal({ transport, onauthrequired });
    await fireEvent.click(screen.getByRole('button', { name: /Send 2 listings/ }));
    await waitFor(() => expect(onauthrequired).toHaveBeenCalledWith('needs_login'));
    await waitFor(() =>
      expect(screen.getByRole('button', { name: /Send 2 listings/ })).toBeTruthy(),
    );
  });

  it('a plain failure surfaces humanError and offers Back to review', async () => {
    const transport = makeTransport({
      submitPlan: vi.fn().mockRejectedValue(new Error('connection refused')),
    });
    openModal({ transport });
    await fireEvent.click(screen.getByRole('button', { name: /Send 2 listings/ }));
    await waitFor(() => expect(screen.getByText('connection refused')).toBeTruthy());
    await fireEvent.click(screen.getByText('Back to review'));
    expect(screen.getByRole('button', { name: /Send 2 listings/ })).toBeTruthy();
  });

  it('stops unsent listings without issuing a second submission', async () => {
    let finish: (result: PlanResponse) => void = () => {};
    const transport = makeTransport({
      submitPlan: vi.fn(() => new Promise<PlanResponse>(resolve => { finish = resolve; })),
      cancelPlan: vi.fn(async () => { finish({ plan_id: 'paused', results: [outcomes.pending as ItemResult] }); }),
    });
    openModal({ transport });
    await fireEvent.click(screen.getByRole('button', { name: /Send 2 listings/ }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Stop after current request' }));
    await screen.findByText(/Batch interrupted/);
    expect(transport.submitPlan).toHaveBeenCalledTimes(1);
    expect(transport.cancelPlan).toHaveBeenCalledTimes(1);
  });

  it('keeps an uncertain mutation separate from terminal failures', async () => {
    openModal({ transport: makeTransport({ submitPlan: vi.fn().mockResolvedValue({ plan_id: 'uncertain', results: [outcomes.uncertain_mutation] }) }) });
    await fireEvent.click(screen.getByRole('button', { name: /Send 2 listings/ }));
    await screen.findByText(/Batch interrupted/);
    expect(screen.getByText('1 saved for resume')).toBeTruthy();
  });

  it('shows a local recording failure alongside the confirmed listing outcome', async () => {
    openModal({ transport: makeTransport({ submitPlan: vi.fn().mockResolvedValue({
      plan_id: 'durability',
      results: [{ slug: 'accelerated_blast', status: 'ok', action: 'created', order_id: 'remote-1' }],
      durability_error: 'Could not save the confirmed listing result: disk full.',
    }) }) });
    await fireEvent.click(screen.getByRole('button', { name: /Send 2 listings/ }));
    await screen.findByText('1 created');
    expect(screen.getByRole('alert').textContent).toContain('Could not save the confirmed listing result');
    expect(screen.getByText('remote-1')).toBeTruthy();
  });

  describe('live prices (desktop only)', () => {
    afterEach(removeTauri);

    it('unregisters a lazily armed progress listener on unmount', async () => {
      const unlisten = vi.fn();
      const listen = vi.fn().mockResolvedValue(unlisten);
      installTauri(vi.fn(async cmd => cmd === 'wfm_access_status' ? null : []), listen);
      const modal = openModal();
      await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
      await waitFor(() => expect(listen).toHaveBeenCalledWith('live-top-progress', expect.any(Function)));
      modal.unmount();
      await waitFor(() => expect(unlisten).toHaveBeenCalledTimes(listen.mock.calls.length));
    });

    it('asks the desktop for each selected row\'s exact tier, renders ask/bid, and one click matches the ask', async () => {
      const invoke = vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => {
        if (cmd === 'wfm_access_status') return null;
        expect(cmd).toBe('live_top_prices');
        return args.queries.map((q) => ({
          slug: q.slug, rank: q.rank, subtype: q.subtype,
          sells: q.slug === 'accelerated_blast' ? [12, 14, 15] : [],
          buys: q.slug === 'accelerated_blast' ? [9] : [30],
          low_sell: q.slug === 'accelerated_blast' ? 12 : null,
          top_buy: q.slug === 'accelerated_blast' ? 9 : 30,
          error: null,
        }));
      });
      installTauri(invoke, undefined);
      openModal();
      const btn = screen.getByRole('button', { name: /Check live prices/ });
      await fireEvent.click(btn);
      await waitFor(() => expect(invoke.mock.calls.filter(call => call[0] === 'live_top_prices')).toHaveLength(1));
      // exact-tier queries: rank 0 default, no subtype
      expect(invoke.mock.calls.find(call => call[0] === 'live_top_prices')?.[1].queries).toEqual([
        { slug: 'accelerated_blast', rank: 0, subtype: null },
        { slug: 'ash_prime_blueprint', rank: 0, subtype: null },
      ]);
      const ask = await screen.findByRole('button', { name: '12p' });
      expect(screen.getByText('no ask')).toBeTruthy();
      // the prefilled 18p is above the 12p live ask → warned; click matches it
      expect(screen.getByDisplayValue('18')).toBeTruthy();
      await fireEvent.click(ask);
      expect(screen.getByDisplayValue('12')).toBeTruthy();
      expect(screen.getByRole('button', { name: /Match lowest asks/ })).toBeTruthy();
    });

    it('surfaces a desktop error without losing the review', async () => {
      const invoke = vi.fn(async () => { throw { code: 'wfm', message: 'HTTP 503' }; });
      installTauri(invoke, undefined);
      openModal();
      await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
      await screen.findByText(/HTTP 503/);
      expect(screen.getByRole('button', { name: /Send 2 listings/ })).toBeTruthy();
    });
  });
});

describe('ListingReviewModal in a Trade Session', () => {
  afterEach(removeTauri);

  // 2 already listed, one a trade: the session relists them and adds 3, a
  // copy a trade, so the row sends 5.
  const live = (quantity: number) => ({ id: 'o1', item_id: 'i1', slug: 'arcane_energize', name: 'Arcane Energize', side: 'sell' as const, platinum: 20, quantity, per_trade: 1, visible: true, rank: null, subtype: null });
  const planCopies = { free: 3, estimated: 5, listed: 2, listed_per_trade: 1, holds: 5, hidden: false, cap: 5 };
  function openPlanned(fetchOrders: DesktopCapabilities['fetchOrders'], copies = planCopies, utcDay = 20774) {
    installTauri(vi.fn(async (cmd: string) => cmd === 'trade_session_state'
      ? { allowance: { remaining: 8, snapshot_id: 1, utc_day: utcDay }, copies: { arcane_energize: copies },
        orders_read: true, listings: 1, bulk_slugs: ['arcane_energize'] }
      : null), undefined);
    openModal({ transport: makeTransport({ fetchOrders }), rows: [{ slug: 'arcane_energize', name: 'Arcane Energize', owned: 5, sellable: 3, low_sell: 20, avg_price: 20, clearing_price: 20,
      inventory_snapshot_id: 1, proposed_quantity: 5, per_trade: 1, bulk: true, listed: 2, listed_per_trade: 1, component_limits: { arcane_energize: 3 }, session: { snapshot_id: 1, utc_day: 20774, budget: 3 } }] });
  }

  // A new UTC day makes the plan out of date, the same caution as a changed
  // inventory; it is not an error.
  it('shows a batch from another day as a caution, not a failure', async () => {
    openPlanned(vi.fn().mockResolvedValue(ordersRead([live(2)])), planCopies, 20775);
    const note = await screen.findByText(/allowance day changed/);
    expect(note.closest('.ui-notice')?.getAttribute('data-tone')).toBe('warn');
  });

  it('says which trades are new and which the listing already takes', async () => {
    openPlanned(vi.fn().mockResolvedValue(ordersRead([live(2)])));
    expect(await screen.findByText(/^3 new trades · 2 for copies already listed · 8 left today\./)).toBeTruthy();
    expect(screen.getByText('2 already listed · the listing becomes 5')).toBeTruthy();
    expect((screen.getByLabelText('Quantity for Arcane Energize') as HTMLInputElement).value).toBe('5');
    await waitFor(() => expect(screen.getByRole('button', { name: /Send 1 listing/ }).hasAttribute('disabled')).toBe(false));
  });

  // Lowering a listing that has nothing left to list fixes nothing: a sold-out
  // listing is told to close, one that sold down to lower.
  it('tells a listing that sold out to close and one that sold down to lower', async () => {
    openPlanned(vi.fn().mockResolvedValue(ordersRead([live(2)])), { ...planCopies, free: 0, estimated: 0, holds: 0, cap: 0 });
    expect(await screen.findByText('Every listed copy sold - close the order in My orders. Left out of this batch.')).toBeTruthy();
    cleanup();
    removeTauri();
    openPlanned(vi.fn().mockResolvedValue(ordersRead([live(2)])), { ...planCopies, free: 0, estimated: 1, holds: 1, cap: 1 });
    expect(await screen.findByText('Listed 2, but only 1 can be listed now - lower it in My orders. Left out of this batch.')).toBeTruthy();
  });

  // The footer counts only the copies the send adds; the row says the same.
  it('subtotals a row with the copies it adds, as the total does', async () => {
    openPlanned(vi.fn().mockResolvedValue(ordersRead([live(2)])));
    await screen.findByText(/^3 new trades/);
    const subtotal = screen.getByLabelText('Quantity for Arcane Energize').closest('tr')!.lastElementChild!.textContent!.trim();
    expect(subtotal).toBe(document.querySelector('footer .totals > span:nth-child(2) b')!.textContent!.trim());
    expect(subtotal).toBe('60');
  });
});

describe('ListingReviewModal under a price rule', () => {
  afterEach(removeTauri);
  const market = { median_now: 18, median_90d: 18, avg: 20, low5_avg: 16, low20_avg: 17, vol: 30 };
  const ruled = [{ ...rows[0], market }];
  const undercut = { basis: 'lowest-ask' as const, offset: -1 };

  it('prefills from the rule, but leaves a Trade Session row at its plan price', () => {
    openModal({ rows: ruled, priceRule: undercut });
    expect(screen.getByDisplayValue('17')).toBeTruthy();
    expect(screen.getByText(/Your price rule \(Lowest ask −1p\) is applied/)).toBeTruthy();
    cleanup();
    openModal({ rows: [{ ...ruled[0], session: { snapshot_id: 1, utc_day: 20774, budget: 3 } }], priceRule: undercut });
    expect(screen.getByDisplayValue('18')).toBeTruthy();
  });

  // A 33.4p rule target makes a 101p lot of 3: 34p a copy would be flagged
  // above the rule by the review's own live check and by My orders.
  it("prefills a bulk row within the rule's whole-lot target", async () => {
    installTauri(vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => cmd === 'wfm_access_status' ? null
      : args.queries.map((q) => ({ slug: q.slug, rank: q.rank, subtype: q.subtype, sells: [30, 31], buys: [], low_sell: 30, top_buy: null, error: null }))), undefined);
    const lot = { ...rows[0], owned: 3, sellable: 3, bulk: true, market: { ...market, median_90d: 33.4 } };
    const { container } = openModal({ rows: [lot], priceRule: { basis: 'median-90d' as const, offset: 0 } });
    expect(screen.getByDisplayValue('33')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
    await screen.findByRole('button', { name: '30p' });
    expect(container.querySelector('.verdict')).toBeNull();
  });

  it('prices a live click from the believable ask, skipping a troll undercut', async () => {
    installTauri(vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => cmd === 'wfm_access_status' ? null
      : args.queries.map((q) => ({ slug: q.slug, rank: q.rank, subtype: q.subtype, sells: [2, 14, 15], buys: [9], low_sell: 2, top_buy: 9, error: null }))), undefined);
    openModal({ rows: ruled, priceRule: undercut });
    await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
    const ask = await screen.findByRole('button', { name: '14p' });
    expect(ask.getAttribute('title')).toBe('Online asks: 2, 14, 15p - click to price at 13p The 2p ask was skipped: it sits under a third of the median.');
    await fireEvent.click(ask);
    expect(screen.getByDisplayValue('13')).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Price by my rule' }).getAttribute('title')).toContain('Lowest ask −1p');
  });

  // The live book crashed under a third of the snapshot's price: the click still
  // sets it, and the tooltip says why the send will refuse it.
  it('says why a live price the send would refuse is refused', async () => {
    installTauri(vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => cmd === 'wfm_access_status' ? null
      : args.queries.map((q) => ({ slug: q.slug, rank: q.rank, subtype: q.subtype, sells: [9, 10], buys: [], low_sell: 9, top_buy: null, error: null }))), undefined);
    openModal({ rows: [{ ...ruled[0], low_sell: 30, clearing_price: 30 }] });
    await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
    const ask = await screen.findByRole('button', { name: '9p' });
    expect(ask.getAttribute('title')).toContain("The send refuses that price: it is under a third of what this item goes for in the snapshot (30p)");
    expect(ask.getAttribute('title')).toContain('10p or more passes.');
    cleanup();
    openModal({ rows: [{ ...ruled[0], low_sell: 12, clearing_price: 12 }] });
    await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
    expect((await screen.findByRole('button', { name: '9p' })).getAttribute('title')).not.toContain('The send refuses');
  });

  it('prices a ranked row from its own live asks, not the rank-0 snapshot', async () => {
    installTauri(vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => cmd === 'wfm_access_status' ? null
      : args.queries.map((q) => ({ slug: q.slug, rank: q.rank, subtype: q.subtype, sells: q.rank > 0 ? [40, 42, 44] : [15, 16], buys: [], low_sell: q.rank > 0 ? 40 : 15, top_buy: null, error: null }))), undefined);
    openModal({ rows: [{ ...ruled[0], rank: 3 }], priceRule: { basis: 'low5-avg' as const, offset: 0 } });
    await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
    await fireEvent.click(await screen.findByRole('button', { name: '40p' }));
    expect(screen.getByDisplayValue('40')).toBeTruthy();
  });

  it('prices the max rank from the snapshot max-rank tier', async () => {
    installTauri(vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => cmd === 'wfm_access_status' ? null
      : args.queries.map((q) => ({ slug: q.slug, rank: q.rank, subtype: q.subtype, sells: q.rank > 0 ? [40, 42, 44] : [15, 16], buys: [], low_sell: q.rank > 0 ? 40 : 15, top_buy: null, error: null }))), undefined);
    const ranked = { rank: 5, avg: 46, low_sell: 40, low5_avg: 47, low20_avg: 49, top_buy: 35, vol: 9, buys: 2, sells: 8, median_now: 46, median_90d: 45 };
    openModal({ rows: [{ ...ruled[0], rank: 5, market: { ...market, ranked } }], priceRule: { basis: 'low5-avg' as const, offset: 0 } });
    await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
    await fireEvent.click(await screen.findByRole('button', { name: '40p' }));
    expect(screen.getByDisplayValue('47')).toBeTruthy();
  });

  it('does not flag the price its own rule set from the live asks, only one past the tolerance', async () => {
    installTauri(vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => cmd === 'wfm_access_status' ? null
      : args.queries.map((q) => ({ slug: q.slug, rank: q.rank, subtype: q.subtype, sells: [15, 16], buys: [], low_sell: 15, top_buy: null, error: null }))), undefined);
    const above = { basis: 'median-90d' as const, offset: 5 };
    const { container } = openModal({ rows: ruled, priceRule: above, priceTolerance: 2 });
    await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
    await fireEvent.click(await screen.findByRole('button', { name: '15p' }));
    // 18p median +5p: above the 15p ask, and exactly what the rule asks for.
    expect(screen.getByDisplayValue('23')).toBeTruthy();
    expect(container.querySelector('.verdict')).toBeNull();
    const price = screen.getByLabelText('Price for Accelerated Blast, platinum');
    await fireEvent.input(price, { target: { value: '25' } });
    expect(container.querySelector('.verdict')).toBeNull();
    await fireEvent.input(price, { target: { value: '26' } });
    const flag = container.querySelector('.verdict');
    expect(flag?.getAttribute('title')).toBe('Your price rule (90-day median sale +5p) puts it at 23p (you: 26p).');
    expect(flag?.textContent).toContain('above your price rule');
  });

  it('matches the believable ask without a rule of your own', async () => {
    installTauri(vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => cmd === 'wfm_access_status' ? null
      : args.queries.map((q) => ({ slug: q.slug, rank: q.rank, subtype: q.subtype, sells: [2, 14, 15], buys: [], low_sell: 2, top_buy: null, error: null }))), undefined);
    openModal({ rows: ruled });
    await fireEvent.click(screen.getByRole('button', { name: /Check live prices/ }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Match lowest asks' }));
    expect(screen.getByDisplayValue('14')).toBeTruthy();
  });
});
