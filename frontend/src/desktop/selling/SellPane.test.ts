import { describe, it, expect, vi, afterEach } from 'vitest';
import { screen, fireEvent, waitFor, within, cleanup } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import SellPane from './SellPane.svelte';
import { createRawSnippet, type ComponentProps } from 'svelte';
import type { SellRow } from '../../contracts/selling';

// Full ResultsTable row shape (SellPane passes results through to the table).
function row(overrides: Partial<SellRow> = {}): SellRow {
  return {
    key: 'k1', slug: 'accelerated_blast', subtype: null, name: 'Accelerated Blast',
    owned: 3, sellable: 2, leveled: 0, type: 'RawUpgrades', kept_lvl: null,
    ducats: null, plat_per_100d: null, avg_price: 20, low_sell: 15, clearing_price: 15, low5_avg: 14,
    top_buy: 10, volume_48h: 40, ratio: 1.4, potential_plat: 100, raw_value: 120,
    sell_score: 45, patience: false, timing: 'peak', medians_7d: [15, 16, 15],
    median_90d: 15, delta_90d_pct: 12, tags: ['peak'], is_augment: false,
    vault_status: 'available',
    ...overrides,
  };
}

function renderPane(props: Partial<ComponentProps<typeof SellPane>> = {}) {
  const base: ComponentProps<typeof SellPane> = {
    minPrice: 10, minOwned: 2, typeFilter: 'all', hideAtLvl: 11,
    activeTags: new Set(), tableView: { rows: [], active: false }, sort: { key: 'sell_score', dir: -1 },
    resolved: { owned: new Map(), unresolved: {} },
    results: [row()],
    deltas: new Map(),
    totalPotential: 100,
    marketFreshness: 'fresh', marketStaleness: null, marketLoadError: null,
    listableRows: [row({ slug: 'a', key: 'a' }), row({ slug: 'b', key: 'b' }), row({ slug: 'c', key: 'c' })],
    availableTags: [['prime', 1]],
    availableTypes: ['RawUpgrades', 'Misc'],
    visibleColumns: null, presetSort: null, emptyReason: null,
    activePreset: null, keepsNothing: false, filtersOpen: false,
    sellOnboardingDismissed: true, keepCopiesNudgeDismissed: true,

    applyPreset: vi.fn(), toggleFiltersOpen: vi.fn(),
    dismissSellOnboarding: vi.fn(), dismissKeepCopiesNudge: vi.fn(),
    openListingFlow: vi.fn(), pendingBanner: createRawSnippet(() => ({ render: () => '<span></span>' })),
    ...props,
  };
  return render(SellPane, { props: base });
}

afterEach(cleanup);

describe('SellPane', () => {
  // What to keep is set in the Keep editor alone; Filters and the suggestion
  // lead there, and no filter chip clears a keep rule.
  it('leads from Filters and the keep suggestion to the Keep editor', async () => {
    const onkeep = vi.fn();
    const { container, rerender } = renderPane({ onkeep, filtersOpen: true });
    const filters = container.querySelector<HTMLElement>('.filter-disclosure')!;
    expect(filters.textContent).not.toContain('Keep copies');
    expect(screen.queryByText(/keep 2 copies/)).toBeNull();
    await fireEvent.click(within(filters).getByRole('button', { name: 'Change what I keep' }));
    expect(onkeep).toHaveBeenCalledTimes(1);
    const card = () => container.querySelector<HTMLElement>('.keep-nudge');
    await rerender({ keepCopiesNudgeDismissed: false, keepsNothing: false });
    expect(card()).toBeNull();
    const onsuggestkeep = vi.fn();
    await rerender({ keepsNothing: true, onsuggestkeep });
    expect(card()!.textContent).toContain('Nothing is being kept');
    expect(card()!.textContent).toContain('TennoWorth may offer your last copy of anything. Dismissing this card leaves it that way.');
    await fireEvent.click(within(card()!).getByRole('button', { name: 'Change what I keep' }));
    expect(onsuggestkeep).toHaveBeenCalledOnce();
    expect(onkeep).toHaveBeenCalledOnce();
  });

  // A failed price snapshot offers Reload market, busy while the reload runs.
  it('reloads a market that failed to load, and ignores a press while the reload runs', async () => {
    const onreloadmarket = vi.fn();
    const { rerender } = renderPane({ marketLoadError: 'Prices offline', onreloadmarket });
    expect(screen.getByRole('alert').textContent).toContain('Prices offline');
    await fireEvent.click(screen.getByRole('button', { name: 'Reload market' }));
    expect(onreloadmarket).toHaveBeenCalledOnce();
    await rerender({ marketLoadError: 'Prices offline', onreloadmarket, marketReloading: true });
    const busy = screen.getByRole('button', { name: 'Reloading…' });
    expect(busy.getAttribute('aria-disabled')).toBe('true');
    await fireEvent.click(busy);
    expect(onreloadmarket).toHaveBeenCalledOnce();
  });

  it('says why a pick that is slow to sell is one all the same', () => {
    renderPane({ results: [row({ volume_48h: 4 }), row({ key: 'k2', slug: 'b', name: 'B', volume_48h: 5 })] });
    const tags = [...document.querySelectorAll('.picks-table .tag.slow')];
    expect(tags.map((tag) => tag.getAttribute('title'))).toEqual(['4 sales in 48 hours. Expect to wait for a buyer, and treat the price as a guess. Still a pick: Top picks need at least 3 sales in 48 hours and a Priority of 20, and it has both.']);
  });

  // A preset that hides the picks is not a day without any.
  it('says why no pick shows and offers what brings them back', async () => {
    const waiting = [row({ sellable: 0 })];
    const applyPreset = vi.fn(), onkeep = vi.fn(), oncheckListings = vi.fn();
    const { rerender } = renderPane({ results: waiting, noPicks: 'view', applyPreset });
    expect(screen.getByText('No picks in this view.')).toBeTruthy();
    expect(screen.queryByText(/Nothing owned is a pick today/)).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Back to Default' }));
    expect(applyPreset).toHaveBeenCalledWith('default');
    await rerender({ results: waiting, noPicks: 'min-owned', applyPreset });
    expect(screen.getByText(/puts Min owned back to 1/)).toBeTruthy();
    await rerender({ results: waiting, noPicks: 'held', onkeep });
    // Cheaper items may still be free in the table below, so it claims no more
    // than the items worth listing.
    expect(screen.getByText('Nothing worth listing is free to sell.')).toBeTruthy();
    expect(screen.queryByText(/hold every copy/)).toBeNull();
    await fireEvent.click(within(screen.getByText('Nothing worth listing is free to sell.').closest<HTMLElement>('.card')!).getByRole('button', { name: 'Change what I keep' }));
    expect(onkeep).toHaveBeenCalled();
    await rerender({ results: waiting, noPicks: 'unknown', oncheckListings, listingActionLabel: 'Scan game' });
    expect(screen.getByText('Picks wait for your quantities.')).toBeTruthy();
    await rerender({ results: waiting, noPicks: 'none' });
    expect(screen.getByText('No picks clear the bar right now.')).toBeTruthy();
  });

  it('labels the bulk listing action without a batch size and states the staged count in its title', () => {
    renderPane();
    expect(screen.getByRole('heading', { name: 'Sell' })).toBeTruthy();
    const stage = screen.getByRole('button', { name: 'List on WFM' });
    expect(stage.getAttribute('title')).toContain('Stage the 3 best-scoring rows');
  });

  it('lists item types alphabetically by the name shown, after All', async () => {
    renderPane({ filtersOpen: true, availableTypes: ['Skins', 'Recipes', 'Arcanes', 'Misc'] });
    await fireEvent.click(screen.getByRole('combobox', { name: 'Type' }));
    const options = await screen.findAllByRole('option');
    expect(options.map((o) => o.textContent?.trim())).toEqual(['All', 'Arcanes', 'Blueprints', 'Cosmetics', 'Misc']);
  });

  it('toggles a tag chip through the bindable activeTags', async () => {
    renderPane();
    const chip = screen.getByRole('button', { name: 'prime 1' }) as HTMLButtonElement;
    expect(chip.getAttribute('aria-pressed')).toBe('false');
    await fireEvent.click(chip);
    await waitFor(() => expect(chip.getAttribute('aria-pressed')).toBe('true'));
    await waitFor(() => expect(screen.getByRole('button', { name: /clear/ })).toBeTruthy());
  });

  it('keeps the main tags on one line and the rest in a grouped list that narrows as you type', async () => {
    const availableTags: [string, number][] = [['mod', 30], ['rare', 25], ['weapon', 12], ['melee', 9], ['nyx', 4], ['jat_kittag', 2], ['axi', 1]];
    renderPane({ availableTags });
    const line = screen.getByRole('group', { name: 'Item types' });
    const onLine = () => [...line.querySelectorAll('button.chip .chip-label')].map((label) => label.firstChild?.textContent?.trim());
    expect(onLine()).toEqual(['mod', 'melee']);
    const more = screen.getByRole('button', { name: '+ 5 more' });
    await fireEvent.click(more);
    expect(more.getAttribute('aria-expanded')).toBe('true');
    expect(screen.getByRole('group', { name: 'Rarity' })).toBeTruthy();
    expect(screen.getByRole('group', { name: 'Relic era' })).toBeTruthy();
    const names = screen.getByRole('group', { name: 'Mods for a Warframe, weapon or companion' });
    expect(names.textContent).toContain('Jat Kittag');
    const narrow = screen.getByRole('textbox', { name: 'Narrow tags' });
    await fireEvent.input(narrow, { target: { value: 'jat k' } });
    await waitFor(() => expect(screen.queryByRole('group', { name: 'Rarity' })).toBeNull());
    expect(screen.getByRole('button', { name: 'Jat Kittag 2' })).toBeTruthy();
    // A tag picked from the list stays put while the list is open, so nothing
    // moves under the pointer, and joins the main line once it closes.
    const jat = screen.getByRole('button', { name: 'Jat Kittag 2' });
    await fireEvent.click(jat);
    await waitFor(() => expect(jat.getAttribute('aria-pressed')).toBe('true'));
    expect(onLine()).toEqual(['mod', 'melee']);
    await fireEvent.input(narrow, { target: { value: 'oberon' } });
    await waitFor(() => expect(screen.getByText('No tag matches “oberon”.')).toBeTruthy());
    await fireEvent.keyDown(narrow, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('textbox', { name: 'Narrow tags' })).toBeNull());
    expect(onLine()).toEqual(['mod', 'melee', 'Jat Kittag']);
  });

  // A pick whose listing starts at the 5p floor quotes 5p per trade, not the
  // rounded 3p clearing price.
  it('quotes the per-trade figure at the price the listing starts at', () => {
    const cheap = row({ low_sell: 3, clearing_price: 3, avg_price: 3, low5_avg: 3, sellable: 2 });
    renderPane({ results: [cheap], bulkSlugs: new Set() });
    expect(screen.getByText('2 trades · 5p per trade')).toBeTruthy();
  });

  // A pick's listing replaces its live order: 7 free + 2 listed relist as 9
  // copies, three lots of 3 at 33p, not 7 copies one a trade.
  it('counts trades for the copies the listing sends, listed ones included', () => {
    const arcane = row({ key: 'arc', slug: 'arcane', name: 'Arcane', owned: 9, sellable: 7, low_sell: 30, clearing_price: 30 });
    const market = { items: { arcane: { price_basis: 'unit', median_90d: 33.4, vol: 40 } } } as unknown as ComponentProps<typeof SellPane>['market'];
    renderPane({ results: [arcane], bulkSlugs: new Set(['arcane']), liveListed: () => 2, priceRule: { basis: 'median-90d', offset: 0 }, market });
    expect(screen.getByText('3 trades · 99p per trade')).toBeTruthy();
  });

  it('splits the picks where today\'s trades run out, and not when the allowance is unknown', async () => {
    const allowance = { remaining: 3, mastery_rank: 12, observed_at: 1, utc_day: 1, snapshot_id: 1, confidence: 'scanned' as const, reason: null, monitoring: true };
    // Two non-bulk copies take 2 trades; nine bulk copies list 3 a trade, so 3
    // more, past the 3 left (not 2: one listing can't mix lots of 6 and 3).
    const results = [row(), row({ key: 'k2', slug: 'arcane_energize', name: 'Arcane Energize', sellable: 9, sell_score: 40 })];
    renderPane({ results, tradeAllowance: allowance, bulkSlugs: new Set(['arcane_energize']) });
    expect(screen.getByText(/Uses 2 of 3 trades today · 1 after the reset/)).toBeTruthy();
    expect(screen.getByText(/After the reset/)).toBeTruthy();
    expect(screen.getByText(/^2 trades · \d+p per trade$/)).toBeTruthy();
    expect(screen.getByText(/^3 trades · \d+p per trade$/)).toBeTruthy();
    // Hiding the first pick frees its trades, so the second now fits today.
    await fireEvent.click(screen.getByRole('button', { name: 'Hide Accelerated Blast for this session' }));
    await waitFor(() => expect(screen.queryByText(/After the reset/)).toBeNull());
    cleanup();
    renderPane({ results, tradeAllowance: { ...allowance, remaining: null }, bulkSlugs: new Set(['arcane_energize']) });
    expect(screen.queryByText(/After the reset/)).toBeNull();
    expect(screen.queryByText(/trades left today/)).toBeNull();
    cleanup();
    // Bulk status unknown (warframe.market locked): ranges, and no guessed divider.
    renderPane({ results, tradeAllowance: allowance, bulkSlugs: null, wfmState: 'locked' });
    expect(screen.getByText('3–9 trades')).toBeTruthy();
    expect(screen.queryByText(/After the reset/)).toBeNull();
    const why = () => screen.getByText('3 trades left today').closest('[title]')?.getAttribute('title');
    expect(why()).toBe('Unlock warframe.market to count each pick’s trades exactly.');
    // The tooltip names the step the player is actually missing.
    cleanup();
    renderPane({ results, tradeAllowance: allowance, bulkSlugs: null, wfmState: 'signed-out' });
    expect(why()).toBe('Sign in to warframe.market to count each pick’s trades exactly.');
    cleanup();
    renderPane({ results, tradeAllowance: allowance, bulkSlugs: null, wfmState: 'unlocked' });
    expect(why()).not.toMatch(/Unlock|Sign in/);
  });

  it('lists the picks after the reset in one batch and draws the day as a gauge', async () => {
    const allowance = { remaining: 3, mastery_rank: 12, observed_at: 1, utc_day: 1, snapshot_id: 1, confidence: 'scanned' as const, reason: null, monitoring: true };
    const later = [row({ key: 'k2', slug: 'arcane_energize', name: 'Arcane Energize', sellable: 9, sell_score: 40 }), row({ key: 'k3', slug: 'galvanized_chamber', name: 'Galvanized Chamber', sellable: 1, sell_score: 30 })];
    const openListingFlow = vi.fn();
    const view = renderPane({ results: [row(), ...later], tradeAllowance: allowance, bulkSlugs: new Set(['arcane_energize']), openListingFlow });
    await fireEvent.click(screen.getByRole('button', { name: 'List these 2 now' }));
    expect(openListingFlow).toHaveBeenCalledWith(later);
    // 12 trades a day: the picks use 2, 1 stays free, 9 are already spent.
    const count = (kind: string) => view.container.querySelectorAll(`.trade-gauge i.${kind}`).length;
    expect([count('plan'), count('free'), count('spent')]).toEqual([2, 1, 9]);
    cleanup();
    // Without the rank the day's size is unknown, so no gauge.
    const unranked = renderPane({ results: [row(), ...later], tradeAllowance: { ...allowance, mastery_rank: null }, bulkSlugs: new Set(['arcane_energize']) });
    expect(unranked.container.querySelector('.trade-gauge')).toBeNull();
  });

  it('says when the weekend buyers come, and nothing early in the week', () => {
    vi.useFakeTimers({ toFake: ['Date'] });
    try {
      vi.setSystemTime(new Date(2026, 10, 20, 12)); // a Friday
      renderPane();
      expect(screen.getByText(/list before Saturday to meet them/)).toBeTruthy();
      cleanup();
      vi.setSystemTime(new Date(2026, 10, 22, 12)); // a Sunday
      renderPane();
      expect(screen.getByText(/^Weekend: about a quarter more buyers/)).toBeTruthy();
      cleanup();
      vi.setSystemTime(new Date(2026, 10, 17, 12)); // a Tuesday
      renderPane();
      expect(screen.queryByText(/quarter more buyers/)).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it('explains a drop pick instead of hiding it like a hold', () => {
    renderPane({ results: [row({ timing: 'drop', delta_90d_pct: -40 })] });
    expect(screen.getByText(/on heavy selling - fewer than half of drops like this recover/)).toBeTruthy();
  });

  it.each([[{ rank: 5 }, 'rank 5'], [{ variant: 'large' }, 'large'], [{ variant: 'crafted' }, 'crafted']])('names the version in a pick\'s buttons: %o', async (over, tier) => {
    renderPane({ results: [row(over)] });
    expect(screen.getByRole('button', { name: `List Accelerated Blast · ${tier} on WFM` })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: `Hide Accelerated Blast · ${tier} for this session` }));
    expect(await screen.findByRole('button', { name: `Undo hiding Accelerated Blast · ${tier}` })).toBeTruthy();
  });

  it('hides a pick behind an Undo receipt that keeps its slot', async () => {
    renderPane();
    expect(screen.getByRole('button', { name: 'List Accelerated Blast on WFM' })).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Hide Accelerated Blast for this session' }));
    // The row stays where it was, as a receipt, so nothing moves under the pointer.
    await waitFor(() => expect(screen.getByText('Hidden for this session.')).toBeTruthy());
    expect(screen.queryByRole('button', { name: 'List Accelerated Blast on WFM' })).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Undo hiding Accelerated Blast' }));
    await waitFor(() => expect(screen.getByRole('button', { name: 'List Accelerated Blast on WFM' })).toBeTruthy());
    expect(screen.queryByText('Hidden for this session.')).toBeNull();
  });

  it('keeps the picks and an Undo receipt when the table is re-sorted', async () => {
    const rows = [
      row({ key: 'a', slug: 'a', name: 'Alpha', sell_score: 30 }),
      row({ key: 'b', slug: 'b', name: 'Bravo', sell_score: 90 }),
      row({ key: 'c', slug: 'c', name: 'Charlie', sell_score: 60 }),
    ];
    const picked = () => [...document.querySelectorAll<HTMLElement>('.pick-actions [data-pick]')].map((el) => el.dataset.pick).filter((k, i, all) => all.indexOf(k) === i);
    const { rerender } = renderPane({ results: rows });
    expect(picked()).toEqual(['b', 'c', 'a']);
    await fireEvent.click(screen.getByRole('button', { name: 'Hide Charlie for this session' }));
    await waitFor(() => expect(screen.getByText('Hidden for this session.')).toBeTruthy());
    // Sorted by name, then by a preset's column: the rows arrive in a new order.
    await rerender({ results: [...rows].reverse() });
    await rerender({ results: [rows[1]!, rows[0]!, rows[2]!] });
    expect(picked()).toEqual(['b', 'c', 'a']);
    expect(screen.getByText('Hidden for this session.')).toBeTruthy();
  });

  it('words a stale snapshot age as a time, not "3 d ago old"', () => {
    renderPane({ marketFreshness: 'stale', marketStaleness: '3 d ago' });
    expect(screen.getByText(/market snapshot was updated 3 d ago\. Rankings/)).toBeTruthy();
  });

  it('relaxFilters drops min price to 1 from the empty state', async () => {
    renderPane({ results: [], emptyReason: { kind: 'price', excluded: 3, candidates: 3 } });
    await fireEvent.click(screen.getByRole('button', { name: 'Drop min price to 1p' }));
    await waitFor(() => expect(screen.getByDisplayValue('1')).toBeTruthy());
  });
});

it('keeps filter edits while native values load and disables stale listing actions', async () => {
  const openListingFlow = vi.fn();
  const view = renderPane({ calculationPending: true, openListingFlow });
  const stage = screen.getByRole('button', { name: 'List on WFM' }) as HTMLButtonElement;
  expect(stage.getAttribute('aria-disabled')).toBe('true');
  expect(screen.getByRole('status').textContent).toContain('Calculating sale values');
  expect(screen.getByRole('group', { name: 'Sell summary' }).textContent).not.toContain('100p');
  await fireEvent.click(stage);
  expect(openListingFlow).not.toHaveBeenCalled();
  const chip = screen.getByRole('button', { name: 'prime 1' });
  await fireEvent.click(chip);
  await waitFor(() => expect(chip.getAttribute('aria-pressed')).toBe('true'));
  expect(screen.queryByRole('button', { name: 'Hide Accelerated Blast for this session' })).toBeNull();
  await view.rerender({ calculationPending: false, activeTags: new Set(['prime']) });
  expect(screen.getByRole('button', { name: 'Hide Accelerated Blast for this session' })).toBeTruthy();
  expect(screen.getByRole('button', { name: 'prime 1' })).toBe(chip);
  expect(chip.getAttribute('aria-pressed')).toBe('true');
  expect(stage.getAttribute('aria-disabled')).toBeNull();
});

it('shows native failure as unavailable values with a retry action', async () => {
  const retry = vi.fn();
  renderPane({ results: [], calculationError: 'Snapshot invalid', onretryCalculation: retry });
  expect(screen.getByRole('alert').textContent).toContain('Snapshot invalid');
  const summary = screen.getByRole('group', { name: 'Sell summary' });
  expect(summary.textContent).not.toContain('100p');
  expect(summary.textContent).toContain('Unavailable');
  await fireEvent.click(screen.getByRole('button', { name: 'Retry calculations' }));
  expect(retry).toHaveBeenCalledOnce();
});

it('shows the filtered sellable count against the whole inventory', () => {
  renderPane({ allSellable: 480 });
  expect(screen.getByRole('group', { name: 'Sell summary' }).textContent).toMatch(/Sellable\s*\d+ of 480/);
});

// Missing data is not zero: with no row's copies known the totals are
// unknown, and while they calculate they are pending, never "Unavailable".
it('marks totals unknown when no copies are placed, and pending while they calculate', async () => {
  const view = renderPane({ allSellable: 480, results: [row({ quantity_unknown: true })] });
  const summary = () => screen.getByRole('group', { name: 'Sell summary' });
  expect(summary().textContent).not.toContain('100p');
  expect(summary().textContent).not.toContain('of 480');
  expect(summary().querySelectorAll('[title="Unknown until the copies you can sell are known"]')).toHaveLength(2);
  await view.rerender({ results: [row()] });
  expect(summary().textContent).toContain('100p');
  await view.rerender({ calculationPending: true });
  expect(summary().textContent).not.toContain('Unavailable');
  expect(summary().querySelectorAll('[title="Calculating…"]')).toHaveLength(2);
});

it('hides the total when the filters show every sellable item', () => {
  renderPane({ allSellable: null });
  expect(screen.getByRole('group', { name: 'Sell summary' }).textContent).not.toMatch(/ of \d/);
});
