import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { createSellWorkspace } from './sell-workspace.svelte';
import { reviewRow } from './listing-review.svelte';
import type { CompleteSet, ScoredInventoryFact } from '../../contracts/generated/domain';
import type { Market, OwnedRecord } from '../../contracts/data';
import { allocationId } from '../../domain/market';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { History } from '../../domain/history';

const record = (slug: string): OwnedRecord => ({ slug, name: slug, count: 1, type: 'Warframe', subtype: null, kept_lvl: null, leveled: 0 });
const allocation = { owned: 1, protected: 0, estimated: 1, listed: 0, available: 1 };
const holding = (free: number | null) => ({ slug: '', rank: null, identity: 'listable', estimated: 1, free, own_listed: free == null ? null : 0 });
// A set that sells better than its parts: Sell lists the set and takes its
// parts' copies for it.
const winner: CompleteSet = {
  set_slug: 'ash_prime_set', set_name: 'Ash Prime', copies: 1, set_low_sell: 60, set_vol: 40, parts_low_sell: 40, set_wins: true,
  parts: [{ slug: 'ash_prime_blueprint', name: 'Blueprint', count: 1, required: 1, low_sell: 20 }, { slug: 'ash_prime_chassis', name: 'Chassis', count: 1, required: 1, low_sell: 20 }],
};

const history = { generated_at: '2026-12-01T00:00:00Z', start: '2025-12-01', days: 365, items: {} };

function workspace(view = 'sell', state: Record<string, unknown> = { snapshot_id: 1, items: Object.fromEntries(winner.parts.map((part) => [part.slug, allocation])),
  rows: Object.fromEntries(winner.parts.map((part) => [`${part.slug}|`, holding(1)])), unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false }, loadHistory: DesktopCapabilities['loadHistory'] = async () => null) {
  const owned = new Map(winner.parts.map((part) => [`${part.slug}|`, record(part.slug)]));
  const market = { updated_at: '2026-12-01T00:00:00Z', platform: 'pc', item_count: 3, catalog_count: 3, catalog: {},
    items: { ash_prime_blueprint: { low_sell: 20, vol: 30 }, ash_prime_chassis: { low_sell: 20, vol: 30 }, ash_prime_set: { low_sell: 60, vol: 40 } },
    calendar: { primes: [] },
    set_to_parts: { ash_prime_set: { name: 'Ash Prime', parts: winner.parts.map((part) => ({ slug: part.slug, component_name: part.name, quantity: 1 })) } } } as unknown as Market;
  const services = {
    scoreInventoryNative: vi.fn(async () => new Map()),
    evaluateAdvisor: vi.fn(async () => ({})),
    setRecos: vi.fn(async () => []),
    completeSets: vi.fn(async () => [winner]),
    relicPlan: vi.fn(async () => []),
    baroValue: vi.fn(async () => ({})),
  };
  let ws!: ReturnType<typeof createSellWorkspace>;
  const stop = $effect.root(() => {
    ws = createSellWorkspace({
      inventory: { resolved: { owned }, market, nativeSnapshotId: 1, pullingInventory: false, previousOwned: null } as never,
      filters: { activePreset: null, reserveCopies: 0, minPrice: 0, minOwned: 0, typeFilter: 'all', hideAtLvl: Infinity, activeTags: new Set(), columnChoice: {}, columnKey: '' } as never,
      protection: { state, error: null, matchesInventory: () => true } as never,
      listing: { wfmStatus: { unlocked: true } } as never,
      transport: { loadHistory } as never,
      services: services as never,
      getView: () => view as never,
      getNow: () => Date.parse('2026-12-01T00:00:00Z'),
    });
  });
  return { ws: () => ws, services, stop };
}

let cleanup: (() => void) | null = null;
afterEach(() => { cleanup?.(); cleanup = null; });

describe('sell workspace', () => {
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
    expect(ws().availability.get('ash_prime_blueprint|')).toBe(1);
    expect(ws().availability.get('ash_prime_chassis|')).toBe(1);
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
    const session = services.scoreInventoryNative.mock.calls.find((call) => (call as unknown[])[4] === ws().availability) as unknown[];
    expect((session[4] as Map<string, number>).get('ash_prime_blueprint|')).toBe(1);
    expect((session[4] as Map<string, number>).get('ash_prime_chassis|')).toBe(1);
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

  const askedWith = (services: ReturnType<typeof workspace>['services']) => services.evaluateAdvisor.mock.calls.map((call) => ((call as unknown[])[0] as { history: History | null }).history);

  // Top picks lead with the calendar's sell-now rows, and some of those need
  // the year's prices. Loaded only when Set picks opened, they reordered the
  // picks the player had already read.
  it('ranks Top picks with the price history from the first time, on Sell itself', async () => {
    const loadHistory = vi.fn(async (onCached?: (h: History) => void) => { await new Promise((done) => setTimeout(done, 20)); onCached?.(history); return history; });
    const { ws, services, stop } = workspace('sell', undefined, loadHistory);
    cleanup = stop;
    flushSync();
    expect(ws().picksPending).toBe(true);
    await vi.waitFor(() => { flushSync(); expect(ws().picksPending).toBe(false); });
    expect(askedWith(services)).toEqual([history]);
    expect(ws().historyNote).toBeNull();
    expect(loadHistory).toHaveBeenCalledTimes(1);
  });

  it('gives picks without the history when it is slow, says so, and ranks again when it lands', async () => {
    vi.useFakeTimers();
    try {
      let land!: (h: History) => void;
      const { ws, services, stop } = workspace('sell', undefined, () => new Promise((resolve) => { land = resolve; }));
      cleanup = stop;
      flushSync();
      await vi.advanceTimersByTimeAsync(1_900); flushSync();
      expect(services.evaluateAdvisor).not.toHaveBeenCalled();
      expect(ws().picksPending).toBe(true);
      await vi.advanceTimersByTimeAsync(200); flushSync();
      await vi.advanceTimersByTimeAsync(0); flushSync();
      expect(askedWith(services)).toEqual([null]);
      expect(ws().picksPending).toBe(false);
      expect(ws().historyNote).toBe('loading');
      land(history);
      await vi.advanceTimersByTimeAsync(0); flushSync();
      await vi.advanceTimersByTimeAsync(0); flushSync();
      expect(askedWith(services)).toEqual([null, history]);
      expect(ws().picksPending).toBe(false);
      expect(ws().historyNote).toBeNull();
    } finally { vi.useRealTimers(); }
  });

  it.each([['none is cached and none can be downloaded', async () => null], ['loading fails', async () => { throw new Error('ipc'); }]])('does not wait for a history when %s', async (_, loadHistory) => {
    const { ws, services, stop } = workspace('sell', undefined, loadHistory);
    cleanup = stop;
    await vi.waitFor(() => { flushSync(); expect(ws().picksPending).toBe(false); }, { timeout: 500 });
    expect(askedWith(services)).toEqual([null]);
    expect(ws().historyNote).toBe('missing');
  });

  // Months-old prices would call an old fall a current one.
  it('waits for the download rather than rank on an old cached history first', async () => {
    const old = { ...history, generated_at: '2026-10-01T00:00:00Z' };
    const { ws, services, stop } = workspace('sell', undefined, async (onCached) => { onCached?.(old); await new Promise((done) => setTimeout(done, 20)); return history; });
    cleanup = stop;
    await vi.waitFor(() => { flushSync(); expect(ws().picksPending).toBe(false); });
    expect(askedWith(services)).toEqual([history]);
  });

  it('ranks again with a history the app downloaded later, keeping the picks up meanwhile', async () => {
    const newer = { ...history, generated_at: '2026-12-02T00:00:00Z' };
    let next = history;
    const { ws, services, stop } = workspace('sell', undefined, async () => next);
    cleanup = stop;
    await vi.waitFor(() => { flushSync(); expect(ws().picksPending).toBe(false); });
    next = newer;
    ws().reloadHistory();
    flushSync();
    expect(ws().picksPending).toBe(false);
    await vi.waitFor(() => { flushSync(); expect(askedWith(services)).toEqual([history, newer]); });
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
    expect(services.scoreInventoryNative.mock.calls.filter((call) => (call as unknown[])[4] === ws().availability)).toHaveLength(1);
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
      evaluateAdvisor: vi.fn(async () => ({})), setRecos: vi.fn(async () => []), completeSets: vi.fn(async () => []),
      relicPlan: vi.fn(async () => []), baroValue: vi.fn(async () => ({})),
    };
    let ws!: ReturnType<typeof createSellWorkspace>;
    cleanup = $effect.root(() => {
      ws = createSellWorkspace({
        inventory: { resolved: { owned }, market, nativeSnapshotId: c.input.scan === 'missing' ? null : 1, pullingInventory: false, previousOwned: null } as never,
        filters: { activePreset: null, reserveCopies: c.input.keep.reserve_copies, minPrice: 0, minOwned: 0, typeFilter: 'all', hideAtLvl: Infinity, activeTags: new Set(), columnChoice: {}, columnKey: '' } as never,
        protection: { state, error: null, matchesInventory: () => true } as never,
        listing: { wfmStatus: { unlocked: true } } as never,
        transport: { loadHistory: async () => null } as never,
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
      expect(ws.availability.get(key), key).toBe(open ? row.free ?? 0 : 0);
      expect(ws.listedFor({ key, slug: '' }), key).toBe(row.own_listed ?? 0);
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
