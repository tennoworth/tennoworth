const sources = { loadMarket: async () => { throw new Error('offline'); }, loadCatalogs: vi.fn(), normalizeInventory: vi.fn() };
import { describe, expect, expectTypeOf, it, vi } from 'vitest';
import { InventoryController } from './controller.svelte';
import { ListingController } from '../selling/controller.svelte';
import { FilterController } from '../selling/filters.svelte';
import { DesktopCmdError } from '../../contracts/errors';
import type { StateStore } from '../../contracts/state-store';
import type { Snapshot } from '../../adapters/state-store';
import type { Market, PendingPlan } from '../../contracts/data';
import type { PresetName } from '../../domain/presets';


function store(snapshot: Snapshot | null = null, settings: Record<string, string> = {}): StateStore {
  return {
    mode: 'local', hydrate: async () => {}, getSetting: key => settings[key] ?? null,
    setSetting: async (key, value) => { settings[key] = value; },
    loadSnapshot: async () => snapshot, saveSnapshot: vi.fn(), clearSnapshot: vi.fn(),
  };
}
const snapshot: Snapshot = { nativeSnapshotId: 1, ts: 100, invName: 'saved', rivens: [], owned: new Map([
  ['item', { slug: 'item', name: 'Item', type: 'Mods', count: 3, leveled: 1, kept_lvl: 5, subtype: null }],
]) };

describe('inventory lifecycle', () => {
  it('is not "restored" until startup has looked for a saved scan, whatever it found', async () => {
    for (const saved of [snapshot, null]) {
      const c = new InventoryController(store(saved), {
        loadCachedMarket: async () => null, refreshMarket: async () => ({ updated: false, updatedAt: null, etag: null }),
        fetchInventory: vi.fn(),
      }, sources);
      // Until then "no inventory" is unknown, not empty: the shell shows the
      // workspace with placeholders rather than the first-run page.
      expect(c.restored).toBe(false);
      const log = vi.spyOn(console, 'error').mockImplementation(() => {});
      try {
        const restoring = c.restore();
        expect(c.restored).toBe(false);
        await restoring;
      } finally { log.mockRestore(); }
      expect(c.restored).toBe(true);
    }
  });

  it('keeps restored quantities and ranked copies visible when prices cannot load', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      const c = new InventoryController(store(snapshot), {
        loadCachedMarket: async () => null, refreshMarket: async () => ({ updated: false, updatedAt: null, etag: null }),
        fetchInventory: vi.fn(),
      }, sources);
      await c.restore();
      expect(c.phase).toBe('done');
      expect(c.resolved.owned.get('item')).toEqual(snapshot.owned.get('item'));
      expect(c.marketLoadError).toContain('saved inventory');
    } finally { log.mockRestore(); }
  });

  // The failed snapshot offers Reload market. A press loads it once, the way
  // startup does; a second press while it runs is ignored, and the error
  // stays until the snapshot lands.
  it('reloads a market that failed to load, once per press, keeping the error until it lands', async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      let answer!: (market: Market) => void;
      const loadMarket = vi.fn(async (): Promise<Market> => { throw new Error('offline'); });
      const c = new InventoryController(store(snapshot), {
        loadCachedMarket: async () => null, refreshMarket: async () => ({ updated: false, updatedAt: null, etag: null }),
        fetchInventory: vi.fn(),
      }, { ...sources, loadMarket });
      await c.restore();
      expect(c.marketLoadError).not.toBeNull();
      loadMarket.mockClear();
      loadMarket.mockImplementationOnce(() => { throw new Error('still offline'); });
      await c.reloadMarket();
      expect(loadMarket).toHaveBeenCalledOnce();
      expect(c.marketLoadError).not.toBeNull();
      expect(c.marketReloading).toBe(false);
      loadMarket.mockClear();
      loadMarket.mockImplementationOnce(() => new Promise<Market>((done) => { answer = done; }));
      const first = c.reloadMarket();
      const second = c.reloadMarket();
      expect(c.marketReloading).toBe(true);
      expect(c.marketLoadError).not.toBeNull();
      const market = { items: {}, updated_at: '2026-12-11T00:00:00Z' } as unknown as Market;
      await vi.waitFor(() => expect(loadMarket).toHaveBeenCalled());
      answer(market);
      await Promise.all([first, second]);
      expect(loadMarket).toHaveBeenCalledOnce();
      expect(c.market).toBe(market);
      expect(c.marketLoadError).toBeNull();
      expect(c.marketReloading).toBe(false);
    } finally { log.mockRestore(); }
  });

  it('rejects overlapping scans and keeps an actionable failure for retry', async () => {
    let fail!: (error: Error) => void;
    const fetchInventory = vi.fn(() => new Promise<{ data: import('../../contracts/data').Inventory; snapshotId: number | null }>((_, reject) => { fail = reject; }));
    const c = new InventoryController(store(), { fetchInventory, loadCachedMarket: vi.fn(), refreshMarket: vi.fn() }, sources);
    const pending = c.pullInventory();
    await c.pullInventory();
    expect(fetchInventory).toHaveBeenCalledTimes(1);
    fail(new Error('Warframe is not running'));
    await pending;
    expect(c.pullingInventory).toBe(false);
    expect(c.pullError).toBe('Warframe is not running');
  });

  // With no market and no error the price-built views would wait with no way
  // forward, so every market load that fails leaves its error until one lands.
  it('keeps a failed market load from a scan or a first-run preload, and clears it once one lands', async () => {
    const scanned = new InventoryController(store(), { fetchInventory: vi.fn(), loadCachedMarket: vi.fn(), refreshMarket: vi.fn() }, sources);
    scanned.catalogs = { uniqueToInfo: new Map() };
    await scanned.handleInventory({ name: 'scan', data: {} as import('../../contracts/data').Inventory }).catch(() => {});
    expect(scanned.market).toBeNull();
    expect(scanned.marketLoadError).toContain('Couldn’t load the price snapshot');

    // A restore that already failed keeps its own words and is not fetched again.
    const restoreLoads = vi.fn(async () => { throw new Error('offline'); });
    const restored = new InventoryController(store(snapshot), { fetchInventory: vi.fn(), loadCachedMarket: vi.fn(), refreshMarket: vi.fn() }, { ...sources, loadMarket: restoreLoads });
    await restored.restore();
    const restoreMessage = restored.marketLoadError;
    expect(restoreMessage).toContain('Your saved inventory is shown below');
    await restored.preloadMarket();
    expect(restored.marketLoadError).toBe(restoreMessage);
    expect(restoreLoads).toHaveBeenCalledTimes(1);

    let online = false;
    const firstRun = new InventoryController(store(), { fetchInventory: vi.fn(), loadCachedMarket: vi.fn(), refreshMarket: vi.fn() },
      { ...sources, loadMarket: async () => { if (!online) throw new Error('offline'); return { items: {} } as Market; } });
    await firstRun.preloadMarket();
    expect(firstRun.marketLoadError).toContain('Prices will be unavailable until it loads');
    online = true;
    await firstRun.reloadMarket();
    expect(firstRun.market).not.toBeNull();
    expect(firstRun.marketLoadError).toBeNull();
  });

});

describe('listing lifecycle', () => {
  it('preserves the pending plan when resuming requires authentication', async () => {
    const requestAuth = vi.fn();
    const c = new ListingController({ getPendingPlan: vi.fn().mockResolvedValue(null), resumePendingPlan: async () => { throw new DesktopCmdError('needs_unlock', 'Unlock'); }, discardPendingPlan: vi.fn(), status: vi.fn(), logout: vi.fn() }, requestAuth);
    const plan = { plan_id: 'pending', started_at: '2026-09-08', items: [] } as PendingPlan;
    c.pendingPlan = plan;
    await c.doResume();
    expect(c.pendingPlan?.plan_id).toBe('pending');
    expect(c.resumePhase).toBe('idle');
    expect(requestAuth).toHaveBeenCalledWith('needs_unlock');
  });

  it('does not report a failed logout as success or discard the review', async () => {
    const c = new ListingController({ getPendingPlan: vi.fn().mockResolvedValue(null), resumePendingPlan: vi.fn(), discardPendingPlan: vi.fn(), status: async () => { throw new Error('unavailable'); }, logout: async () => { throw new Error('failed'); } }, vi.fn());
    c.wfmStatus = { logged_in: true, unlocked: true };
    c.listingOpen = true;
    await expect(c.handleWfmLogout()).rejects.toThrow('failed');
    expect(c.wfmStatus?.unlocked).toBe(true);
    expect(c.listingOpen).toBe(true);
  });

  it('shows the saved batch when logout is refused to keep it', async () => {
    const plan = { plan_id: 'saved', started_at: '2026-09-08', items: [] } as PendingPlan;
    const refusal = new DesktopCmdError('pending_plan', 'A listing batch is still saved on this device. Resume or discard it before signing out.');
    const c = new ListingController({ getPendingPlan: vi.fn().mockResolvedValue(plan), resumePendingPlan: vi.fn(), discardPendingPlan: vi.fn(), status: async () => ({ logged_in: true, unlocked: true }), logout: async () => { throw refusal; } }, vi.fn());
    c.wfmStatus = { logged_in: true, unlocked: true };
    await expect(c.handleWfmLogout()).rejects.toBe(refusal);
    expect(c.pendingPlan?.plan_id).toBe('saved');
    expect(c.wfmStatus?.logged_in).toBe(true);
  });
});

it('restores filter preferences and preserves reserves when changing presets', async () => {
  const save = vi.fn(async (count: number) => count);
  const c = new FilterController(store(null, { view: 'orders' }), 3, save);
  expect(c.reserveCopies).toBe(3);
  expect(c.view).toBe('orders');
  c.applyPreset('default');
  expect(c.reserveCopies).toBe(3);
  // Every preset lookup reads the active name as a key of PRESETS, so a name
  // outside the table must not type-check.
  expectTypeOf(c.activePreset).toEqualTypeOf<PresetName | null>();
  for (const raw of ['-1', '1000001', '2abc', '1.5', '']) expect(await c.setReserveCopies(raw), raw).toEqual({ kind: 'range' });
  expect(save).not.toHaveBeenCalled();
  expect(c.reserveCopies).toBe(3);
  expect(await c.setReserveCopies('0')).toBeNull();
  expect(save).toHaveBeenCalledWith(0);
  expect(c.reserveCopies).toBe(0);
});

it('keeps the count and reports the native reason when a save is refused', async () => {
  const save = vi.fn(async (): Promise<number> => { throw new Error('Wait for the current listing operation before changing protection.'); });
  const c = new FilterController(store(), 2, save);
  expect(await c.setReserveCopies(5)).toEqual({ kind: 'refused', message: 'Wait for the current listing operation before changing protection.' });
  expect(c.reserveCopies).toBe(2);
});

it('preserves the saved inventory when native normalization fails', async () => {
  const log = vi.spyOn(console, 'error').mockImplementation(() => {});
  try {
    const storage = store(snapshot);
    const c = new InventoryController(storage, {
      fetchInventory: vi.fn(), loadCachedMarket: vi.fn(), refreshMarket: vi.fn(),
    }, { ...sources, normalizeInventory: async () => { throw new Error('Inventory count is invalid'); } });
    c.market = { items: {} } as import('../../contracts/data').Market;
    c.catalogs = { uniqueToInfo: new Map() };
    await c.handleInventory({ name: 'scan', data: {} });
    expect(c.phase).toBe('error');
    expect(c.error).toBe('Inventory count is invalid');
    expect(storage.saveSnapshot).not.toHaveBeenCalled();
  } finally { log.mockRestore(); }
});

function deferred<T>() {
  let resolve!: (value: T) => void;
  let reject!: (error: unknown) => void;
  return { promise: new Promise<T>((yes, no) => { resolve = yes; reject = no; }), resolve, reject };
}
function normalized(name: string) {
  return { owned: new Map([[name, { ...snapshot.owned.get('item')!, slug: name, name }]]), unresolved: {}, flatCount: 1 };
}
function normalizationController(normalizeInventory: typeof sources.normalizeInventory, storage = store()) {
  const c = new InventoryController(storage, { fetchInventory: vi.fn(), loadCachedMarket: vi.fn(), refreshMarket: vi.fn() }, { ...sources, normalizeInventory });
  c.catalogs = { uniqueToInfo: new Map() };
  c.market = { items: {} } as import('../../contracts/data').Market;
  return c;
}

it('an import replaces the previous scan rivens instead of keeping them beside it', async () => {
  const c = normalizationController(vi.fn());
  c.ownedRivens = [{ weaponName: 'Previous Scan Weapon' } as unknown as (typeof c.ownedRivens)[number]];
  await c.handleImported({ invName: 'import', ts: 123, ownedMap: normalized('import').owned, rivens: [] });
  expect(c.ownedRivens).toEqual([]);
});

it('an import shows and saves the rivens the backup carries', async () => {
  const storage = store();
  const c = new InventoryController(storage, { fetchInventory: vi.fn(), loadCachedMarket: vi.fn(), refreshMarket: vi.fn() }, sources);
  c.market = { items: {} } as import('../../contracts/data').Market;
  const rivens = [{ weaponName: 'Backed Up Weapon' } as unknown as (typeof c.ownedRivens)[number]];
  await c.handleImported({ invName: 'import', ts: 123, ownedMap: normalized('import').owned, rivens });
  expect(c.ownedRivens).toEqual(rivens);
  expect(storage.saveSnapshot).toHaveBeenCalledWith(expect.objectContaining({ rivens }), 123);
});

describe('inventory replacement races', () => {
  it('keeps the newer normalized inventory when responses arrive out of order', async () => {
    const first = deferred<ReturnType<typeof normalized>>();
    const second = deferred<ReturnType<typeof normalized>>();
    const normalize = vi.fn().mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    const storage = store();
    const c = normalizationController(normalize, storage);
    const old = c.handleInventory({ name: 'old', data: {} });
    await vi.waitFor(() => expect(normalize).toHaveBeenCalledTimes(1));
    const newer = c.handleInventory({ name: 'new', data: {} });
    await vi.waitFor(() => expect(normalize).toHaveBeenCalledTimes(2));
    second.resolve(normalized('new'));
    await newer;
    first.resolve(normalized('old'));
    await old;
    expect(c.inventoryName).toBe('new');
    expect([...c.resolved.owned.keys()]).toEqual(['new']);
    expect(storage.saveSnapshot).toHaveBeenCalledTimes(1);
  });

  it('ignores a normalization failure after a newer import succeeds', async () => {
    const pending = deferred<ReturnType<typeof normalized>>();
    const normalize = vi.fn(() => pending.promise);
    const c = normalizationController(normalize);
    const scan = c.handleInventory({ name: 'scan', data: {} });
    await vi.waitFor(() => expect(normalize).toHaveBeenCalled());
    await c.handleImported({ invName: 'import', ts: 123, ownedMap: normalized('import').owned, rivens: [] });
    pending.reject(new Error('stale failure'));
    await scan;
    expect(c.phase).toBe('done');
    expect(c.error).toBeNull();
    expect(c.inventoryName).toBe('import');
    expect([...c.resolved.owned.keys()]).toEqual(['import']);
  });

  it('does not persist or show a normalized inventory after clearing', async () => {
    const pending = deferred<ReturnType<typeof normalized>>();
    const normalize = vi.fn(() => pending.promise);
    const storage = store();
    const c = normalizationController(normalize, storage);
    const scan = c.handleInventory({ name: 'scan', data: {} });
    await vi.waitFor(() => expect(normalize).toHaveBeenCalled());
    await c.clear();
    pending.resolve(normalized('stale'));
    await scan;
    expect(c.phase).toBe('idle');
    expect(c.inventoryName).toBeNull();
    expect(c.resolved.owned.size).toBe(0);
    expect(storage.saveSnapshot).not.toHaveBeenCalled();
    expect(storage.clearSnapshot).toHaveBeenCalledOnce();
  });

  it('orders Clear after an already dispatched snapshot write', async () => {
    const saving = deferred<void>();
    const writes: string[] = [];
    const storage = store();
    storage.saveSnapshot = vi.fn(async () => { await saving.promise; writes.push('save'); });
    storage.clearSnapshot = vi.fn(async () => { writes.push('clear'); });
    const c = normalizationController(vi.fn(async () => normalized('scan')), storage);
    const scan = c.handleInventory({ name: 'scan', data: {} });
    await vi.waitFor(() => expect(storage.saveSnapshot).toHaveBeenCalled());
    const clearing = c.clear();
    saving.resolve();
    await Promise.all([scan, clearing]);
    expect(writes).toEqual(['save', 'clear']);
    expect(c.phase).toBe('idle');
    expect(c.resolved.owned.size).toBe(0);
  });

  it('ignores acquired inventory after a newer import without releasing the acquisition guard early', async () => {
    const acquisition = deferred<{ data: import('../../contracts/data').Inventory; snapshotId: number | null }>();
    const normalize = vi.fn();
    const fetchInventory = vi.fn(() => acquisition.promise);
    const c = new InventoryController(store(), { fetchInventory, loadCachedMarket: vi.fn(), refreshMarket: vi.fn() }, { ...sources, normalizeInventory: normalize });
    c.market = { items: {} } as import('../../contracts/data').Market;
    const scan = c.pullInventory();
    await c.handleImported({ invName: 'import', ts: 123, ownedMap: normalized('import').owned, rivens: [] });
    await c.pullInventory();
    expect(fetchInventory).toHaveBeenCalledOnce();
    acquisition.resolve({ data: {}, snapshotId: 1 });
    await scan;
    expect(normalize).not.toHaveBeenCalled();
    expect(c.inventoryName).toBe('import');
    expect(c.pullingInventory).toBe(false);
  });
});

describe('background scans', () => {
  it('adopts a scan the app took on its own through the same path as a user scan', async () => {
    const storage = store();
    const c = normalizationController(vi.fn(async () => normalized('background')), storage);
    await c.adoptScan({ Suits: [] } as import('../../contracts/data').Inventory, 42);
    expect(c.nativeSnapshotId).toBe(42);
    expect([...c.resolved.owned.keys()]).toEqual(['background']);
    // The adopted scan is persisted like any other, so a reload restores it.
    expect(storage.saveSnapshot).toHaveBeenCalledTimes(1);
  });
});

it('ignores a late startup restore after the user has imported an inventory', async () => {  const c = normalizationController(vi.fn(), store(snapshot));
  await c.handleImported({ invName: 'import', ts: 123, ownedMap: normalized('import').owned, rivens: [] });
  await c.restore();
  expect(c.inventoryName).toBe('import');
  expect([...c.resolved.owned.keys()]).toEqual(['import']);
});

it('cannot restore a saved snapshot after Clear while its read is pending', async () => {
  const read = deferred<Snapshot | null>();
  const storage = store();
  storage.loadSnapshot = vi.fn(() => read.promise);
  const c = normalizationController(vi.fn(), storage);
  const restoring = c.restore();
  await c.clear();
  read.resolve(snapshot);
  await restoring;
  expect(c.inventoryName).toBeNull();
  expect(c.resolved.owned.size).toBe(0);
  expect(c.phase).toBe('idle');
});

it('reports an active failed import while keeping prior inventory after superseding a scan', async () => {
  const pending = deferred<ReturnType<typeof normalized>>();
  const normalize = vi.fn(() => pending.promise);
  const storage = store(snapshot);
  storage.saveSnapshot = vi.fn(async () => { throw new Error('Snapshot write failed'); });
  const c = normalizationController(normalize, storage);
  c.resolved = { owned: snapshot.owned, unresolved: {} };
  c.inventoryName = 'saved';
  c.lastUpdated = snapshot.ts;
  const scan = c.handleInventory({ name: 'scan', data: {} });
  await vi.waitFor(() => expect(normalize).toHaveBeenCalled());
  await expect(c.handleImported({ invName: 'import', ts: 123, ownedMap: normalized('import').owned, rivens: [] })).rejects.toThrow('Snapshot write failed');
  expect(c.phase).toBe('error');
  expect(c.error).toBe('Snapshot write failed');
  expect(c.inventoryName).toBe('saved');
  expect(c.resolved.owned).toEqual(snapshot.owned);
  expect(c.lastUpdated).toBe(snapshot.ts);
  pending.resolve(normalized('stale scan'));
  await scan;
  expect(c.phase).toBe('error');
  expect(c.resolved.owned).toEqual(snapshot.owned);
  expect(storage.saveSnapshot).toHaveBeenCalledOnce();
});

for (const outcome of ['invalid', 'empty', 'untradeable', 'persistence'] as const) {
  it(`retains the last successful inventory identity and quantities after ${outcome} replacement`, async () => {
    const log = vi.spyOn(console, 'error').mockImplementation(() => {});
    try {
      const storage = store(snapshot);
      const normalize = vi.fn(async () => {
        if (outcome === 'invalid') throw new Error('Inventory count is invalid');
        if (outcome === 'empty' || outcome === 'untradeable') return { owned: new Map(), unresolved: {}, flatCount: outcome === 'empty' ? 0 : 4 };
        return normalized('replacement');
      });
      if (outcome === 'persistence') storage.saveSnapshot = vi.fn().mockRejectedValue(new Error('Storage unavailable'));
      const c = normalizationController(normalize, storage);
      await c.restore();
      await c.handleInventory({ name: 'replacement', data: {} });
      expect(c.inventoryName).toBe(snapshot.invName);
      expect(c.lastUpdated).toBe(snapshot.ts);
      expect(c.resolved.owned).toEqual(snapshot.owned);
      expect(c.error ?? c.pullError).toBeTruthy();
      expect(c.refreshFailed).toBe(outcome === 'invalid' || outcome === 'persistence');
      expect(c.noTradeables).toBe(outcome === 'empty' || outcome === 'untradeable');
      c.error = null; c.pullError = null;
      expect(c.refreshFailed).toBe(outcome === 'invalid' || outcome === 'persistence');
      expect(c.noTradeables).toBe(outcome === 'empty' || outcome === 'untradeable');
      expect(storage.clearSnapshot).not.toHaveBeenCalled();
      await c.clear();
      expect(c.refreshFailed).toBe(false);
    } finally { log.mockRestore(); }
  });
}

it('makes a failed snapshot read recoverable and ignores a read superseded by Clear', async () => {
  const log = vi.spyOn(console, 'error').mockImplementation(() => {});
  try {
    const storage = store();
    storage.loadSnapshot = vi.fn().mockRejectedValue(new Error('Saved inventory unavailable'));
    const c = normalizationController(vi.fn(), storage);
    await c.restore();
    expect(c.phase).toBe('error');
    expect(c.error).toBe('Saved inventory unavailable');
    const pending = deferred<Snapshot | null>();
    const nextStore = store();
    nextStore.loadSnapshot = vi.fn(() => pending.promise);
    const next = normalizationController(vi.fn(), nextStore);
    const restoring = next.restore();
    await next.clear();
    pending.reject(new Error('obsolete read'));
    await restoring;
    expect(next.phase).toBe('idle');
    expect(next.error).toBeNull();
  } finally { log.mockRestore(); }
});

it('a successful import clears the failed-refresh marker and preserves its original timestamp', async () => {
  const storage = store();
  const c = normalizationController(vi.fn(), storage);
  c.refreshFailed = true;
  await c.handleImported({ invName: 'older import', ts: 123, ownedMap: normalized('import').owned, rivens: [] });
  expect(c.refreshFailed).toBe(false);
  expect(c.source).toBe('import');
  expect(c.lastUpdated).toBe(123);
  expect(storage.saveSnapshot).toHaveBeenCalledWith({ invName: 'older import', owned: normalized('import').owned, rivens: [] }, 123);
});

it('distinguishes a scan with no tradeables from a failed refresh and clears that outcome on success', async () => {
  const storage = store(snapshot);
  let empty = true;
  const c = new InventoryController(storage, { fetchInventory: vi.fn(), loadCachedMarket: vi.fn(), refreshMarket: vi.fn() }, {
    ...sources, normalizeInventory: async () => ({ owned: empty ? new Map() : snapshot.owned, unresolved: {}, flatCount: 1 }),
  });
  c.market = { items: {} } as import('../../contracts/data').Market;
  c.catalogs = { uniqueToInfo: new Map() };
  await c.restore();
  const timestamp = c.lastUpdated;
  await c.handleInventory({ name: 'No tradeables', data: {} });
  expect(c.refreshFailed).toBe(false);
  expect(c.noTradeables).toBe(true);
  expect(c.lastUpdated).toBe(timestamp);
  c.pullError = null;
  expect(c.noTradeables).toBe(true);
  empty = false;
  await c.handleInventory({ name: 'New scan', data: {} });
  expect(c.noTradeables).toBe(false);
});

describe('background market refresh', () => {
  const market = (updated_at: string) => ({ updated_at, items: { a: { avg: 1 } } }) as unknown as Market;
  function controller(fetched: string) {
    return new InventoryController(store(), {
      fetchInventory: vi.fn(), loadCachedMarket: vi.fn(),
      refreshMarket: async () => ({ updated: true, updatedAt: fetched, etag: null, market: market(fetched) }),
    }, sources);
  }

  it('keeps a newer snapshot over an older fetch, and takes a newer one', async () => {
    const c = controller('2026-07-19T10:00:00Z');
    c.market = market('2026-07-20T10:00:00Z');
    await c.refreshMarketInBackground();
    expect(c.market?.updated_at).toBe('2026-07-20T10:00:00Z');
    const d = controller('2026-07-21T10:00:00Z');
    d.market = market('2026-07-20T10:00:00Z');
    await d.refreshMarketInBackground();
    expect(d.market?.updated_at).toBe('2026-07-21T10:00:00Z');
  });

  // A fish's size is a row of its own only while the market prices it, so
  // a new market keys the scan on screen again, as native does.
  it('keys the scan again when a new market prices a fish by size', async () => {
    const record = (subtype: string | null) => ({ slug: 'murkray', name: 'Murkray', type: 'Fish', count: 1, leveled: 0, kept_lvl: null, subtype });
    const normalizeInventory = vi.fn(async (_data: unknown, _catalogs: unknown, m: Market) => {
      const sized = !!(m as unknown as { sized?: boolean }).sized;
      const owned = new Map([[sized ? 'murkray|large' : 'murkray|', record(sized ? 'large' : null)]]);
      return { owned, unresolved: {}, flatCount: 1 };
    });
    const newer = { ...market('2026-07-21T10:00:00Z'), sized: true } as unknown as Market;
    const c = new InventoryController(store(), {
      fetchInventory: vi.fn(), loadCachedMarket: vi.fn(),
      refreshMarket: async () => ({ updated: true, updatedAt: newer.updated_at, etag: null, market: newer }),
    }, { ...sources, loadCatalogs: async () => ({}) as never, normalizeInventory });
    c.market = market('2026-07-20T10:00:00Z');
    await c.handleInventory({ name: 'scan', data: {} as never, snapshotId: 1 });
    expect([...c.resolved.owned.keys()]).toEqual(['murkray|']);
    await c.refreshMarketInBackground();
    expect([...c.resolved.owned.keys()]).toEqual(['murkray|large']);
  });

  it('replaces a snapshot stamped implausibly far in the future', async () => {
    const c = controller('2026-07-20T10:00:00Z');
    c.market = market('2099-01-01T00:00:00Z');
    await c.refreshMarketInBackground();
    expect(c.market?.updated_at).toBe('2026-07-20T10:00:00Z');
  });
});

// The refresh starts with the app, so it can bring newer prices while the
// bundled ones are still loading. Those must not then replace them.
describe('a bundled load that lands after a refresh', () => {
  const bundled = { updated_at: '2026-10-01T00:00:00Z', items: { a: {} } } as unknown as Market;
  const newer = { updated_at: '2026-10-02T00:00:00Z', items: { a: {} } } as unknown as Market;
  const late = (snapshot: Snapshot | null = null) => {
    const load = deferred<Market>();
    const c = new InventoryController(store(snapshot), { fetchInventory: vi.fn(), loadCachedMarket: async () => null, refreshMarket: async () => ({ updated: true, updatedAt: newer.updated_at, etag: null, market: newer }) }, { ...sources, loadMarket: () => load.promise });
    return { c, load };
  };
  it.each([
    ['first run', null, (c: InventoryController) => c.preloadMarket()],
    ['a restored scan', { invName: 'Saved', ts: 1, owned: new Map(), rivens: [], nativeSnapshotId: 1 } as unknown as Snapshot, (c: InventoryController) => c.restore()],
    ['a new scan', null, (c: InventoryController) => c.adoptScan({} as never, 1)],
  ])('keeps the newer prices on %s', async (_, snapshot, start) => {
    const { c, load } = late(snapshot);
    const started = start(c);
    await c.refreshMarketInBackground();
    expect(c.market).toBe(newer);
    load.resolve(bundled);
    await started;
    expect(c.market).toBe(newer);
  });
});
