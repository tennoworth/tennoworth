import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import TradeSessionPane from './TradeSessionPane.svelte';
import type { SessionPlan } from '../../domain/trade-session';
import type { Market, OwnedRecord } from '../../contracts/data';
import type { ScoredInventoryFact } from '../../contracts/generated/domain';

const services = vi.hoisted(() => ({
  evaluateTradeSession: vi.fn(),
  desktopTradeSessionState: vi.fn(),
  desktopLiveTopPrices: vi.fn(),
  listenForTauriEvent: vi.fn(() => () => {}),
}));
vi.mock('../shell/desktop-context', () => ({ useDesktopServices: () => services }));
afterEach(() => { cleanup(); vi.clearAllMocks(); });

type Plan = SessionPlan;
const copy = (n: number) => ({ free: n, estimated: n, listed: 0, listed_per_trade: null, holds: n, hidden: false, cap: n });
function plan(name: string): Plan {
  return { rows: [{ key: name, slug: name, name, owned: 2, sellable: 2, leveled: 0, type: 'Mod', hold: false, bulk: false,
    market: { avg: 10, low_sell: 10, vol: 30, top_buy: 0, buys: 0, sells: 0, ratio: 0 },
    component_limits: { [name]: 2 }, quantity: 1, per_trade: 1, platinum: 10, trades: 1, reason: 'Liquid singles; match credible asks.', bid: null }],
    trades: 1, listed_trades: 0, other_listings: 0, total: 10, excluded: [], target: null, shortfall: null };
}
async function mountPane() {
  services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, copies: {}, orders_read: true, listings: 0, bulk_slugs: [] });
  services.evaluateTradeSession.mockImplementation(async () => plan('Initial'));
  const onreview = vi.fn();
  const view = render(TradeSessionPane, { props: { owned: new Map(), market: null, advice: new Map(), scanning: false, onscan: async () => {}, onreview } });
  await waitFor(() => expect((screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement).disabled).toBe(false));
  return { ...view, onreview };
}
function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (reason: unknown) => void;
  const promise = new Promise<T>((yes, no) => { resolve = yes; reject = no; });
  return { promise, resolve, reject };
}

describe('native Trade Session planning', () => {
  it('does not plan before the session quantities arrive', async () => {
    const session = deferred<{ allowance: { remaining: number; snapshot_id: string }; copies: Record<string, unknown>; orders_read: boolean; listings: number; bulk_slugs: string[] }>();
    services.desktopTradeSessionState.mockReturnValue(session.promise);
    services.evaluateTradeSession.mockImplementation(async () => plan('Initial'));
    render(TradeSessionPane, { props: { owned: new Map(), market: null, advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn() } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(services.evaluateTradeSession).not.toHaveBeenCalled();
    session.resolve({ allowance: { remaining: 8, snapshot_id: 'one' }, copies: {}, orders_read: true, listings: 0, bulk_slugs: [] });
    await waitFor(() => expect(services.evaluateTradeSession).toHaveBeenCalledTimes(1));
  });
  // The daily allowance and the budget cap are both named, so one number never
  // carries two meanings.
  it('names the daily allowance and the budget cap it sets', async () => {
    await mountPane();
    expect(screen.getByText(/^8 trades left today$/)).toBeTruthy();
    expect(screen.getByText("Can't exceed the 8 trades left today.")).toBeTruthy();
  });

  it('names the per-batch cap when it is lower than the daily allowance', async () => {
    services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 80, snapshot_id: 'one' }, copies: {}, orders_read: true, listings: 0, bulk_slugs: [] });
    services.evaluateTradeSession.mockImplementation(async () => plan('Initial'));
    render(TradeSessionPane, { props: { owned: new Map(), market: null, advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn() } });
    expect(await screen.findByText('Up to 50 estimated trades per batch.')).toBeTruthy();
  });

  it('disables review while pending and ignores a stale successful reply', async () => {
    const { onreview } = await mountPane();
    const older = deferred<Plan>();
    const newer = deferred<Plan>();
    services.evaluateTradeSession.mockImplementation(({ mode }) => mode === 'clear' ? older.promise : newer.promise);
    await fireEvent.click(screen.getByRole('button', { name: /^Clear Inventory/ }));
    expect((screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement).disabled).toBe(true);
    expect(screen.getByText('Updating suggested batch…')).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: /^Max Value/ }));
    newer.resolve(plan('Current'));
    await waitFor(() => expect(screen.getByText('Current')).toBeTruthy());
    older.resolve(plan('Stale'));
    await Promise.resolve();
    expect(screen.queryByText('Stale')).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Review batch' }));
    // The review gets the plan and the request it was made from, to plan again with.
    expect(onreview).toHaveBeenCalledWith(expect.objectContaining({ rows: [expect.objectContaining({ name: 'Current' })] }),
      expect.objectContaining({ mode: 'max', budget: 8, remaining: 8, listings: 0 }), expect.anything());
  });

  it('retains prior rows but blocks review after rejection and clears the error on a successful retry', async () => {
    await mountPane();
    services.evaluateTradeSession.mockRejectedValue(new Error('Native planner unavailable'));
    await fireEvent.click(screen.getByRole('button', { name: /^Clear Inventory/ }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Native planner unavailable'));
    expect(screen.getByText('Initial')).toBeTruthy();
    expect((screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Check live prices' }) as HTMLButtonElement).disabled).toBe(true);
    services.evaluateTradeSession.mockResolvedValue(plan('Recovered'));
    await fireEvent.click(screen.getByRole('button', { name: /^Max Value/ }));
    await waitFor(() => expect(screen.getByText('Recovered')).toBeTruthy());
    expect(screen.queryByRole('alert')).toBeNull();
    expect((screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement).disabled).toBe(false);
  });

  it('ignores a stale rejection and replies delivered after unmount', async () => {
    const { unmount } = await mountPane();
    const old = deferred<Plan>();
    services.evaluateTradeSession.mockImplementation(({ mode }) => mode === 'clear' ? old.promise : Promise.resolve(plan('Current')));
    await fireEvent.click(screen.getByRole('button', { name: /^Clear Inventory/ }));
    await fireEvent.click(screen.getByRole('button', { name: /^Max Value/ }));
    await waitFor(() => expect(screen.getByText('Current')).toBeTruthy());
    old.reject(new Error('Old failure'));
    await Promise.resolve();
    expect(screen.queryByRole('alert')).toBeNull();
    const late = deferred<Plan>();
    services.evaluateTradeSession.mockReturnValue(late.promise);
    await fireEvent.click(screen.getByRole('button', { name: /^Clear Inventory/ }));
    await unmount();
    late.resolve(plan('Late'));
    await Promise.resolve();
    expect(screen.queryByText('Late')).toBeNull();
  });
});

it('explains blocked review and restores the action without discarding the draft', async () => {
  const view = await mountPane();
  await view.rerender({ listingBlockReason: 'Connect WFM to check current listings before posting.' });
  expect((screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement).disabled).toBe(true);
  expect(screen.getByText('Connect WFM to check current listings before posting.')).toBeTruthy();
  await fireEvent.click(screen.getByRole('button', { name: 'Review batch' }));
  expect(view.onreview).not.toHaveBeenCalled();
  await view.rerender({ listingBlockReason: null });
  await waitFor(() => expect((screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement).disabled).toBe(false));
  await fireEvent.click(screen.getByRole('button', { name: 'Review batch' }));
  expect(view.onreview).toHaveBeenCalledOnce();
});

it.each([
  { error: null, low_sell: 0, top_buy: 0, note: 'Online competitors checked' },
  { error: 'Unavailable', low_sell: 10, top_buy: 8, note: '1 price check failed; that item retains its previous price' },
])('preserves Trade Session live-book semantics ($error)', async expected => {
  services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, copies: { Initial: copy(2) }, orders_read: true, listings: 0, bulk_slugs: [] });
  services.evaluateTradeSession.mockImplementation(async () => plan('Initial'));
  services.desktopLiveTopPrices.mockResolvedValue([{ slug: 'Initial', low_sell: null, top_buy: null, sells: [], buys: [], error: expected.error }]);
  const market: Market = { updated_at: '2026-10-02T00:00:00Z', platform: 'pc', item_count: 1, catalog_count: 1, catalog: { initial: 'Initial' }, items: { Initial: { avg: 10, low_sell: 10, top_buy: 8, vol: 30, buys: 1, sells: 1, ratio: 1 } } };
  const owned = new Map<string, OwnedRecord>([['Initial', { slug: 'Initial', name: 'Initial', type: 'Mod', count: 2, kept_lvl: null, leveled: 0, subtype: null }]]);
  const nativeFacts = new Map<string, ScoredInventoryFact>([['Initial', {
    key: 'Initial', sellable: 2, clearing_price: 10, sell_score: 20, patience: false,
    ducats: null, plat_per_100d: null, potential_plat: 20, raw_value: 20,
    medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral',
    demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
  }]]);
  render(TradeSessionPane, { props: { owned, market, nativeFacts, advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn() } });
  const check = screen.getByRole('button', { name: 'Check live prices' });
  await waitFor(() => expect((check as HTMLButtonElement).disabled).toBe(false));
  const previousCalls = services.evaluateTradeSession.mock.calls.length;
  await fireEvent.click(check);
  await screen.findByText(new RegExp(expected.note));
  if (!expected.error) await waitFor(() => expect(services.evaluateTradeSession.mock.calls.length).toBeGreaterThan(previousCalls));
  await waitFor(() => expect((screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement).disabled).toBe(false));
  expect(services.evaluateTradeSession.mock.calls.at(-1)?.[0].candidates[0].market).toMatchObject({ low_sell: expected.low_sell, top_buy: expected.top_buy });
  expect(services.desktopLiveTopPrices).toHaveBeenCalledWith([{ slug: 'Initial', rank: 0, subtype: null }], expect.any(Number));
});

// A failed read is neither an empty batch nor a reason to scan again.
it('says Trade Session could not be loaded, without a total of 0', async () => {
  services.desktopTradeSessionState.mockRejectedValue(new Error('Storage is busy'));
  render(TradeSessionPane, { props: { owned: new Map(), market: null, advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn() } });
  expect((await screen.findByRole('alert')).textContent).toContain('Storage is busy');
  expect(screen.getByText(/could not be loaded/)).toBeTruthy();
  expect(screen.queryByText(/No eligible batch/)).toBeNull();
  expect(screen.queryByText(/0 listings/)).toBeNull();
  expect(screen.queryByText(/0 new trades/)).toBeNull();
  services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, copies: {}, orders_read: true, listings: 0, bulk_slugs: [] });
  services.evaluateTradeSession.mockResolvedValue({ ...plan('x'), rows: [], total: 0, trades: 0 });
  await fireEvent.click(screen.getByRole('button', { name: 'Retry' }));
  // Loaded and planned, 0 is an answer.
  expect(await screen.findByText(/^0 listings/)).toBeTruthy();
  expect(screen.getByText(/No eligible batch/)).toBeTruthy();
});

it('drops live prices from the previous session when the account changes', async () => {
  services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, copies: { Initial: copy(2) }, orders_read: true, listings: 0, bulk_slugs: [] });
  services.evaluateTradeSession.mockImplementation(async () => plan('Initial'));
  services.desktopLiveTopPrices.mockResolvedValue([{ slug: 'Initial', low_sell: 30, top_buy: 25, sells: [30], buys: [25], own_ask: 20 }]);
  const market: Market = { updated_at: '2026-10-02T00:00:00Z', platform: 'pc', item_count: 1, catalog_count: 1, catalog: { initial: 'Initial' }, items: { Initial: { avg: 10, low_sell: 10, top_buy: 8, vol: 30, buys: 1, sells: 1, ratio: 1 } } };
  const owned = new Map<string, OwnedRecord>([['Initial', { slug: 'Initial', name: 'Initial', type: 'Mod', count: 2, kept_lvl: null, leveled: 0, subtype: null }]]);
  const nativeFacts = new Map<string, ScoredInventoryFact>([['Initial', {
    key: 'Initial', sellable: 2, clearing_price: 10, sell_score: 20, patience: false,
    ducats: null, plat_per_100d: null, potential_plat: 20, raw_value: 20,
    medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral',
    demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
  }]]);
  const view = render(TradeSessionPane, { props: { owned, market, nativeFacts, advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn(), sessionEpoch: 0 } });
  const check = screen.getByRole('button', { name: 'Check live prices' });
  await waitFor(() => expect((check as HTMLButtonElement).disabled).toBe(false));
  await fireEvent.click(check);
  await screen.findByText(/Online competitors checked/);
  await waitFor(() => expect(services.evaluateTradeSession.mock.calls.at(-1)?.[0].candidates[0].market).toMatchObject({ low_sell: 30, top_buy: 25 }));
  await view.rerender({ sessionEpoch: 1 });
  await waitFor(() => expect(services.evaluateTradeSession.mock.calls.at(-1)?.[0].candidates[0].market).toMatchObject({ low_sell: 10, top_buy: 8 }));
  expect(screen.queryByText(/Online competitors checked/)).toBeNull();
});

// A set offers the copies Sell would (planners::allocate_sets), and its parts
// reference is what one set's worth of parts would sell for together.
it('offers each set the copies its parts make and prices the parts it uses', async () => {
  services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, copies: { a: copy(2), b: copy(3), x_set: copy(1) }, orders_read: true, listings: 0, bulk_slugs: [],
    set_recipes: { x_set: { a: 1, b: 2 } } });
  const entry = (low_sell: number) => ({ avg: low_sell, low_sell, top_buy: 0, vol: 30, buys: 1, sells: 1, ratio: 1 });
  const market: Market = { updated_at: '2026-10-02T00:00:00Z', platform: 'pc', item_count: 3, catalog_count: 3, catalog: {},
    // The 9p ask on b stops at 1.5 times what buyers paid: 3.825p a copy.
    items: { a: entry(10), b: { ...entry(9), avg: 2.55, median_now: 2.55, median_90d: 2.55 }, x_set: entry(30) }, set_to_parts: { x_set: { name: 'X Prime', parts: [] } } } as unknown as Market;
  const record = (slug: string, count: number): OwnedRecord => ({ slug, name: slug, type: 'Prime', count, kept_lvl: null, leveled: 0, subtype: null });
  const owned = new Map<string, OwnedRecord>([['a|', record('a', 4)], ['b|', record('b', 5)]]);
  const fact = (key: string, sellable: number): ScoredInventoryFact => ({
    key, sellable, clearing_price: 10, sell_score: 20, patience: false, ducats: null, plat_per_100d: null, potential_plat: 20, raw_value: 20,
    medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral', demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
  });
  services.evaluateTradeSession.mockImplementation(async ({ candidates }: { candidates: Array<Record<string, unknown>> }) => {
    const set = candidates.find(row => row.slug === 'x_set')!;
    return { ...plan('x_set'), rows: [{ ...plan('x_set').rows[0]!, ...set, quantity: 1, platinum: 30 }] };
  });
  render(TradeSessionPane, { props: { owned, market, nativeFacts: new Map([['a|', fact('a|', 4)], ['b|', fact('b|', 5)]]), advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn() } });
  await waitFor(() => expect(services.evaluateTradeSession.mock.calls.at(-1)?.[0].candidates.find((row: { slug: string }) => row.slug === 'x_set'))
    .toMatchObject({ owned: 2, sellable: 1, components: { a: 1, b: 2 }, name: 'X Prime Set' }));
  await screen.findByText('Sells better as a set: its parts would sell for 18p together.');
});

// Sell, Set picks and Trade Session give one answer per set: a set that does
// not beat its parts is never offered, and one Sell says to wait on is held.
it('offers a set only when Sell would sell it, and holds it when Sell says wait', async () => {
  const fact = (key: string, sellable: number): ScoredInventoryFact => ({
    key, sellable, clearing_price: 10, sell_score: 20, patience: false, ducats: null, plat_per_100d: null, potential_plat: 20, raw_value: 20,
    medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral', demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
  });
  const entry = (low_sell: number) => ({ avg: low_sell, low_sell, top_buy: 0, vol: 30, buys: 1, sells: 1, ratio: 1 });
  const mount = async (setAsk: number, channel: Record<string, number> = {}) => {
    services.evaluateTradeSession.mockClear();
    services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, copies: { a: copy(2), b: copy(3), x_set: copy(1) }, orders_read: true, listings: 0, bulk_slugs: [],
      set_recipes: { x_set: { a: 1, b: 2 } } });
    services.evaluateTradeSession.mockImplementation(async () => ({ ...plan('x'), rows: [] }));
    const market = { updated_at: '2026-10-02T00:00:00Z', platform: 'pc', item_count: 3, catalog_count: 3, catalog: {},
      items: { a: entry(10), b: entry(4), x_set: { ...entry(setAsk), ...channel } }, set_to_parts: { x_set: { name: 'X Prime', parts: [] } } } as unknown as Market;
    const record = (slug: string, count: number): OwnedRecord => ({ slug, name: slug, type: 'Prime', count, kept_lvl: null, leveled: 0, subtype: null });
    const view = render(TradeSessionPane, { props: { owned: new Map([['a|', record('a', 4)], ['b|', record('b', 5)]]), market,
      nativeFacts: new Map([['a|', fact('a|', 4)], ['b|', fact('b|', 5)]]), advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn() } });
    await waitFor(() => expect(services.evaluateTradeSession.mock.calls.at(-1)?.[0].candidates.some((row: { slug: string }) => row.slug === 'a')).toBe(true));
    const set = services.evaluateTradeSession.mock.calls.at(-1)?.[0].candidates.find((row: { slug: string }) => row.slug === 'x_set');
    view.unmount();
    return set;
  };
  // 20p against 18p of parts is under the 5p margin: Sell lists the parts.
  expect(await mount(20)).toBeUndefined();
  // 30p near the bottom of a 28-100p channel is a dip: Sell's set row says wait.
  expect(await mount(30, { median_now: 30, median_90d: 60, donch_top_90d: 100, donch_bot_90d: 28 })).toMatchObject({ hold: true });
  expect(await mount(30, { median_now: 30, median_90d: 60, donch_top_90d: 40, donch_bot_90d: 10 })).toMatchObject({ hold: false });
});

it('keeps a typed budget within the batch cap and holds review while it does not fit', async () => {
  await mountPane();
  const field = screen.getByRole('spinbutton', { name: 'Trade budget' }) as HTMLInputElement;
  await fireEvent.input(field, { target: { value: '0' } });
  expect(field.getAttribute('aria-invalid')).toBe('true');
  expect((screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement).disabled).toBe(true);
  await fireEvent.input(field, { target: { value: '20' } });
  await fireEvent.change(field);
  await waitFor(() => expect(field.value).toBe('8'));
  expect(field.getAttribute('aria-invalid')).toBeNull();
});

// The batch is planned from the session's own scoring, so its state is the
// one the pane reports: a failed scoring is not "nothing to sell".
describe('the session scoring behind the batch', () => {
  async function mountWith(props: Record<string, unknown>) {
    services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, copies: {}, orders_read: true, listings: 0, bulk_slugs: [] });
    services.evaluateTradeSession.mockImplementation(async () => ({ ...plan('Initial'), rows: [] }));
    const view = render(TradeSessionPane, { props: { owned: new Map(), market: null, advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn(), ...props } });
    await waitFor(() => expect(services.evaluateTradeSession).toHaveBeenCalled());
    return view;
  }

  it('says the sales could not be calculated, with Retry, instead of no batch', async () => {
    const onretryFacts = vi.fn();
    await mountWith({ factsPhase: 'error', factsError: 'IPC failed', onretryFacts });
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('IPC failed');
    expect(screen.queryByText(/No eligible batch/)).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Retry calculations' }));
    expect(onretryFacts).toHaveBeenCalledOnce();
  });

  it('says it is calculating, not that there is no batch, while the scoring loads', async () => {
    await mountWith({ factsPhase: 'loading' });
    await waitFor(() => expect(screen.getAllByRole('status').some(node => /Calculating/i.test(node.textContent ?? ''))).toBe(true));
    expect(screen.queryByText(/No eligible batch/)).toBeNull();
  });
});

// Each row starts from the copies its own listing holds, counted natively,
// and the pane says which trades are new and which the listings already take.
describe('whole listings', () => {
  const market: Market = { updated_at: '2026-10-02T00:00:00Z', platform: 'pc', item_count: 1, catalog_count: 1, catalog: { initial: 'Initial' }, items: { Initial: { avg: 10, low_sell: 10, top_buy: 8, vol: 30, buys: 1, sells: 1, ratio: 1 } } };
  const owned = new Map<string, OwnedRecord>([['Initial', { slug: 'Initial', name: 'Initial', type: 'Mod', count: 5, kept_lvl: null, leveled: 0, subtype: null }]]);
  const nativeFacts = new Map<string, ScoredInventoryFact>([['Initial', {
    key: 'Initial', sellable: 5, clearing_price: 10, sell_score: 20, patience: false,
    ducats: null, plat_per_100d: null, potential_plat: 20, raw_value: 20,
    medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral',
    demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
  }]]);
  const mount = (state: Record<string, unknown>, result: Partial<Plan> = {}) => {
    services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, bulk_slugs: [], ...state });
    services.evaluateTradeSession.mockImplementation(async () => {
      const base = plan('Initial');
      return { ...base, ...result, rows: [{ ...base.rows[0]!, ...(result.rows?.[0] ?? {}) }] };
    });
    render(TradeSessionPane, { props: { owned, market, nativeFacts, advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn() } });
  };

  it('plans each row from its listing and words the new and listed trades', async () => {
    mount({ copies: { Initial: { free: 2, estimated: 5, listed: 3, listed_per_trade: 1, holds: 5 } }, orders_read: true, listings: 4 },
      { trades: 1, listed_trades: 3, other_listings: 3, rows: [{ listed: 3, quantity: 4 } as Plan['rows'][number]] });
    await waitFor(() => expect(services.evaluateTradeSession.mock.calls.at(-1)?.[0]).toMatchObject({
      remaining: 8, listings: 4, candidates: [expect.objectContaining({ sellable: 2, listed: 3, listed_per_trade: 1, holds: 5 })],
    }));
    expect(await screen.findByText('1 new trade · 3 for copies already listed · 8 left today')).toBeTruthy();
    expect(screen.getByText('3 other listings may also use trades today.')).toBeTruthy();
    expect(screen.getByText('Relists the 3 already listed')).toBeTruthy();
    expect(screen.queryByText(/Orders not read/)).toBeNull();
  });

  // A relist reprices the live order too, so the row shows the change.
  it('shows the price a relist moves the live order from', async () => {
    mount({ copies: { Initial: { free: 2, estimated: 5, listed: 3, listed_per_trade: 1, listed_platinum: 14, holds: 5 } }, orders_read: true, listings: 4 },
      { trades: 1, listed_trades: 3, rows: [{ listed: 3, quantity: 4 } as Plan['rows'][number]] });
    expect(await screen.findByText('Relists 3 · 14p → 10p')).toBeTruthy();
  });

  // A compact marker beside the price, and the caution in full in the Why
  // column, where keyboard and touch users read it too.
  it('says which way a cautioned price is off the average', async () => {
    mount({ copies: { Initial: copy(2) }, orders_read: true, listings: 0 },
      { rows: [{ price_off: { anchor: 'average', reference: 30, percent: 30, off: -67 } } as Plan['rows'][number]] });
    expect(await screen.findByText('▼ 67%')).toBeTruthy();
    expect(screen.getByText('67% under the 48h average (30p): check before sending.').closest('td')?.className).toContain('reason');
  });

  it('names the 90-day median when the item had no trade in 48h', async () => {
    mount({ copies: { Initial: copy(2) }, orders_read: true, listings: 0 },
      { rows: [{ price_off: { anchor: 'median-90d', reference: 30, percent: 30, off: 41 } } as Plan['rows'][number]] });
    expect(await screen.findByText('▲ 41%')).toBeTruthy();
    expect(screen.getByText('41% over the 90-day median (30p): check it will sell before sending.')).toBeTruthy();
  });

  // WFM prices a lot; the native count gives the price per copy, so a lot of
  // 6 at 40p reads 6.67p, never the lot's 40p.
  it('compares a relisted lot per copy', async () => {
    mount({ copies: { Initial: { free: 0, estimated: 12, listed: 12, listed_per_trade: 6, listed_platinum: 40 / 6, holds: 12 } }, orders_read: true, listings: 1 },
      { trades: 0, listed_trades: 2, rows: [{ listed: 12, quantity: 12, per_trade: 6 } as Plan['rows'][number]] });
    expect(await screen.findByText('Relists 12 · 6.67p → 10p')).toBeTruthy();
  });

  it('plans from the estimate and says so while the orders are unread', async () => {
    mount({ copies: { Initial: { free: null, estimated: 5, listed: null, listed_per_trade: null, holds: null } }, orders_read: false, listings: null },
      { other_listings: null });
    await waitFor(() => expect(services.evaluateTradeSession.mock.calls.at(-1)?.[0]).toMatchObject({
      candidates: [expect.objectContaining({ sellable: 5, listed: 0 })],
    }));
    expect(services.evaluateTradeSession.mock.calls.at(-1)?.[0].listings).toBeUndefined();
    expect(await screen.findByText('Orders not read - live listings not included')).toBeTruthy();
  });

  // Signed out or locked, the pane plans what the scan leaves to sell. Those
  // figures ignore live listings, so they are named estimates, and opening the
  // account counts them again before a review can start from them.
  it('shows estimates while listing waits, and reviews only a batch counted since', async () => {
    const unread = { allowance: { remaining: 8, snapshot_id: 'one' }, bulk_slugs: [], copies: { Initial: { free: null, estimated: 5, listed: null, listed_per_trade: null, holds: null } }, orders_read: false, listings: null };
    const base = plan('Initial');
    services.desktopTradeSessionState.mockResolvedValue(unread);
    services.evaluateTradeSession.mockImplementation(async ({ candidates }) => ({ ...base, other_listings: null, rows: [{ ...base.rows[0]!, sellable: candidates[0].sellable, owned: 5 }] }));
    const onreview = vi.fn();
    const props = { owned, market, nativeFacts, advice: new Map(), scanning: false, onscan: async () => {}, onreview, availability: new Map([['Initial', 5]]), listingBlockReason: 'Sign in to check your listings.' as string | null };
    const view = render(TradeSessionPane, { props });
    const review = () => screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement;
    expect(await screen.findByText('1 listing · 10p estimated potential')).toBeTruthy();
    expect(screen.getByText('About 1 new trade')).toBeTruthy();
    expect(screen.getByText(/^5 estimated sellable \/ 5 owned/)).toBeTruthy();
    expect(screen.queryByText(/confirmed sellable|already listed/)).toBeNull();
    expect(review().disabled).toBe(true);
    // The account opens: 3 of the 5 turn out to be listed.
    const counted = deferred<unknown>();
    services.desktopTradeSessionState.mockReturnValue(counted.promise);
    await view.rerender({ ...props, listingBlockReason: null, availability: new Map([['Initial', 2]]) });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(review().disabled).toBe(true);
    await fireEvent.click(review());
    expect(onreview).not.toHaveBeenCalled();
    counted.resolve({ ...unread, copies: { Initial: { free: 2, estimated: 5, listed: 3, listed_per_trade: 1, holds: 5 } }, orders_read: true, listings: 1 });
    await waitFor(() => expect(review().disabled).toBe(false));
    expect(screen.getByText(/^2 confirmed sellable \/ 5 owned/)).toBeTruthy();
    expect(screen.getByText('1 listing · 10p potential')).toBeTruthy();
    await fireEvent.click(review());
    expect(onreview.mock.calls[0]![1]).toMatchObject({ listings: 1, candidates: [expect.objectContaining({ sellable: 2, listed: 3 })] });
  });

  const closedState = (remaining: number, read: boolean) => ({ allowance: { remaining, snapshot_id: 'one' }, bulk_slugs: [], orders_read: read, listings: read ? 1 : null,
    copies: { Initial: read ? { free: 2, estimated: 5, listed: 3, listed_per_trade: 1, holds: 5 } : { free: null, estimated: 5, listed: null, listed_per_trade: null, holds: null } } });
  const closedProps = (onreview = vi.fn()) => {
    const base = plan('Initial');
    services.evaluateTradeSession.mockImplementation(async ({ candidates, remaining }) => ({ ...base, other_listings: null, rows: remaining === 0 ? [] : [{ ...base.rows[0]!, sellable: candidates[0].sellable, owned: 5 }] }));
    return { owned, market, nativeFacts, advice: new Map(), scanning: false, onscan: async () => {}, onreview, availability: new Map([['Initial', 5]]), listingBlockReason: 'Unlock.' as string | null };
  };

  it('leaves out of an estimated batch what the session cannot list', async () => {
    services.desktopTradeSessionState.mockResolvedValue({ ...closedState(8, false), supported_slugs: null, snapshot_slugs: ['other'] });
    render(TradeSessionPane, { props: closedProps() });
    await waitFor(() => expect(services.evaluateTradeSession.mock.calls.at(-1)?.[0].candidates).toEqual([expect.objectContaining({ slug: 'Initial', supported: false })]));
  });

  it('keeps calling a batch estimated when the orders still cannot be read', async () => {
    services.desktopTradeSessionState.mockResolvedValue(closedState(8, false));
    const props = closedProps();
    const view = render(TradeSessionPane, { props });
    await screen.findByText('1 listing · 10p estimated potential');
    await view.rerender({ ...props, listingBlockReason: null });
    // The review reads the orders itself before it can send.
    await waitFor(() => expect((screen.getByRole('button', { name: 'Review batch' }) as HTMLButtonElement).disabled).toBe(false));
    expect(screen.getByText('1 listing · 10p estimated potential')).toBeTruthy();
    expect(screen.queryByText(/confirmed sellable/)).toBeNull();
  });

  it('never calls a kept estimate confirmed once the orders are read', async () => {
    services.desktopTradeSessionState.mockResolvedValue(closedState(1, false));
    const props = closedProps();
    const view = render(TradeSessionPane, { props });
    await screen.findByText(/^5 estimated sellable/);
    // The last trade is made, then the account opens.
    services.desktopTradeSessionState.mockResolvedValue(closedState(0, true));
    await view.rerender({ ...props, listingBlockReason: null });
    await screen.findByText(/No trades left today/);
    await waitFor(() => expect(screen.queryByText('Updating suggested batch…')).toBeNull());
    expect(screen.getByText(/^5 estimated sellable/)).toBeTruthy();
    expect(screen.queryByText(/confirmed sellable|already listed/)).toBeNull();
  });

  it('counts again without the account as soon as it closes', async () => {
    services.desktopTradeSessionState.mockResolvedValue(closedState(8, true));
    const props = { ...closedProps(), listingBlockReason: null as string | null };
    const view = render(TradeSessionPane, { props });
    await screen.findByText(/^2 confirmed sellable/);
    services.desktopTradeSessionState.mockResolvedValue(closedState(8, false));
    await view.rerender({ ...props, listingBlockReason: 'Unlock.' });
    expect(await screen.findByText(/^5 estimated sellable/)).toBeTruthy();
    expect(screen.getByText('Orders not read - live listings not included')).toBeTruthy();
  });
});
