// @ts-nocheck - vitest fixtures; the transport's TS contract is exercised by tsc.
import scanResponse from '../../../tests/fixtures/protection/scan-response.json';
import outcomes from '../../../tests/fixtures/wfm-access/outcomes.json';
import { describe, it, expect, afterEach, vi } from 'vitest';
import { installTauri, removeTauri } from '../dev/testing/test-utils.js';
import { isDesktopRuntime, installDesktopExternalLinkHandler } from './runtime';
import { HostedTransport } from './hosted';
import { TauriTransport, desktopWfmStatus, desktopWfmLogout, desktopWfmLogin, desktopWfmLoginCancel, desktopWfmLoginWithToken, desktopWfmUnlock, parseScanPayload } from './desktop';
import { DesktopCmdError } from '../contracts/errors';

// The desktop sniff and TauriTransport read the Tauri globals; install/remove
// them per test so the two modes are isolated.

afterEach(() => {
  removeTauri();
  vi.restoreAllMocks();
});

describe('isDesktopRuntime', () => {
  it('is false with no Tauri runtime injected', () => {
    removeTauri();
    expect(isDesktopRuntime()).toBe(false);
  });

  it('is true once __TAURI_INTERNALS__ is present', () => {
    installTauri(vi.fn());
    expect(isDesktopRuntime()).toBe(true);
  });
});

describe('HostedTransport - the informational site has no interactive ops', () => {
  ;

  ;

  it('loadHistory() fetches same-origin /history.json and validates the shape', async () => {
    const body = { generated_at: '2026-08-17T06:00:00Z', start: '2025-08-17', days: 365, items: {} };
    const fetchMock = vi.fn().mockResolvedValue({ ok: true, json: async () => body });
    vi.stubGlobal('fetch', fetchMock);
    try {
      await expect(new HostedTransport().loadHistory()).resolves.toEqual(body);
      expect(fetchMock.mock.calls[0][0]).toBe('/history.json');
      fetchMock.mockResolvedValueOnce({ ok: false });
      await expect(new HostedTransport().loadHistory()).resolves.toBeNull();
      fetchMock.mockResolvedValueOnce({ ok: true, json: async () => ({ nope: 1 }) });
      await expect(new HostedTransport().loadHistory()).resolves.toBeNull();
    } finally {
      vi.unstubAllGlobals();
    }
  });

  ;
});

describe('TauriTransport op → invoke mapping', () => {
  it('health() invokes the `health` command and returns its payload', async () => {
    const invoke = vi.fn().mockResolvedValue({ ok: true, platform: 'linux' });
    installTauri(invoke);
    const t = new TauriTransport();
    await expect(t.health()).resolves.toEqual({ ok: true, platform: 'linux' });
    expect(invoke).toHaveBeenCalledWith('health');
  });

  it('fetchInventory() preserves the recorded snapshot identity while decoding scan inventory', async () => {
    const invoke = vi.fn().mockResolvedValue(scanResponse);
    installTauri(invoke);
    const t = new TauriTransport();
    await expect(t.fetchInventory()).resolves.toEqual({ data: { Suits: [{ a: 1 }] }, snapshotId: 7 });
    expect(invoke).toHaveBeenCalledWith('scan_inventory');
  });

  it('refuses a scan identity that cannot name a recorded snapshot', async () => {
    const invoke = vi.fn().mockResolvedValue({ inventory: '{"Suits":[]}', snapshot_id: 0 });
    installTauri(invoke);
    await expect(new TauriTransport().fetchInventory()).rejects.toThrow(/Invalid inventory scan identity/);
  });

  it('fetchInventory() surfaces the command rejection verbatim (graceful no-game text)', async () => {    const invoke = vi
      .fn()
      .mockRejectedValue("Warframe doesn't appear to be running.\nStart the game, log past the title screen, then retry.");
    installTauri(invoke);
    const t = new TauriTransport();
    await expect(t.fetchInventory()).rejects.toThrow(/Warframe doesn't appear to be running/);
  });


  it('prefers window.__TAURI__.core.invoke over the internals shim', async () => {
    const publicInvoke = vi.fn().mockResolvedValue({ ok: true });
    const internalInvoke = vi.fn().mockResolvedValue({ ok: false });
    globalThis.__TAURI_INTERNALS__ = { invoke: internalInvoke };
    globalThis.__TAURI__ = { core: { invoke: publicInvoke } };
    const t = new TauriTransport();
    await t.health();
    expect(publicInvoke).toHaveBeenCalledWith('health');
    expect(internalInvoke).not.toHaveBeenCalled();
  });

  it('loadCachedMarket() invokes `cached_market` and JSON-parses the body', async () => {
    const invoke = vi.fn().mockResolvedValue('{"updated_at":"2026-07-20T10:00:00Z","items":{"a":{}}}');
    installTauri(invoke);
    const t = new TauriTransport();
    await expect(t.loadCachedMarket()).resolves.toEqual({
      updated_at: '2026-07-20T10:00:00Z',
      items: { a: {} },
    });
    expect(invoke).toHaveBeenCalledWith('cached_market');
  });

  it('loadCachedMarket() returns null on a first run (command returns null)', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    installTauri(invoke);
    await expect(new TauriTransport().loadCachedMarket()).resolves.toBeNull();
  });

  it('loadCachedMarket() returns null on a corrupt cache rather than throwing', async () => {
    const invoke = vi.fn().mockResolvedValue('{not json');
    installTauri(invoke);
    await expect(new TauriTransport().loadCachedMarket()).resolves.toBeNull();
  });

  it.each([
    ['an unreadable stamp', '{"updated_at":"whenever","items":{"a":{}}}'],
    ['no items', '{"updated_at":"2026-07-20T10:00:00Z","items":{}}'],
    ['a stamp only', '{"updated_at":"2026-07-20T10:00:00Z"}'],
    ['a null body', 'null'],
  ])('loadCachedMarket() treats a cache with %s as absent', async (_case, body) => {
    installTauri(vi.fn().mockResolvedValue(body));
    await expect(new TauriTransport().loadCachedMarket()).resolves.toBeNull();
  });

  it('refreshMarket() adopts a valid body and refuses one that breaks the contract', async () => {
    const valid = '{"updated_at":"2026-07-20T10:00:00Z","items":{"a":{}}}';
    const invoke = vi.fn().mockResolvedValue({ updated: true, updated_at: '2026-07-20T10:00:00Z', etag: 'x', body: valid });
    installTauri(invoke);
    await expect(new TauriTransport().refreshMarket()).resolves.toMatchObject({ updated: true, market: { items: { a: {} } } });
    invoke.mockResolvedValue({ updated: true, updated_at: '2026-07-21T10:00:00Z', etag: 'x', body: '{"updated_at":"2026-07-21T10:00:00Z","items":{}}' });
    await expect(new TauriTransport().refreshMarket()).resolves.toEqual({ updated: false, updatedAt: '2026-07-21T10:00:00Z', etag: 'x', market: undefined });
  });

  it('loadHistory() offers the cached copy before the refresh answers', async () => {
    const cached = '{"generated_at":"2026-08-16T06:00:00Z","start":"2025-08-16","days":365,"items":{}}';
    let finish!: (r: unknown) => void;
    installTauri(vi.fn(async (cmd: string) => cmd === 'cached_history' ? cached : new Promise((resolve) => { finish = resolve; })));
    const early = vi.fn();
    const loaded = new TauriTransport().loadHistory(early);
    await vi.waitFor(() => expect(early).toHaveBeenCalledWith(expect.objectContaining({ generated_at: '2026-08-16T06:00:00Z' })));
    await vi.waitFor(() => expect(finish).toBeDefined());
    finish({ updated: false, updated_at: '2026-08-16T06:00:00Z', body: null });
    await expect(loaded).resolves.toMatchObject({ generated_at: '2026-08-16T06:00:00Z' });
  });

  // The app's own background refresh can store a newer copy between the two
  // calls; the refresh then answers "not updated" with that copy's stamp.
  it('loadHistory() reads the cache again when it moved on meanwhile', async () => {
    const fresh = '{"generated_at":"2026-08-17T06:00:00Z","start":"2025-08-17","days":365,"items":{}}';
    let reads = 0;
    installTauri(vi.fn(async (cmd: string) => cmd === 'cached_history' ? (reads++ ? fresh : null) : { updated: false, updated_at: '2026-08-17T06:00:00Z', body: null }));
    await expect(new TauriTransport().loadHistory()).resolves.toMatchObject({ generated_at: '2026-08-17T06:00:00Z' });
    expect(reads).toBe(2);
  });

  it('loadHistory() prefers a refreshed body over the cache and survives IPC faults', async () => {
    const cached = '{"generated_at":"2026-08-16T06:00:00Z","start":"2025-08-16","days":365,"items":{}}';
    const fresh = '{"generated_at":"2026-08-17T06:00:00Z","start":"2025-08-17","days":365,"items":{}}';
    const invoke = vi.fn(async (cmd: string) => {
      if (cmd === 'cached_history') return cached;
      if (cmd === 'refresh_history') return { updated: true, body: fresh };
      throw new Error(cmd);
    });
    installTauri(invoke);
    await expect(new TauriTransport().loadHistory()).resolves.toMatchObject({ generated_at: '2026-08-17T06:00:00Z' });
    // 304 path: cache wins
    invoke.mockImplementation(async (cmd: string) => (cmd === 'cached_history' ? cached : { updated: false, body: null }));
    await expect(new TauriTransport().loadHistory()).resolves.toMatchObject({ generated_at: '2026-08-16T06:00:00Z' });
    // nothing anywhere
    invoke.mockImplementation(async (cmd: string) => (cmd === 'cached_history' ? null : { updated: false, body: null }));
    await expect(new TauriTransport().loadHistory()).resolves.toBeNull();
    // IPC fault on refresh keeps the cache
    invoke.mockImplementation(async (cmd: string) => { if (cmd === 'cached_history') return cached; throw new Error('ipc'); });
    await expect(new TauriTransport().loadHistory()).resolves.toMatchObject({ generated_at: '2026-08-16T06:00:00Z' });
    // A refreshed body the contract rejects keeps the cache, and says which field failed.
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    try {
      const outside = '{"generated_at":"2026-08-17T06:00:00Z","start":"2025-08-17","days":365,"through":"2026-08-17","items":{}}';
      invoke.mockImplementation(async (cmd: string) => (cmd === 'cached_history' ? cached : { updated: true, body: outside }));
      await expect(new TauriTransport().loadHistory()).resolves.toMatchObject({ generated_at: '2026-08-16T06:00:00Z' });
      expect(warn).toHaveBeenCalledWith('history.json from the refresh rejected: through');
    } finally {
      warn.mockRestore();
    }
  });

  it('refreshMarket() on a 200 parses body into market and reports updated+etag', async () => {
    const invoke = vi.fn().mockResolvedValue({
      updated: true,
      updated_at: '2026-07-20T10:00:00Z',
      etag: '"e1"',
      body: '{"updated_at":"2026-07-20T10:00:00Z","items":{"x":{"avg":9}}}',
    });
    installTauri(invoke);
    const res = await new TauriTransport().refreshMarket();
    expect(invoke).toHaveBeenCalledWith('refresh_market');
    expect(res.updated).toBe(true);
    expect(res.updatedAt).toBe('2026-07-20T10:00:00Z');
    expect(res.etag).toBe('"e1"');
    expect(res.market).toEqual({ updated_at: '2026-07-20T10:00:00Z', items: { x: { avg: 9 } } });
  });

  it('refreshMarket() on a 304/offline no-op reports updated:false with no market', async () => {
    const invoke = vi.fn().mockResolvedValue({
      updated: false,
      updated_at: '2026-07-20T10:00:00Z',
      etag: '"e1"',
      body: null,
    });
    installTauri(invoke);
    const res = await new TauriTransport().refreshMarket();
    expect(res.updated).toBe(false);
    expect(res.market).toBeUndefined();
    expect(res.updatedAt).toBe('2026-07-20T10:00:00Z');
  });

  // Listing / order ops: op → command mapping.
  it('submitPlan() invokes `submit_plan` with the items and returns the PlanResponse', async () => {
    const resp = { plan_id: 'p1', results: [{ slug: 'loki_prime_set', status: 'ok', message: null, order_id: 'o1' }] };
    const invoke = vi.fn().mockResolvedValue(resp);
    installTauri(invoke);
    const items = [{ slug: 'loki_prime_set', platinum: 120, quantity: 1, order_type: 'sell', visible: false }];
    await expect(new TauriTransport().submitPlan(items)).resolves.toEqual(resp);
    expect(invoke).toHaveBeenCalledWith('submit_plan', { items, requestId: expect.any(String) });
  });

  it('a CmdError rejection surfaces as DesktopCmdError with its code (needs_login)', async () => {
    const invoke = vi.fn().mockRejectedValue({ code: 'needs_login', message: 'Sign in to warframe.market to create or edit listings.' });
    installTauri(invoke);
    const err = await new TauriTransport().submitPlan([]).catch((e) => e);
    expect(err).toBeInstanceOf(DesktopCmdError);
    expect(err.code).toBe('needs_login');
    expect(err.message).toMatch(/Sign in to warframe.market/);
  });

  it('needs_unlock rejections keep their code too (locked session, login on disk)', async () => {
    const invoke = vi.fn().mockRejectedValue({ code: 'needs_unlock', message: 'Opening your saved warframe.market sign-in.' });
    installTauri(invoke);
    const err = await new TauriTransport().resumePendingPlan().catch((e) => e);
    expect(err).toBeInstanceOf(DesktopCmdError);
    expect(err.code).toBe('needs_unlock');
  });

  it('getPendingPlan() maps the command null to null (no pending plan)', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    installTauri(invoke);
    await expect(new TauriTransport().getPendingPlan()).resolves.toBeNull();
    expect(invoke).toHaveBeenCalledWith('get_pending_plan');
  });

  it('updateOrder()/applyQuantityFix()/deleteOrder() pass orderId + patch through', async () => {
    const invoke = vi.fn().mockResolvedValue({ order_id: 'o9', status: 'ok', message: null });
    installTauri(invoke);
    const t = new TauriTransport();
    await t.updateOrder('o9', { platinum: 25 });
    expect(invoke).toHaveBeenCalledWith('update_order', { orderId: 'o9', patch: { platinum: 25 } });
    // A quantity fix names the verdict, which native judges again first.
    await t.applyQuantityFix('o9', 'kept', 2);
    expect(invoke).toHaveBeenLastCalledWith('apply_quantity_fix', { orderId: 'o9', kind: 'kept', suggested: 2 });
    invoke.mockResolvedValue(null);
    await t.deleteOrder('o9');
    expect(invoke).toHaveBeenCalledWith('delete_order', { orderId: 'o9' });
  });

  it('bulkVisibility() wraps the results array to match the HTTP response shape', async () => {
    const invoke = vi.fn().mockResolvedValue([{ order_id: 'o1', status: 'ok', message: null }]);
    installTauri(invoke);
    const res = await new TauriTransport().bulkVisibility(['o1'], true);
    expect(invoke).toHaveBeenCalledWith('bulk_visibility', { orderIds: ['o1'], visible: true });
    expect(res).toEqual({ results: [{ order_id: 'o1', status: 'ok', message: null }] });
  });
});

describe('parseScanPayload', () => {
  // Both scan routes share this: the `scan_inventory` response and the
  // `inventory-scanned` event carry the same Rust struct, and the webview must
  // not adopt a scan whose identity cannot name the snapshot it recorded.
  it('accepts an absent identity and a positive integer one', () => {
    expect(parseScanPayload({ inventory: '{"Suits":[]}', snapshot_id: null })).toEqual({ data: { Suits: [] }, snapshotId: null });
    expect(parseScanPayload({ inventory: '{"Suits":[]}', snapshot_id: 12 }).snapshotId).toBe(12);
  });

  it('refuses an identity that is not a recorded snapshot', () => {
    for (const snapshot_id of [0, -1, 1.5, Number.NaN]) {
      expect(() => parseScanPayload({ inventory: '{"Suits":[]}', snapshot_id })).toThrow(/Invalid inventory scan identity/);
    }
  });
});

describe('desktop external links', () => {
  it('routes target=_blank HTTPS anchors through the system-browser command', async () => {
    const invoke = vi.fn().mockResolvedValue(true);
    installTauri(invoke);
    const a = document.createElement('a');
    a.href = 'https://warframe.market/items/kogake_prime_set';
    a.target = '_blank';
    a.textContent = 'Kogake Prime';
    document.body.append(a);
    const remove = installDesktopExternalLinkHandler();
    a.click();
    await Promise.resolve();
    expect(invoke).toHaveBeenCalledWith('open_external_url', {
      url: 'https://warframe.market/items/kogake_prime_set',
    });
    remove();
    a.remove();
  });

  it('leaves hosted links alone', () => {
    removeTauri();
    const remove = installDesktopExternalLinkHandler();
    expect(remove).toBeTypeOf('function');
  });
});

describe('desktop WFM auth ops', () => {
  it('desktopWfmStatus() invokes wfm_auth_status', async () => {
    const invoke = vi.fn().mockResolvedValue({ logged_in: true, unlocked: false });
    installTauri(invoke);
    await expect(desktopWfmStatus()).resolves.toEqual({ logged_in: true, unlocked: false });
    expect(invoke).toHaveBeenCalledWith('wfm_auth_status');
  });

  it('desktopWfmLogout() invokes wfm_logout and resolves void', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    installTauri(invoke);
    await expect(desktopWfmLogout()).resolves.toBeUndefined();
    expect(invoke).toHaveBeenCalledWith('wfm_logout');
  });

  it('desktopWfmLoginWithToken() passes the pasted token and platform through', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    installTauri(invoke);
    await desktopWfmLoginWithToken('a.b.c', 'pc');
    expect(invoke).toHaveBeenCalledWith('wfm_login_with_token', { token: 'a.b.c', platform: 'pc' });
  });

  it('desktopWfmLoginCancel() invokes wfm_login_cancel', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    installTauri(invoke);
    await desktopWfmLoginCancel();
    expect(invoke).toHaveBeenCalledWith('wfm_login_cancel');
  });

  it('desktopWfmLogin() sends no WFM credentials, only the platform', async () => {
    const invoke = vi.fn().mockResolvedValue(null);
    installTauri(invoke);
    await desktopWfmLogin('pc');
    expect(invoke).toHaveBeenCalledWith('wfm_login', { platform: 'pc' });
  });

  it('desktopWfmUnlock() asks for nothing and surfaces keyring_unavailable as a typed DesktopCmdError', async () => {
    const invoke = vi.fn().mockRejectedValue({ code: 'keyring_unavailable', message: 'Your system keyring didn’t answer.' });
    installTauri(invoke);
    const err = await desktopWfmUnlock().catch((e) => e);
    expect(invoke).toHaveBeenCalledWith('unlock_jwt');
    expect(err).toBeInstanceOf(DesktopCmdError);
    expect(err.code).toBe('keyring_unavailable');
  });

  it('a non-CmdError rejection (plain string) still becomes an Error, not a swallow', async () => {
    const invoke = vi.fn().mockRejectedValue('boom');
    installTauri(invoke);
    const err = await desktopWfmStatus().catch((e) => e);
    expect(err).toBeInstanceOf(Error);
    expect(err).not.toBeInstanceOf(DesktopCmdError);
    expect(err.message).toBe('boom');
  });
});

it('hosted capabilities do not expose account or native operations', () => {
  const publicData = new HostedTransport();
  for (const name of ['fetchInventory', 'submitPlan', 'fetchOrders', 'scanOverlayNow']) expect(name in publicData).toBe(false);
});

it('preserves the shared WFM access error codes across IPC', async () => {
  for (const code of outcomes.codes) {
    installTauri(vi.fn().mockRejectedValue({ code, message: 'Market access unavailable' }));
    await expect(new TauriTransport().submitPlan([])).rejects.toMatchObject({ code, message: 'Market access unavailable' });
  }
  removeTauri();
});
