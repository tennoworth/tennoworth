import { afterEach, expect, it, vi } from 'vitest';
import { tick } from 'svelte';
import { cleanup, fireEvent, screen } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import GamingSell from './GamingSell.svelte';
import type { SellRow } from '../../contracts/selling';
import type { ItemResult, Market } from '../../contracts/data';
import type { OwnOrder } from '../../contracts/generated/desktop';
import { reactiveBox } from '../../dev/testing/controller-test-root.svelte';
import { HiddenListings } from '../orders/hidden-listings.svelte';
import type { Judged } from '../orders/controller.svelte';

afterEach(cleanup);

const row: SellRow = {
  key: 'k1', slug: 'cheap_mod', subtype: null, name: 'Cheap Mod',
  owned: 3, sellable: 2, leveled: 0, type: 'RawUpgrades', kept_lvl: null,
  ducats: null, plat_per_100d: null, avg_price: 3, low_sell: 3, low5_avg: 3, clearing_price: 3,
  top_buy: 2, volume_48h: 40, ratio: 1.4, potential_plat: 6, raw_value: 6,
  sell_score: 45, patience: false, timing: 'peak', medians_7d: [3, 3, 3],
  median_90d: 3, delta_90d_pct: 12, tags: ['peak'], is_augment: false,
  vault_status: 'available',
};

const props = {
  results: [row], market: { items: {} } as unknown as Market, priceRule: { basis: 'lowest-ask' as const, offset: 0 }, bulkSlugs: null,
  ready: true, pending: false, hasInventory: true, canList: true, blockReason: null as string | null, actionLabel: null, tradeAllowance: null, adviceError: null as string | null, adviceRetrying: false, historyNote: null as 'loading' | 'missing' | null, calculationError: null as string | null, marketLoadError: null as string | null, marketReloading: false, onreloadmarket: vi.fn(),
  onlist: vi.fn(), oncheck: vi.fn(), onretry: vi.fn(),
};

// The review lists at the platinum floor after the player's rule, not at the
// rounded clearing price: 3p clearing, 5p listed.
it('shows what each pick is worth and, apart from it, the price its listing starts at', () => {
  render(GamingSell, { props: {
    results: [row], market: { items: {} } as unknown as Market, priceRule: { basis: 'lowest-ask', offset: 0 }, bulkSlugs: null,
    ready: true, pending: false, hasInventory: true, canList: true, blockReason: null, actionLabel: null, tradeAllowance: null, adviceError: null, adviceRetrying: false, historyNote: null as 'loading' | 'missing' | null, calculationError: null, marketLoadError: null, marketReloading: false, onreloadmarket: vi.fn(),
    onlist: vi.fn(), oncheck: vi.fn(), onretry: vi.fn(),
  } });
  expect(screen.getByText('×2 · lists at 5p each')).toBeTruthy();
  expect(screen.getByRole('button', { name: /Cheap Mod/ }).textContent).toContain('6p');
  expect(screen.getByText(/1 pick · 6p/)).toBeTruthy();
});

// A pick's listing replaces its live order, so it is priced for the copies
// the review sends: 1 free + 2 listed go in a 101p lot of 3 at a 33.4p
// target, 33p a copy, where the free copy alone would quote 34p.
it('quotes a pick with listed copies at the price its review starts at', () => {
  const arcane = { ...row, slug: 'arcane', name: 'Arcane', sellable: 1, owned: 3, clearing_price: 30 };
  const market = { items: { arcane: { price_basis: 'unit', median_90d: 33.4, vol: 40 } } } as unknown as Market;
  render(GamingSell, { props: { ...props, results: [arcane], market, priceRule: { basis: 'median-90d' as const, offset: 0 }, bulkSlugs: new Set(['arcane']), liveListed: () => 2 } });
  expect(screen.getByText('×1 · lists at 33p each')).toBeTruthy();
});

// One Akjagara Prime set and five more Links: the set keeps its own.
it('quotes only the copies beyond a set that sells better whole', () => {
  render(GamingSell, { props: { ...props, results: [{ ...row, sellable: 6, owned: 6, potential_plat: 18, breaks_set: 1 }] } });
  expect(screen.getByText('×5 · lists at 5p each')).toBeTruthy();
  expect(screen.getByRole('button', { name: /Cheap Mod/ }).textContent).toContain('15p');
  expect(screen.getByText(/1 pick · 15p/)).toBeTruthy();
});

// Two rows of one item differ by its rank, size or version alone, and have
// different prices; #848 lists weapon parts as the version the player holds.
it.each([
  [{ rank: 0 }, { rank: 5 }, 'rank 0', 'rank 5'],
  [{ variant: 'small' }, { variant: 'large' }, 'small', 'large'],
  [{ variant: 'blueprint' }, { variant: 'crafted' }, 'blueprint', 'crafted'],
])('names two rows of one item apart: %o and %o', (first, second, one, two) => {
  const results = [{ ...row, ...first }, { ...row, ...second, key: 'k2', low_sell: 60, clearing_price: 60 }];
  render(GamingSell, { props: { ...props, results } });
  for (const tier of [one, two]) {
    const pick = screen.getByRole('button', { name: `List Cheap Mod · ${tier} on WFM` });
    expect(pick.querySelector('.gm-name')!.textContent).toBe(`Cheap Mod · ${tier}`);
    // The picture viewer opens the item, whichever row it was opened from.
    expect(pick.dataset.itemName).toBe('Cheap Mod');
  }
});

// Without the advisor, picks include rows it would hold; the pad layout says
// so with Retry, as the desktop layout does.
it('says when the prime calendar advice failed and retries it', async () => {
  const onretry = vi.fn();
  render(GamingSell, { props: { ...props, adviceError: 'history unavailable', onretry } });
  expect(screen.getByRole('status').textContent).toContain('Prime calendar advice unavailable: history unavailable');
  await fireEvent.click(screen.getByRole('button', { name: 'Retry calculations' }));
  expect(onretry).toHaveBeenCalledOnce();
});

it('says above the picks that the prices are old, unless none loaded at all', async () => {
  const { rerender } = render(GamingSell, { props: { ...props, marketFreshness: 'aging', marketStaleness: '20 h ago' } });
  expect(screen.queryByText(/Prices may be outdated/)).toBeNull();
  await rerender({ ...props, marketFreshness: 'stale', marketStaleness: '9 d ago' });
  const notice = screen.getByText(/Prices may be outdated - this market snapshot was updated 9 d ago/);
  expect(notice.compareDocumentPosition(screen.getByRole('button', { name: /Cheap Mod/ })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  await rerender({ ...props, marketFreshness: 'stale', marketStaleness: null });
  expect(screen.getByText(/updated at an unknown time/)).toBeTruthy();
  await rerender({ ...props, marketFreshness: 'stale', marketLoadError: 'offline' });
  expect(screen.queryByText(/Prices may be outdated/)).toBeNull();
});

// With the Sell / Wait preset the advice failure is the calculation's own
// error: there are no picks to warn about, and "Working out what sells" would
// never end. The error takes its place, with Retry.
it('shows a failed calculation instead of a wait that never ends', async () => {
  const onretry = vi.fn();
  render(GamingSell, { props: { ...props, ready: false, adviceError: null, calculationError: 'history unavailable', onretry } });
  expect(screen.queryByText('Working out what sells…')).toBeNull();
  expect(screen.queryByText(/Hold\/sell advice unavailable/)).toBeNull();
  expect(screen.getByRole('alert').textContent).toContain('Sale calculations unavailable: history unavailable');
  await fireEvent.click(screen.getByRole('button', { name: 'Retry calculations' }));
  expect(onretry).toHaveBeenCalledOnce();
});

// With every quantity unknown nothing is being worked out: the block notice
// and its button are the whole pane, not over a wait that never ends.
it('leaves only the block notice when quantities are unknown and nothing is pending', async () => {
  const { rerender } = render(GamingSell, { props: { ...props, ready: false, pending: true } });
  expect(screen.getByText('Working out what sells…')).toBeTruthy();
  await rerender({ ...props, ready: false, pending: false, canList: false, blockReason: 'Check your listings first.', actionLabel: 'Check listings' });
  expect(screen.queryByText('Working out what sells…')).toBeNull();
  expect(screen.getByText('Check your listings first.')).toBeTruthy();
  expect(screen.getByRole('button', { name: /Check listings/ })).toBeTruthy();
});

// The section's first focus goes to the top pick (focusSectionDefault); after
// that the player's focus is theirs. A second A on Retry after a retry that
// failed again must retry, not open the pick the notice warns about.
it('leaves the focus on Retry when a retry fails again and the picks return', async () => {
  const onretry = vi.fn();
  const { rerender } = render(GamingSell, { props: { ...props, adviceError: 'history unavailable', onretry } });
  const retry = () => screen.getByRole('button', { name: 'Retry calculations' });
  retry().focus();
  await fireEvent.click(retry());
  expect(onretry).toHaveBeenCalledOnce();
  await rerender({ ...props, ready: false, adviceError: 'history unavailable', onretry });
  retry().focus();
  await rerender({ ...props, ready: true, adviceError: 'history unavailable', onretry });
  await tick();
  expect(document.activeElement).toBe(retry());
});

// Retry while its own retry runs: a second press would bump the calculation
// epoch and restart the run in flight. Retry says it is retrying, ignores the
// press and keeps the focus (aria-disabled, not disabled).
it('ignores Retry while the advice is being retried, and keeps the focus on it', async () => {
  const onretry = vi.fn();
  render(GamingSell, { props: { ...props, adviceError: 'history unavailable', adviceRetrying: true, onretry } });
  const retry = screen.getByRole('button', { name: 'Retrying…' });
  retry.focus();
  await fireEvent.click(retry);
  expect(onretry).not.toHaveBeenCalled();
  expect(retry.getAttribute('aria-disabled')).toBe('true');
  expect(document.activeElement).toBe(retry);
});

it('ignores the failed calculation\'s Retry while the calculation runs again', async () => {
  const onretry = vi.fn();
  render(GamingSell, { props: { ...props, ready: false, pending: true, calculationError: 'history unavailable', onretry } });
  await fireEvent.click(screen.getByRole('button', { name: 'Retrying…' }));
  expect(onretry).not.toHaveBeenCalled();
});

// Without the market snapshot nothing can be worked out; the pane names the
// failure, as the desktop layout does.
it('says why when the market snapshot did not load', () => {
  render(GamingSell, { props: { ...props, ready: false, pending: false, marketLoadError: 'Market data unavailable' } });
  expect(screen.getByRole('alert').textContent).toContain('Market data unavailable');
  expect(screen.queryByText('Working out what sells…')).toBeNull();
  expect(screen.queryByRole('button', { name: /Retry/ })).toBeNull();
});

it('reloads the market from its notice, and ignores a press while the reload runs', async () => {
  const onreloadmarket = vi.fn();
  const { rerender } = render(GamingSell, { props: { ...props, ready: false, marketLoadError: 'Market data unavailable', onreloadmarket } });
  await fireEvent.click(screen.getByRole('button', { name: 'Reload market' }));
  expect(onreloadmarket).toHaveBeenCalledOnce();
  await rerender({ ...props, ready: false, marketLoadError: 'Market data unavailable', marketReloading: true, onreloadmarket });
  const busy = screen.getByRole('button', { name: 'Reloading…' });
  expect(busy.getAttribute('aria-disabled')).toBe('true');
  await fireEvent.click(busy);
  expect(onreloadmarket).toHaveBeenCalledOnce();
});

// The picks reorder when the history lands, so the layout says what they rest
// on, as the desktop layout does.
it.each([['loading', /still loading/], ['missing', /unavailable/]] as const)('says the price history is %s', (historyNote, text) => {
  render(GamingSell, { props: { ...props, historyNote } });
  expect(screen.getByText(/^Price history is/).textContent).toMatch(text);
});

// No picks has four causes, and only one of them is about what is owned.
it('says why there are no picks and offers what the pad can do about it', async () => {
  const ondefaultview = vi.fn(), onkeep = vi.fn();
  const empty = { ...props, results: [], ondefaultview, onkeep };
  const { rerender } = render(GamingSell, { props: { ...empty, noPicks: 'view' as const } });
  expect(screen.getByText('No picks in this view.')).toBeTruthy();
  const back = screen.getByRole('button', { name: 'Back to Default' });
  expect(back.hasAttribute('data-pad-default')).toBe(true);
  await fireEvent.click(back);
  expect(ondefaultview).toHaveBeenCalledOnce();
  await rerender({ ...empty, noPicks: 'min-owned' });
  expect(screen.getByText(/puts Min owned back to 1/)).toBeTruthy();
  await rerender({ ...empty, noPicks: 'held' });
  expect(screen.getByText('Nothing worth listing is free to sell.')).toBeTruthy();
  await fireEvent.click(screen.getByRole('button', { name: 'Change what I keep' }));
  expect(onkeep).toHaveBeenCalledOnce();
  // The notice above carries the check, so this one only explains.
  await rerender({ ...empty, noPicks: 'unknown' });
  expect(screen.getByText('Picks wait for your quantities.')).toBeTruthy();
  expect(screen.queryByRole('button')).toBeNull();
  await rerender({ ...empty, noPicks: 'none' });
  expect(screen.queryByText('Picks wait for your quantities.')).toBeNull();
  expect(screen.queryByRole('button')).toBeNull();
});

// The line goes with its last listing, and the pick it stood above is what the
// player came for. A player who moved on meanwhile keeps the cursor.
it('gives the cursor to the first pick when the hidden listings line goes', async () => {
  const order = { id: 'o1', slug: 'hidden_mod', name: 'Hidden Mod', quantity: 1, platinum: 5 };
  const line = (waiting: unknown[]) => ({ waiting, line: waiting, showable: true, busy: false, problem: null, makeVisible: async () => {}, keep: () => {} }) as never;
  const rows = [row, { ...row, key: 'k2', slug: 'other_mod', name: 'Other Mod' }];
  const view = render(GamingSell, { props: { ...props, results: rows, hidden: line([order]) } });
  const picks = () => [...view.container.querySelectorAll<HTMLElement>('.gm-row')];
  for (const canList of [true, false]) for (const name of ['Make visible', 'Keep hidden']) {
    await view.rerender({ canList, hidden: line([order]) });
    screen.getByRole('button', { name }).focus();
    await view.rerender({ hidden: line([]) });
    await tick();
    expect(document.activeElement, name).toBe(picks()[0]);
  }
  await view.rerender({ hidden: line([order]) });
  picks()[1]!.focus();
  await view.rerender({ hidden: line([]) });
  await tick();
  expect(document.activeElement).toBe(picks()[1]);
});

// Back to Default is the next step with no picks; Retry above it is not.
it('gives the cursor to Back to Default when the hidden listings line goes and there are no picks', async () => {
  const order = { id: 'o1', slug: 'hidden_mod', name: 'Hidden Mod', quantity: 1, platinum: 5 };
  const line = (waiting: unknown[]) => ({ waiting, line: waiting, showable: true, busy: false, problem: null, makeVisible: async () => {}, keep: () => {} }) as never;
  const view = render(GamingSell, { props: { ...props, results: [], noPicks: 'view' as const, ondefaultview: vi.fn(), adviceError: 'offline', hidden: line([order]) } });
  expect(screen.getByRole('button', { name: /^Retry/ })).toBeTruthy();
  screen.getByRole('button', { name: 'Keep hidden' }).focus();
  await view.rerender({ hidden: line([]) });
  await tick();
  expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Back to Default' }));
});

// Make visible reads the orders again, and a changed listing waits for its
// verdict in between: the line is still at work, so it stays.
it('keeps the hidden listings line and its cursor while Make visible is busy', async () => {
  const order = (quantity: number): OwnOrder => ({ id: 'o1', item_id: 'o1', slug: 'hidden_mod', name: 'Hidden Mod', platinum: 5, quantity, visible: false, rank: null, side: 'sell', per_trade: null, subtype: null });
  const orders = reactiveBox([order(1)]);
  const verdict = reactiveBox<Judged>('fine');
  let answered = () => {};
  const hidden = new HiddenListings({
    get orders() { return orders.value; }, judged: () => verdict.value,
    store: { getSetting: () => null, setSetting: async () => {} },
    recheck: () => { orders.value = [order(3)]; verdict.value = 'pending'; return new Promise<void>((done) => { answered = () => { verdict.value = 'fine'; done(); }; }); },
    show: async (): Promise<ItemResult[]> => [], failed: String,
  });
  render(GamingSell, { props: { ...props, hidden } });
  const button = screen.getByRole('button', { name: 'Make visible' });
  button.focus();
  await fireEvent.click(button);
  await tick();
  const line = screen.getByRole('group', { name: 'Hidden listings' });
  expect(line.textContent).toContain('1 listing is hidden from buyers');
  expect(line.textContent).toContain('Hidden Mod');
  expect(document.activeElement).toBe(button);
  answered();
  await vi.waitFor(() => expect(hidden.busy).toBe(false));
  await tick();
  expect(screen.getByRole('alert').textContent).not.toBe('');
  expect(document.activeElement).toBe(button);
});
