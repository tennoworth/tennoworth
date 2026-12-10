import { afterEach, describe, expect, it, vi } from 'vitest';
import { baroValue, buildPlan, callDomain, ducatPlan, evaluateAdvisor, evaluateTradeSession, normalizeInventoryNative, relicPlan, scoreInventoryNative, setRecos, completeSets } from './domain';
import { DesktopCmdError } from '../contracts/errors';
import marketKeys from '../../../tests/fixtures/planners/market-keys.json';
import type { Market } from '../contracts/data';

afterEach(() => vi.unstubAllGlobals());
function invokeMock() {
  const invoke = vi.fn();
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
  return invoke;
}
describe('native domain transport', () => {
  it('uses the generated operation envelope and validates the returned operation', async () => {
    const invoke = invokeMock();
    invoke.mockResolvedValue({ operation: 'trade_session', result: { rows: [] } });
    const input = { candidates: [], mode: 'fast' as const, budget: 0, target: null };
    expect(await callDomain('trade_session', input)).toEqual({ rows: [] });
    expect(invoke).toHaveBeenCalledWith('evaluate_domain', { request: { operation: 'trade_session', input } });
    invoke.mockResolvedValue({ operation: 'advisor', result: {} });
    await expect(callDomain('trade_session', input)).rejects.toThrow('unexpected response');
    invoke.mockResolvedValue(null);
    await expect(callDomain('trade_session', input)).rejects.toThrow('unexpected response');
  });
  it('preserves typed native rejections without running a fallback', async () => {
    const invoke = invokeMock();
    invoke.mockRejectedValue({ code: 'busy', message: 'Try again.' });
    await expect(callDomain('advisor', { slugs: [], market: {}, history: null, now_ms: 0 })).rejects.toBeInstanceOf(DesktopCmdError);
    expect(invoke).toHaveBeenCalledTimes(1);
  });
  it('rejects trade rows that do not belong to the requested candidates', async () => {
    const invoke = invokeMock();
    invoke.mockResolvedValue({ operation: 'trade_session', result: { rows: [{ key: 'unexpected' }] } });
    await expect(evaluateTradeSession({ candidates: [], mode: 'fast', budget: 1, target: null })).rejects.toThrow('unknown item');
  });
  it('sends only requested history medians from a public-sized archive', async () => {
    const invoke = invokeMock();
    invoke.mockResolvedValue({ operation: 'advisor', result: {} });
    const median = Array.from({ length: 365 }, () => 20);
    const items = Object.fromEntries(Array.from({ length: 4_000 }, (_, i) => [`item_${i}`, { median, volume: median, subtype: null }]));
    await evaluateAdvisor({ slugs: ['item_1', 'item_1'], now_ms: 0,
      market: { items: { item_1: { median_now: 20 }, unrelated: { median_now: 50 } }, usage: { unrelated: 'large' }, calendar: {}, set_to_parts: {} },
      history: { start: '2025-01-01', items } });
    const input = invoke.mock.calls[0][1].request.input;
    expect(input.slugs).toEqual(['item_1']);
    expect(input.history).toEqual({ start: '2025-01-01', items: { item_1: { median } } });
    expect(input.market).toEqual({ items: { item_1: { median_now: 20 } }, calendar: {}, set_to_parts: {} });
    expect(JSON.stringify(input).length).toBeLessThan(2_000);
  });

});

describe('fish sizes', () => {
  const tier = { avg: 12, low_sell: 11, low5_avg: 12, low20_avg: 13, top_buy: 9, vol: 4, ratio: 0.5, buys: 1, sells: 2, median_now: 12, median_90d: 12 };
  const market = { updated_at: 'now', items: {
    yogwun: { avg: 2, low_sell: 2, top_buy: 1, vol: 60, ratio: 1, buys: 3, sells: 9, subtypes: ['small', 'large'], by_subtype: { small: { ...tier, low_sell: 2 }, large: tier } },
    vitality: { avg: 3, low_sell: 3, top_buy: 1, vol: 90, ratio: 1, buys: 3, sells: 9 },
  } } as unknown as Market;

  it('scans read sizes against the snapshot\'s priced subtypes', async () => {
    const invoke = invokeMock();
    invoke.mockResolvedValue({ operation: 'normalize_inventory', result: { owned: [], unresolved: {}, flat_count: 0 } });
    await normalizeInventoryNative({}, { uniqueToInfo: new Map() }, market);
    expect(invoke.mock.calls[0][1].request.input.market.subtypes).toEqual({ yogwun: ['small', 'large'] });
  });

  it('scoring prices each size by its own tier, under its owned key', async () => {
    const invoke = invokeMock();
    invoke.mockResolvedValue({ operation: 'score_inventory', result: [] });
    const rec = (slug: string, subtype: string | null) => ({ slug, name: slug, type: 'Fish', count: 1, subtype, kept_lvl: null, leveled: 0 });
    await scoreInventoryNative(new Map([
      ['yogwun|small', rec('yogwun', 'small')], ['yogwun|large', rec('yogwun', 'large')], ['vitality|', rec('vitality', null)],
    ]), market, 0, false);
    const items = invoke.mock.calls[0][1].request.input.market.items;
    expect(Object.keys(items).sort()).toEqual(['vitality', 'yogwun|large', 'yogwun|small']);
    expect([items['yogwun|large'].low_sell, items['yogwun|small'].low_sell, items.vitality.low_sell]).toEqual([11, 2, 3]);
  });

  it('scoring prices a ranked row by its rank\'s tier, and skips a rank the snapshot does not price', async () => {
    const invoke = invokeMock();
    invoke.mockResolvedValue({ operation: 'score_inventory', result: [] });
    const ranked = { ...market, items: { ...market.items, vitality: { ...market.items.vitality, ranked: { ...tier, rank: 10, low_sell: 40 } } } } as Market;
    const rec = (rank?: number) => ({ slug: 'vitality', name: 'Vitality', type: 'Mods', count: 2, subtype: null, kept_lvl: null, leveled: 0, rank, in_use: rank ? 1 : undefined });
    await scoreInventoryNative(new Map([['vitality|', rec()], ['vitality||10', rec(10)], ['vitality||3', rec(3)]]), ranked, 0, false);
    const input = invoke.mock.calls[0][1].request.input;
    expect(Object.keys(input.market.items).sort()).toEqual(['vitality', 'vitality||10']);
    expect([input.market.items.vitality.low_sell, input.market.items['vitality||10'].low_sell]).toEqual([3, 40]);
    expect(input.owned[1][1]).toMatchObject({ rank: 10, in_use: 1 });
  });

  it('planners count unranked copies only', async () => {
    const invoke = invokeMock();
    invoke.mockResolvedValue({ operation: 'set_recos', result: [] });
    const rec = (rank?: number) => ({ slug: 'vitality', name: 'Vitality', type: 'Mods', count: 2, subtype: null, kept_lvl: null, leveled: 0, rank });
    await setRecos(new Map([['vitality|', rec()], ['vitality||10', rec(10)]]), market);
    expect(invoke.mock.calls[0][1].request.input.owned).toEqual([{ slug: 'vitality', name: 'Vitality', count: 2, subtype: null }]);
  });
});

describe('planner requests', () => {
  it('send each planner only the snapshot keys the native tests check it reads', async () => {
    const invoke = vi.fn(async (_cmd: string, args: { request: { operation: string } }) => ({
      operation: args.request.operation,
      result: args.request.operation === 'ducat_plan' ? { candidates: [], plan: { picks: [], heldBack: [] } } : [],
    }));
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
    const market = { updated_at: 'now', items: { a: {} }, set_to_parts: {}, relic_rewards: {}, catalog: {}, path_to_info: {}, recipes: {}, usage_history: {} } as unknown as Market;
    const owned = new Map([['a', { slug: 'a', name: 'A', count: 1, subtype: null, type: 'Misc', kept_lvl: null, leveled: 0 }]]);
    await relicPlan(new Map([['relic', { ...owned.get('a')!, subtype: 'intact' }]]), market);
    await setRecos(owned, market);
    await completeSets(owned, market);
    await ducatPlan(owned, market, 0);
    await baroValue([], market, owned);
    await buildPlan('a_set', 'A', [], market, owned, null);
    const sent = Object.fromEntries(invoke.mock.calls.map(([, { request }]) => [request.operation, Object.keys((request as unknown as { input: { market: object } }).input.market).sort()]));
    // baro_stock_rank is a view op, not a desktop planner; market-browse.test.ts covers it.
    const planners = Object.entries(marketKeys).filter(([operation]) => operation !== 'baro_stock_rank');
    expect(sent).toEqual(Object.fromEntries(planners.map(([operation, keys]) => [operation, [...keys].sort()])));
    // The scrap plan's keep-above line is the native default.
    expect(invoke.mock.calls.find(([, { request }]) => request.operation === 'ducat_plan')?.[1].request).toMatchObject({ input: { keepAbove: null } });
  });

  it('keeps a missing snapshot missing', async () => {
    const invoke = vi.fn(async () => ({ operation: 'relic_plan', result: [] }));
    vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
    await relicPlan(null, null);
    expect(invoke).toHaveBeenCalledWith('evaluate_domain', { request: { operation: 'relic_plan', input: { owned: [], market: null, limit: 3 } } });
  });
});


it('sends the relic plan only the reward tables of relics the player holds intact', async () => {
  const invoke = vi.fn(async (_cmd: string, args: { request: { operation: string } }) => ({ operation: args.request.operation, result: [] }));
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
  const table = [{ reward_slug: 'part', reward_name: 'Part', rarity: 'rare', chance: 2 }];
  const market = { items: {}, relic_rewards: { held_relic: table, radiant_relic: table, other_relic: table } } as unknown as Market;
  const row = (slug: string, subtype: string) => ({ slug, name: slug, count: 1, subtype, type: 'Relics', kept_lvl: null, leveled: 0 });
  await relicPlan(new Map([['held_relic|intact', row('held_relic', 'intact')], ['radiant_relic|radiant', row('radiant_relic', 'radiant')]]), market);
  const rewards = (call: number) => Object.keys((invoke.mock.calls[call][1].request as unknown as { input: { market: { relic_rewards: object } } }).input.market.relic_rewards);
  expect(invoke.mock.calls[0][1].request).toMatchObject({ input: { market: { relic_rewards: { held_relic: table } } } });
  expect(rewards(0)).toEqual(['held_relic']);
  // No call at all when no relic is held intact.
  await expect(relicPlan(new Map([['radiant_relic|radiant', row('radiant_relic', 'radiant')]]), market)).resolves.toEqual([]);
  expect(invoke).toHaveBeenCalledTimes(1);
});
it('keeps planner payloads below the large-inventory budget and excludes unrelated item metadata', async () => {
  const invoke = vi.fn(async (_cmd: string, args: any) => ({ operation: args.request.operation, result: [] }));
  vi.stubGlobal('__TAURI_INTERNALS__', { invoke });
  const items = Object.fromEntries(Array.from({ length: 2700 }, (_, i) => ['item_' + i, {
    low_sell: 10, median_now: 12, median_90d: 11, avg: 12, vol: 20, ducats: 15, top_buy: 9,
    medians_7d: Array(100).fill(11), tags: Array(20).fill('unrelated'),
  }]));
  const market = { items, set_to_parts: {} } as unknown as Market;
  await setRecos(new Map(), market);
  const input = invoke.mock.calls[0][1].request.input;
  expect(JSON.stringify(input).length).toBeLessThan(400_000);
  expect(input.market.items.item_0).not.toHaveProperty('medians_7d');
  expect(input.market.items.item_0).not.toHaveProperty('tags');
});
