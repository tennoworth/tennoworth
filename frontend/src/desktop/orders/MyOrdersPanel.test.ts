// Listing-health wiring for the My orders panel: the desktop's order
// verdicts, the "Check live" round-trip, and that a quantity fix goes through
// the desktop, which judges it again before it changes anything.
import { ordersRead } from '../../dev/testing/own-orders';
import { describe, it, expect, vi, afterEach } from 'vitest';
import { screen, fireEvent, waitFor, within, cleanup } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import MyOrdersPanel from './MyOrdersPanel.svelte';
import type { OrdersInput } from './controller.svelte';
import OrdersViewHarness from '../../dev/testing/OrdersViewHarness.svelte';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { Market } from '../../contracts/data';
import type { Gap, OrderQuantity } from '../../contracts/generated/desktop';
import { installTauri, removeTauri } from '../../dev/testing/test-utils';
import { ActivityLog } from '../shell/activity.svelte';

afterEach(() => { cleanup(); removeTauri(); });

const ORDERS = [
      { id: 'o1', platinum: 20, visible: true, quantity: 1, rank: 0, name: 'Primed Flow', slug: 'primed_flow', item_id: 'primed_flow', side: 'sell' as const, per_trade: null, subtype: null },
      { id: 'o2', platinum: 30, visible: true, quantity: 3, rank: null, name: 'Ash Prime Blueprint', slug: 'ash_prime_blueprint', item_id: 'ash_prime_blueprint', side: 'sell' as const, per_trade: null, subtype: null },
  ];

type Verdicts = Record<string, Partial<OrderQuantity>> | 'unreadable' | { gap: Gap };

/** The desktop's verdict on each listing (`order_verdicts`), on a scan it
 *  watched since: a kind with no `fits` names the copies the scan holds. */
function verdictsInvoke(verdicts: Verdicts = {}) {
  return async (cmd: string) => {
    if (cmd !== 'order_verdicts') return [];
    if (verdicts === 'unreadable') throw new Error('no ledger');
    if ('gap' in verdicts && typeof verdicts.gap === 'string') return { evidence: { kind: 'none', gap: verdicts.gap }, orders: {}, checked: { count: 0, of: 0 }, watched_until: null };
    const orders = Object.fromEntries(Object.entries(verdicts as Record<string, Partial<OrderQuantity>>).map(([id, v]) => [id,
      { kind: null, listed: 1, fits: null, scanned: 1, given: 0, unsure: 0, certain: true, ...v }]));
    // As native counts them when every listing is one the scan could measure.
    const count = Object.values(orders).filter((v) => v.scanned != null).length;
    return { evidence: { kind: 'watched' }, orders, checked: { count, of: Object.keys(orders).length }, watched_until: null };
  };
}

function ledger(verdicts: Verdicts = {}) {
  installTauri(vi.fn(verdictsInvoke(verdicts)), undefined);
}

/** Primed Flow fine, the blueprint (listed ×3) as `blueprint` says. */
const judged = (blueprint: Partial<OrderQuantity>) => ({ o1: {}, o2: { listed: 3, ...blueprint } });
const NOT_OWNED = judged({ kind: 'not_owned', fits: 0, scanned: 0 });
const EXCESS = judged({ kind: 'excess', fits: 2, scanned: 2 });

function renderPanel({ marketStaleness, activity, ...input }: Omit<OrdersInput, 'active'> & { marketStaleness?: string; activity?: ActivityLog }) {
  return render(OrdersViewHarness, { props: { view: MyOrdersPanel, input, marketStaleness, activity } });
}

function makeTransport(overrides: Partial<DesktopCapabilities> = {}) {
  return {
    fetchOrders: vi.fn().mockResolvedValue(ordersRead(ORDERS)),
    updateOrder: vi.fn().mockResolvedValue({ status: 'ok' }),
    deleteOrder: vi.fn().mockResolvedValue(undefined),
    applyQuantityFix: vi.fn().mockResolvedValue({ order_id: 'o2', status: 'ok', message: null }),
    bulkVisibility: vi.fn().mockResolvedValue({ results: [] }),
    ...overrides,
  } as unknown as DesktopCapabilities;
}

describe('MyOrdersPanel listing health', () => {
  it('keeps an unreported visibility state unknown and blocks its toggle', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([
      { ...ORDERS[0], visible: null },
    ])) });
    renderPanel({ transport });
    await screen.findByText('Primed Flow');
    const toggle = screen.getByTitle('Visibility unavailable; refresh orders') as HTMLButtonElement;
    expect(toggle.disabled).toBe(true);
    expect(toggle.textContent).toContain('?');
    expect(screen.getByRole('button', { name: 'Hidden 0' })).toBeTruthy();
    expect(transport.updateOrder).not.toHaveBeenCalled();
  });

  it('unregisters a lazily armed live-progress listener on unmount', async () => {
    const unlisten = vi.fn();
    const listen = vi.fn().mockResolvedValue(unlisten);
    const invoke = vi.fn().mockResolvedValue([]);
    installTauri(invoke, listen);
    const panel = renderPanel({ transport: makeTransport() });
    await screen.findByText('Primed Flow');
    // The panel also listens for what changes the order verdicts.
    const before = listen.mock.calls.length;
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await waitFor(() => expect(listen).toHaveBeenCalledTimes(before + 1));
    panel.unmount();
    await waitFor(() => expect(unlisten).toHaveBeenCalledTimes(before + 1));
  });

  describe('a price edited over a crowded book', () => {
    const BOOK = { vol: 265, avg: 30, low_sell: 30, low5_avg: 30.4, low20_avg: 32, sells: 72, median_now: 30, median_90d: 30, price_basis: 'unit' };
    const market = (item: object) => ({ updated_at: '2026-12-27T03:38:32Z', items: { ash_prime_blueprint: item } }) as unknown as Market;
    const LINE = /^20 or more sellers within 10%: match the lowest ask, (\d+)p, to sell first$/;
    async function edit(item: object, order: object = {}) {
      ledger();
      renderPanel({ transport: makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([{ ...ORDERS[1], ...order }])) }), market: market(item) });
      await fireEvent.click(await screen.findByRole('button', { name: /^Edit price for/ }));
      const field = screen.getByLabelText(/^New price/) as HTMLInputElement;
      const type = (value: string) => fireEvent.input(field, { target: { value } });
      return { field, type, ask: () => screen.queryByText(LINE)?.textContent?.match(LINE)?.[1] ?? null };
    }

    it('names the lowest ask while the typed price stands above it', async () => {
      const { field, type, ask } = await edit(BOOK);
      expect(ask()).toBeNull();
      await type('33');
      expect(ask()).toBe('30');
      expect(field.getAttribute('aria-describedby')).toBe(screen.getByText(LINE).id);
      await type('30');
      expect(ask()).toBeNull();
      await type('');
      expect(ask()).toBeNull();
    });

    it('reads a lot by its total and a ranked listing by its own book', async () => {
      const lot = await edit(BOOK, { platinum: 180, quantity: 6, per_trade: 6 });
      await lot.type('190');
      expect(lot.ask()).toBe('180');
      cleanup();
      const ranked = await edit({ ...BOOK, ranked: { ...BOOK, rank: 5, sells: 3 } }, { rank: 5 });
      await ranked.type('33');
      expect(ranked.ask()).toBeNull();
    });

    it('leaves a row alone that already names a price to move to', async () => {
      const { type, ask } = await edit(BOOK, { platinum: 60 });
      expect(document.querySelector('.health-cell')!.textContent).toContain('60p → 30p');
      await type('33');
      expect(ask()).toBeNull();
    });
  });

  it('flags a listing the last scan says you no longer own, and deleting it takes a confirmation', async () => {
    const transport = makeTransport();
    ledger(NOT_OWNED);
    renderPanel({ transport });
    await screen.findByText('1 not owned');
    // A verdict the app vouches for is something to act on: ink edge, not a caution.
    const first = document.querySelector('td.health-cell .issue')!.closest('tr')!.querySelector('td.l')!;
    expect(first.classList.contains('action-edge')).toBe(true);
    expect(first.classList.contains('caution-edge')).toBe(false);
    await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    // Removing a live listing is consequential: one click arms, it does not act.
    expect(transport.deleteOrder).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm' }));
    await waitFor(() => expect(transport.applyQuantityFix).toHaveBeenCalledWith('o2', 'not_owned', 0));
    expect(transport.deleteOrder).not.toHaveBeenCalled();
  });

  it('tells listings of one item apart by rank and variant, in text and in control names', async () => {
    const arcane = { ...ORDERS[0], name: 'Arcane Energize', slug: 'arcane_energize' };
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([
      { ...arcane, id: 'a0', rank: 0 },
      { ...arcane, id: 'a5', rank: 5 },
      { ...ORDERS[0], id: 'fish', name: 'Mawfish', slug: 'mawfish', rank: null, subtype: 'large' },
      { ...ORDERS[1], rank: null },
    ])) });
    renderPanel({ transport });
    await screen.findByText('Mawfish');
    expect([...document.querySelectorAll('.orders-table .item-id')].map((el) => el.textContent?.trim())).toEqual([
      'Arcane Energize · rank 0', 'Arcane Energize · rank 5', 'Mawfish · large', 'Ash Prime Blueprint',
    ]);
    const names = [...document.querySelectorAll('.orders-table .delete[data-order]')].map((el) => el.getAttribute('aria-label') ?? '');
    expect(new Set(names).size).toBe(4);
    expect(names[1]).toContain('Arcane Energize · rank 5');
  });

  it('shows no confirmation until the destructive fix is armed, and cancel restores it', async () => {
    const transport = makeTransport();
    ledger(NOT_OWNED);
    renderPanel({ transport });
    await screen.findByText('1 not owned');
    expect(screen.queryByRole('button', { name: 'Confirm' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(screen.getByRole('button', { name: 'Confirm' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel delete' }));
    expect(screen.queryByRole('button', { name: 'Confirm' })).toBeNull();
    expect(transport.applyQuantityFix).not.toHaveBeenCalled();
    // The listing is still there, and still fixable.
    expect(screen.getByRole('button', { name: 'Delete' })).toBeTruthy();
  });

  it('keeps focus on the control that replaces the one that was activated', async () => {
    const transport = makeTransport();
    ledger(NOT_OWNED);
    renderPanel({ transport });
    await screen.findByText('1 not owned');

    const remove = screen.getByRole('button', { name: 'Delete' });
    remove.focus();
    await fireEvent.click(remove);
    // Arming replaces the button the user was on; focus must follow to the safe
    // choice, so a second Enter cannot delete a live order.
    const cancel = screen.getByRole('button', { name: 'Cancel delete' });
    expect(document.activeElement).toBe(cancel);

    await fireEvent.click(cancel);
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Delete' }));
  });

  it('flags a listing quantity above what you own and Set qty patches it', async () => {
    const transport = makeTransport();
    ledger(EXCESS);
    renderPanel({ transport });
    await screen.findByText('1 over-quantity');
    await fireEvent.click(screen.getByRole('button', { name: 'Set qty' }));
    await waitFor(() => expect(transport.applyQuantityFix).toHaveBeenCalledWith('o2', 'excess', 2));
  });

  it('desktop: a live check abandoned by a session change is not reported as a clean result', async () => {
    installTauri(vi.fn(() => new Promise(() => {})), undefined);
    const activity = new ActivityLog();
    const transport = makeTransport();
    const view = renderPanel({ transport, activity });
    await screen.findByText('Primed Flow');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await waitFor(() => expect(activity.current?.tone).toBe('busy'));
    await view.rerender({ input: { transport, sessionEpoch: 1 } });
    await waitFor(() => expect(activity.current?.tone).not.toBe('busy'));
    expect(activity.current?.label).toBe('Live check stopped: the WFM session changed');
  });

  it('desktop: a live check that returns no quotes does not date the snapshot health as live', async () => {
    installTauri(vi.fn(verdictsInvoke(EXCESS)), undefined);
    renderPanel({ transport: makeTransport() });
    await screen.findByText('1 over-quantity');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await screen.findByRole('button', { name: 'Re-check live' });
    const rail = document.querySelector('.orders .rail .exp')?.textContent;
    expect(rail).toMatch(/attention · fixes apply immediately/);
    expect(rail).not.toMatch(/live prices from/);
  });

  // Native answers a failed read per listing, so an outage still ends the check.
  it.each([['all', 2], ['some', 1]] as const)('desktop: a live check that could not read %s prices is not reported as a clean result', async (_, missing) => {
    installTauri(vi.fn(async (cmd: string, args: { queries: object[] }) => cmd === 'live_top_prices'
      ? args.queries.map((q, i) => ({ ...q, sells: [], buys: [], low_sell: null, top_buy: null, error: i < missing ? 'timed out' : null })) : verdictsInvoke(judged({}))(cmd)), undefined);
    const activity = new ActivityLog();
    renderPanel({ transport: makeTransport(), activity });
    await screen.findByText('Primed Flow');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    const rail = () => document.querySelector('.orders .rail .exp')?.textContent;
    await waitFor(() => expect(rail()).toContain(`Live prices are missing for ${missing} listing`));
    expect(rail()).not.toMatch(/no issues/);
    expect(activity.current).toMatchObject({ label: `${missing} live price${missing === 1 ? '' : 's'} missing`, tone: 'bad' });
    expect(screen.getAllByText('live price not read')).toHaveLength(missing);
  });

  it('desktop: an unread listing keeps its snapshot hint with the snapshot\'s age, and says so beside a quantity issue', async () => {
    installTauri(vi.fn(async (cmd: string, args: { queries: object[] }) => cmd === 'live_top_prices'
      ? args.queries.map((q) => ({ ...q, sells: [], buys: [], low_sell: null, top_buy: null, error: 'timed out' })) : verdictsInvoke(EXCESS)(cmd)), undefined);
    const market = { items: { primed_flow: { price_basis: 'unit', low5_avg: 5, avg: 5, low_sell: 5, median_now: 5, median_90d: 5, top_buy: 0, vol: 40, ratio: 1, buys: 0, sells: 9 } }, catalog: {}, set_to_parts: {} };
    renderPanel({ transport: makeTransport(), market: market as never, marketStaleness: '3 h ago' });
    const row = (name: string) => screen.getByText(name).closest('tr')!.textContent;
    await waitFor(() => expect(row('Primed Flow')).toContain('may be above market'));
    await fireEvent.click(screen.getAllByRole('button', { name: 'Check live' })[0]!);
    await waitFor(() => expect(row('Ash Prime Blueprint')).toMatch(/×3 → ×2.*live price not read/s));
    const rail = document.querySelector('.orders .rail .exp')!.textContent;
    expect(rail).toContain('Live prices are missing for 2 listings');
    expect(rail, 'no live price was read, so none has a time').not.toMatch(/live prices from/);
    expect(row('Primed Flow')).toContain('may be above market');
    expect(row('Primed Flow')).not.toContain('live price not read');
    expect(screen.getByText(/last market snapshot \(updated 3 h ago\)/)).toBeTruthy();
  });

  it('desktop: a price the player\'s rule has no figure for is not reported as a clean result', async () => {
    installTauri(vi.fn(async (cmd: string, args: { queries: object[] }) => cmd === 'live_top_prices'
      ? args.queries.map((q) => ({ ...q, sells: [20], buys: [], low_sell: 20, top_buy: null, error: null })) : verdictsInvoke(judged({}))(cmd)), undefined);
    const activity = new ActivityLog();
    renderPanel({ transport: makeTransport(), activity, healthPrefs: { rule: { basis: 'median-90d', offset: 0 }, tolerance: 0, muted: [] } });
    await screen.findByText('Primed Flow');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await waitFor(() => expect(document.querySelector('.orders .rail .exp')?.textContent).toMatch(/2 have no price to compare · live prices from \d/));
    expect(document.querySelector('.orders .rail .exp')?.textContent).not.toMatch(/no issues/);
    expect(activity.current?.label).toBe('2 prices not judged');
    expect(screen.getAllByText('no price to compare')).toHaveLength(2);
  });

  it('desktop: Check live asks for each sell listing\'s tier and Reprice matches the lowest other ask', async () => {
    const invoke = vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => {
      if (cmd !== 'live_top_prices') return null;
      return args.queries.map((q) => ({
        slug: q.slug, rank: q.rank, subtype: q.subtype,
        sells: q.slug === 'primed_flow' ? [15] : [], buys: [],
        low_sell: q.slug === 'primed_flow' ? 15 : null, top_buy: null,
        own_ask: q.slug === 'primed_flow' ? 20 : null, own_bid: null, error: null,
      }));
    });
    installTauri(invoke, undefined);
    const transport = makeTransport();
    renderPanel({ transport });
    await screen.findByText('Primed Flow');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    const live = () => invoke.mock.calls.filter(([cmd]) => cmd === 'live_top_prices');
    await waitFor(() => expect(live()).toHaveLength(1));
    expect(live()[0][1].queries).toEqual([
      { slug: 'primed_flow', rank: 0, subtype: null },
      { slug: 'ash_prime_blueprint', rank: 0, subtype: null },
    ]);
    expect(live()[0][1]).toMatchObject({ requestId: expect.any(Number) });
    await screen.findByText('1 above the market');
    expect(document.querySelector('.orders .rail .exp')?.textContent).toMatch(/attention · fixes apply immediately · live prices from \d/);
    await fireEvent.click(screen.getByRole('button', { name: 'Reprice' }));
    await waitFor(() => expect(transport.updateOrder).toHaveBeenCalledWith('o1', { platinum: 15 }));
  });

  it('states a snapshot drift as a change to your ask, with the snapshot\'s real age', async () => {
    const book = { vol: 20, low_sell: 50, avg: 50, median_now: 50, median_90d: 50 };
    const market = { updated_at: '2026-10-02T12:00:00Z', items: { primed_flow: book, ash_prime_blueprint: { ...book, low_sell: 30, avg: 30, median_now: 30, median_90d: 30 } } } as unknown as Market;
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([
      { ...ORDERS[0], platinum: 90 },
      { ...ORDERS[1], platinum: 50, quantity: 6, per_trade: 6 },
    ])) });
    renderPanel({ transport, market, marketStaleness: '3 d ago' });
    const cut = await screen.findByText(/may be above market \(44% cut by the snapshot\)/);
    expect(cut.getAttribute('title')).toBe("Matching the last snapshot's clearing price (50p) cuts your ask by 44% - a starting point, not a quote.");
    // A 50p lot of 6 is 8.33p a unit, not 8.333333333333334p.
    expect(screen.getByText('8.33p →', { exact: false })).toBeTruthy();
    expect(screen.getByText(/last market snapshot \(updated 3 d ago\)/)).toBeTruthy();
    // A days-old snapshot is not a fix: the row asks for a live check, and
    // nothing counts as needing a fix until one confirms it.
    expect(screen.queryByRole('button', { name: 'Reprice' })).toBeNull();
    expect(screen.getAllByRole('button', { name: 'Check live' }).length).toBeGreaterThan(1);
    expect(screen.queryByText('Needs fixing')).toBeNull();
    expect(screen.getByText(/may be off the last market snapshot/)).toBeTruthy();
  });

  it('labels a drifted listing as slow to sell only under 5 sales in 48 hours', async () => {
    const book = { vol: 3, low_sell: 50, avg: 50, median_now: 50, median_90d: 50 };
    const market = { updated_at: '2026-10-02T12:00:00Z', items: { primed_flow: book, ash_prime_blueprint: { ...book, vol: 5 } } } as unknown as Market;
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([{ ...ORDERS[0], platinum: 90 }, { ...ORDERS[1], platinum: 90, quantity: 1 }])) });
    renderPanel({ transport, market, marketStaleness: '3 d ago' });
    expect(await screen.findAllByText(/may be above market/)).toHaveLength(2);
    const tags = [...document.querySelectorAll('.orders .tag.slow')];
    expect(tags.map((tag) => tag.getAttribute('title'))).toEqual(['3 sales in 48 hours. Expect to wait for a buyer, and treat the price as a guess.']);
    expect(tags[0]!.closest('tr')!.textContent).toContain('Primed Flow');
  });

  it('reprices a bulk order with a lot total while comparing fractional unit prices', async () => {
    installTauri(vi.fn().mockResolvedValue([{
      slug: 'arcane_energize', rank: 0, subtype: null, sells: [7.2], buys: [],
      low_sell: 7.2, top_buy: null, own_ask: 8, own_bid: null, error: null,
    }]), undefined);
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([{
      id: 'bulk', platinum: 48, quantity: 12, visible: false, rank: 0,
      name: 'Arcane Energize', slug: 'arcane_energize', item_id: 'arcane_energize', side: 'sell' as const, per_trade: 6, subtype: null,
    }])) });
    renderPanel({ transport });
    await screen.findByText('Arcane Energize');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await screen.findByText('1 above the market');
    await fireEvent.click(screen.getByRole('button', { name: 'Reprice' }));
    await waitFor(() => expect(transport.updateOrder).toHaveBeenCalledWith('bulk', { platinum: 44 }));
  });

  // A request the transport managed to send is not a change WFM accepted: the
  // row keeps what the live listing has.
  it('leaves the row alone when the remote outcome was not confirmed', async () => {
    const transport = makeTransport({
      applyQuantityFix: vi.fn().mockResolvedValue({ status: 'pending', message: 'not sent yet' }),
    });
    ledger(EXCESS);
    renderPanel({ transport });
    await screen.findByText('1 over-quantity');
    await fireEvent.click(screen.getByRole('button', { name: 'Set qty' }));
    await waitFor(() => expect(transport.applyQuantityFix).toHaveBeenCalled());
    // Still listed ×3 against 2 owned, because nothing confirmed the change.
    expect(screen.queryByText('1 over-quantity')).not.toBeNull();
  });

  it('applies bulk visibility only to the rows WFM confirmed', async () => {
    const transport = makeTransport({
      bulkVisibility: vi.fn().mockResolvedValue({
        results: [
          { order_id: 'o1', status: 'ok' },
          { order_id: 'o2', status: 'error', message: 'WFM said no' },
        ],
      }),
    });
    renderPanel({ transport });
    await screen.findByText('Primed Flow');
    expect(screen.queryAllByTitle('Click to make visible')).toHaveLength(0);
    await fireEvent.click(screen.getByRole('button', { name: 'All hidden' }));
    await waitFor(() => expect(transport.bulkVisibility).toHaveBeenCalled());
    // Only the confirmed row is hidden; o2 still says ON.
    expect(screen.getAllByTitle('Click to make visible')).toHaveLength(1);
  });
});

// What each listing holds is native; the panel shows a verdict it can vouch
// for as a fix, one it cannot as advice, and none as unchecked.
describe('MyOrdersPanel order verdicts', () => {
  it('advises with no fix on a verdict the app cannot vouch for', async () => {
    ledger(judged({ kind: 'not_owned', fits: 0, scanned: 0, certain: false }));
    renderPanel({ transport: makeTransport() });
    const cell = await screen.findByText('may no longer be in your inventory', { exact: false });
    expect(cell.closest('.issue')?.classList.contains('bad')).toBe(false);
    expect(screen.getByText('1 not owned').classList.contains('bad')).toBe(false);
    expect(cell.closest('.issue')?.getAttribute('title')).toMatch(/check the listing yourself/);
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
    // Only the uncertain verdict keeps the dashed caution.
    expect(cell.closest('.issue')?.classList.contains('may')).toBe(true);
    expect(cell.closest('tr')?.querySelector('td.l')?.classList.contains('caution-edge')).toBe(true);
  });

  it('advises on a ranked listing past its rank\'s free copies', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([{ ...ORDERS[0], id: 'a5', name: 'Arcane Energize', slug: 'arcane_energize', rank: 5, quantity: 4 }])) });
    ledger({ a5: { kind: 'rank_short', listed: 4, fits: 1, certain: false } });
    renderPanel({ transport });
    await screen.findByText('1 above the rank\'s free copies');
    expect(screen.getByText('more than this rank’s free copies', { exact: false })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Set qty' })).toBeNull();
  });

  it('says why no listing was checked, and never that the quantities are fine', async () => {
    ledger({ gap: 'attempt_failed' });
    renderPanel({ transport: makeTransport() });
    await waitFor(() => expect(document.querySelector('.orders .rail .exp')?.textContent).toMatch(/quantities not checked: the last scan attempt failed/));
    expect(document.querySelector('.orders .rail .exp')?.textContent).not.toMatch(/checked against your last scan/);
  });

  it('says to scan when the inventory changed since the last one', async () => {
    ledger({ gap: 'inventory_changed' });
    renderPanel({ transport: makeTransport() });
    await waitFor(() => expect(document.querySelector('.orders .rail .exp')?.textContent).toMatch(/quantities not checked: inventory changed since your last scan - scan to check listings/));
  });

  it('judges nothing while the verdicts cannot be read', async () => {
    ledger('unreadable');
    renderPanel({ transport: makeTransport() });
    await screen.findByText('Ash Prime Blueprint');
    await waitFor(() => expect(document.querySelector('.orders .rail .exp')?.textContent).toMatch(/quantities not checked: some listings could not be read/));
    expect(screen.queryByText(/not owned/)).toBeNull();
    expect(document.querySelector('.orders .rail .exp')?.textContent).not.toMatch(/checked against your last scan/);
  });

  it('reads the verdicts again when a scan lands', async () => {
    let verdicts: Verdicts = NOT_OWNED;
    const handlers = new Map<string, (e: { payload: null }) => void>();
    installTauri(vi.fn((cmd: string) => verdictsInvoke(verdicts)(cmd)), vi.fn(async (name: string, handler: (e: { payload: null }) => void) => { handlers.set(name, handler); return () => {}; }));
    renderPanel({ transport: makeTransport() });
    await screen.findByText('1 not owned');
    verdicts = { gap: 'not_latest' };
    handlers.get('inventory-scanned')?.({ payload: null });
    await waitFor(() => expect(screen.queryByText(/not owned/)).toBeNull());
    verdicts = NOT_OWNED;
    handlers.get('ledger-changed')?.({ payload: null });
    await screen.findByText('1 not owned');
  });

  // A listing touched since the scan has no measure: it is not called checked.
  it('says how many listings were checked when the scan measured only some', async () => {
    ledger({ o1: {}, o2: { listed: 3, scanned: null } });
    renderPanel({ transport: makeTransport() });
    await screen.findByText(/quantities checked for 1 of 2 listings/);
  });

  // Every listing made since the scan: none checked, and the line says so
  // rather than nothing, as the Keep status does.
  it('says none were checked when every listing changed since the scan', async () => {
    ledger({ o1: { scanned: null }, o2: { listed: 3, scanned: null } });
    renderPanel({ transport: makeTransport() });
    await screen.findByText(/quantities checked for 0 of 2 listings/);
    expect(document.querySelector('.orders .rail .exp')?.textContent, 'nothing was checked, so nothing is called fine').not.toMatch(/no issues/);
    expect(document.querySelector('.orders .rail .exp')?.textContent).toMatch(/check live/);
  });

  it('reports the quantities checked once a watched scan finds nothing wrong', async () => {
    ledger(judged({}));
    renderPanel({ transport: makeTransport() });
    await screen.findByText(/checked against your last scan/);
  });

  // A listing no scan measures (rank 0 of a ranked item) is not one checked.
  it('counts only the listings the scan measured as checked', async () => {
    const quantity = (scanned: number | null) => ({ kind: null, listed: 1, fits: null, scanned, given: 0, unsure: 0, certain: true });
    installTauri(vi.fn(async (cmd: string) => cmd === 'order_verdicts'
      ? { evidence: { kind: 'watched' }, orders: { o1: quantity(1), o2: quantity(null) }, checked: { count: 1, of: 1 }, watched_until: null }
      : []), undefined);
    renderPanel({ transport: makeTransport() });
    await screen.findByText('no issues in 1 listing · quantities checked against your last scan');
  });
});

// The platinum beside the count is what the sell listings ask, so a buy order
// belongs in neither.
it('counts the same listings in Listed as in its platinum', async () => {
  const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([...ORDERS, { ...ORDERS[0], id: 'bid', side: 'buy' as const, platinum: 7 }])) });
  renderPanel({ transport });
  await waitFor(() => expect(screen.getByRole('group', { name: 'Orders summary' }).textContent?.trim()).toBe('Listed2 · 110p'));
  expect(screen.getByRole('button', { name: 'All 3' })).toBeTruthy();
});

describe('MyOrdersPanel after a failed refresh', () => {
  it('keeps the last confirmed rows readable and pauses changes', async () => {
    const fetchOrders = vi.fn().mockResolvedValueOnce(ordersRead(ORDERS)).mockRejectedValueOnce(new Error('network down'));
    renderPanel({ transport: makeTransport({ fetchOrders }) });
    await waitFor(() => expect(screen.getByText('Primed Flow')).toBeTruthy());
    await fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => expect(screen.getAllByRole('alert').map((alert) => alert.textContent).join(' ')).toContain("Couldn't refresh orders"));
    expect(screen.getByText('Primed Flow')).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Delete Primed Flow · rank 0' }) as HTMLButtonElement).disabled).toBe(true);
  });
});

describe('MyOrdersPanel under a price rule of the player\'s own', () => {
  it('flags and reprices against the rule, and names it instead of the lowest ask', async () => {
    installTauri(vi.fn(async (_cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => args.queries.map((q) => ({
      slug: q.slug, rank: q.rank, subtype: q.subtype,
      sells: q.slug === 'primed_flow' ? [15] : [], buys: [],
      low_sell: q.slug === 'primed_flow' ? 15 : null, top_buy: null,
      own_ask: q.slug === 'primed_flow' ? 20 : null, own_bid: null, error: null,
    }))), undefined);
    const transport = makeTransport();
    const healthPrefs = { rule: { basis: 'lowest-ask' as const, offset: -1 }, tolerance: 0, muted: [] };
    renderPanel({ transport, healthPrefs });
    await screen.findByText('Primed Flow');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    const cell = await screen.findByText('above your price rule', { exact: false });
    expect(cell.closest('.issue')?.getAttribute('title')).toBe('Your price rule (Lowest ask −1p) puts it at 14p (you: 20p).');
    expect(screen.queryByText('above the lowest other ask', { exact: false })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Reprice' }));
    await waitFor(() => expect(transport.updateOrder).toHaveBeenCalledWith('o1', { platinum: 14 }));
  });
});

describe('MyOrdersPanel listings it cannot read', () => {
  const odd = { id: 'odd', slug: 'barrel', name: 'Barrel' };
  it.each([[ORDERS, 'Primed Flow'], [[], null]])('says so beside those it can, never that there are none', async (orders, beside) => {
    renderPanel({ transport: makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead(orders, [odd])) }) });
    expect(await screen.findByText("This version can't read 1 listing. Check your orders on warframe.market. · Barrel")).toBeTruthy();
    if (beside) expect(screen.getByText(beside)).toBeTruthy();
    expect(screen.queryByText('No active listings.')).toBeNull();
  });
});

// A listing that sells kept copies is fixed by lowering it or by keeping
// fewer, so the row offers the Keep editor beside Set qty, and alone when
// the keep rules leave nothing to lower to.
describe('MyOrdersPanel kept-copies listings', () => {
  const barrel = { ...ORDERS[1], id: 'b', name: 'Barrel', slug: 'barrel', item_id: 'barrel', quantity: 3 };
  const stock = { ...ORDERS[1], id: 's', name: 'Stock', slug: 'stock', item_id: 'stock', quantity: 3 };
  const mount = (onkeeprules?: () => void) => {
    ledger({ b: { kind: 'kept', listed: 3, fits: 0, scanned: 3 }, s: { kind: 'kept', listed: 3, fits: 2, scanned: 3 } });
    renderPanel({ transport: makeTransport({ fetchOrders: vi.fn().mockResolvedValue(ordersRead([barrel, stock])) }), onkeeprules });
  };

  it('offers the keep rules on every kept-copies listing, with nothing to lower to as well', async () => {
    const onkeeprules = vi.fn();
    mount(onkeeprules);
    const barrelRules = await screen.findByRole('button', { name: 'Change the keep rules for Barrel' });
    expect(screen.getByRole('button', { name: 'Change the keep rules for Stock' })).toBeTruthy();
    expect(screen.getAllByRole('button', { name: 'Set qty' })).toHaveLength(1);
    await fireEvent.click(barrelRules);
    expect(onkeeprules).toHaveBeenCalledOnce();
  });

  it('offers no keep rules action when they cannot be changed to any effect', async () => {
    mount();
    await screen.findByText('Barrel');
    await screen.findByRole('button', { name: 'Set qty' });
    expect(screen.queryByRole('button', { name: /Change the keep rules/ })).toBeNull();
  });
});

// A live price dash says why: not checked yet, the check failed for that
// row, or nobody is listing. A failed check must not read as an empty book.
it('gives each missing live price its own reason', async () => {
  installTauri(vi.fn(async (cmd: string) => cmd === 'live_top_prices' ? [
    { slug: 'primed_flow', rank: 0, subtype: null, low_sell: null, top_buy: null, sells: [], buys: [], error: 'timed out' },
    { slug: 'ash_prime_blueprint', rank: null, subtype: null, low_sell: null, top_buy: null, sells: [], buys: [], error: null },
  ] : verdictsInvoke()(cmd)), undefined);
  renderPanel({ transport: makeTransport() });
  await screen.findByText('Primed Flow');
  expect(screen.getAllByTitle('Not checked yet: press Check live')).toHaveLength(4);
  await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
  await waitFor(() => expect(screen.getAllByTitle('The live check failed for this item')).toHaveLength(2));
  expect(screen.getByTitle('No other online sell orders right now')).toBeTruthy();
  expect(screen.getByTitle('No online buy orders right now')).toBeTruthy();
});

// A count of 0 says the player has none; a read that failed cannot say that.
it('shows no filter count until the listings are read', async () => {
  ledger();
  const fetchOrders = vi.fn().mockRejectedValue(new Error('offline'));
  renderPanel({ transport: { fetchOrders } as unknown as DesktopCapabilities, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market });
  await screen.findByRole('button', { name: 'Try again' });
  const filters = () => within(screen.getByRole('group', { name: 'Show' })).getAllByRole('button').map((b) => b.textContent!.replace(/\s+/g, ' ').trim());
  expect(filters().join()).not.toMatch(/\d/);
  expect(filters()[0]).toContain('Unknown until your listings load');
  fetchOrders.mockResolvedValue(ordersRead([]));
  await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
  await waitFor(() => expect(filters()).toEqual(['All 0', 'Sell 0', 'Buy 0', 'Hidden 0', 'Issues 0']));
});

// Only listings to sell are checked, so an account that only buys has none to
// wait for.
it('counts 0 issues for an account with only buy orders', async () => {
  ledger();
  const transport = { fetchOrders: vi.fn().mockResolvedValue(ordersRead([{ ...ORDERS[0], side: 'buy' }])) } as unknown as DesktopCapabilities;
  renderPanel({ transport, market: { items: {}, catalog: {}, set_to_parts: {} } as unknown as Market });
  await waitFor(() => expect(screen.getByRole('button', { name: 'Buy 1' })).toBeTruthy());
  expect(screen.getByRole('button', { name: 'Issues 0' })).toBeTruthy();
});
