import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';
import { DESKTOP_CONTEXT } from '../../contracts/services';
import type { InventoryController } from '../inventory/controller.svelte';
import type { DomainResult } from './domain-result.svelte';
import type { ScoredInventoryFact, SetReco, Verdict } from '../../contracts/generated/domain';
import type { Market, OwnedRecord } from '../../contracts/data';
import { computeResults } from '../../domain/filter-engine';
import timing from '../../../../tests/fixtures/sell-priority/timing.json';
import SetPicksView from './SetPicksView.svelte';
afterEach(cleanup);

const reco = (slug: string): SetReco => ({ kind: 'near-complete', set_slug: slug, set_name: slug, parts: [{ slug: `${slug}_a`, name: 'A', count: 1, required: 1, low_sell: 5 }], missing: [{ slug: `${slug}_b`, name: 'B', quantity: 1, low_sell: 9 } as never], missing_cost: 9, net_plat: 10 });

it('compares building and buying only for the set whose section is opened', async () => {
  const buildPlan = vi.fn(() => new Promise(() => {}));
  const market = { items: {}, set_to_parts: { one_set: { name: 'One', parts: [] }, two_set: { name: 'Two', parts: [] } } };
  const inventory = { market, resolved: { owned: new Map() } } as unknown as InventoryController;
  const setRecos = [reco('one_set'), reco('two_set')];
  render(SetPicksView, {
    props: { inventory, setSurfaceAge: null, keepSection: createRawSnippet(() => ({ render: () => '<div></div>' })), guidanceUnavailable: false,
      setResult: { phase: 'done', error: null, value: setRecos } as unknown as DomainResult<SetReco[]>, setRecos, adviceMap: new Map(), onretry: () => {} },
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
      setResult: { phase: 'done', error: null, value: [spare] } as unknown as DomainResult<SetReco[]>, setRecos: [spare], adviceMap: new Map(), onretry: () => {} },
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
      setResult: { phase: 'done', error: null, value: setRecos } as unknown as DomainResult<SetReco[]>, setRecos, adviceMap: new Map(), onretry: () => {} },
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
        setResult: { phase: 'done', error: null, value: [reco] } as unknown as DomainResult<SetReco[]>, setRecos: [reco], adviceMap: new Map(verdict ? [['x_set', verdict]] : []), onretry: () => {} },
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
