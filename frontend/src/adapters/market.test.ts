// @ts-nocheck - vitest runs these as JS-style fixtures; full TS shapes here would be busy-work without catching real bugs.
import { describe, it, expect, beforeEach, afterEach, vi } from 'vitest';
import freshnessCases from '../../../tests/fixtures/surface-freshness.json';
import * as surfaceRules from '../domain/market';

// We import inside each test so we can reset module state (cached promise).
async function freshMarket() {
  vi.resetModules();
  return { ...await import('./market.js'), ...await import('../domain/market') };
}

describe('loadMarket', () => {
  beforeEach(() => {
    globalThis.fetch = vi.fn();
  });

  it('parses the JSON snapshot and returns it', async () => {
    globalThis.fetch.mockResolvedValue({
      ok: true,
      json: async () => ({
        updated_at: '2026-05-26T18:39:22Z',
        items: { axi_k2_relic: { avg: 10 } },
        catalog: { 'axi k2 relic': 'axi_k2_relic' },
      }),
    });
    const { loadMarket } = await freshMarket();
    const m = await loadMarket();
    expect(m.items.axi_k2_relic.avg).toBe(10);
  });

  it('caches the result so a second call does not refetch', async () => {
    globalThis.fetch.mockResolvedValue({
      ok: true,
      json: async () => ({ updated_at: '2026-05-26T18:39:22Z', items: { axi_k2_relic: {} }, catalog: {} }),
    });
    const { loadMarket } = await freshMarket();
    await loadMarket();
    await loadMarket();
    expect(globalThis.fetch).toHaveBeenCalledOnce();
  });

  it.each([null, {}, { updated_at: '2026-05-26T18:39:22Z' }, { updated_at: '2026-05-26T18:39:22Z', items: null }])(
    'rejects a successful response that is not a usable snapshot (%j) and retries next time',
    async body => {
      globalThis.fetch.mockResolvedValue({ ok: true, json: async () => body });
      const { loadMarket } = await freshMarket();
      await expect(loadMarket()).rejects.toThrow(/incomplete or malformed/);
      globalThis.fetch.mockResolvedValue({ ok: true, json: async () => ({ updated_at: '2026-05-26T18:39:22Z', items: { a: {} } }) });
      await expect(loadMarket()).resolves.toMatchObject({ items: { a: {} } });
    },
  );

  it('throws a helpful error on HTTP failure', async () => {
    globalThis.fetch.mockResolvedValue({ ok: false, status: 404 });
    const { loadMarket } = await freshMarket();
    await expect(loadMarket()).rejects.toThrow(/404/);
  });
});

describe('loadPublicMarket', () => {
  const snapshot = { updated_at: '2026-10-26T12:00:00Z', platform: 'pc', items: { a: { median_now: 5 } } };
  beforeEach(() => { globalThis.fetch = vi.fn(); });

  it('reads the slim copy written beside the snapshot', async () => {
    globalThis.fetch.mockResolvedValue({ ok: true, status: 200, json: async () => snapshot });
    const { loadPublicMarket } = await freshMarket();
    await expect(loadPublicMarket()).resolves.toEqual(snapshot);
    expect(globalThis.fetch.mock.calls.map(([url]) => url)).toEqual(['/market-public.json']);
  });

  it('reads the full snapshot while the slim copy does not exist yet', async () => {
    globalThis.fetch.mockImplementation(async url => url === '/market-public.json'
      ? { ok: false, status: 404 }
      : { ok: true, status: 200, json: async () => snapshot });
    const { loadPublicMarket } = await freshMarket();
    await expect(loadPublicMarket()).resolves.toEqual(snapshot);
    expect(globalThis.fetch.mock.calls.map(([url]) => url)).toEqual(['/market-public.json', '/market.json']);
  });

  it('reports a failing server instead of downloading the full snapshot', async () => {
    globalThis.fetch.mockResolvedValue({ ok: false, status: 503 });
    const { loadPublicMarket } = await freshMarket();
    await expect(loadPublicMarket()).rejects.toThrow(/503/);
    expect(globalThis.fetch).toHaveBeenCalledOnce();
  });

  it('revalidates the slim copy with the server', async () => {
    globalThis.fetch.mockResolvedValue({ ok: true, status: 200, json: async () => ({ ...snapshot, updated_at: '2026-10-26T14:00:00Z' }) });
    const { revalidatePublicMarket } = await freshMarket();
    await expect(revalidatePublicMarket(snapshot)).resolves.toMatchObject({ updated_at: '2026-10-26T14:00:00Z' });
    expect(globalThis.fetch).toHaveBeenCalledWith('/market-public.json', { cache: 'no-cache' });
  });
});

describe('loadHomeMarket', () => {
  const snapshot = { updated_at: '2026-10-26T12:00:00Z', platform: 'pc', items: { a: { median_now: 5 } } };
  beforeEach(() => { globalThis.fetch = vi.fn(); });

  it('reads the homepage copy, and the full snapshot until that copy exists', async () => {
    globalThis.fetch.mockResolvedValue({ ok: true, status: 200, json: async () => snapshot });
    let { loadHomeMarket } = await freshMarket();
    await expect(loadHomeMarket()).resolves.toEqual(snapshot);
    expect(globalThis.fetch.mock.calls.map(([url]) => url)).toEqual(['/market-home.json']);
    globalThis.fetch = vi.fn(async url => url === '/market-home.json'
      ? { ok: false, status: 404 }
      : { ok: true, status: 200, json: async () => snapshot });
    ({ loadHomeMarket } = await freshMarket());
    await expect(loadHomeMarket()).resolves.toEqual(snapshot);
    expect(globalThis.fetch.mock.calls.map(([url]) => url)).toEqual(['/market-home.json', '/market.json']);
  });

  it('reads the full snapshot when a dev server answers the missing copy with its page', async () => {
    globalThis.fetch = vi.fn(async url => url === '/market-home.json'
      ? { ok: true, status: 200, headers: new Headers({ 'content-type': 'text/html' }), json: async () => { throw new SyntaxError('<!DOCTYPE'); } }
      : { ok: true, status: 200, json: async () => snapshot });
    const { loadHomeMarket } = await freshMarket();
    await expect(loadHomeMarket()).resolves.toEqual(snapshot);
  });

  it('revalidates the homepage copy with the server', async () => {
    globalThis.fetch.mockResolvedValue({ ok: true, status: 200, json: async () => ({ ...snapshot, updated_at: '2026-10-26T14:00:00Z' }) });
    const { revalidateHomeMarket } = await freshMarket();
    await expect(revalidateHomeMarket(snapshot as never)).resolves.toMatchObject({ updated_at: '2026-10-26T14:00:00Z' });
    expect(globalThis.fetch).toHaveBeenCalledWith('/market-home.json', { cache: 'no-cache' });
  });
});

describe('lookup', () => {
  it('returns the stats entry for a known slug', async () => {
    const { lookup } = await freshMarket();
    const market = { items: { axi_k2_relic: { avg: 10, vol: 72 } } };
    expect(lookup(market, 'axi_k2_relic')).toEqual({ avg: 10, vol: 72 });
  });

  it('returns null for an unknown slug', async () => {
    const { lookup } = await freshMarket();
    expect(lookup({ items: {} }, 'nope')).toBeNull();
  });
});

describe('staleSurfaceTimestamp', () => {
  const NOW = Date.parse('2026-09-03T00:00:00Z');
  const OLD = '2026-08-23T00:00:00Z';

  it.each(freshnessCases.cases)('$name', async ({ disposition, data_fetched_at, shell_warning }) => {
    const { staleSurfaceTimestamp } = surfaceRules;
    const market = disposition === null
      ? { relic_rewards: {}, surface_fetched_at: { relic_rewards: data_fetched_at } }
      : { surface_provenance: { relic_rewards: { disposition, data_fetched_at, attempted_at: freshnessCases.now } } };
    expect(staleSurfaceTimestamp(market, 'relic_rewards', NOW)).toBe(shell_warning);
  });

  it('does not call hash-verified unchanged data stale', async () => {
    const { staleSurfaceTimestamp } = surfaceRules;
    const market = {
      surface_fetched_at: { relic_rewards: OLD },
      surface_provenance: {
        relic_rewards: {
          disposition: 'preserved_unchanged',
          attempted_at: '2026-09-03T00:00:00Z',
          data_fetched_at: OLD,
        },
      },
    };

    expect(staleSurfaceTimestamp(market, 'relic_rewards', NOW)).toBeNull();
  });

  it.each(['preserved_unavailable', 'preserved_invalid'])(
    'keeps the age warning for %s data',
    async (disposition) => {
      const { staleSurfaceTimestamp } = surfaceRules;
      const market = {
        surface_provenance: {
          relic_rewards: {
            disposition,
            attempted_at: '2026-09-03T00:00:00Z',
            data_fetched_at: OLD,
          },
        },
      };

      expect(staleSurfaceTimestamp(market, 'relic_rewards', NOW)).toBe(OLD);
    },
  );

  // A partial merge that carried rows writes the age of those rows, because
  // nothing re-observed them. This is the consumer end of that contract: if the
  // producer ever goes back to stamping the merge time, or this function starts
  // exempting 'merged_partial', the warning below silently stops appearing.
  it('warns about a partial merge that carried rows from an older fetch', async () => {
    const { staleSurfaceTimestamp } = surfaceRules;
    const market = {
      surface_provenance: {
        set_to_parts: {
          disposition: 'merged_partial',
          attempted_at: '2026-09-03T00:00:00Z',
          data_fetched_at: OLD,
        },
      },
    };

    expect(staleSurfaceTimestamp(market, 'set_to_parts', NOW)).toBe(OLD);
  });

  it('does not replace an explicitly unknown source age with a later attempt stamp', async () => {
    const { staleSurfaceTimestamp } = surfaceRules;
    const market = {
      surface_fetched_at: { relic_rewards: freshnessCases.now },
      surface_provenance: { relic_rewards: {
        disposition: 'merged_partial',
        attempted_at: freshnessCases.now,
        data_fetched_at: '',
      } },
    };

    expect(staleSurfaceTimestamp(market, 'relic_rewards', NOW)).toBe('unknown');
  });

  it('keeps the legacy timestamp fallback for snapshots without provenance', async () => {
    const { staleSurfaceTimestamp } = surfaceRules;
    const market = { surface_fetched_at: { relic_rewards: OLD } };

    expect(staleSurfaceTimestamp(market, 'relic_rewards', NOW)).toBe(OLD);
  });

  it('falls back safely when provenance carries a malformed timestamp', async () => {
    const { staleSurfaceTimestamp } = surfaceRules;
    const market = {
      surface_fetched_at: { relic_rewards: OLD },
      surface_provenance: {
        relic_rewards: {
          disposition: 'preserved_invalid',
          attempted_at: '2026-09-03T00:00:00Z',
          data_fetched_at: 'not-a-date',
        },
      },
    };

    expect(staleSurfaceTimestamp(market, 'relic_rewards', NOW)).toBe(OLD);
  });
});

describe('staleSurfaceTimestamp on a malformed snapshot', () => {
  it('judges odd values instead of throwing', () => {
    const NOW = Date.parse('2026-09-03T00:00:00Z');
    const { staleSurfaceTimestamp } = surfaceRules;
    expect(staleSurfaceTimestamp({ relic_rewards: {}, surface_fetched_at: { relic_rewards: 12 } }, 'relic_rewards', NOW)).toBe('unknown');
    expect(staleSurfaceTimestamp({ surface_provenance: { relic_rewards: { disposition: 5, data_fetched_at: '2026-09-02T00:00:00Z' } } }, 'relic_rewards', NOW)).toBe('unknown');
    expect(staleSurfaceTimestamp({ relic_rewards: {}, surface_fetched_at: { relic_rewards: '2026-09-02T00:00:00Z' } }, 'relic_rewards', Number.NaN)).toBe('2026-09-02T00:00:00Z');
    let deep: unknown = 'x';
    for (let i = 0; i < 200; i++) deep = { deep };
    expect(staleSurfaceTimestamp({ surface_provenance: { relic_rewards: { disposition: deep, data_fetched_at: deep } } }, 'relic_rewards', NOW)).toBe('unknown');
    expect(staleSurfaceTimestamp({ relic_rewards: {}, surface_fetched_at: { relic_rewards: deep } }, 'relic_rewards', NOW)).toBe('unknown');
  });
});

describe('startMarketRefreshLoop', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('refreshes when triggered, every 30 minutes, and immediately on reconnect', async () => {
    const { MARKET_REFRESH_INTERVAL_MS, startMarketRefreshLoop } = await freshMarket();
    expect(MARKET_REFRESH_INTERVAL_MS).toBe(1_800_000);
    const refresh = vi.fn().mockResolvedValue(undefined);
    const loop = startMarketRefreshLoop(refresh);

    loop.trigger();
    await vi.waitFor(() => expect(refresh).toHaveBeenCalledTimes(1));
    await vi.advanceTimersByTimeAsync(MARKET_REFRESH_INTERVAL_MS);
    expect(refresh).toHaveBeenCalledTimes(2);
    window.dispatchEvent(new Event('online'));
    await vi.waitFor(() => expect(refresh).toHaveBeenCalledTimes(3));
    loop.stop();
  });

  it('queues one follow-up when reconnect happens during an in-flight refresh', async () => {
    const { startMarketRefreshLoop } = await freshMarket();
    let finishFirst: () => void = () => {};
    const first = new Promise<void>((resolve) => { finishFirst = resolve; });
    const refresh = vi.fn()
      .mockReturnValueOnce(first)
      .mockResolvedValue(undefined);
    const loop = startMarketRefreshLoop(refresh);

    loop.trigger();
    window.dispatchEvent(new Event('online'));
    window.dispatchEvent(new Event('online'));
    expect(refresh).toHaveBeenCalledTimes(1);
    finishFirst();
    await vi.waitFor(() => expect(refresh).toHaveBeenCalledTimes(2));
    loop.stop();
  });

  it('stops timers, reconnect handling, and queued retries', async () => {
    const { MARKET_REFRESH_INTERVAL_MS, startMarketRefreshLoop } = await freshMarket();
    let finish: () => void = () => {};
    const refresh = vi.fn().mockReturnValue(new Promise<void>((resolve) => { finish = resolve; }));
    const loop = startMarketRefreshLoop(refresh);
    loop.trigger();
    window.dispatchEvent(new Event('online'));
    loop.stop();
    finish();
    await Promise.resolve();
    await vi.advanceTimersByTimeAsync(MARKET_REFRESH_INTERVAL_MS);
    window.dispatchEvent(new Event('online'));
    expect(refresh).toHaveBeenCalledTimes(1);
  });
});

describe('revalidateHomeMarket', () => {
  const snapshot = (updated_at, extra = {}) => ({ updated_at, items: { a: { avg: 1 } }, ...extra });
  beforeEach(() => {
    globalThis.fetch = vi.fn();
  });

  it('adopts only a valid, strictly newer snapshot and asks the server to revalidate', async () => {
    const { loadHomeMarket, revalidateHomeMarket } = await freshMarket();
    globalThis.fetch.mockResolvedValue({ ok: true, json: async () => snapshot('2026-10-13T10:00:00Z') });
    const first = await loadHomeMarket();
    globalThis.fetch.mockResolvedValue({ ok: true, json: async () => snapshot('2026-10-13T10:00:00Z') });
    expect(await revalidateHomeMarket(first)).toBeNull();
    globalThis.fetch.mockResolvedValue({ ok: true, json: async () => snapshot('2026-10-13T09:00:00Z') });
    expect(await revalidateHomeMarket(first)).toBeNull();
    globalThis.fetch.mockResolvedValue({ ok: true, json: async () => snapshot('2026-10-13T12:00:00Z', { marker: 'newer' }) });
    const newer = await revalidateHomeMarket(first);
    expect(newer).toMatchObject({ marker: 'newer' });
    expect(globalThis.fetch).toHaveBeenLastCalledWith('/market-home.json', { cache: 'no-cache' });
    expect(await loadHomeMarket()).toBe(newer);
  });

  it('replaces a shown snapshot stamped implausibly far in the future', async () => {
    const { revalidateHomeMarket } = await freshMarket();
    globalThis.fetch.mockResolvedValue({ ok: true, json: async () => snapshot('2026-10-13T10:00:00Z') });
    expect(await revalidateHomeMarket(snapshot('2099-01-01T00:00:00Z'))).toMatchObject({ updated_at: '2026-10-13T10:00:00Z' });
  });

  it.each([
    ['an HTTP failure', { ok: false, status: 503 }],
    ['a body that breaks the contract', { ok: true, json: async () => ({ updated_at: '2026-10-13T12:00:00Z', items: {} }) }],
  ])('keeps the current snapshot on %s', async (_case, response) => {
    const { loadHomeMarket, revalidateHomeMarket } = await freshMarket();
    globalThis.fetch.mockResolvedValue({ ok: true, json: async () => snapshot('2026-10-13T10:00:00Z') });
    const first = await loadHomeMarket();
    globalThis.fetch.mockResolvedValue(response);
    await expect(revalidateHomeMarket(first)).rejects.toThrow();
    expect(await loadHomeMarket()).toBe(first);
  });
});

describe('startHostedMarketRevalidation', () => {
  beforeEach(() => { vi.useFakeTimers(); });
  afterEach(() => {
    vi.useRealTimers();
    Object.defineProperty(document, 'hidden', { configurable: true, get: () => false });
  });
  const setHidden = (hidden) => Object.defineProperty(document, 'hidden', { configurable: true, get: () => hidden });

  it('checks on return to the tab at most every ten minutes, and every 30 minutes while visible', async () => {
    const { HOSTED_RETURN_MIN_INTERVAL_MS, MARKET_REFRESH_INTERVAL_MS, startHostedMarketRevalidation } = await freshMarket();
    expect(HOSTED_RETURN_MIN_INTERVAL_MS).toBe(600_000);
    const revalidate = vi.fn().mockResolvedValue(undefined);
    const stop = startHostedMarketRevalidation(revalidate);
    window.dispatchEvent(new Event('focus'));
    expect(revalidate).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(HOSTED_RETURN_MIN_INTERVAL_MS);
    window.dispatchEvent(new Event('focus'));
    await vi.waitFor(() => expect(revalidate).toHaveBeenCalledTimes(1));
    document.dispatchEvent(new Event('visibilitychange'));
    expect(revalidate).toHaveBeenCalledTimes(1);
    await vi.advanceTimersByTimeAsync(MARKET_REFRESH_INTERVAL_MS);
    expect(revalidate).toHaveBeenCalledTimes(2);
    stop();
  });

  it('skips while the tab is hidden and checks when it becomes visible again', async () => {
    const { MARKET_REFRESH_INTERVAL_MS, startHostedMarketRevalidation } = await freshMarket();
    const revalidate = vi.fn().mockResolvedValue(undefined);
    const stop = startHostedMarketRevalidation(revalidate);
    setHidden(true);
    await vi.advanceTimersByTimeAsync(MARKET_REFRESH_INTERVAL_MS * 2);
    document.dispatchEvent(new Event('visibilitychange'));
    expect(revalidate).not.toHaveBeenCalled();
    setHidden(false);
    document.dispatchEvent(new Event('visibilitychange'));
    await vi.waitFor(() => expect(revalidate).toHaveBeenCalledTimes(1));
    stop();
  });

  it('stops listening and checking once stopped', async () => {
    const { HOSTED_RETURN_MIN_INTERVAL_MS, MARKET_REFRESH_INTERVAL_MS, startHostedMarketRevalidation } = await freshMarket();
    const revalidate = vi.fn().mockResolvedValue(undefined);
    const stop = startHostedMarketRevalidation(revalidate);
    stop();
    await vi.advanceTimersByTimeAsync(Math.max(HOSTED_RETURN_MIN_INTERVAL_MS, MARKET_REFRESH_INTERVAL_MS));
    window.dispatchEvent(new Event('focus'));
    document.dispatchEvent(new Event('visibilitychange'));
    window.dispatchEvent(new Event('online'));
    expect(revalidate).not.toHaveBeenCalled();
  });
});
