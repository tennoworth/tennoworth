import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { createSellWorkspace } from './sell-workspace.svelte';
import { selectPicks } from '../../domain/sell-priority';
import { reviewRow } from './listing-review.svelte';
import type { CompleteSet, ScoredInventoryFact } from '../../contracts/generated/domain';
import type { Market, OwnedRecord } from '../../contracts/data';
import type { SellRow } from '../../contracts/selling';
import { HIDE_RANKED_OFF } from '../../domain/presets';
import { allocationId } from '../../domain/market';
import type { AdviceAnswer, HistoryState } from '../../contracts/generated/domain';

const record = (slug: string): OwnedRecord => ({ slug, name: slug, count: 1, type: 'Warframe', subtype: null, kept_lvl: null, leveled: 0 });
const allocation = { owned: 1, protected: 0, estimated: 1, listed: 0, available: 1 };
const holding = (free: number | null) => ({ slug: '', rank: null, identity: 'listable', estimated: 1, free, own_listed: free == null ? null : 0 });
// A set that sells better than its parts: Sell lists the set and takes its
// parts' copies for it.
const winner: CompleteSet = {
  set_slug: 'ash_prime_set', set_name: 'Ash Prime', copies: 1, set_price: 60, set_vol: 40, parts_price: 40, set_wins: true,
  parts: [{ slug: 'ash_prime_blueprint', name: 'Blueprint', count: 1, required: 1, low_sell: 20 }, { slug: 'ash_prime_chassis', name: 'Chassis', count: 1, required: 1, low_sell: 20 }],
};

function workspace(view = 'sell', state: Record<string, unknown> = { snapshot_id: 1, items: Object.fromEntries(winner.parts.map((part) => [part.slug, allocation])),
  rows: Object.fromEntries(winner.parts.map((part) => [`${part.slug}|`, holding(1)])), unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false }, advise: () => Promise<AdviceAnswer> = async () => ({ verdicts: {}, history: 'current' }), activePreset: string | null = null, counts: Record<string, number> = {}, loadSets: () => Promise<CompleteSet[]> = async () => [winner]) {
  const owned = new Map(winner.parts.map((part) => [`${part.slug}|`, { ...record(part.slug), count: counts[part.slug] ?? 1 }]));
  const market = { updated_at: '2026-12-01T00:00:00Z', platform: 'pc', item_count: 3, catalog_count: 3, catalog: {},
    items: { ash_prime_blueprint: { avg: 20, low_sell: 20, vol: 30, ducats: 45 }, ash_prime_chassis: { avg: 20, low_sell: 20, vol: 30, ducats: 45 }, ash_prime_set: { avg: 60, low_sell: 60, vol: 40 } },
    calendar: { primes: [] },
    set_to_parts: { ash_prime_set: { name: 'Ash Prime', parts: winner.parts.map((part) => ({ slug: part.slug, component_name: part.name, quantity: 1 })) } } } as unknown as Market;
  const services = {
    scoreInventoryNative: vi.fn(async () => new Map()),
    evaluateAdvisor: vi.fn(advise),
    setRecos: vi.fn(async () => []),
    completeSets: vi.fn(loadSets),
    relicPlan: vi.fn(async () => []),
    baroValue: vi.fn(async () => ({})),
  };
  const filters = $state({ activePreset, reserveCopies: 0, minPrice: 0, minOwned: 0, typeFilter: 'all', hideAtLvl: HIDE_RANKED_OFF, activeTags: new Set(), columnChoice: {}, columnKey: '' });
  let ws!: ReturnType<typeof createSellWorkspace>;
  const stop = $effect.root(() => {
    ws = createSellWorkspace({
      inventory: { resolved: { owned }, market, nativeSnapshotId: 1, pullingInventory: false, previousOwned: null } as never,
      filters: filters as never,
      protection: { state, error: null, matchesInventory: () => true } as never,
      listing: { wfmStatus: { unlocked: true } } as never,
      services: services as never,
      getView: () => view as never,
      getNow: () => Date.parse('2026-12-01T00:00:00Z'),
    });
  });
  return { ws: () => ws, services, filters, stop };
}

let cleanup: (() => void) | null = null;
afterEach(() => { cleanup?.(); cleanup = null; });

describe('sell workspace', () => {
  // The set takes both parts' copies, so there is one thing to sell: the
  // sidebar and Sell's "of all" count it, as the rows in view do. A preset
  // that shows no sets must not change that whole-inventory count.
  it.each([null, 'spares'])('counts a set the parts make among everything sellable (preset %s)', async (preset) => {
    const { ws, services, stop } = workspace('sell', undefined, undefined, preset);
    cleanup = stop;
    services.scoreInventoryNative.mockImplementation((async (owned: Map<string, OwnedRecord>, _m: unknown, _r: unknown, _s: unknown, available: Map<string, number>) =>
      new Map([...owned.keys()].map((key) => [key, { key, sellable: available.get(key) ?? 0, clearing_price: 20, sell_score: 20, patience: false, timing: 'neutral', medians_7d: [], demand: { usage: null } }]))) as never);
    ws().calculationEpoch += 1;
    await vi.waitFor(() => {
      flushSync();
      expect(ws().calculationsReady).toBe(true);
      expect(ws().sellableCount).toBe(1);
    });
    if (!preset) await vi.waitFor(() => { flushSync(); expect(ws().results.filter((row) => row.sellable > 0).map((row) => row.slug)).toEqual(['ash_prime_set']); });
  });

  // Trade Session shares each part between its set and itself, so it reads
  // the parts' copies from before Sell's winning sets take them.
  it('hands Trade Session the parts of a set Sell sells as a set', async () => {
    const { ws, services, stop } = workspace();
    cleanup = stop;
    // Sell scores the set as a row of its own, with its one copy.
    await vi.waitFor(() => {
      flushSync();
      const scored = services.scoreInventoryNative.mock.calls.find((call) => (call as unknown[])[0] instanceof Map && ((call as unknown[])[0] as Map<string, unknown>).has('ash_prime_set|'));
      expect(((scored as unknown[] | undefined)?.[4] as Map<string, number> | undefined)?.get('ash_prime_set|')).toBe(1);
    });
    expect(ws().guidanceAvailability.get('ash_prime_blueprint|')).toBe(1);
    expect(ws().guidanceAvailability.get('ash_prime_chassis|')).toBe(1);
  });

  // Sell's facts cap each part at its copies after the set split, 0 for a
  // winning set's parts; Trade Session scores the parts on their own copies.
  it('scores Trade Session\'s parts on their copies before the set takes them', async () => {
    const { ws, services, stop } = workspace('session');
    cleanup = stop;
    // Once Sell has split the winning set off its parts.
    await vi.waitFor(() => {
      flushSync();
      expect(services.scoreInventoryNative.mock.calls.some((call) => ((call as unknown[])[0] as Map<string, unknown>).has('ash_prime_set|'))).toBe(true);
      expect(ws().sessionFacts.phase).toBe('done');
    });
    // The session run is handed the workspace's own availability map.
    const session = services.scoreInventoryNative.mock.calls.find((call) => (call as unknown[])[4] === ws().guidanceAvailability) as unknown[];
    expect((session[4] as Map<string, number>).get('ash_prime_blueprint|')).toBe(1);
    expect((session[4] as Map<string, number>).get('ash_prime_chassis|')).toBe(1);
  });

  // Baro's ducat total counts what may be scrapped, and says so when rules or
  // listings hold the rest: the raw count told a player who keeps nine of each
  // to earmark parts they had decided to keep.
  it('counts only free copies for Baro', async () => {
    const held = { ...holding(0), estimated: 0 };
    const { ws, services, stop } = workspace('baro', { snapshot_id: 1, items: {}, unknown: 0, unchecked: 0,
      rows: { 'ash_prime_blueprint|': held, 'ash_prime_chassis|': holding(1) } });
    cleanup = stop;
    services.baroValue.mockImplementation((async (_stock: unknown, _market: unknown, owned: Map<string, OwnedRecord>) => {
      const copies = [...owned.values()].reduce((sum, row) => sum + row.count, 0);
      return { fodderItems: copies, fodderDucats: copies * 45 };
    }) as never);
    await vi.waitFor(() => { flushSync(); expect(ws().ducatStats).toEqual({ count: 1, total: 45, heldBack: true, inSets: 0 }); });
  });

  // Baro takes parts, so parts of a set that sells better whole are counted,
  // but the player is told before scrapping one breaks the set.
  it('says how many of the ducat copies make a set that sells better whole', async () => {
    const { ws, services, stop } = workspace('baro', { snapshot_id: 1, items: {}, unknown: 0, unchecked: 0,
      rows: { 'ash_prime_blueprint|': holding(1), 'ash_prime_chassis|': holding(1) } });
    cleanup = stop;
    services.baroValue.mockImplementation((async (_stock: unknown, _market: unknown, owned: Map<string, OwnedRecord>) => {
      const copies = [...owned.values()].reduce((sum, row) => sum + row.count, 0);
      return { fodderItems: copies, fodderDucats: copies * 45 };
    }) as never);
    await vi.waitFor(() => { flushSync(); expect(ws().ducatStats).toEqual({ count: 2, total: 90, heldBack: false, inSets: 2 }); });
  });

  it('marks those parts in the Ducats preset and leaves them out of its picks and batch', async () => {
    const { ws, services, stop } = workspace('sell', undefined, undefined, 'ducats');
    cleanup = stop;
    services.scoreInventoryNative.mockImplementation((async (owned: Map<string, OwnedRecord>) => new Map([...owned.keys()].map((key) => [key, {
      key, sellable: 1, clearing_price: 20, sell_score: 60, patience: false, ducats: 45, plat_per_100d: 44, potential_plat: 20, raw_value: 20,
      medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral', demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
    }]))) as never);
    ws().calculationEpoch += 1;
    await vi.waitFor(() => { flushSync(); expect(ws().calculationsReady).toBe(true); expect(ws().results.map((row) => [row.slug, row.sellable, row.breaks_set])).toEqual([['ash_prime_blueprint', 1, 1], ['ash_prime_chassis', 1, 1]]); });
    expect(selectPicks(ws().results)).toEqual([]);
    expect(ws().listableRows).toEqual([]);
  });

  // One set and five more chassis: only the set's own copy waits for the set.
  it('offers the copies beyond the set from the picks, the batch and the review', async () => {
    const { ws, services, stop } = workspace('sell', { snapshot_id: 1, items: {}, unknown: 0, unchecked: 0,
      rows: { 'ash_prime_blueprint|': holding(1), 'ash_prime_chassis|': { ...holding(6), estimated: 6 } } }, undefined, 'ducats', { ash_prime_chassis: 6 });
    cleanup = stop;
    services.scoreInventoryNative.mockImplementation((async (owned: Map<string, OwnedRecord>) => new Map([...owned].map(([key, row]) => [key, {
      key, sellable: row.count, clearing_price: 20, sell_score: 60, patience: false, ducats: 45, plat_per_100d: 44, potential_plat: 20, raw_value: 20,
      medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral', demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
    }]))) as never);
    ws().calculationEpoch += 1;
    await vi.waitFor(() => { flushSync(); expect(ws().calculationsReady).toBe(true); expect(ws().results.map((row) => [row.slug, row.sellable, row.breaks_set])).toEqual(expect.arrayContaining([['ash_prime_blueprint', 1, 1], ['ash_prime_chassis', 6, 1]])); });
    expect(selectPicks(ws().results).map((row) => row.slug)).toEqual(['ash_prime_chassis']);
    expect(ws().listableRows.map((row) => row.slug)).toEqual(['ash_prime_chassis']);
    const review = (row: SellRow, listed = 0) => reviewRow(row, { snapshotId: 1, bulkSlugs: null, listedFor: () => listed }).proposed_quantity;
    const [chassis] = ws().listableRows;
    expect(review(chassis!)).toBe(5);
    // A send replaces the open order, so its copies are asked for again.
    expect(review(chassis!, 2)).toBe(7);
    // A part with no real spare is listed only by hand, as the player asked.
    expect(review(ws().results.find((row) => row.slug === 'ash_prime_blueprint')!)).toBeUndefined();
  });

  // Default sells the parts as their set, so its own set row is what it would show.
  it.each([['hold', 'none'], ['neutral', 'view']] as const)('judges what Default would show by its sets: %s gives %s', async (advice, expected) => {
    const verdicts = { ash_prime_set: { advice, reasons: [] } } as unknown as AdviceAnswer['verdicts'];
    const { ws, services, stop } = workspace('sell', undefined, async () => ({ verdicts, history: 'current' }), 'ducats');
    cleanup = stop;
    services.scoreInventoryNative.mockImplementation((async (owned: Map<string, OwnedRecord>) => new Map([...owned.keys()].map((key) => [key, {
      key, sellable: 1, clearing_price: 60, sell_score: 60, patience: false, ducats: 45, plat_per_100d: 44, potential_plat: 60, raw_value: 60,
      medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral', demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
    }]))) as never);
    ws().calculationEpoch += 1;
    await vi.waitFor(() => { flushSync(); expect(ws().picksPending).toBe(false); expect(ws().results).toHaveLength(2); expect(selectPicks(ws().results)).toEqual([]); expect(ws().noPicks).toBe(expected); });
  });

  // In the Ducats preset only the set count holds a set's parts back, so they
  // are not offered while it is unknown.
  const scored = (async (owned: Map<string, OwnedRecord>) => new Map([...owned].map(([key, row]) => [key, {
    key, sellable: row.count, clearing_price: 20, sell_score: 60, patience: false, ducats: 45, plat_per_100d: 44, potential_plat: 20, raw_value: 20,
    medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral', demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
  }]))) as never;
  it('keeps the last set count while the sets are counted again, and offers nothing when that fails', async () => {
    const { ws, services, stop } = workspace('sell', undefined, undefined, 'ducats');
    cleanup = stop;
    services.scoreInventoryNative.mockImplementation(scored);
    ws().calculationEpoch += 1;
    const breaks = () => ws().results.map((row) => row.breaks_set);
    await vi.waitFor(() => { flushSync(); expect(ws().calculationsReady).toBe(true); expect(breaks()).toEqual([1, 1]); });
    let fail!: (error: Error) => void;
    services.completeSets.mockImplementation(() => new Promise((_, reject) => { fail = reject; }));
    ws().calculationEpoch += 1;
    flushSync();
    await vi.waitFor(() => { flushSync(); expect(fail).toBeTruthy(); });
    expect(ws().completeResult.phase).toBe('loading');
    expect(ws().completeSets.map((set) => set.set_slug)).toEqual(['ash_prime_set']);
    expect(breaks().every((count) => count === 1)).toBe(true);
    expect(selectPicks(ws().results)).toEqual([]);
    expect(ws().listableRows).toEqual([]);
    fail(new Error('planner offline'));
    await vi.waitFor(() => { flushSync(); expect(ws().calculationError).toBe('planner offline'); });
    expect(ws().calculationsReady).toBe(false);
    // Retry counts them again.
    services.completeSets.mockImplementation(async () => [winner]);
    ws().calculationEpoch += 1;
    await vi.waitFor(() => { flushSync(); expect(ws().calculationError).toBeNull(); expect(ws().calculationsReady).toBe(true); });
    expect(breaks()).toEqual([1, 1]);
  });

  it('offers no part from the Ducats preset before the first set count', async () => {
    let count!: (sets: CompleteSet[]) => void;
    // The Spares preset scores without waiting for the sets.
    const { ws, services, filters, stop } = workspace('sell', undefined, undefined, 'spares', {}, () => new Promise((resolve) => { count = resolve; }));
    cleanup = stop;
    filters.minPrice = 3;
    services.scoreInventoryNative.mockImplementation(scored);
    ws().calculationEpoch += 1;
    await vi.waitFor(() => { flushSync(); expect(ws().calculationsReady).toBe(true); expect(count).toBeTruthy(); });
    await vi.waitFor(() => { flushSync(); expect(ws().defaultFacts.phase).toBe('done'); });
    Object.assign(filters, { activePreset: 'ducats', minPrice: 0 });
    flushSync();
    expect(ws().completeResult.phase).toBe('loading');
    expect(ws().calculationsReady).toBe(false);
    expect(ws().listableRows).toEqual([]);
    count([winner]);
    await vi.waitFor(() => { flushSync(); expect(ws().calculationsReady).toBe(true); expect(ws().results.map((row) => row.breaks_set)).toEqual([1, 1]); });
    expect(ws().listableRows).toEqual([]);
  });

  it('says nothing about ducats while no copy is placed', async () => {
    const { ws, services, stop } = workspace('baro', { snapshot_id: null, items: {}, unknown: 0, unchecked: 0, rows: {} });
    cleanup = stop;
    services.baroValue.mockResolvedValue({ fodderItems: 0, fodderDucats: 0 });
    flushSync();
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(ws().ducatStats).toBeNull();
    expect(services.baroValue).not.toHaveBeenCalled();
  });

  it('tells parts the rules hold from too few parts', async () => {
    const held = { ...holding(0), estimated: 0 };
    const { ws, services, stop } = workspace('sets', { snapshot_id: 1, items: {}, unknown: 0, unchecked: 0, rows: Object.fromEntries(winner.parts.map((part) => [`${part.slug}|`, held])) });
    cleanup = stop;
    services.setRecos.mockImplementation((async (owned: Map<string, OwnedRecord>) => ([...owned.values()].some((row) => row.count > 0) ? [{ set_slug: 'ash_prime_set' }] : [])) as never);
    await vi.waitFor(() => { flushSync(); expect(ws().setResult.phase).toBe('done'); expect(ws().noSets).toBe('held'); });
    services.setRecos.mockResolvedValue([]);
    ws().calculationEpoch += 1;
    await vi.waitFor(() => { flushSync(); expect(ws().noSets).toBe('none'); });
    // The check for held parts failing says nothing about what is owned.
    services.setRecos.mockImplementation((async (owned: Map<string, OwnedRecord>) => { if ([...owned.values()].some((row) => row.count > 0)) throw new Error('planner offline'); return []; }) as never);
    ws().calculationEpoch += 1;
    await vi.waitFor(() => { flushSync(); expect(ws().noSets).toBe('unknown'); expect(ws().heldSetsError).toBe('planner offline'); });
  });

  it('does not call a set left out for an unknown part too few parts', async () => {
    const { ws, services, stop } = workspace('sets', { snapshot_id: 1, items: {}, unknown: 1, unchecked: 0,
      rows: { 'ash_prime_blueprint|': holding(1), 'ash_prime_chassis|': { ...holding(null), estimated: null } } });
    cleanup = stop;
    services.setRecos.mockImplementation((async () => [{ set_slug: 'ash_prime_set' }]) as never);
    await vi.waitFor(() => { flushSync(); expect(ws().setResult.value).toHaveLength(1); });
    expect(ws().setRecos).toEqual([]);
    expect(ws().noSets).toBe('unknown');
  });

  // A goal whose recipe stopped resolving leaves every row estimated but none
  // available: Sell keeps its guidance and only the send waits for the goal.
  it('keeps guidance when the goal no longer resolves, and blocks only listing', () => {
    const estimated = { ...allocation, available: null };
    const { ws, stop } = workspace('sell', { snapshot_id: 1, goal_unresolved: true, issues: ['Recipe for gone_set is unresolved.'],
      items: Object.fromEntries(winner.parts.map((part) => [part.slug, estimated])),
      rows: Object.fromEntries(winner.parts.map((part) => [`${part.slug}|`, holding(null)])), unknown: 0, unchecked: 2 });
    cleanup = stop;
    flushSync();
    expect(ws().guidanceUnavailable).toBe(false);
    expect(ws().calculationError).toBeNull();
    expect(ws().guidanceOwned.size).toBe(2);
    expect(ws().guidanceAvailability.get('ash_prime_blueprint|')).toBe(1);
    expect(ws().listingBlockReason).toMatch(/crafting goal/);
    expect(ws().listingAction).toBe('keep');
    expect(ws().listingActionLabel).toBe('Review the goal');
    expect(ws().listableRows).toEqual([]);
  });

  // A set row is offered like any item, so the advisor is asked about it:
  // a set it says to hold must not head the picks.
  it('asks the advisor about the complete sets the parts make', async () => {
    const { services, stop } = workspace();
    cleanup = stop;
    await vi.waitFor(() => {
      flushSync();
      const asked = services.evaluateAdvisor.mock.calls.map((call) => ((call as unknown[])[0] as { slugs: string[] }).slugs);
      expect(asked.at(-1)).toEqual(['ash_prime_blueprint', 'ash_prime_chassis', 'ash_prime_set']);
    });
  });

  // Native advice reads the snapshot and the year of prices itself, so the page
  // names the snapshot it shows and Top picks wait for the answer.
  it('ranks Top picks on advice for the snapshot on screen, asked for once', async () => {
    let answer!: (a: AdviceAnswer) => void;
    const { ws, services, stop } = workspace('sell', undefined, () => new Promise((resolve) => { answer = resolve; }));
    cleanup = stop;
    await vi.waitFor(() => { flushSync(); expect(services.evaluateAdvisor).toHaveBeenCalled(); });
    expect(services.evaluateAdvisor.mock.calls.at(-1)).toEqual([{ slugs: expect.arrayContaining(['ash_prime_blueprint', 'ash_prime_set']), snapshot: '2026-12-01T00:00:00Z' }]);
    expect(ws().picksPending).toBe(true);
    answer({ verdicts: {}, history: 'current' });
    await vi.waitFor(() => { flushSync(); expect(ws().picksPending).toBe(false); });
    expect(ws().historyNote).toBeNull();
    expect(services.evaluateAdvisor).toHaveBeenCalledTimes(1);
  });

  it.each(['loading', 'missing'] as const)('says the price history is %s, and ranks again when it arrives with the picks kept up', async (state) => {
    let history: HistoryState = state;
    const { ws, services, stop } = workspace('sell', undefined, async () => ({ verdicts: {}, history }));
    cleanup = stop;
    await vi.waitFor(() => { flushSync(); expect(ws().historyNote).toBe(state); });
    expect(ws().picksPending).toBe(false);
    history = 'current';
    ws().reloadHistory();
    flushSync();
    expect(ws().picksPending).toBe(false);
    expect(ws().historyNote).toBe(state);
    await vi.waitFor(() => { flushSync(); expect(ws().historyNote).toBeNull(); });
    expect(services.evaluateAdvisor).toHaveBeenCalledTimes(2);
  });

  // Sell's set split changes only Sell's copies, so it must not restart the
  // session's scoring and blank its batch.
  it('does not score Trade Session again when Sell splits off a set', async () => {
    const { ws, services, stop } = workspace('session');
    cleanup = stop;
    await vi.waitFor(() => {
      flushSync();
      expect(services.scoreInventoryNative.mock.calls.some((call) => ((call as unknown[])[0] as Map<string, unknown>).has('ash_prime_set|'))).toBe(true);
      expect(ws().sessionFacts.phase).toBe('done');
    });
    expect(services.scoreInventoryNative.mock.calls.filter((call) => (call as unknown[])[4] === ws().guidanceAvailability)).toHaveLength(1);
  });

  // A scan holds a set only as its parts, so the set's own order is not on
  // any row; a send for the set replaces that order and must keep its copies.
  it('starts a set row\'s review at its free copies plus its own order', () => {
    const { ws, stop } = workspace('sell', { snapshot_id: 1, items: Object.fromEntries(winner.parts.map((part) => [part.slug, allocation])),
      rows: Object.fromEntries(winner.parts.map((part) => [`${part.slug}|`, holding(1)])), unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false, own_sets: { ash_prime_set: 2 } });
    cleanup = stop;
    flushSync();
    const set = { slug: 'ash_prime_set', key: 'ash_prime_set|', name: 'Ash Prime Set', owned: 1, sellable: 1, low_sell: 60, avg_price: 60, clearing_price: 60,
      set: { parts: [] } } as never;
    const row = reviewRow(set, { snapshotId: 1, bulkSlugs: null, listedFor: (r) => ws().listedFor(r) });
    expect(row.listed).toBe(2);
    expect(row.sellable + (row.listed ?? 0)).toBe(3);
  });

  it('does not score for Trade Session while it is closed', async () => {
    const { ws, stop } = workspace('sell');
    cleanup = stop;
    flushSync();
    await Promise.resolve();
    expect(ws().sessionFacts.phase).toBe('idle');
  });
});

// tests/fixtures/holdings, the cases native holdings answer: Sell offers each
// row exactly native's share, stages only rows native lists, adds a row's own
// listing back, and gates the send as native's counts say.
const cases = import.meta.glob('../../../../tests/fixtures/holdings/*.json', { eager: true, import: 'default' }) as Record<string, {
  name: string;
  input: { rows: Array<{ key: string; slug: string; subtype?: string | null; rank?: number | null; count: number; leveled?: number; in_use?: number }>; items: Record<string, { subtypes?: string[]; priced_rank?: number | null }>; scan: string; keep: { reserve_copies: number } };
  expect: { items?: Record<string, unknown>; ranked?: Record<string, unknown>; rows: Record<string, { identity: string; free: number | null; own_listed: number | null; estimated?: number | null }>; unknown: number; unchecked: number; goal_unresolved?: boolean };
}>;

describe('sell workspace over native holdings', () => {
  const fact = (key: string, sellable: number): ScoredInventoryFact => ({
    key, sellable, clearing_price: 10, sell_score: 20 + sellable, patience: false, ducats: null, plat_per_100d: null, potential_plat: 10 * sellable, raw_value: 10 * sellable,
    medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral', demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null },
  });
  type Case = (typeof cases)[string];
  function holdingsWorkspace(c: Case, state: Record<string, unknown> | null) {
    const owned = new Map<string, OwnedRecord>(c.input.rows.map(row => [row.key, { slug: row.slug, name: row.slug, type: 'Misc', count: row.count, subtype: row.subtype ?? null,
      kept_lvl: null, leveled: row.leveled ?? 0, ...(row.rank != null ? { rank: row.rank, in_use: row.in_use ?? 0 } : {}) }]));
    const market = { updated_at: '2026-12-01T00:00:00Z', platform: 'pc', item_count: 1, catalog_count: 0, catalog: {},
      items: Object.fromEntries(Object.entries(c.input.items).map(([slug, facts]) => [slug, { low_sell: 10, avg: 10, vol: 30, median_90d: 10,
        ...(facts.subtypes?.length ? { subtypes: facts.subtypes, by_subtype: Object.fromEntries(facts.subtypes.map(size => [size, { low_sell: 10, avg: 10, vol: 30, median_90d: 10 }])) } : {}),
        ...(facts.priced_rank ? { ranked: { rank: facts.priced_rank, low_sell: 50, avg: 50, vol: 30, median_90d: 50 } } : {}) }])),
      set_to_parts: {} } as unknown as Market;
    const services = {
      // Native scoring caps each row at the availability it is handed.
      scoreInventoryNative: vi.fn(async (rows: Map<string, OwnedRecord>, _m: unknown, _r: unknown, _s: unknown, available?: Map<string, number>) =>
        new Map([...rows.keys()].map(key => [key, fact(key, available?.get(key) ?? 0)]))),
      evaluateAdvisor: vi.fn(async () => ({ verdicts: {}, history: 'current' })), setRecos: vi.fn(async () => []), completeSets: vi.fn(async () => []),
      relicPlan: vi.fn(async () => []), baroValue: vi.fn(async () => ({})),
    };
    let ws!: ReturnType<typeof createSellWorkspace>;
    cleanup = $effect.root(() => {
      ws = createSellWorkspace({
        inventory: { resolved: { owned }, market, nativeSnapshotId: c.input.scan === 'missing' ? null : 1, pullingInventory: false, previousOwned: null } as never,
        filters: { activePreset: null, reserveCopies: c.input.keep.reserve_copies, minPrice: 0, minOwned: 0, typeFilter: 'all', hideAtLvl: HIDE_RANKED_OFF, activeTags: new Set(), columnChoice: {}, columnKey: '' } as never,
        protection: { state, error: null, matchesInventory: () => true } as never,
        listing: { wfmStatus: { unlocked: true } } as never,
        services: services as never,
        getView: () => 'sell' as never,
        getNow: () => Date.parse('2026-12-01T00:00:00Z'),
      });
    });
    return { ws, owned };
  }
  it.each(Object.values(cases).map(c => [c.name, c] as const))('%s', async (_, c) => {
    const latest = c.input.scan === 'latest';
    const state = { plan: { reserves: {}, goal: null }, snapshot_id: latest ? 1 : null, items: c.expect.items ?? {}, ranked: c.expect.ranked ?? {},
      issues: [], conflicts: false, goal_unresolved: !!c.expect.goal_unresolved, rows: c.expect.rows, protectable: [], unknown: c.expect.unknown, unchecked: c.expect.unchecked };
    const { ws, owned } = holdingsWorkspace(c, state);
    const open = latest && !c.expect.goal_unresolved && !c.expect.unknown && !c.expect.unchecked;
    if (owned.size && c.input.scan !== 'missing') await vi.waitFor(() => { flushSync(); expect(ws.calculationsReady).toBe(true); });
    flushSync();
    expect(ws.listingBlockReason === null).toBe(open);
    for (const [key, row] of Object.entries(c.expect.rows)) {
      // Trade Session plans on these: estimates, never zeros, while listing waits.
      expect(ws.guidanceAvailability.get(key), key).toBe((row.identity === 'listable' ? open ? row.free : row.estimated : 0) ?? 0);
      expect(ws.listedFor({ key, slug: '' }), key).toBe(row.own_listed ?? 0);
      expect(ws.countedFor({ key, slug: '' }), key).toBe(row.own_listed);
    }
    const listable = Object.entries(c.expect.rows).filter(([, row]) => open && row.identity === 'listable' && (row.free ?? 0) > 0).map(([key]) => key);
    expect(ws.listableRows.map(row => row.key).sort()).toEqual(listable.sort());
    for (const row of ws.listableRows) expect(row.sellable, row.key).toBe(c.expect.rows[row.key!]!.free);
  });
  // Before holdings answer, Baro and Sell count the rows whose copies are not
  // yet known. Sets, relics, items off the market and unpriced ranks never
  // have copies to know, so counting them inflated "quantities unknown".
  it.each(Object.values(cases).filter(c => c.input.rows.length).map(c => [c.name, c] as const))('counts only rows native will list while holdings are pending: %s', (_, c) => {
    const { ws } = holdingsWorkspace(c, null);
    flushSync();
    const listable = c.input.rows.filter(row => c.expect.rows[row.key]?.identity === 'listable');
    expect([...ws.unknownSlugs].sort()).toEqual([...new Set(listable.map(row => allocationId(row)))].sort());
  });
});

// "Since scan" compares what can be sold now with what the last scan could
// have sold, so both leave out kept and listed copies.
describe('sell workspace since the last scan', () => {
  const COPIES = { kept: 1, listed: 2 };
  /** `now` and `before` are copies by item; each keeps one and lists two. */
  function rescanned(now: Record<string, number>, before: Record<string, number>, { previous = {}, preset = null, sets = [] }: { previous?: Record<string, unknown>; preset?: string | null; sets?: CompleteSet[] } = {}) {
    const rows = (counts: Record<string, number>) => new Map(Object.entries(counts).map(([slug, count]) => [`${slug}|`, { ...record(slug), count }]));
    const free = (count: number) => ({ ...holding(Math.max(0, count - COPIES.kept - COPIES.listed)), estimated: count - COPIES.kept });
    const shares = (counts: Record<string, number>) => Object.fromEntries(Object.entries(counts).map(([slug, count]) => [`${slug}|`, free(count)]));
    const slugs = [...new Set([...Object.keys(now), ...Object.keys(before), 'ash_prime_set'])];
    const market = { updated_at: '2026-12-01T00:00:00Z', platform: 'pc', item_count: 1, catalog_count: 0, catalog: {}, calendar: { primes: [] },
      items: Object.fromEntries(slugs.map(slug => [slug, { low_sell: 10, avg: 14, vol: 30, median_90d: 10 }])), set_to_parts: { ash_prime_set: { name: 'Ash Prime', parts: [] } } } as unknown as Market;
    const services = {
      // Native scoring caps each row at the availability it is handed, and
      // offers every copy past the reserve when it is handed none.
      scoreInventoryNative: vi.fn(async (owned: Map<string, OwnedRecord>, _m: unknown, reserve: number, _s: unknown, available?: Map<string, number>) =>
        new Map([...owned].map(([key, row]): [string, ScoredInventoryFact] => {
          const sellable = available ? available.get(key) ?? 0 : Math.max(0, row.count - reserve);
          return [key, { key, sellable, clearing_price: 10, sell_score: 20 + sellable, patience: false, ducats: null, plat_per_100d: null, potential_plat: 10 * sellable, raw_value: 10 * sellable,
            medians_7d: [], median_90d: null, delta_90d_pct: null, timing: 'neutral', demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null } }];
        }))),
      evaluateAdvisor: vi.fn(async () => ({ verdicts: {}, history: 'current' })), setRecos: vi.fn(async () => []), completeSets: vi.fn(async () => sets),
      relicPlan: vi.fn(async () => []), baroValue: vi.fn(async () => ({})),
    };
    const owned = rows(now);
    let ws!: ReturnType<typeof createSellWorkspace>;
    cleanup = $effect.root(() => {
      ws = createSellWorkspace({
        inventory: { resolved: { owned }, market, nativeSnapshotId: 2, pullingInventory: false, previousOwned: rows(before), deltas: new Map() } as never,
        filters: { activePreset: preset, reserveCopies: COPIES.kept, minPrice: 0, minOwned: 0, typeFilter: 'all', hideAtLvl: HIDE_RANKED_OFF, activeTags: new Set(), columnChoice: {}, columnKey: '' } as never,
        protection: { state: { snapshot_id: 2, items: {}, rows: shares(now), previous: { ...shares(before), ...previous }, unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false }, error: null, matchesInventory: () => true } as never,
        listing: { wfmStatus: { unlocked: true } } as never, services: services as never,
        getView: () => 'sell' as never, getNow: () => Date.parse('2026-12-01T00:00:00Z'),
      });
    });
    return { ws, services };
  }
  async function settled(ws: ReturnType<typeof createSellWorkspace>) {
    await vi.waitFor(() => { flushSync(); expect(ws.calculationsReady).toBe(true); expect(ws.prevSummary).not.toBeNull(); });
    return { plat: ws.totalPotential - ws.prevSummary!.potential, sellable: ws.results.filter(row => row.sellable > 0).length - ws.prevSummary!.sellable };
  }

  it('shows no change when the scans hold the same copies', async () => {
    const { ws } = rescanned({ flow: 5, vigor: 3 }, { flow: 5, vigor: 3 });
    expect(await settled(ws)).toEqual({ plat: 0, sellable: 0 });
    expect(ws.totalPotential).toBe(20);
  });

  it('shows the copies gained or gone, without the listed ones', async () => {
    // Flow: 4 free, 2 before. Vigor: none free, before or now. Reach is gone, with 1 free.
    const { ws } = rescanned({ flow: 7, vigor: 3 }, { flow: 5, vigor: 2, reach: 4 });
    expect(await settled(ws)).toEqual({ plat: 10, sellable: -1 });
  });

  // A part's copies go to the set that sells better, in both scans alike.
  it('counts a complete set the same way in both scans', async () => {
    const sets = [{ ...winner, parts: winner.parts.map(part => ({ ...part, count: 1 })) }];
    const { ws } = rescanned({ ash_prime_blueprint: 4, ash_prime_chassis: 4, flow: 5 }, { ash_prime_blueprint: 4, ash_prime_chassis: 4, flow: 4 }, { sets });
    expect(await settled(ws)).toEqual({ plat: 10, sellable: 0 });
  });

  // Advice is read for the items held now, so a scan that changed cannot be
  // put through a view that shows only advised rows.
  it('leaves the change out where advice picks the rows and the scan changed', async () => {
    const { ws } = rescanned({ flow: 7 }, { flow: 5 }, { preset: 'holdsell' });
    await vi.waitFor(() => { flushSync(); expect(ws.calculationsReady).toBe(true); });
    await new Promise(resolve => setTimeout(resolve, 20));
    flushSync();
    expect(ws.prevSummary).toBeNull();
  });
});
