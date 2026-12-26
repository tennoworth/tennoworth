import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { createRawSnippet, type ComponentProps } from 'svelte';
import type { ListingCandidate } from '../../contracts/listing';
import { DESKTOP_CONTEXT } from '../../contracts/services';
import type { InventoryController } from '../inventory/controller.svelte';
import type { DomainResult } from './domain-result.svelte';
import type { ScoredInventoryFact, SetReco, Verdict } from '../../contracts/generated/domain';
import type { Market, OwnedRecord } from '../../contracts/data';
import { computeResults } from '../../domain/filter-engine';
import timing from '../../../../tests/fixtures/sell-priority/timing.json';
import type { SetPick } from './set-picks.svelte';
import SetPicksView from './SetPicksView.svelte';
afterEach(cleanup);

// The listing side of the view, for the tests that are not about it.
const act = { canList: true, checkLabel: 'Check WFM listings', oncheck: () => {}, onlist: () => {} };
const doing = (recos: SetReco[], action: SetPick['action'] = 'complete_set') => new Map<string, SetPick>(recos.map(r => [r.set_slug, { action, waiting: action === 'wait', rows: [], waits: [], plat: r.net_plat, partsPlat: r.net_plat }]));

const reco = (slug: string): SetReco => ({ kind: 'near-complete', set_slug: slug, set_name: slug, parts: [{ slug: `${slug}_a`, name: 'A', count: 1, required: 1, low_sell: 5 }], missing: [{ slug: `${slug}_b`, name: 'B', quantity: 1, low_sell: 9 } as never], missing_cost: 9, net_plat: 10 });

it('compares building and buying only for the set whose section is opened', async () => {
  const buildPlan = vi.fn(() => new Promise(() => {}));
  const market = { items: {}, set_to_parts: { one_set: { name: 'One', parts: [] }, two_set: { name: 'Two', parts: [] } } };
  const inventory = { market, resolved: { owned: new Map() } } as unknown as InventoryController;
  const setRecos = [reco('one_set'), reco('two_set')];
  render(SetPicksView, {
    props: { inventory, setSurfaceAge: null, keepSection: createRawSnippet(() => ({ render: () => '<div></div>' })), guidanceUnavailable: false,
      setResult: { phase: 'done', error: null, value: setRecos } as unknown as DomainResult<SetReco[]>, setRecos, adviceMap: new Map(), onretry: () => {}, picks: doing(setRecos), ...act },
    context: new Map([[DESKTOP_CONTEXT, { buildPlan }]]),
  });
  const sections = screen.getAllByText('build it or buy it');
  expect(sections).toHaveLength(2);
  expect(buildPlan).not.toHaveBeenCalled();
  const details = sections[1].closest('details')!;
  details.open = true;
  await fireEvent(details, new Event('toggle'));
  await vi.waitFor(() => expect(buildPlan).toHaveBeenCalledTimes(1));
  expect((buildPlan.mock.calls[0] as unknown[])[0]).toBe('two_set');
});

// A thin item's clearing price can be a fraction; plat is whole everywhere, and
// the total agrees with the row.
it('shows clearing values as whole platinum, in the row, its text and the total', () => {
  const spare: SetReco = { kind: 'complete-with-extras', set_slug: 'a_set', set_name: 'A', parts: [{ slug: 'a_a', name: 'A', count: 2, required: 1, low_sell: 90 }],
    sets: 1, spares: [{ slug: 'a_a', name: 'A', count: 2, price: 67.75 }], extras_plat: 135.5, net_plat: 135.5, set_wins: false };
  const { container } = render(SetPicksView, {
    props: { inventory: { market: { items: {}, set_to_parts: {} }, resolved: { owned: new Map() } } as unknown as InventoryController, setSurfaceAge: null, keepSection: createRawSnippet(() => ({ render: () => '<div></div>' })), guidanceUnavailable: false,
      setResult: { phase: 'done', error: null, value: [spare] } as unknown as DomainResult<SetReco[]>, setRecos: [spare], adviceMap: new Map(), onretry: () => {}, picks: doing([spare], 'list_parts'), toList: 135.5, ...act },
    context: new Map([[DESKTOP_CONTEXT, { buildPlan: vi.fn(() => new Promise(() => {})) }]]),
  });
  expect(container.textContent).not.toContain('135.5');
  expect(container.querySelector('.ui-totals')!.textContent).toContain('136p');
  expect(container.querySelector('td.price')!.textContent).toBe('136p');
});

// Without a set price there is no set-or-parts verdict, so the row must not
// claim the parts beat the set.
it('says a set without a price has nothing to compare, not that its parts win', () => {
  const complete = (slug: string, set_wins?: boolean): SetReco => ({ kind: 'complete-with-extras', set_slug: slug, set_name: slug, parts: [{ slug: `${slug}_a`, name: 'A', count: 2, required: 1, low_sell: 5 }],
    sets: 1, spares: [{ slug: `${slug}_a`, name: 'A', count: 2 }], net_plat: 10, ...(set_wins === undefined ? {} : { set_wins }) } as SetReco);
  const setRecos = [complete('lost_set', false), complete('unpriced_set')];
  const market = { items: {}, set_to_parts: {} };
  render(SetPicksView, {
    props: { inventory: { market, resolved: { owned: new Map() } } as unknown as InventoryController, setSurfaceAge: null, keepSection: createRawSnippet(() => ({ render: () => '<div></div>' })), guidanceUnavailable: false,
      setResult: { phase: 'done', error: null, value: setRecos } as unknown as DomainResult<SetReco[]>, setRecos, adviceMap: new Map(), onretry: () => {}, picks: doing(setRecos), ...act },
    context: new Map([[DESKTOP_CONTEXT, { buildPlan: vi.fn(() => new Promise(() => {})) }]]),
  });
  const [lost, unpriced] = screen.getAllByRole('row').slice(1);
  expect(lost.textContent).toContain('parts sell better');
  expect(lost.textContent).toContain("doesn't beat its parts");
  expect(unpriced.textContent).not.toContain('parts sell better');
  expect(unpriced.textContent).not.toContain("doesn't beat its parts");
  expect(unpriced.textContent).toContain('No set price to compare');
});

// A set reads the same in Set picks as on its Sell row. The Sell row is
// scored natively; its price position here is the one the shared timing
// fixture says the scorer gives for that market entry.
it('gives a set the answer its Sell row gives, for a dip, a peak and a calendar override', () => {
  const at = (name: string) => {
    const c = timing.cases.find(x => x.name === name)!;
    return { entry: { avg: c.price, median_now: c.price, median_90d: c.median, low_sell: c.low_sell, top_buy: c.top_buy, vol: c.vol, vol_28d: c.vol_28d, donch_top_90d: c.top, donch_bot_90d: c.bot, buys: 1, sells: 1, ratio: 1 }, timing: c.expected as ScoredInventoryFact['timing'] };
  };
  const vaulted: Verdict = { advice: 'hold', cause: { kind: 'post_vault', days: 21 }, reasons: ['vaulted 21 d ago - the post-vault ramp typically runs for months'] };
  const sellRow = (case_: ReturnType<typeof at>, verdict?: Verdict) => {
    const owned = new Map<string, OwnedRecord>([['x_set|', { slug: 'x_set', name: 'X Prime Set', type: 'Set', count: 1, kept_lvl: null, leveled: 0, subtype: null }]]);
    const fact: ScoredInventoryFact = { key: 'x_set|', sellable: 1, clearing_price: 10, sell_score: 20, patience: false, ducats: null, plat_per_100d: null, potential_plat: 20, raw_value: 20,
      medians_7d: [], median_90d: null, delta_90d_pct: null, timing: case_.timing, demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null } };
    const filters = { minPrice: 0, minOwned: 1, typeFilter: 'all', hideAtLvl: 11, activeTags: new Set<string>(), vaultOnly: false, ducatsOnly: false, minVol: 0, minMedian: 0, typesAny: [], sparesOnly: false, adviceOnly: false };
    const market = { items: { x_set: case_.entry } } as unknown as Market;
    return computeResults(owned, market, filters as never, new Map([['x_set|', fact]]), new Map(verdict ? [['x_set', verdict]] : []))[0]!.row_advice;
  };
  const setPicksTag = (case_: ReturnType<typeof at>, verdict?: Verdict) => {
    const reco = { kind: 'complete-with-extras', set_slug: 'x_set', set_name: 'X Prime', parts: [{ slug: 'x_a', name: 'A', count: 1, required: 1, low_sell: 5 }],
      sets: 1, spares: [], net_plat: 10, set_wins: true } as unknown as SetReco;
    const view = render(SetPicksView, {
      props: { inventory: { market: { items: { x_set: case_.entry }, set_to_parts: {} }, resolved: { owned: new Map() } } as unknown as InventoryController, setSurfaceAge: null, keepSection: createRawSnippet(() => ({ render: () => '<div></div>' })), guidanceUnavailable: false,
        setResult: { phase: 'done', error: null, value: [reco] } as unknown as DomainResult<SetReco[]>, setRecos: [reco], adviceMap: new Map(verdict ? [['x_set', verdict]] : []), onretry: () => {}, picks: doing([reco], 'sell_sets'), ...act },
      context: new Map([[DESKTOP_CONTEXT, { buildPlan: vi.fn(() => new Promise(() => {})) }]]),
    });
    const tag = view.container.querySelector('.tag.advice')?.firstChild?.textContent ?? null;
    view.unmount();
    return tag;
  };
  const word = { sell_now: 'Sell now', wait: 'Wait' } as const;
  const dip = at('quiet dip');
  const peak = at('peak on heavy volume stays a peak');
  expect(dip.timing).toBe('hold');
  expect(peak.timing).toBe('peak');
  // A note names what it is about: a price falling on heavy selling is no reprint.
  const drop = at('flooded dip');
  const reprint: Verdict = { advice: 'neutral', cause: { kind: 'reprint', until: '2027-01-08' }, reasons: ['Prime Resurgence is reprinting it until 2027-01-08'] };
  expect(sellRow(drop)?.act).toBeNull();
  expect(setPicksTag(drop)).toBe('falling');
  expect(setPicksTag(drop, reprint)).toBe('reprint');
  const cases: [ReturnType<typeof at>, Verdict | undefined, string][] = [[dip, undefined, 'Wait'], [peak, undefined, 'Sell now'], [peak, vaulted, 'Wait']];
  for (const [case_, verdict, expected] of cases) {
    const sell = sellRow(case_, verdict);
    expect(sell?.act ? word[sell.act] : null).toBe(expected);
    expect(setPicksTag(case_, verdict)).toBe(expected);
  }
});

const part = (slug: string, name: string, more: Partial<ListingCandidate> = {}): ListingCandidate => ({ key: `${slug}|`, slug, name, owned: 4, sellable: 4, low_sell: 15, avg_price: 15, clearing_price: 15, proposed_quantity: 3, ...more });
const spares: SetReco = { kind: 'extras', set_slug: 'ivara_prime_set', set_name: 'Ivara Prime', net_plat: 45, extras: 3, extras_plat: 45, sell_vol: 20,
  parts: [{ slug: 'neuroptics', name: 'Ivara Prime Neuroptics Blueprint', count: 4, required: 1, low_sell: 15 }, { slug: 'chassis', name: 'Ivara Prime Chassis Blueprint', count: 0, required: 1, low_sell: 9 }],
  spares: [{ slug: 'neuroptics', name: 'Ivara Prime Neuroptics Blueprint', count: 3, price: 15 }] };
const show = (pick: SetPick, more: Partial<ComponentProps<typeof SetPicksView>> = {}) => {
  const onlist = vi.fn(), oncheck = vi.fn();
  render(SetPicksView, {
    props: { inventory: { market: { items: {}, set_to_parts: {} }, resolved: { owned: new Map() } } as unknown as InventoryController, setSurfaceAge: null, keepSection: createRawSnippet(() => ({ render: () => '<div></div>' })), guidanceUnavailable: false,
      setResult: { phase: 'done', error: null, value: [spares] } as unknown as DomainResult<SetReco[]>, setRecos: [spares], adviceMap: new Map(), onretry: () => {}, picks: new Map([[spares.set_slug, pick]]), ...act, onlist, oncheck, ...more },
    context: new Map([[DESKTOP_CONTEXT, { buildPlan: vi.fn() }]]),
  });
  return { onlist, oncheck, row: screen.getAllByRole('row')[1]! };
};

it('names the spare parts, says which copy stays back, and opens the review with them', async () => {
  const rows = [part('neuroptics', 'Ivara Prime Neuroptics Blueprint')];
  const { onlist, row } = show({ action: 'list_spares', waiting: false, rows, waits: [], plat: 45, partsPlat: 45 });
  expect(row.querySelector('.price')!.classList.contains('ghost')).toBe(false);
  expect(row.textContent).toContain('3 spare copies, 45p: Neuroptics Blueprint ×3.');
  expect(row.textContent).toContain('1 copy stays back for the set.');
  await fireEvent.click(screen.getByRole('button', { name: 'List spares: Ivara Prime' }));
  expect(onlist).toHaveBeenCalledWith(rows);
});

it('labels a set under 5 sales as slow to sell, and says what a set to finish costs first', () => {
  const pick: SetPick = { action: 'complete_set', waiting: false, rows: [], waits: [], plat: 45, partsPlat: 0 };
  const read = (set_vol: number) => {
    const reco = { ...spares, kind: 'near-complete', set_vol, missing: [], missing_cost: 9, set_price: 60, parts_price: 15 } as unknown as SetReco;
    const { row } = show(pick, { setRecos: [reco], setResult: { phase: 'done', error: null, value: [reco] } as unknown as DomainResult<SetReco[]> });
    const label = row.querySelector('.slow');
    const out = label && [label.firstChild!.textContent, label.getAttribute('title')];
    cleanup();
    return out;
  };
  expect(read(5)).toBeNull();
  expect(read(4)).toEqual(['slow to sell', '4 sales in 48 hours. Expect to wait for a buyer, and treat the price as a guess. You pay for the missing parts before it sells.']);
});

it('says a parts row is as slow as its slowest part, by name, not that the whole row is slow', () => {
  const pick: SetPick = { action: 'list_spares', waiting: false, rows: [], waits: [], plat: 45, partsPlat: 45 };
  const two = [spares.spares![0]!, { slug: 'chassis', name: 'Ivara Prime Chassis Blueprint', count: 1, price: 9 }];
  const read = (more: Partial<SetReco>) => {
    const reco = { ...spares, ...more } as SetReco;
    const { row } = show(pick, { setRecos: [reco], setResult: { phase: 'done', error: null, value: [reco] } as unknown as DomainResult<SetReco[]> });
    const label = row.querySelector('.slow');
    const out = label && [label.firstChild!.textContent, label.getAttribute('title')];
    cleanup();
    return out;
  };
  expect(read({ sell_vol: 4, spares: two, slowest_part: 'Ivara Prime Chassis Blueprint' })).toEqual(['slowest part', 'Chassis Blueprint is the slowest of these parts: 4 sales in 48 hours. Expect to wait for a buyer for it, and treat its price as a guess.']);
  expect(read({ sell_vol: 5, spares: two, slowest_part: 'Ivara Prime Chassis Blueprint' })).toBeNull();
  // One part listed: the row is that part.
  expect(read({ sell_vol: 4 })![0]).toBe('slow to sell');
});

it('says Wait with the reason Sell gives, and still lets the player list', async () => {
  const rows = [part('neuroptics', 'Ivara Prime Neuroptics Blueprint', { chosen: true })];
  const { onlist, row } = show({ action: 'wait', waiting: true, rows, waits: [{ slug: 'neuroptics', name: 'Ivara Prime Neuroptics Blueprint', why: 'dip near 90-day low' }], plat: 45, partsPlat: 45 });
  expect(row.querySelector('.verb')?.textContent).toContain('Wait');
  expect(row.textContent).not.toContain('List spares');
  expect(row.textContent).toContain('Advice: wait on Neuroptics Blueprint (dip near 90-day low).');
  // Its worth is not something to list now, so the figure is quiet.
  expect(row.querySelector('.price')!.classList.contains('ghost')).toBe(true);
  // Nothing the picks say to list, so no total claims it.
  expect(screen.queryByText('To list')).toBeNull();
  await fireEvent.click(screen.getByRole('button', { name: 'List anyway: Ivara Prime' }));
  expect(onlist).toHaveBeenCalledWith(rows);
});

it('shows the value of what it says to list, not of a set and a spare that wait', () => {
  const whole: SetReco = { kind: 'complete-with-extras', set_slug: 'ivara_prime_set', set_name: 'Ivara Prime', net_plat: 135, sets: 2, set_wins: true, set_price: 55, extras: 2, extras_plat: 25, sell_vol: 20, parts: [],
    spares: [{ slug: 'neuroptics', name: 'Ivara Prime Neuroptics Blueprint', count: 1, price: 10 }, { slug: 'chassis', name: 'Ivara Prime Chassis Blueprint', count: 1, price: 15 }] };
  const { row } = show({ action: 'list_spares', waiting: false, rows: [part('neuroptics', 'Ivara Prime Neuroptics Blueprint')], plat: 10, partsPlat: 10,
    waits: [{ slug: 'ivara_prime_set', name: 'Ivara Prime', why: 'vaulted 5 d ago' }, { slug: 'chassis', name: 'Ivara Prime Chassis Blueprint', why: 'dip near 90-day low' }] }, { setRecos: [whole], toList: 10 });
  expect(row.querySelector('.price')?.textContent).toBe('10p');
  expect(row.textContent).not.toContain('worth selling whole');
  expect(row.textContent).toContain('The 2 full sets (55p each) sell better whole, so they wait.');
  expect(row.textContent).toContain('10p: Neuroptics Blueprint.');
  expect(screen.getByText('To list').parentElement?.textContent).toMatch(/10\s*p/);
});

it('holds posting until listings are checked and offers the check', async () => {
  const { onlist, oncheck } = show({ action: 'list_spares', waiting: false, rows: [part('neuroptics', 'Ivara Prime Neuroptics Blueprint')], waits: [], plat: 45, partsPlat: 45 }, { canList: false, blockReason: 'Sign in first.', checkLabel: 'Sign in' });
  const list = screen.getByRole('button', { name: 'List spares: Ivara Prime' });
  expect((list as HTMLButtonElement).disabled).toBe(true);
  expect(list.title).toBe('Sign in first.');
  await fireEvent.click(screen.getByRole('button', { name: 'Sign in' }));
  expect(oncheck).toHaveBeenCalled();
  expect(onlist).not.toHaveBeenCalled();
});

it('tells the player nothing to do before Sell has scored the parts', () => {
  render(SetPicksView, {
    props: { inventory: { market: { items: {}, set_to_parts: {} }, resolved: { owned: new Map() } } as unknown as InventoryController, setSurfaceAge: null, keepSection: createRawSnippet(() => ({ render: () => '<div></div>' })), guidanceUnavailable: false,
      setResult: { phase: 'done', error: null, value: [spares] } as unknown as DomainResult<SetReco[]>, setRecos: [spares], adviceMap: new Map(), onretry: () => {}, picks: new Map(), picksPending: true, ...act },
    context: new Map([[DESKTOP_CONTEXT, { buildPlan: vi.fn() }]]),
  });
  expect(screen.getByRole('status').textContent).toBe('Calculating set opportunities…');
});

describe('an empty Set picks', () => {
  const emptyView = (more: Partial<ComponentProps<typeof SetPicksView>>) => render(SetPicksView, {
    props: { inventory: { market: { items: {}, set_to_parts: {} }, resolved: { owned: new Map() } } as unknown as InventoryController, setSurfaceAge: null, keepSection: createRawSnippet(() => ({ render: () => '<div></div>' })), guidanceUnavailable: false,
      setResult: { phase: 'done', error: null, value: [] } as unknown as DomainResult<SetReco[]>, setRecos: [], adviceMap: new Map(), onretry: () => {}, picks: new Map(), ...act, ...more },
    context: new Map([[DESKTOP_CONTEXT, { buildPlan: vi.fn() }]]),
  });
  it('blames the keep rules when they hide the parts, and offers them', async () => {
    const onkeep = vi.fn();
    emptyView({ empty: 'held', onkeep });
    expect(screen.queryByText(/own enough prime parts/)).toBeNull();
    expect(screen.getByText(/your keep rules hold them/)).toBeTruthy();
    await fireEvent.click(screen.getByRole('button', { name: 'Change what I keep' }));
    expect(onkeep).toHaveBeenCalled();
  });
  it('says the player owns too few parts only when that is so', () => {
    emptyView({ empty: 'none' });
    expect(screen.getByText(/own enough prime parts/)).toBeTruthy();
  });
  it('claims nothing while prices or quantities are missing', () => {
    const view = emptyView({ empty: 'none', marketNotice: createRawSnippet(() => ({ render: () => '<p>Prices offline</p>' })) });
    expect(screen.getByText('Prices offline')).toBeTruthy();
    expect(screen.queryByText(/own enough prime parts/)).toBeNull();
    view.unmount();
    emptyView({ empty: 'unknown' });
    expect(screen.queryByText(/own enough prime parts/)).toBeNull();
  });
});

it('says a part to buy is already owned when a rule or listing holds it', () => {
  const missing = { ...reco('ivara_prime_set'), set_name: 'Ivara Prime' };
  const inventory = { market: { items: {}, set_to_parts: {} }, resolved: { owned: new Map([['b', { slug: 'ivara_prime_set_b', name: 'B', count: 1, subtype: null }]]) } } as unknown as InventoryController;
  render(SetPicksView, {
    props: { inventory, setSurfaceAge: null, keepSection: createRawSnippet(() => ({ render: () => '<div></div>' })), guidanceUnavailable: false,
      setResult: { phase: 'done', error: null, value: [missing] } as unknown as DomainResult<SetReco[]>, setRecos: [missing], adviceMap: new Map(), onretry: () => {}, picks: doing([missing]), ...act },
    context: new Map([[DESKTOP_CONTEXT, { buildPlan: vi.fn() }]]),
  });
  expect(screen.getByText('Already owned, but kept or listed: B.')).toBeTruthy();
});
