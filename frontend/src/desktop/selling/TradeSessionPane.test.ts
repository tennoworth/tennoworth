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
function plan(name: string): Plan {
  return { rows: [{ key: name, slug: name, name, owned: 2, sellable: 2, leveled: 0, type: 'Mod', hold: false, bulk: false,
    market: { avg: 10, low_sell: 10, vol: 30, top_buy: 0, buys: 0, sells: 0, ratio: 0 },
    component_limits: { [name]: 2 }, quantity: 1, per_trade: 1, platinum: 10, trades: 1, reason: 'Liquid singles; match credible asks.', bid: null }],
    trades: 1, total: 10, excluded: [], target: null, shortfall: null };
}
async function mountPane() {
  services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, quantities: {}, bulk_slugs: [] });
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
    const session = deferred<{ allowance: { remaining: number; snapshot_id: string }; quantities: Record<string, number>; bulk_slugs: string[] }>();
    services.desktopTradeSessionState.mockReturnValue(session.promise);
    services.evaluateTradeSession.mockImplementation(async () => plan('Initial'));
    render(TradeSessionPane, { props: { owned: new Map(), market: null, advice: new Map(), scanning: false, onscan: async () => {}, onreview: vi.fn() } });
    await new Promise((resolve) => setTimeout(resolve, 20));
    expect(services.evaluateTradeSession).not.toHaveBeenCalled();
    session.resolve({ allowance: { remaining: 8, snapshot_id: 'one' }, quantities: {}, bulk_slugs: [] });
    await waitFor(() => expect(services.evaluateTradeSession).toHaveBeenCalledTimes(1));
  });
  // The header's "8 remaining" sat beside "Up to 8 estimated trades": one
  // number with two meanings. Both now say what the number counts.
  it('names the daily allowance and the budget cap it sets', async () => {
    await mountPane();
    expect(screen.getByText(/^8 trades left today$/)).toBeTruthy();
    expect(screen.getByText("Can't exceed the 8 trades left today.")).toBeTruthy();
  });

  it('names the per-batch cap when it is lower than the daily allowance', async () => {
    services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 80, snapshot_id: 'one' }, quantities: {}, bulk_slugs: [] });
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
    expect(onreview).toHaveBeenCalledWith(expect.arrayContaining([expect.objectContaining({ name: 'Current' })]), 8, expect.anything());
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
  await fireEvent.click(screen.getByRole('button', { name: 'Review batch' }));
  expect(view.onreview).toHaveBeenCalledOnce();
});

it.each([
  { error: null, low_sell: 0, top_buy: 0, note: 'Online competitors checked' },
  { error: 'Unavailable', low_sell: 10, top_buy: 8, note: '1 price check failed; that item retains its previous price' },
])('preserves Trade Session live-book semantics ($error)', async expected => {
  services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, quantities: { Initial: 2 }, bulk_slugs: [] });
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

it('drops live prices from the previous session when the account changes', async () => {
  services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, quantities: { Initial: 2 }, bulk_slugs: [] });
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
// reference is what one set's worth of parts asks together.
it('offers each set the copies its parts make and prices the parts it uses', async () => {
  services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, quantities: { a: 2, b: 3 }, bulk_slugs: [],
    set_recipes: { x_set: { a: 1, b: 2 } } });
  const entry = (low_sell: number) => ({ avg: low_sell, low_sell, top_buy: 0, vol: 30, buys: 1, sells: 1, ratio: 1 });
  const market: Market = { updated_at: '2026-10-02T00:00:00Z', platform: 'pc', item_count: 3, catalog_count: 3, catalog: {},
    items: { a: entry(10), b: entry(4), x_set: entry(30) }, set_to_parts: { x_set: { name: 'X Prime', parts: [] } } } as unknown as Market;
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
  await screen.findByText('Parts reference: 18p · set ask 30p');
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
    services.desktopTradeSessionState.mockResolvedValue({ allowance: { remaining: 8, snapshot_id: 'one' }, quantities: {}, bulk_slugs: [] });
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
