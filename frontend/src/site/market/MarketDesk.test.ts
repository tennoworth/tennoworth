import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, screen, within } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import MarketDesk from './MarketDesk.svelte';
import { answerText, currentBoard, deskRow, partsSale } from './desk';
import { boardRows, buildBrowseIndex } from '../../domain/market-browse';
import type { Market } from '../../contracts/data';

const item = (now: number, usual: number, extra = {}) => ({ avg: now, low_sell: now, top_buy: now - 2, vol: 150, ratio: 1, median_now: now, median_90d: usual, donch_bot_90d: 10, donch_top_90d: 90, medians_7d: [usual, now], ...extra });
const market = {
  updated_at: '2026-08-16T12:00:00Z', platform: 'pc', item_count: 6, catalog_count: 6,
  catalog: { 'ash prime set': 'ash_prime_set', 'ash prime systems': 'ash_prime_systems', 'ash prime chassis': 'ash_prime_chassis', 'primed flow': 'primed_flow', 'quiet thing': 'quiet_thing', 'bo prime set': 'bo_prime_set' },
  items: {
    ash_prime_set: item(60, 50), ash_prime_systems: item(20, 20), ash_prime_chassis: item(15, 15),
    primed_flow: item(20, 30, { ranked: { rank: 5, vol: 9, median_now: 80, avg: 81 } }), bo_prime_set: item(30, 20),
    quiet_thing: item(99, 40, { vol: 0, avg: 0 }),
  },
  set_to_parts: { ash_prime_set: { name: 'Ash Prime Set', parts: [{ slug: 'ash_prime_systems', component_name: 'Systems', quantity: 2 }, { slug: 'ash_prime_chassis', component_name: 'Chassis', quantity: 1 }] } },
  sell_board: {
    answers: { ash_prime_set: { act: 'sell_now', basis: 'price' }, primed_flow: { act: 'wait', basis: 'calendar', cause: { kind: 'vault_soon', days: 20 } } },
    sell_now: ['ash_prime_set', 'gone_item'], wait: ['primed_flow'],
  },
} as unknown as Market;
const { sell_board: _, ...older } = market;
const NOW = Date.parse('2026-08-16T18:00:00Z');
const mount = (m: Market = market, loadHistory = vi.fn().mockResolvedValue(null), now = NOW) => {
  const view = render(MarketDesk, { props: { market: m, index: buildBrowseIndex(m), now, loadHistory } });
  return { ...view, loadHistory };
};
const row = (slug: string) => deskRow(market, boardRows(market, buildBrowseIndex(market), [slug])[0]!);
const story = () => within(screen.getByRole('region', { name: 'Price story' }));
const input = () => screen.getByLabelText('Search items') as HTMLInputElement;
const phone = (narrow: boolean) => vi.stubGlobal('matchMedia', (query: string) => ({ matches: narrow && query.includes('max-width'), media: query, addEventListener() {}, removeEventListener() {} }));

beforeEach(() => phone(false));
afterEach(() => { cleanup(); vi.unstubAllGlobals(); vi.useRealTimers(); vi.restoreAllMocks(); window.history.replaceState(null, '', '/'); });

describe('the desk', () => {
  it('opens on Sell now with the first item\'s story and the app\'s answer', () => {
    mount();
    expect(screen.getByRole('tab', { name: 'Sell now' }).getAttribute('aria-selected')).toBe('true');
    expect(screen.getAllByRole('row')).toHaveLength(2);
    expect(story().getByRole('heading', { name: 'Ash Prime Set' })).toBeTruthy();
    expect(story().getByText('Sell now.')).toBeTruthy();
    expect(story().getByText(/over 3 sales, 5p less than the set/)).toBeTruthy();
  });

  it('hides the advice, rather than guessing it, on a snapshot without the board', () => {
    mount(older as Market);
    expect(screen.queryByRole('tab', { name: 'Sell now' })).toBeNull();
    expect(screen.getByRole('tab', { name: 'Rising' }).getAttribute('aria-selected')).toBe('true');
    expect(screen.queryByText(/Sell now|strong call|Better to wait/)).toBeNull();
  });

  it('dates stale advice beside it, and withdraws it after a week', () => {
    const { unmount } = mount(market, undefined, NOW + 3 * 86_400_000);
    expect(story().getByText(/From prices 3 d ago/)).toBeTruthy();
    unmount();
    mount(market, undefined, NOW + 8 * 86_400_000);
    expect(screen.queryByRole('tab', { name: 'Sell now' })).toBeNull();
    expect(screen.queryByText(/Sell now|strong call/)).toBeNull();
  });

  it('says an unranked price is one, with the full-rank price beside it', async () => {
    mount();
    expect(screen.queryByText('unranked')).toBeNull();
    await fireEvent.click(screen.getByRole('tab', { name: 'Better to wait' }));
    expect(screen.getByText('unranked')).toBeTruthy();
    expect(story().getByText(/for an unranked copy. At rank 5/).textContent).toContain('80p');
  });

  it('opens the story of the row the arrow keys reach', async () => {
    mount();
    await fireEvent.input(input(), { target: { value: 'ash prime' } });
    const picks = screen.getAllByRole('button', { name: /^Ash Prime/ });
    picks[0]!.focus();
    await fireEvent.keyDown(picks[0]!, { key: 'ArrowDown' });
    expect(document.activeElement).toBe(picks[1]);
    expect(story().getByRole('heading').textContent).toBe(picks[1]!.textContent);
  });

  it('opens and closes the story under its row on a phone', async () => {
    phone(true);
    mount();
    const pick = screen.getByRole('button', { name: 'Ash Prime Set' });
    expect(pick.getAttribute('aria-expanded')).toBe('false');
    expect(screen.queryByText('Sell now.')).toBeNull();
    await fireEvent.click(pick);
    expect(pick.closest('tr')!.nextElementSibling!.textContent).toContain('Sell now.');
    await fireEvent.click(pick);
    expect(screen.queryByText('Sell now.')).toBeNull();
  });

  it('downloads the year only when asked, once, and says when it is missing', async () => {
    const { loadHistory } = mount();
    expect(loadHistory).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: '1 year' }));
    expect(await screen.findByText('The year of prices is unavailable right now.')).toBeTruthy();
    expect(loadHistory).toHaveBeenCalledTimes(1);
  });
});

describe('the desk search', () => {
  it('opens on the query in the URL', () => {
    window.history.replaceState(null, '', '/?q=primed');
    mount();
    expect(input().value).toBe('primed');
    expect(screen.getByText('Item · 1 match')).toBeTruthy();
  });

  it('replaces the current entry once typing settles, keeping other params and the hash', async () => {
    vi.useFakeTimers();
    window.history.replaceState(null, '', '/?ref=x#faq');
    const replace = vi.spyOn(window.history, 'replaceState');
    mount();
    for (const value of ['b', 'bo', 'bo prime']) await fireEvent.input(input(), { target: { value } });
    expect(replace).not.toHaveBeenCalled();
    vi.advanceTimersByTime(250);
    expect(replace).toHaveBeenCalledTimes(1);
    expect(`${location.pathname}${location.search}${location.hash}`).toBe('/?ref=x&q=bo+prime#faq');
  });

  it('writes a pending query on blur, and a list choice clears it', async () => {
    vi.useFakeTimers();
    mount();
    await fireEvent.input(input(), { target: { value: 'flow' } });
    await fireEvent.blur(input());
    expect(location.search).toBe('?q=flow');
    await fireEvent.click(screen.getByRole('tab', { name: 'Better to wait' }));
    expect(location.search).toBe('');
    expect(story().getByText(/may be vaulted in about 20 days/)).toBeTruthy();
  });

  it('says when nothing matches', async () => {
    mount();
    await fireEvent.input(input(), { target: { value: 'zzz' } });
    expect(screen.getByText(/No tradeable item matches “zzz”/)).toBeTruthy();
  });
});

describe('the figures', () => {
  it('values an untraded item as the app does, without a change against its median', () => {
    expect(row('quiet_thing')).toMatchObject({ price: 60, latest: null, deltaPct: null });
    expect(row('ash_prime_set')).toMatchObject({ price: 60, latest: 60 });
  });

  it('values one odd sale as the app does, shows no move from it, and says the item is slow to sell', async () => {
    const m = { ...market, items: { ...market.items, quiet_thing: item(1950, 110, { low_sell: 300, vol: 1 }) } } as unknown as Market;
    expect(deskRow(m, boardRows(m, buildBrowseIndex(m), ['quiet_thing'])[0]!)).toMatchObject({ price: 165, latest: 1950, deltaPct: null });
    mount(m);
    await fireEvent.input(input(), { target: { value: 'quiet' } });
    expect(story().getByText('165p')).toBeTruthy();
    expect(story().getByText(/^Slow to sell: 1 sale/)).toBeTruthy();
  });

  it('gives the odds a dip has, and none it does not', () => {
    const wait = { act: 'wait', basis: 'price' } as const;
    expect(answerText(wait, row('ash_prime_set')).why).toContain('About half');
    expect(answerText(wait, { ...row('ash_prime_set'), median90: 110 }).why).toContain('coin flip');
  });

  it('never states an old full-rank trade as today\'s price, and tags a mod without one', () => {
    const at = (extra: object) => { const m = { ...market, items: { ...market.items, primed_flow: item(20, 30, extra) } } as unknown as Market; return deskRow(m, boardRows(m, buildBrowseIndex(m), ['primed_flow'])[0]!).maxed; };
    expect(at({ ranked: { rank: 5, vol: 0, median_now: 115, median_90d: 28 } })).toEqual({ rank: 5, price: 28 });
    expect(at({ max_rank: 10 })).toEqual({ rank: 10, price: null });
  });

  it('drops a Resurgence order at the rotation\'s own hour', () => {
    const m = { ...market, calendar: { resurgence_current: { from: '2026-07-20T18:00:00Z', to: '2026-08-16T19:20:00Z', frames: [] } }, sell_board: { answers: { ash_prime_set: { act: 'sell_now', basis: 'calendar', cause: { kind: 'reprint', until: '2026-08-16' } } }, sell_now: ['ash_prime_set'], wait: [] } } as unknown as Market;
    expect(currentBoard(m, Date.parse('2026-08-16T19:19:00Z'))?.sell_now).toHaveLength(1);
    expect(currentBoard(m, Date.parse('2026-08-16T19:20:00Z'))?.sell_now).toHaveLength(0);
  });

  it('drops a Resurgence order the day after the rotation ends', () => {
    const m = { ...market, sell_board: { answers: { ash_prime_set: { act: 'sell_now', basis: 'calendar', cause: { kind: 'reprint', until: '2026-08-16' } } }, sell_now: ['ash_prime_set'], wait: [] } } as Market;
    expect(currentBoard(m, NOW)?.sell_now).toEqual(['ash_prime_set']);
    expect(currentBoard(m, NOW + 86_400_000)).toEqual({ answers: {}, sell_now: [], wait: [] });
  });

  it('gives no parts total when a part has no price', () => {
    expect(partsSale(market, row('ash_prime_set'))).toMatchObject({ total: 55, sales: 3 });
    const { ash_prime_chassis: _gone, ...items } = market.items;
    expect(partsSale({ ...market, items } as Market, row('ash_prime_set'))).toBeNull();
  });

  it('words an order, a reason without an order, and nothing to say differently', () => {
    const set = row('ash_prime_set');
    expect(answerText({ act: 'sell_now', basis: 'calendar', cause: { kind: 'unvaulted', date: '2026-08-01', days: 15 } }, set)).toMatchObject({ act: 'sell', why: expect.stringContaining('15 days ago') });
    expect(answerText({ act: null, basis: 'calendar', cause: { kind: 'reprint', until: '2027-01-07' } }, set)).toMatchObject({ act: null, why: expect.stringContaining('7 January') });
    expect(answerText({ act: null, basis: 'price' }, set).why).toContain('falling');
    expect(answerText(undefined, set).head).toBe('No strong call.');
  });
});
