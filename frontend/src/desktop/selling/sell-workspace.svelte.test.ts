import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { createSellWorkspace } from './sell-workspace.svelte';
import type { CompleteSet } from '../../contracts/generated/domain';
import type { Market, OwnedRecord } from '../../contracts/data';

const record = (slug: string): OwnedRecord => ({ slug, name: slug, count: 1, type: 'Warframe', subtype: null, kept_lvl: null, leveled: 0 });
const allocation = { owned: 1, protected: 0, estimated: 1, listed: 0, available: 1 };
// A set that sells better than its parts: Sell lists the set and takes its
// parts' copies for it.
const winner: CompleteSet = {
  set_slug: 'ash_prime_set', set_name: 'Ash Prime', copies: 1, set_low_sell: 60, set_vol: 40, parts_low_sell: 40, set_wins: true,
  parts: [{ slug: 'ash_prime_blueprint', name: 'Blueprint', count: 1, required: 1, low_sell: 20 }, { slug: 'ash_prime_chassis', name: 'Chassis', count: 1, required: 1, low_sell: 20 }],
};

function workspace(view = 'sell', state: Record<string, unknown> = { snapshot_id: 1, items: Object.fromEntries(winner.parts.map((part) => [part.slug, allocation])) }) {
  const owned = new Map(winner.parts.map((part) => [`${part.slug}|`, record(part.slug)]));
  const market = { updated_at: '2026-12-01T00:00:00Z', platform: 'pc', item_count: 3, catalog_count: 3, catalog: {},
    items: { ash_prime_blueprint: { low_sell: 20, vol: 30 }, ash_prime_chassis: { low_sell: 20, vol: 30 }, ash_prime_set: { low_sell: 60, vol: 40 } },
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
      transport: { loadHistory: async () => null } as never,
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
  // the parts' copies from before Sell's winning sets take them. Reading
  // Sell's own split left every part of a winning set at 0, and the set the
  // player should sell first vanished from the batch.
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
    const session = services.scoreInventoryNative.mock.calls.filter((call) => !((call as unknown[])[0] as Map<string, unknown>).has('ash_prime_set|')).at(-1) as unknown[];
    expect((session[4] as Map<string, number>).get('ash_prime_blueprint|')).toBe(1);
    expect((session[4] as Map<string, number>).get('ash_prime_chassis|')).toBe(1);
  });

  // A goal whose recipe stopped resolving leaves every row estimated but none
  // available: Sell keeps its guidance and only the send waits for the goal.
  it('keeps guidance when the goal no longer resolves, and blocks only listing', () => {
    const estimated = { ...allocation, available: null };
    const { ws, stop } = workspace('sell', { snapshot_id: 1, goal_unresolved: true, issues: ['Recipe for gone_set is unresolved.'],
      items: Object.fromEntries(winner.parts.map((part) => [part.slug, estimated])) });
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

  it('does not score for Trade Session while it is closed', async () => {
    const { ws, stop } = workspace('sell');
    cleanup = stop;
    flushSync();
    await Promise.resolve();
    expect(ws().sessionFacts.phase).toBe('idle');
  });
});
