import { describe, it, expect, vi, afterEach } from 'vitest';
import { screen, fireEvent, waitFor, cleanup } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import LedgerPanel from './LedgerPanel.svelte';
import { installTauri, ipcAnswer, removeTauri } from '../../dev/testing/test-utils';
import { LEDGER_CHANGED_EVENT, RECORDING_CHANGED_EVENT, TRADE_DETECTED_EVENT } from '../../contracts/events';
import type { LedgerSummary, ListingOutcomes, TradeRow } from '../../contracts/desktop';
import type { LedgerSet } from '../../contracts/generated/web';
import { ledgerSets, ledgerShares, since, totals } from '../../domain/ledger';

afterEach(() => { cleanup(); removeTauri(); vi.restoreAllMocks(); });

const NOW = Math.floor(Date.now() / 1000);
const trades = [
  { id: 2, at: NOW - 60, partner: 'Buyer', kind: 'sale', plat: 45, items: [{ name: 'Primed Flow', qty: 1, direction: 'given' }], log_stamp: null, wfm_closed: true, reading: null },
  { id: 1, at: NOW - 30 * 86400, partner: 'Seller', kind: 'purchase', plat: 20, items: [{ name: 'Ash Prime Blueprint', qty: 2, direction: 'received' }], log_stamp: null, wfm_closed: false, reading: null },
];

/** What `ledger_summary` answers for these rows, all sold in the running week. */
function summaryOf(rows: unknown[], sets: LedgerSet[] = []): LedgerSummary {
  const stored = rows as TradeRow[];
  const counted = stored.filter((row) => row.kind === 'sale' && !row.reading?.hidden);
  const sold = new Map<string, number>();
  for (const share of counted.flatMap((row) => ledgerShares(row, sets))) sold.set(share.name, (sold.get(share.name) ?? 0) + share.plat);
  const all = totals(stored);
  return {
    all_time: all, last_7_days: totals(since(stored, 7, NOW)),
    weeks: [{ start: NOW * 1000, plat: all.platIn, sales: all.sales, partial: true }],
    sold: [...sold].map(([name, plat]) => ({ name, plat, qty: 1, trades: 1 })),
  };
}

type Recording = 'off' | 'recording' | { paused: { ledger: { error: string } } | { log: { error: string } } };

function install(
  status: { path: string | null; auto_close: boolean; recording?: Recording },
  rows = trades,
  sets: LedgerSet[] = [],
) {
  if (status.recording === undefined) status = { ...status, recording: 'recording' };
  const invoke = vi.fn(async (cmd: string) => {
    if (cmd === 'list_trades') return rows;
    if (cmd === 'ledger_summary') return summaryOf(rows, sets);
    if (cmd === 'eelog_status') return status;
    if (cmd === 'set_auto_close') return null;
    throw new Error(`unexpected ${cmd}`);
  });
  installTauri(invoke, undefined);
  return invoke;
}

describe('LedgerPanel', () => {
  it.each(['success', 'failure'])('ignores an older load %s after a recording update', async outcome => {
    let resolve!: (value: typeof trades) => void;
    let reject!: (error: Error) => void;
    const old = new Promise<typeof trades>((yes, no) => { resolve = yes; reject = no; });
    const handlers: Record<string, (event: { payload: unknown }) => void> = {};
    let loads = 0;
    installTauri(vi.fn(async (cmd: string) => {
      if (cmd === 'list_trades') return ++loads === 1 ? old : trades;
      if (cmd === 'ledger_summary') return summaryOf(trades);
      if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: loads > 1, recording: 'recording' };
      throw new Error(`unexpected ${cmd}`);
    }), vi.fn((name, handler) => { handlers[name] = handler; return Promise.resolve(() => {}); }));
    render(LedgerPanel, { props: {} });
    await waitFor(() => expect(loads).toBe(1));
    handlers[RECORDING_CHANGED_EVENT]({ payload: null });
    await screen.findByText('Primed Flow', { selector: 'td' });
    if (outcome === 'success') resolve([]);
    else reject(new Error('Stale ledger failure'));
    await new Promise(done => setTimeout(done, 0));
    expect(screen.getByText('Primed Flow', { selector: 'td' })).toBeTruthy();
    expect((screen.getByRole('checkbox') as HTMLInputElement).checked).toBe(true);
    expect(screen.queryByText(/Stale ledger failure/)).toBeNull();
  });

  it('shows a trade as soon as it is stored, before its follow-up', async () => {
    const handlers: Record<string, (event: { payload: unknown }) => void> = {};
    let rows: typeof trades = [];
    installTauri(vi.fn(async (cmd: string) => {
      if (cmd === 'list_trades') return rows;
      if (cmd === 'ledger_summary') return summaryOf(rows);
      if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: true, recording: 'recording' };
      throw new Error(`unexpected ${cmd}`);
    }), vi.fn((name, handler) => { handlers[name] = handler; return Promise.resolve(() => {}); }));
    render(LedgerPanel, { props: {} });
    await waitFor(() => expect(handlers[LEDGER_CHANGED_EVENT]).toBeDefined());
    rows = trades;
    handlers[LEDGER_CHANGED_EVENT]({ payload: null });
    await screen.findByText('Primed Flow', { selector: 'td' });
    expect(screen.queryByText(/Sold for/)).toBeNull();
  });

  it('shows totals, rows and the listing-updated marker', async () => {
    install({ path: '/x/EE.log', auto_close: true });
    render(LedgerPanel, { props: {} });
    await screen.findByText('+25p');          // all-time net 45 − 20
    expect(screen.getByText('+45p', { selector: 'td' })).toBeTruthy();
    expect(screen.getByText('−20p')).toBeTruthy();
    // A purchase is money spent, not an error: ink with its sign, never red.
    expect(screen.getByText('−20p').classList.contains('bad')).toBe(false);
    expect(screen.getByText('+45p', { selector: 'td' }).classList.contains('good')).toBe(true);
    expect(screen.getByText('listing updated')).toBeTruthy();
    expect(screen.getByText('Ash Prime Blueprint ×2')).toBeTruthy();
  });

  it('counts every stored trade and reaches the oldest, past the newest 500', async () => {
    const stored = Array.from({ length: 612 }, (_, i) => ({ ...trades[0], id: 612 - i, at: NOW - i * 3600, plat: 1, items: [{ name: i === 611 ? 'Oldest Mod' : 'Primed Flow', qty: 1, direction: 'given' }] }));
    installTauri(vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'list_trades') return ipcAnswer(stored.slice(0, (args?.limit as number | null) ?? stored.length));
      if (cmd === 'ledger_summary') return summaryOf(stored);
      if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: true, recording: 'recording' };
      throw new Error(`unexpected ${cmd}`);
    }), undefined);
    render(LedgerPanel, { props: {} });
    expect(await screen.findByText('612 confirmed trades · 612 sold · 0 bought')).toBeTruthy();
    expect(screen.getByText('+612p', { selector: '.v' })).toBeTruthy();
    for (let page = 0; page < 6; page++) await fireEvent.click(screen.getByRole('button', { name: 'Next ›' }));
    expect(screen.getByText('Oldest Mod', { selector: 'td' })).toBeTruthy();
  });

  it('keeps the history and shows unknown totals, not zero, when they fail to add up', async () => {
    let failing = true;
    installTauri(vi.fn(async (cmd: string) => {
      if (cmd === 'list_trades') return trades;
      if (cmd === 'ledger_summary') { if (failing) throw { code: 'internal', message: 'disk I/O error' }; return summaryOf(trades); }
      if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: true, recording: 'recording' };
      throw new Error(`unexpected ${cmd}`);
    }), undefined);
    render(LedgerPanel, { props: {} });
    expect(await screen.findByText('Primed Flow', { selector: 'td' })).toBeTruthy();
    expect(screen.getByText(/Couldn't add up your totals: disk I\/O error/)).toBeTruthy();
    const strip = screen.getByRole('group', { name: 'Ledger summary' });
    expect(strip.textContent).not.toMatch(/\d+p/);
    expect(strip.querySelectorAll('.missing')).toHaveLength(3);
    expect(screen.getByText('2 confirmed trades')).toBeTruthy();
    expect(screen.queryByText('No sales recorded yet.')).toBeNull();
    failing = false;
    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    expect(await screen.findByText('+25p')).toBeTruthy();
    expect(screen.queryByText(/add up your totals/)).toBeNull();
  });

  describe('editing how a trade counts', () => {
    const multi = { id: 5, at: NOW - 60, partner: 'Buyer', kind: 'sale', plat: 90, items: [
      { name: 'Primed Flow', qty: 1, direction: 'given' }, { name: 'Lith C5 Relic', qty: 2, direction: 'given' },
    ], log_stamp: null, wfm_closed: false, reading: null as unknown };
    function editable(row = multi) {
      let current = ipcAnswer(row);
      const invoke = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === 'list_trades') return [current];
        if (cmd === 'ledger_summary') return summaryOf([current]);
        if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: true, recording: 'recording' };
        if (cmd === 'set_trade_reading') { current = { ...current, reading: args?.reading ?? null }; return null; }
        throw new Error(`unexpected ${cmd}`);
      });
      installTauri(invoke, undefined);
      return invoke;
    }

    it('starts from the split by quantity and saves only shares that add up', async () => {
      const invoke = editable();
      render(LedgerPanel, { props: {} });
      await fireEvent.click(await screen.findByRole('button', { name: /Edit how this trade counts/ }));
      const flow = screen.getByLabelText('Plat for Primed Flow') as HTMLInputElement;
      const relic = screen.getByLabelText('Plat for Lith C5 Relic') as HTMLInputElement;
      expect([flow.value, relic.value]).toEqual(['30', '60']);
      await waitFor(() => expect(document.activeElement).toBe(flow));
      await fireEvent.input(flow, { target: { value: '85' } });
      expect(screen.getByText('55p over the trade')).toBeTruthy();
      expect((screen.getByRole('button', { name: 'Save' }) as HTMLButtonElement).disabled).toBe(true);
      await fireEvent.input(relic, { target: { value: '5' } });
      expect(screen.getByText('Adds up to 90p')).toBeTruthy();
      await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() => expect(invoke).toHaveBeenCalledWith('set_trade_reading', { id: 5, reading: { as_parts: false, shares: { 'Primed Flow': 85, 'Lith C5 Relic': 5 }, hidden: false } }));
      expect(await screen.findByText('· edited')).toBeTruthy();
      expect(screen.getByText('85p', { selector: '.sval' })).toBeTruthy();
    });

    it('leaves a trade out of the totals, and Undo edits brings it back', async () => {
      const invoke = editable();
      render(LedgerPanel, { props: {} });
      await screen.findAllByText('+90p', { selector: '.v' });
      await fireEvent.click(await screen.findByRole('button', { name: /Edit how this trade counts/ }));
      await fireEvent.click(screen.getByRole('checkbox', { name: /Leave this trade out/ }));
      await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() => expect(invoke).toHaveBeenCalledWith('set_trade_reading', { id: 5, reading: { as_parts: false, shares: null, hidden: true } }));
      expect(await screen.findByText('· not counted')).toBeTruthy();
      expect(screen.getAllByText('0p', { selector: '.v' }).length).toBeGreaterThan(0);
      await fireEvent.click(screen.getByRole('button', { name: /Edit how this trade counts/ }));
      await fireEvent.click(screen.getByRole('button', { name: 'Undo edits' }));
      await waitFor(() => expect(invoke).toHaveBeenCalledWith('set_trade_reading', { id: 5, reading: null }));
      await screen.findAllByText('+90p', { selector: '.v' });
      expect(screen.queryByText('· not counted')).toBeNull();
    });

    it('saves nothing for an edit that changes nothing, and Escape returns to the button', async () => {
      const invoke = editable();
      render(LedgerPanel, { props: {} });
      const edit = await screen.findByRole('button', { name: /Edit how this trade counts/ });
      await fireEvent.click(edit);
      const flow = screen.getByLabelText('Plat for Primed Flow');
      await fireEvent.keyDown(flow, { key: 'Escape' });
      expect(screen.queryByLabelText('Plat for Primed Flow')).toBeNull();
      await waitFor(() => expect(document.activeElement).toBe(edit));
      await fireEvent.click(edit);
      await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      await waitFor(() => expect(invoke).toHaveBeenCalledWith('set_trade_reading', { id: 5, reading: null }));
    });

    it('shows the error and keeps the form when the save is refused', async () => {
      installTauri(vi.fn(async (cmd: string) => {
        if (cmd === 'list_trades') return [multi];
        if (cmd === 'ledger_summary') return summaryOf([multi]);
        if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: true, recording: 'recording' };
        if (cmd === 'set_trade_reading') throw { code: 'not_found', message: 'That trade is no longer in the ledger.' };
        throw new Error(`unexpected ${cmd}`);
      }), undefined);
      render(LedgerPanel, { props: {} });
      await fireEvent.click(await screen.findByRole('button', { name: /Edit how this trade counts/ }));
      await fireEvent.click(screen.getByRole('checkbox', { name: /Leave this trade out/ }));
      await fireEvent.click(screen.getByRole('button', { name: 'Save' }));
      expect(await screen.findByText(/no longer in the ledger/)).toBeTruthy();
      expect(screen.getByRole('checkbox', { name: /Leave this trade out/ })).toBeTruthy();
    });
  });

  it('shows a set traded as its parts as the set, with the parts it covers', async () => {
    const parts = ['Pyrana Prime Barrel', 'Pyrana Prime Blueprint', 'Pyrana Prime Receiver'];
    const market = {
      catalog: Object.fromEntries(parts.map((name) => [name.toLowerCase(), name.toLowerCase().replaceAll(' ', '_')])),
      set_to_parts: { pyrana_prime_set: { name: 'Pyrana Prime', parts: parts.map((name) => ({ slug: name.toLowerCase().replaceAll(' ', '_'), component_name: name.split(' ').at(-1)!, quantity: 1 })) } },
    };
    install({ path: '/x/EE.log', auto_close: true }, [
      { id: 3, at: NOW - 60, partner: 'Buyer', kind: 'sale', plat: 90, items: parts.map((name) => ({ name, qty: 1, direction: 'given' })), log_stamp: null, wfm_closed: false, reading: null },
    ], ledgerSets(market));
    render(LedgerPanel, { props: { market } });
    const cell = await screen.findByText('Pyrana Prime Set', { selector: 'td' });
    expect(cell.textContent).toBe('Pyrana Prime Set (Barrel, Blueprint, Receiver)');
    expect(screen.getByText('Pyrana Prime Set', { selector: '.sname' })).toBeTruthy();
  });

  describe('when the market snapshot changes', () => {
    const parts = ['Pyrana Prime Barrel', 'Pyrana Prime Blueprint', 'Pyrana Prime Receiver'];
    const slug = (name: string) => name.toLowerCase().replaceAll(' ', '_');
    const without = { catalog: {}, set_to_parts: {} };
    const withSet = {
      catalog: Object.fromEntries(parts.map((name) => [name.toLowerCase(), slug(name)])),
      set_to_parts: { pyrana_prime_set: { name: 'Pyrana Prime', parts: parts.map((name) => ({ slug: slug(name), component_name: name.split(' ').at(-1)!, quantity: 1 })) } },
    };
    const sold = [{ ...trades[0], id: 3, plat: 90, items: parts.map((name) => ({ name, qty: 1, direction: 'given' })) }];

    /** Answers each totals request with the sets it carried, once released. */
    function deferred() {
      const requests: { sets: LedgerSet[]; answer: () => void }[] = [];
      installTauri(vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
        if (cmd === 'list_trades') return ipcAnswer(sold);
        if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: true, recording: 'recording' };
        if (cmd === 'ledger_summary') {
          const sets = args?.sets as LedgerSet[];
          return new Promise((resolve) => requests.push({ sets, answer: () => resolve(summaryOf(sold, sets)) }));
        }
        throw new Error(`unexpected ${cmd}`);
      }), undefined);
      return requests;
    }

    it('regroups top sellers with the history, after one read on mount', async () => {
      const requests = deferred();
      const view = render(LedgerPanel, { props: { market: without } });
      await waitFor(() => expect(requests).toHaveLength(1));
      requests[0]!.answer();
      expect(await screen.findByText('Pyrana Prime Barrel', { selector: '.sname' })).toBeTruthy();
      expect(requests).toHaveLength(1);
      await view.rerender({ market: withSet });
      await waitFor(() => expect(requests).toHaveLength(2));
      expect(requests[1]!.sets.map((set) => set.name)).toEqual(['Pyrana Prime Set']);
      requests[1]!.answer();
      expect(await screen.findByText('Pyrana Prime Set', { selector: '.sname' })).toBeTruthy();
      expect(screen.getByText('Pyrana Prime Set', { selector: 'td' })).toBeTruthy();
      expect(screen.queryByText('Pyrana Prime Barrel', { selector: '.sname' })).toBeNull();
    });

    it.each([['old first', [0, 1]], ['new first', [1, 0]]] as const)('keeps the totals of the newest snapshot, answered %s', async (_, order) => {
      const requests = deferred();
      const view = render(LedgerPanel, { props: { market: without } });
      await waitFor(() => expect(requests).toHaveLength(1));
      await view.rerender({ market: withSet });
      await waitFor(() => expect(requests).toHaveLength(2));
      for (const index of order) {
        requests[index]!.answer();
        await new Promise((done) => setTimeout(done, 0));
        // Totals still on their way are not totals that failed, nor no sales.
        expect(screen.queryByText('Pyrana Prime Barrel', { selector: '.sname' })).toBeNull();
        expect(screen.queryByText('No sales recorded yet.')).toBeNull();
      }
      expect(await screen.findByText('Pyrana Prime Set', { selector: '.sname' })).toBeTruthy();
    });
  });

  it('explains when the game log was not found and disables the toggle', async () => {
    install({ path: null, auto_close: true }, []);
    render(LedgerPanel, { props: {} });
    await screen.findByText(/Game log not found/);
    expect((screen.getByRole('checkbox') as HTMLInputElement).disabled).toBe(true);
    expect(screen.getByText(/No trades recorded yet/)).toBeTruthy();
  });

  it('says recording is paused, and why, when the ledger refused a trade', async () => {
    install({
      path: '/x/EE.log',
      auto_close: true,
      recording: { paused: { ledger: { error: 'database is locked' } } },
    });
    render(LedgerPanel, { props: {} });
    await screen.findByText(/Trade recording paused/);
    // The consequence and the cause both have to be on screen: the user needs to
    // know their trades are missing, and what to do about it.
    expect(screen.getByText(/not in the history below yet/)).toBeTruthy();
    expect(screen.getByText(/database is locked/)).toBeTruthy();
    // Trades going missing is a failure, so the notice is red, not a caution.
    expect(screen.getByText(/database is locked/).closest('.ui-notice')?.getAttribute('data-tone')).toBe('bad');
  });

  it('names the log, not the ledger, when the log itself could not be read', async () => {
    install({
      path: '/x/EE.log',
      auto_close: true,
      recording: { paused: { log: { error: 'the game log could not be read' } } },
    });
    render(LedgerPanel, { props: {} });
    await screen.findByText(/Trade recording paused/);
    expect(screen.getByText(/may not be recorded/)).toBeTruthy();
    expect(screen.queryByText(/not in the history below yet/)).toBeNull();
    expect(screen.getByText(/may not be recorded/).closest('.ui-notice')?.getAttribute('data-tone')).toBe('bad');
  });

  it('shows no pause notice while recording is healthy', async () => {
    install({ path: '/x/EE.log', auto_close: true, recording: 'recording' });
    render(LedgerPanel, { props: {} });
    await screen.findByText('+25p');
    expect(screen.queryByText(/Trade recording paused/)).toBeNull();
  });

  it('the auto-close toggle saves through its own command', async () => {
    const invoke = install({ path: '/x/EE.log', auto_close: true });
    render(LedgerPanel);
    const box = (await screen.findByRole('checkbox')) as HTMLInputElement;
    expect(box.checked).toBe(true);
    await fireEvent.click(box);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('set_auto_close', { enabled: false }));
    await waitFor(() => expect(box.checked).toBe(false));
    expect(invoke).not.toHaveBeenCalledWith('set_setting', expect.anything());
  });
});

describe('LedgerPanel listing outcomes', () => {
  const none = { listings: 0, quantity_listed: 0, quantity_sold: 0, within_day: { eligible: 0, sold: 0 }, within_week: { eligible: 0, sold: 0 }, median_hours_to_first_sale: null, price_ratio: null, priced_quantity: 0 };
  const sample: ListingOutcomes = {
    enabled: true, window_days: 30,
    session: { listings: 4, quantity_listed: 10, quantity_sold: 6, within_day: { eligible: 4, sold: 2 }, within_week: { eligible: 3, sold: 3 }, median_hours_to_first_sale: 5.2, price_ratio: 0.95, priced_quantity: 5 },
    manual: none,
  };

  function installOutcomes(initial: ListingOutcomes | Error) {
    let current = initial;
    const invoke = vi.fn(async (cmd: string, args?: Record<string, unknown>) => {
      if (cmd === 'list_trades') return trades;
      if (cmd === 'ledger_summary') return summaryOf(trades);
      if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: true, recording: 'recording' };
      if (cmd === 'listing_outcomes') { if (current instanceof Error) throw current; return current; }
      if (cmd === 'set_listing_outcomes') { current = { ...(current as ListingOutcomes), enabled: Boolean(args?.enabled), session: none, manual: none }; return null; }
      throw new Error(`unexpected ${cmd}`);
    });
    installTauri(invoke, undefined);
    return invoke;
  }

  it('shows listing outcomes open, as meters, omitting a group with none', async () => {
    installOutcomes(sample);
    render(LedgerPanel, { props: {} });
    const block = await screen.findByTestId('listing-outcomes');
    expect((block as HTMLDetailsElement).open).toBe(true);
    expect(screen.getByRole('meter', { name: 'Copies sold' }).getAttribute('aria-valuetext')).toBe('6 of 10');
    expect(screen.getByRole('meter', { name: 'Sold in a week' }).getAttribute('aria-valuetext')).toBe('3 of 3');
    expect(block.textContent).toContain('4 listings in 30 days · 3 of 3 sold within a week');
    expect(screen.getByText('Trade Session')).toBeTruthy();
    expect(screen.queryByText('Other listings')).toBeNull();
    expect(screen.getByText('6 of 10')).toBeTruthy();
    expect(screen.getByText('5 h')).toBeTruthy();
    expect(screen.getByText('95%')).toBeTruthy();
  });

  it('turning the record off saves it and shows it as off', async () => {
    const invoke = installOutcomes(sample);
    render(LedgerPanel, { props: {} });
    const box = (await screen.findByLabelText(/Keep a record of listings/)) as HTMLInputElement;
    expect(box.checked).toBe(true);
    await fireEvent.click(box);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith('set_listing_outcomes', { enabled: false }));
    await waitFor(() => expect(screen.getByTestId('listing-outcomes').textContent).toContain('· off'));
    expect(screen.queryByText('Trade Session')).toBeNull();
  });

  it('a failed outcome read leaves the ledger working and shows no block', async () => {
    installOutcomes(new Error('no such table'));
    render(LedgerPanel, { props: {} });
    await screen.findByText('+25p');
    expect(screen.queryByTestId('listing-outcomes')).toBeNull();
    expect(screen.queryByText(/no such table/)).toBeNull();
  });
});

it.each(['manual', 'destroy'])('cancels a ledger toast timer on %s dismissal', async dismissal => {
  const handlers: Record<string, (event: { payload: unknown }) => void> = {};
  installTauri(vi.fn(async (cmd: string) => {
    if (cmd === 'list_trades') return trades;
    if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: true, recording: 'recording' };
    throw new Error(`unexpected ${cmd}`);
  }), vi.fn((name, handler) => { handlers[name] = handler; return Promise.resolve(() => {}); }));
  const view = render(LedgerPanel, { props: {} });
  await waitFor(() => expect(handlers[TRADE_DETECTED_EVENT]).toBeDefined());
  const scheduled = vi.spyOn(window, 'setTimeout');
  const cancelled = vi.spyOn(window, 'clearTimeout');
  handlers[TRADE_DETECTED_EVENT]({ payload: { id: 3, trade: trades[0], adjusted: [] } });
  await screen.findByText(/Sold for 45p:/);
  const index = scheduled.mock.calls.findIndex(call => call[1] === 5000);
  expect(index).toBeGreaterThanOrEqual(0);
  const timer = scheduled.mock.results[index].value;
  if (dismissal === 'manual') await fireEvent.click(screen.getByRole('button', { name: 'Dismiss' }));
  else view.unmount();
  expect(cancelled).toHaveBeenCalledWith(timer);
});

// Loading is not empty, and a failed load offers Try again beside it.
// The panel's toast stack keeps its live regions in the page, empty until a toast arrives.
const notice = (role: 'status' | 'alert') => screen.queryAllByRole(role).filter((el) => !el.closest('.toast-stack'));
it('holds its place while loading, and retries a failed load from the notice', async () => {
  let answer!: (value: typeof trades) => void;
  let loads = 0;
  installTauri(vi.fn(async (cmd: string) => {
    if (cmd === 'eelog_status') return { path: '/x/EE.log', auto_close: true, recording: 'recording' };
    if (cmd === 'listing_outcomes') return null;
    if (cmd !== 'list_trades') throw new Error(`unexpected ${cmd}`);
    loads += 1;
    if (loads === 1) return new Promise<typeof trades>((yes) => { answer = yes; });
    if (loads === 2) throw new Error('Ledger offline');
    return trades;
  }), undefined);
  const view = render(LedgerPanel, { props: {} });
  await waitFor(() => expect(loads).toBe(1));
  expect(notice('status').map((el) => el.textContent).join()).toContain('Loading your trades');
  expect(screen.queryByText(/No trades recorded yet/)).toBeNull();
  expect(screen.queryByText(/confirmed trade/)).toBeNull();
  answer([]);
  await screen.findByText(/No trades recorded yet/);
  view.unmount();
  render(LedgerPanel, { props: {} });
  await waitFor(() => expect(notice('alert').map((el) => el.textContent).join()).toContain('Ledger offline'));
  expect(screen.queryByText(/confirmed trade/)).toBeNull();
  await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
  await screen.findByText('Primed Flow', { selector: 'td' });
  expect(screen.getByText(/2 confirmed trades/)).toBeTruthy();
});
