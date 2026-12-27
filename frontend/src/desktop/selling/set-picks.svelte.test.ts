import { flushSync } from 'svelte';
import { expect, it, vi } from 'vitest';
import type { Market, OwnedRecord } from '../../contracts/data';
import type { SellRow } from '../../contracts/selling';
import type { CompleteSet, ScoredInventoryFact, SetReco, Verdict } from '../../contracts/generated/domain';
import { createSetPicks, type SetPick } from './set-picks.svelte';

const entry = (low: number) => ({ avg: low, low_sell: low, low5_avg: low, top_buy: 1, vol: 20, ratio: 1, buys: 1, sells: 1 });
const market = { items: { x_set: entry(60), a: entry(10), b: entry(20) } } as unknown as Market;
const rec = (slug: string, count: number): OwnedRecord => ({ slug, name: `X Prime ${slug.toUpperCase()}`, count, type: 'Weapon', subtype: null, kept_lvl: null, leveled: 0 });
const fact = (key: string, sellable: number, timing: ScoredInventoryFact['timing'] = 'neutral'): ScoredInventoryFact => ({ key, sellable, clearing_price: 10, sell_score: 20, patience: false, ducats: null, plat_per_100d: null,
  potential_plat: 20, raw_value: 20, medians_7d: [], median_90d: null, delta_90d_pct: null, timing, demand: { usage: null, inherited: false, liquidity: 'sells-today', band: null } });
const parts = [{ slug: 'a', name: 'X Prime A', count: 5, required: 2, low_sell: 10 }, { slug: 'b', name: 'X Prime B', count: 3, required: 1, low_sell: 20 }];
const sets: CompleteSet = { set_slug: 'x_set', set_name: 'X Prime', copies: 2, set_price: 60, set_vol: 20, parts_price: 40, set_wins: true, parts };

async function pickOf(reco: Partial<SetReco>, { complete = [], timing = {}, advice = new Map(), listed = {} }: { complete?: CompleteSet[]; timing?: Record<string, ScoredInventoryFact['timing']>; advice?: Map<string, Verdict>; listed?: Record<string, number> } = {}): Promise<SetPick> {
  const sellable = new Map([['a|', rec('a', 5)], ['b|', rec('b', 3)]]);
  const full = { set_slug: 'x_set', set_name: 'X Prime', parts, net_plat: 1, ...reco } as SetReco;
  let picks!: ReturnType<typeof createSetPicks>;
  const stop = $effect.root(() => {
    picks = createSetPicks({
      active: true, epoch: 0, market, recos: [full], completeSets: complete, setsPhase: 'done', setsError: null, sellable, copies: new Map([['a|', 5], ['b|', 3]]),
      facts: new Map([['a|', fact('a|', 5, timing.a)], ['b|', fact('b|', 3, timing.b)]]), advice, listedFor: (row: SellRow) => listed[row.slug] ?? 0,
    }, { scoreInventoryNative: async (owned) => new Map([...owned.keys()].map((key) => [key, fact(key, 2, timing.set)])) });
  });
  flushSync();
  await vi.waitFor(() => expect(picks.settled).toBe(true));
  const pick = picks.picks.get('x_set')!;
  stop();
  return pick;
}
const spare = (slug: string, count: number, vol = 20) => ({ slug, name: `X Prime ${slug.toUpperCase()}`, count, price: 10, vol });
const listed = (pick: SetPick) => pick.rows.map((row) => [row.slug, row.proposed_quantity ?? row.sellable, row.chosen ?? false]);

it('offers the spares, keeping the copies the set still needs', async () => {
  const pick = await pickOf({ kind: 'extras', spares: [spare('a', 3)] });
  expect(pick.action).toBe('list_spares');
  expect(listed(pick)).toEqual([['a', 3, false]]);
});

it('takes the slowest part from those Sell does not wait on', async () => {
  const reco = { kind: 'extras' as const, spares: [spare('a', 3, 4), spare('b', 2, 40)] };
  const read = ({ sellVol, slowestPart }: SetPick) => [sellVol, slowestPart];
  expect(read(await pickOf(reco))).toEqual([4, 'X Prime A']);
  expect(read(await pickOf(reco, { timing: { a: 'hold' } }))).toEqual([40, undefined]);
});

it('keeps what is already on the part\'s own listing on it', async () => {
  const pick = await pickOf({ kind: 'extras', spares: [spare('a', 3)] }, { listed: { a: 2 } });
  expect(listed(pick)).toEqual([['a', 5, false]]);
});

it('says to wait where Sell does, and names the reason', async () => {
  const pick = await pickOf({ kind: 'extras', spares: [spare('a', 3)] }, { timing: { a: 'hold' } });
  expect(pick.action).toBe('wait');
  expect(pick.waits).toEqual([{ slug: 'a', name: 'X Prime A', why: 'dip near 90-day low' }]);
  expect(listed(pick)).toEqual([['a', 3, true]]);
});

it('sells the sets with only the copies past them as spares', async () => {
  const pick = await pickOf({ kind: 'complete-with-extras', set_wins: true, sets: 2, spares: [spare('a', 1), spare('b', 1)] }, { complete: [sets] });
  expect(pick.action).toBe('sell_sets');
  expect(listed(pick)).toEqual([['x_set', 2, false], ['a', 1, false], ['b', 1, false]]);
  // The review may raise a spare no further than the sets leave.
  expect(pick.rows.map((row) => row.sellable)).toEqual([2, 1, 1]);
});

it('leaves the spares to list while Sell waits on the set', async () => {
  const hold: Verdict = { advice: 'hold', cause: { kind: 'post_vault', days: 5 }, reasons: ['vaulted'] };
  const pick = await pickOf({ kind: 'complete-with-extras', set_wins: true, sets: 2, spares: [spare('a', 1)] }, { complete: [sets], advice: new Map([['x_set', hold]]) });
  expect(pick.action).toBe('list_spares');
  expect(pick.waits.map((w) => w.why)).toEqual(['vaulted 5 d ago']);
});

// The figure beside "List spares" is what the button lists: a set Sell waits
// on, and a spare it waits on, are not platinum to list now.
it('values a row by what it says to list', async () => {
  const hold: Verdict = { advice: 'hold', cause: { kind: 'post_vault', days: 5 }, reasons: ['vaulted'] };
  const whole = { kind: 'complete-with-extras' as const, set_wins: true, sets: 2, set_price: 60, net_plat: 140, spares: [spare('a', 1), spare('b', 1)] };
  const all = await pickOf(whole, { complete: [sets] });
  expect([all.plat, all.partsPlat]).toEqual([140, 20]);
  const later = await pickOf(whole, { complete: [sets], advice: new Map([['x_set', hold]]) });
  expect([later.action, later.plat, later.partsPlat]).toEqual(['list_spares', 20, 20]);
  const one = await pickOf(whole, { complete: [sets], advice: new Map([['x_set', hold]]), timing: { b: 'hold' } });
  expect([one.action, one.plat, one.partsPlat]).toEqual(['list_spares', 10, 10]);
  // Waiting on everything keeps the whole value: what List anyway would list.
  const none = await pickOf(whole, { complete: [sets], advice: new Map([['x_set', hold]]), timing: { a: 'hold', b: 'hold' } });
  expect([none.action, none.plat, none.partsPlat]).toEqual(['wait', 140, 20]);
});

// Set picks' rows and Sell's sets come from two calculations.
it('says a set that beats its parts is not ready, or failed, while Sell has no row for it', () => {
  const reco = { kind: 'complete-with-extras', set_wins: true, sets: 2, set_price: 60, set_slug: 'x_set', set_name: 'X Prime', parts, net_plat: 120, spares: [] } as SetReco;
  const read = (setsPhase: 'loading' | 'error', setsError: string | null) => {
    let picks!: ReturnType<typeof createSetPicks>;
    const stop = $effect.root(() => {
      picks = createSetPicks({ active: true, epoch: 0, market, recos: [reco], completeSets: [], setsPhase, setsError, sellable: new Map([['a|', rec('a', 5)], ['b|', rec('b', 3)]]), copies: new Map([['a|', 5], ['b|', 3]]),
        facts: new Map(), advice: new Map(), listedFor: () => 0 }, { scoreInventoryNative: async () => new Map() });
    });
    flushSync();
    const state = [picks.settled, picks.error];
    stop();
    return state;
  };
  expect(read('loading', null)).toEqual([false, null]);
  expect(read('error', 'planner offline')).toEqual([true, 'planner offline']);
});

it('ranks the rows by that value and totals what there is to list', async () => {
  const hold: Verdict = { advice: 'hold', cause: { kind: 'post_vault', days: 5 }, reasons: ['vaulted'] };
  const waiting = { kind: 'complete-with-extras', set_slug: 'x_set', set_name: 'X Prime', parts, set_wins: true, sets: 2, set_price: 60, net_plat: 130, spares: [spare('a', 1)] } as SetReco;
  const other = { kind: 'extras', set_slug: 'y_set', set_name: 'Y Prime', parts: [], net_plat: 30, spares: [spare('b', 3)] } as unknown as SetReco;
  let picks!: ReturnType<typeof createSetPicks>;
  const stop = $effect.root(() => {
    picks = createSetPicks({ active: true, epoch: 0, market, recos: [waiting, other], completeSets: [sets], setsPhase: 'done', setsError: null, sellable: new Map([['a|', rec('a', 5)], ['b|', rec('b', 5)]]), copies: new Map([['a|', 5], ['b|', 5]]),
      facts: new Map([['a|', fact('a|', 5)], ['b|', fact('b|', 5)]]), advice: new Map([['x_set', hold]]), listedFor: () => 0 }, { scoreInventoryNative: async (owned) => new Map([...owned.keys()].map((key) => [key, fact(key, 2)])) });
  });
  flushSync();
  await vi.waitFor(() => expect(picks.settled).toBe(true));
  expect(picks.recos.map((r) => r.set_slug)).toEqual(['y_set', 'x_set']);
  expect(picks.toList).toBe(40);
  stop();
});

// Buying the last part for a set to hold is not something to do now.
it('places a set to complete that waits after the rows to list, and says it waits', async () => {
  const hold: Verdict = { advice: 'hold', cause: { kind: 'post_vault', days: 5 }, reasons: ['vaulted'] };
  const unfinished = { kind: 'near-complete', set_slug: 'x_set', set_name: 'X Prime', parts, net_plat: 80 } as unknown as SetReco;
  const other = { kind: 'extras', set_slug: 'y_set', set_name: 'Y Prime', parts: [], net_plat: 30, spares: [spare('b', 3)] } as unknown as SetReco;
  const read = async (advice: Map<string, Verdict>) => {
    let picks!: ReturnType<typeof createSetPicks>;
    const stop = $effect.root(() => {
      picks = createSetPicks({ active: true, epoch: 0, market, recos: [unfinished, other], completeSets: [], setsPhase: 'done', setsError: null, sellable: new Map([['b|', rec('b', 5)]]), copies: new Map([['b|', 5]]),
        facts: new Map([['b|', fact('b|', 5)]]), advice, listedFor: () => 0 }, { scoreInventoryNative: async () => new Map() });
    });
    flushSync();
    await vi.waitFor(() => expect(picks.settled).toBe(true));
    const out = [picks.recos.map((r) => r.set_slug), picks.picks.get('x_set')!.action, picks.picks.get('x_set')!.waiting];
    stop();
    return out;
  };
  expect(await read(new Map())).toEqual([['x_set', 'y_set'], 'complete_set', false]);
  expect(await read(new Map([['x_set', hold]]))).toEqual([['y_set', 'x_set'], 'complete_set', true]);
});
