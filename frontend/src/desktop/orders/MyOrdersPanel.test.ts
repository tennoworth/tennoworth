// Listing-health wiring for the My orders panel: the "not owned" check from
// the scan, the desktop "Check live" round-trip, and that a fix goes through
// the same transport call as a manual edit.
import { describe, it, expect, vi, afterEach } from 'vitest';
import { screen, fireEvent, waitFor, cleanup } from '@testing-library/svelte';
import { tick } from 'svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import MyOrdersPanel from './MyOrdersPanel.svelte';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { Market } from '../../contracts/data';
import { installTauri, removeTauri } from '../../dev/testing/test-utils';
import { ActivityLog } from '../shell/activity.svelte';

afterEach(() => { cleanup(); removeTauri(); });

const ORDERS = [
      { id: 'o1', platinum: 20, visible: true, quantity: 1, rank: 0, name: 'Primed Flow', slug: 'primed_flow', item_id: 'primed_flow', side: 'sell' as const, per_trade: null, subtype: null },
      { id: 'o2', platinum: 30, visible: true, quantity: 3, name: 'Ash Prime Blueprint', slug: 'ash_prime_blueprint', item_id: 'ash_prime_blueprint', side: 'sell' as const, per_trade: null, subtype: null },
  ];

/** A scan taken this session that named everything it saw. */
function scanOf(owned: Record<string, number>, over: { failed?: boolean; unresolved?: number | null; snapshotId?: number | null } = {}) {
  return { owned, snapshotId: 1, failed: false, unresolved: 0, ...over };
}

type Evidence = { takenAt?: number; traded?: Array<{ slug: string | null; at: number }> } | null | 'unreadable';

/** The desktop's answer for the scan on screen: taken a minute ago with no
 *  trade since, unless told otherwise. */
function evidenceInvoke(evidence: Evidence = {}) {
  return async (cmd: string) => {
    if (cmd !== 'scan_trades') return [];
    if (evidence === 'unreadable') throw new Error('no ledger');
    return evidence && { takenAt: Date.now() - 60_000, traded: [], ...evidence };
  };
}

function ledger(evidence: Evidence = {}) {
  installTauri(vi.fn(evidenceInvoke(evidence)), undefined);
}

/** A snapshot that knows its recipes and names, so an item the scan has no
 *  count for is not taken for a set or an unnamed trade. */
const LEDGER_MARKET = { catalog: {}, set_to_parts: {} } as unknown as Market;

function makeTransport(overrides: Partial<DesktopCapabilities> = {}) {
  return {
    fetchOrders: vi.fn().mockResolvedValue(ORDERS),
    updateOrder: vi.fn().mockResolvedValue({ status: 'ok' }),
    deleteOrder: vi.fn().mockResolvedValue(undefined),
    bulkVisibility: vi.fn().mockResolvedValue({ results: [] }),
    ...overrides,
  } as unknown as DesktopCapabilities;
}

describe('MyOrdersPanel listing health', () => {
  it('keeps an unreported visibility state unknown and blocks its toggle', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue([
      { ...ORDERS[0], visible: null },
    ]) });
    render(MyOrdersPanel, { props: { transport } });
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
    const panel = render(MyOrdersPanel, { props: { transport: makeTransport() } });
    await screen.findByText('Primed Flow');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await waitFor(() => expect(listen).toHaveBeenCalledTimes(1));
    panel.unmount();
    await waitFor(() => expect(unlisten).toHaveBeenCalledTimes(1));
  });

  it('flags a listing the last scan says you no longer own, and deleting it takes a confirmation', async () => {
    const transport = makeTransport();
    const scan = scanOf({ 'primed_flow|': 1, 'ash_prime_blueprint|': 0 });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan , market: LEDGER_MARKET } });
    await screen.findByText('1 not owned');
    await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    // Removing a live listing is consequential: one click arms, it does not act.
    expect(transport.deleteOrder).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Confirm' }));
    await waitFor(() => expect(transport.deleteOrder).toHaveBeenCalledWith('o2'));
  });

  it('tells listings of one item apart by rank and variant, in text and in control names', async () => {
    const arcane = { ...ORDERS[0], name: 'Arcane Energize', slug: 'arcane_energize' };
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue([
      { ...arcane, id: 'a0', rank: 0 },
      { ...arcane, id: 'a5', rank: 5 },
      { ...ORDERS[0], id: 'fish', name: 'Mawfish', slug: 'mawfish', rank: null, subtype: 'large' },
      { ...ORDERS[1], rank: null },
    ]) });
    render(MyOrdersPanel, { props: { transport } });
    await screen.findByText('Mawfish');
    expect([...document.querySelectorAll('.orders-table .item-id')].map((el) => el.textContent?.trim())).toEqual([
      'Arcane Energize · rank 0', 'Arcane Energize · rank 5', 'Mawfish · large', 'Ash Prime Blueprint',
    ]);
    const names = [...document.querySelectorAll('.orders-table .delete[data-order]')].map((el) => el.getAttribute('aria-label') ?? '');
    expect(new Set(names).size).toBe(4);
    expect(names[1]).toContain('Arcane Energize · rank 5');
  });

  it('never offers to delete a ranked arcane or a sized fish the scan cannot count', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue([
      ORDERS[1],
      { ...ORDERS[0], id: 'arcane', name: 'Arcane Energize', slug: 'arcane_energize', rank: 5 },
      { ...ORDERS[0], id: 'fish', name: 'Mawfish', slug: 'mawfish', rank: null, subtype: 'large' },
    ]) });
    const scan = scanOf({ 'arcane_energize|': 0, 'mawfish|': 4, 'ash_prime_blueprint|': 0 });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan, market: SET_MARKET as unknown as Market } });
    await screen.findByText('Mawfish');
    // The ordinary listing is still flagged, so the check did run.
    await screen.findByText('1 not owned');
    expect(screen.getAllByRole('button', { name: 'Delete' })).toHaveLength(1);
  });

  it('shows no confirmation until the destructive fix is armed, and cancel restores it', async () => {
    const transport = makeTransport();
    const scan = scanOf({ 'primed_flow|': 1, 'ash_prime_blueprint|': 0 });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan , market: LEDGER_MARKET } });
    await screen.findByText('1 not owned');
    expect(screen.queryByRole('button', { name: 'Confirm' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Delete' }));
    expect(screen.getByRole('button', { name: 'Confirm' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel delete' }));
    expect(screen.queryByRole('button', { name: 'Confirm' })).toBeNull();
    expect(transport.deleteOrder).not.toHaveBeenCalled();
    // The listing is still there, and still fixable.
    expect(screen.getByRole('button', { name: 'Delete' })).toBeTruthy();
  });

  it('keeps focus on the control that replaces the one that was activated', async () => {
    const transport = makeTransport();
    const scan = scanOf({ 'primed_flow|': 1, 'ash_prime_blueprint|': 0 });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan , market: LEDGER_MARKET } });
    await screen.findByText('1 not owned');

    const remove = screen.getByRole('button', { name: 'Delete' });
    remove.focus();
    await fireEvent.click(remove);
    // Arming replaces the button the user was on; focus must follow it rather
    // than dropping to the document body.
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Confirm' }));

    await fireEvent.click(screen.getByRole('button', { name: 'Cancel delete' }));
    expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Delete' }));
  });

  it('flags a listing quantity above what you own and Set qty patches it', async () => {
    const transport = makeTransport();
    const scan = scanOf({ 'primed_flow|': 1, 'ash_prime_blueprint|': 2 });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan , market: LEDGER_MARKET } });
    await screen.findByText('1 over-quantity');
    await fireEvent.click(screen.getByRole('button', { name: 'Set qty' }));
    await waitFor(() => expect(transport.updateOrder).toHaveBeenCalledWith('o2', { quantity: 2 }));
  });

  it('desktop: a live check abandoned by a session change is not reported as a clean result', async () => {
    installTauri(vi.fn(() => new Promise(() => {})), undefined);
    const activity = new ActivityLog();
    const view = render(MyOrdersPanel, { props: { transport: makeTransport(), activity, sessionEpoch: 0 } });
    await screen.findByText('Primed Flow');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await waitFor(() => expect(activity.current?.tone).toBe('busy'));
    await view.rerender({ sessionEpoch: 1 });
    await waitFor(() => expect(activity.current?.tone).not.toBe('busy'));
    expect(activity.current?.label).toBe('Live check stopped: the WFM session changed');
  });

  it('desktop: a live check that returns no quotes does not date the snapshot health as live', async () => {
    installTauri(vi.fn(evidenceInvoke()), undefined);
    const scan = scanOf({ 'primed_flow|': 1, 'ash_prime_blueprint|': 2 });
    render(MyOrdersPanel, { props: { transport: makeTransport(), scan , market: LEDGER_MARKET } });
    await screen.findByText('1 over-quantity');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await screen.findByRole('button', { name: 'Re-check live' });
    const rail = document.querySelector('.orders .rail .exp')?.textContent;
    expect(rail).toMatch(/attention · fixes apply immediately/);
    expect(rail).not.toMatch(/live prices from/);
  });

  it('desktop: Check live asks for each sell listing\'s tier and Reprice matches the lowest other ask', async () => {
    const invoke = vi.fn(async (cmd: string, args: { queries: Array<{ slug: string; rank: number; subtype: string | null }> }) => {
      expect(cmd).toBe('live_top_prices');
      return args.queries.map((q) => ({
        slug: q.slug, rank: q.rank, subtype: q.subtype,
        sells: q.slug === 'primed_flow' ? [15] : [], buys: [],
        low_sell: q.slug === 'primed_flow' ? 15 : null, top_buy: null,
        own_ask: q.slug === 'primed_flow' ? 20 : null, own_bid: null, error: null,
      }));
    });
    installTauri(invoke, undefined);
    const transport = makeTransport();
    render(MyOrdersPanel, { props: { transport } });
    await screen.findByText('Primed Flow');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await waitFor(() => expect(invoke).toHaveBeenCalledTimes(1));
    expect(invoke.mock.calls[0][1].queries).toEqual([
      { slug: 'primed_flow', rank: 0, subtype: null },
      { slug: 'ash_prime_blueprint', rank: 0, subtype: null },
    ]);
    expect(invoke.mock.calls[0][1]).toMatchObject({ requestId: expect.any(Number) });
    await screen.findByText('1 above the market');
    expect(document.querySelector('.orders .rail .exp')?.textContent).toMatch(/attention · fixes apply immediately · live prices from \d/);
    await fireEvent.click(screen.getByRole('button', { name: 'Reprice' }));
    await waitFor(() => expect(transport.updateOrder).toHaveBeenCalledWith('o1', { platinum: 15 }));
  });

  it('states a snapshot drift as a change to your ask, with the snapshot\'s real age', async () => {
    const book = { vol: 20, low_sell: 50, avg: 50, median_now: 50, median_90d: 50 };
    const market = { updated_at: '2026-10-02T12:00:00Z', items: { primed_flow: book, ash_prime_blueprint: { ...book, low_sell: 30, avg: 30, median_now: 30, median_90d: 30 } } } as unknown as Market;
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue([
      { ...ORDERS[0], platinum: 90 },
      { ...ORDERS[1], platinum: 50, quantity: 6, per_trade: 6 },
    ]) });
    render(MyOrdersPanel, { props: { transport, market, marketStaleness: '3 d ago' } });
    const cut = await screen.findByText(/44% cut, snapshot/);
    expect(cut.getAttribute('title')).toBe("Matching the last snapshot's clearing price (50p) cuts your ask by 44% - a starting point, not a quote.");
    // A 50p lot of 6 is 8.33p a unit, not 8.333333333333334p.
    expect(screen.getByText('8.33p →', { exact: false })).toBeTruthy();
    expect(screen.getByText(/last market snapshot \(updated 3 d ago\)/)).toBeTruthy();
  });

  it('reprices a bulk order with a lot total while comparing fractional unit prices', async () => {
    installTauri(vi.fn().mockResolvedValue([{
      slug: 'arcane_energize', rank: 0, subtype: null, sells: [7.2], buys: [],
      low_sell: 7.2, top_buy: null, own_ask: 8, own_bid: null, error: null,
    }]), undefined);
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue([{
      id: 'bulk', platinum: 48, quantity: 12, visible: false, rank: 0,
      name: 'Arcane Energize', slug: 'arcane_energize', item_id: 'arcane_energize', side: 'sell' as const, per_trade: 6, subtype: null,
    }]) });
    render(MyOrdersPanel, { props: { transport } });
    await screen.findByText('Arcane Energize');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    await screen.findByText('1 above the market');
    await fireEvent.click(screen.getByRole('button', { name: 'Reprice' }));
    await waitFor(() => expect(transport.updateOrder).toHaveBeenCalledWith('bulk', { platinum: 44 }));
  });

  // A request the transport managed to send is not a change WFM accepted. The
  // panel used to apply the local edit anyway, so the row showed a quantity the
  // live listing did not have.
  it('leaves the row alone when the remote outcome was not confirmed', async () => {
    const transport = makeTransport({
      updateOrder: vi.fn().mockResolvedValue({ status: 'pending', message: 'not sent yet' }),
    });
    const scan = scanOf({ 'primed_flow|': 1, 'ash_prime_blueprint|': 2 });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan , market: LEDGER_MARKET } });
    await screen.findByText('1 over-quantity');
    await fireEvent.click(screen.getByRole('button', { name: 'Set qty' }));
    await waitFor(() => expect(transport.updateOrder).toHaveBeenCalled());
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
    render(MyOrdersPanel, { props: { transport } });
    await screen.findByText('Primed Flow');
    expect(screen.queryAllByTitle('Click to make visible')).toHaveLength(0);
    await fireEvent.click(screen.getByRole('button', { name: 'All hidden' }));
    await waitFor(() => expect(transport.bulkVisibility).toHaveBeenCalled());
    // Only the confirmed row is hidden; o2 still says ON.
    expect(screen.getAllByTitle('Click to make visible')).toHaveLength(1);
  });

  // A prime set is assembled from parts, so a scan of individual items can
  // never contain the set itself. Its absence from the owned map is therefore
  // absence of evidence, not evidence of absence - and the verdict it used to
  // produce offered a one-click delete of a live listing the user can build.
  const SET_ORDER = [
    { id: 'set1', platinum: 120, visible: true, quantity: 1, rank: null, name: 'Ash Prime Set', slug: 'ash_prime_set', item_id: 'ash_prime_set', side: 'sell' as const, per_trade: null, subtype: null },
  ];
  const SET_MARKET = { catalog: {}, items: { ash_prime_set: { tags: ['prime', 'set', 'warframe'] } }, path_to_info: { '/Lotus/AshPrimeBlueprint': { name: 'Ash Prime Blueprint', slug: 'ash_prime_blueprint', category: 'Warframes' } }, set_to_parts: { ash_prime_set: { parts: [{ slug: 'ash_prime_blueprint', quantity: 1 }] } } };

  it('stays silent about a listed set the scan cannot report, and offers no delete', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(SET_ORDER) });
    // The scan holds a component of the set, never the assembled set.
    const scan = scanOf({ 'ash_prime_blueprint|': 1 });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan, market: SET_MARKET as unknown as Market } });
    // The set appears in the orders table either way; wait for the load to settle.
    await screen.findAllByText('Ash Prime Set');
    expect(screen.queryByText(/not owned/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  it('counts a set the scanned parts complete as owned', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue([{ ...SET_ORDER[0], quantity: 2 }]) });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan: scanOf({ 'ash_prime_blueprint|': 1 }), market: SET_MARKET as unknown as Market } });
    await screen.findByText('1 over-quantity');
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  it('flags a set whose parts the scan did not find', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(SET_ORDER) });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan: scanOf({ 'primed_flow|': 1 }), market: SET_MARKET as unknown as Market } });
    await screen.findByText('1 not owned');
  });

  it('still flags a set the scan holds real evidence about', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue(SET_ORDER) });
    // Present in the map with a real count: the evidence exists, so assess it.
    const scan = scanOf({ 'ash_prime_set|': 0 });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan, market: SET_MARKET as unknown as Market } });
    await screen.findByText('1 not owned');
  });
});

describe('MyOrdersPanel ownership evidence', () => {
  const owned = { 'primed_flow|': 1, 'ash_prime_blueprint|': 0 };
  // Primed Flow is listed with a rank, so it gets no quantity verdict: a
  // listing without one shows that the check ran at all.
  const withBlade = () => makeTransport({ fetchOrders: vi.fn().mockResolvedValue([
    ORDERS[1], { ...ORDERS[0], id: 'o3', name: 'Nikana Prime Blade', slug: 'nikana_prime_blade', rank: null },
  ]) });
  const ownedWithBlade = { ...owned, 'nikana_prime_blade|': 1 };

  it('offers no delete and claims no quantity check from a scan past a day old', async () => {
    ledger({ takenAt: Date.now() - 25 * 3_600_000 });
    render(MyOrdersPanel, { props: { transport: makeTransport(), scan: scanOf(owned), market: LEDGER_MARKET } });
    await screen.findByText('Ash Prime Blueprint');
    expect(screen.queryByText(/not owned/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
    expect(document.querySelector('.orders .rail .exp')?.textContent).not.toMatch(/checked against your last scan/);
  });

  it('stops judging when the scan turns a day old while the panel stays open', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval', 'Date'] });
    try {
      ledger({ takenAt: Date.now() - 24 * 3_600_000 + 30_000 });
      render(MyOrdersPanel, { props: { transport: makeTransport(), scan: scanOf(owned), market: LEDGER_MARKET } });
      await screen.findByText('1 not owned');
      vi.advanceTimersByTime(60_000);
      await tick();
      expect(screen.queryByText(/not owned/)).toBeNull();
      expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('offers no delete after a scan attempt failed', async () => {
    ledger();
    render(MyOrdersPanel, { props: { transport: makeTransport(), scan: scanOf(owned, { failed: true }) , market: LEDGER_MARKET } });
    await screen.findByText('Ash Prime Blueprint');
    expect(screen.queryByText(/not owned/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  it('judges an item a partial scan has no count for as unknown, and one it counted at zero as not owned', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue([
      ORDERS[1],
      { ...ORDERS[0], id: 'o3', name: 'Nikana Prime Blade', slug: 'nikana_prime_blade' },
    ]) });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan: scanOf(owned, { unresolved: 3 }), market: LEDGER_MARKET } });
    await screen.findByText('1 not owned');
    expect(screen.getAllByRole('button', { name: 'Delete' })).toHaveLength(1);
  });

  it('offers no delete for an item traded since the scan', async () => {
    ledger({ traded: [{ slug: 'ash_prime_blueprint', at: Date.now() - 30_000 }] });
    render(MyOrdersPanel, { props: { transport: withBlade(), scan: scanOf(ownedWithBlade), market: LEDGER_MARKET } });
    await screen.findByText('Ash Prime Blueprint');
    await waitFor(() => expect(document.querySelector('.orders .rail .exp')?.textContent).toMatch(/checked against your last scan/));
    expect(screen.queryByText(/not owned/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  it('judges nothing while the trades since the scan cannot be read', async () => {
    ledger('unreadable');
    render(MyOrdersPanel, { props: { transport: makeTransport(), scan: scanOf(owned), market: LEDGER_MARKET } });
    await screen.findByText('Ash Prime Blueprint');
    expect(screen.queryByText(/not owned/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  it('judges nothing once a newer scan exists, until it is loaded', async () => {
    ledger(null);
    render(MyOrdersPanel, { props: { transport: makeTransport(), scan: scanOf(owned), market: LEDGER_MARKET } });
    await screen.findByText('Ash Prime Blueprint');
    expect(screen.queryByText(/not owned/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  it('stops judging when a newer scan lands, and judges again when it is loaded', async () => {
    let evidence: Evidence = {};
    const handlers = new Map<string, (e: { payload: null }) => void>();
    installTauri(vi.fn((cmd: string) => evidenceInvoke(evidence)(cmd)), vi.fn(async (name: string, handler: (e: { payload: null }) => void) => { handlers.set(name, handler); return () => {}; }));
    render(MyOrdersPanel, { props: { transport: makeTransport(), scan: scanOf(owned), market: LEDGER_MARKET } });
    await screen.findByText('1 not owned');
    evidence = null;
    handlers.get('inventory-scanned')?.({ payload: null });
    await waitFor(() => expect(screen.queryByText(/not owned/)).toBeNull());
    evidence = {};
    handlers.get('ledger-changed')?.({ payload: null });
    await screen.findByText('1 not owned');
  });

  it('judges the scan by when the desktop took it, not when the page loaded it', async () => {
    // Walked an hour ago, held, loaded now: the trade between them counts.
    ledger({ takenAt: Date.now() - 3_600_000, traded: [{ slug: 'ash_prime_blueprint', at: Date.now() - 1_800_000 }] });
    render(MyOrdersPanel, { props: { transport: withBlade(), scan: scanOf(ownedWithBlade), market: LEDGER_MARKET } });
    await screen.findByText('Ash Prime Blueprint');
    await waitFor(() => expect(document.querySelector('.orders .rail .exp')?.textContent).toMatch(/checked against your last scan/));
    expect(screen.queryByText(/not owned/)).toBeNull();
  });

  it('never judges an imported backup: it is no scan of this account the desktop holds', async () => {
    ledger();
    render(MyOrdersPanel, { props: { transport: makeTransport(), scan: scanOf(owned, { snapshotId: null }), market: LEDGER_MARKET } });
    await screen.findByText('Ash Prime Blueprint');
    expect(screen.queryByText(/not owned/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  // The scan leaves out rank-0 copies kept in Upgrades, so its count of a mod
  // or arcane can be short: neither a cut nor a delete is offered on it.
  it('gives a listing with a rank no quantity verdict', async () => {
    const transport = makeTransport({ fetchOrders: vi.fn().mockResolvedValue([
      { ...ORDERS[0], id: 'a5', name: 'Arcane Energize', slug: 'arcane_energize', rank: 5, quantity: 4 },
      { ...ORDERS[0], id: 'pf', name: 'Primed Flow', slug: 'primed_flow', rank: 0, quantity: 3 },
      { ...ORDERS[0], id: 'pc', name: 'Primed Chamber', slug: 'primed_chamber', rank: 10 },
    ]) });
    ledger();
    render(MyOrdersPanel, { props: { transport, scan: scanOf({ 'arcane_energize|': 1, 'primed_flow|': 1, 'ash_prime_blueprint|': 3 }), market: LEDGER_MARKET } });
    await screen.findByText('Primed Chamber');
    expect(screen.queryByText(/over-quantity/)).toBeNull();
    expect(screen.queryByText(/not owned/)).toBeNull();
    expect(screen.queryByRole('button', { name: 'Delete' })).toBeNull();
  });

  it('reports the quantities checked once a fresh scan finds nothing wrong', async () => {
    ledger();
    render(MyOrdersPanel, { props: { transport: makeTransport(), scan: scanOf({ 'primed_flow|': 1, 'ash_prime_blueprint|': 3 }) , market: LEDGER_MARKET } });
    await screen.findByText(/checked against your last scan/);
  });
});

describe('MyOrdersPanel after a failed refresh', () => {
  it('keeps the last confirmed rows readable and pauses changes', async () => {
    const fetchOrders = vi.fn().mockResolvedValueOnce(ORDERS).mockRejectedValueOnce(new Error('network down'));
    render(MyOrdersPanel, { props: { transport: makeTransport({ fetchOrders }) } });
    await waitFor(() => expect(screen.getByText('Primed Flow')).toBeTruthy());
    await fireEvent.click(screen.getByRole('button', { name: 'Refresh' }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain("Couldn't refresh orders"));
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
    render(MyOrdersPanel, { props: { transport, healthPrefs } });
    await screen.findByText('Primed Flow');
    await fireEvent.click(screen.getByRole('button', { name: 'Check live' }));
    const cell = await screen.findByText('above your price rule', { exact: false });
    expect(cell.closest('.issue')?.getAttribute('title')).toBe('Your price rule (Lowest ask −1p) puts it at 14p (you: 20p).');
    expect(screen.queryByText('above the lowest other ask', { exact: false })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Reprice' }));
    await waitFor(() => expect(transport.updateOrder).toHaveBeenCalledWith('o1', { platinum: 14 }));
  });
});

// A listing that sells kept copies is fixed by lowering it or by keeping
// fewer, so the row offers the Keep editor beside Set qty, and alone when
// the keep rules leave nothing to lower to.
describe('MyOrdersPanel kept-copies listings', () => {
  const barrel = { ...ORDERS[1], id: 'b', name: 'Barrel', slug: 'barrel', item_id: 'barrel', quantity: 3 };
  const stock = { ...ORDERS[1], id: 's', name: 'Stock', slug: 'stock', item_id: 'stock', quantity: 3 };
  const kept = [{ slug: 'barrel', subtype: null, listed: 3, fits: 0, overlisted: false }, { slug: 'stock', subtype: null, listed: 3, fits: 2, overlisted: false }];
  const mount = (onkeeprules?: () => void) => {
    ledger();
    render(MyOrdersPanel, { props: { transport: makeTransport({ fetchOrders: vi.fn().mockResolvedValue([barrel, stock]) }),
      scan: scanOf({ 'barrel|': 3, 'stock|': 3 }), market: LEDGER_MARKET, kept, onkeeprules } });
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
