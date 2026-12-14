// @ts-nocheck - vitest fixtures; the module's TS contract is exercised by tsc.
import { describe, it, expect, afterEach, vi } from 'vitest';
import { installTauri, removeTauri } from '../dev/testing/test-utils.js';
import updateCheckOutcomesFixture from '../../../tests/fixtures/update-check-outcomes.json';
import updateSupportFixture from '../../../tests/fixtures/update-support.json';
import { updateStatus, checkUpdate, installUpdate, restartApp, onUpdateAvailable } from './desktop-update';
import { UPDATE_CHECK_INTERVAL_MS, UPDATE_CHECK_OUTCOMES, UPDATE_SUPPORT } from '../contracts/update';


afterEach(() => {
  removeTauri();
  vi.restoreAllMocks();
});

const NO_UPDATE = {
  checked: true,
  outcome: 'ok',
  available: false,
  support: 'supported',
  current_version: '0.1.0',
  version: null,
  notes: null,
};

describe('command mapping', () => {
  it('keeps updater support states aligned with Rust', () => {
    expect([...UPDATE_SUPPORT]).toEqual(updateSupportFixture);
  });

  it('keeps check outcomes aligned with Rust', () => {
    expect([...UPDATE_CHECK_OUTCOMES]).toEqual(updateCheckOutcomesFixture);
  });

  it('checks for updates every half hour', () => {
    expect(UPDATE_CHECK_INTERVAL_MS).toBe(1_800_000);
  });

  it('checkUpdate invokes its command and passes the result through', async () => {
    const invoke = vi.fn().mockResolvedValue(NO_UPDATE);
    installTauri(invoke);
    expect(await checkUpdate()).toEqual(NO_UPDATE);
    expect(invoke).toHaveBeenCalledWith('check_update');
  });

  it('updateStatus invokes its command and passes the payload through', async () => {
    const invoke = vi.fn().mockResolvedValue(NO_UPDATE);
    installTauri(invoke);
    expect(await updateStatus()).toEqual(NO_UPDATE);
    expect(invoke.mock.calls.map((c) => c[0])).toEqual(['update_status']);
  });

  it('installUpdate invokes install_update and surfaces a typed rejection verbatim', async () => {
    const invoke = vi.fn().mockRejectedValue({
      code: 'update_install_failed',
      message: 'Update could not be installed: signature mismatch',
      category: 'signature_error',
    });
    installTauri(invoke);
    await expect(installUpdate()).rejects.toMatchObject({
      message: 'Update could not be installed: signature mismatch',
      code: 'update_install_failed',
      category: 'signature_error',
    });
    expect(invoke).toHaveBeenCalledWith('install_update');
  });

  it('restartApp invokes restart_app', async () => {
    const invoke = vi.fn().mockResolvedValue(undefined);
    installTauri(invoke);
    await restartApp();
    expect(invoke).toHaveBeenCalledWith('restart_app');
  });
});

describe('onUpdateAvailable', () => {
  it('registers on the update-available event and forwards the payload', async () => {
    const handlers = {};
    const unlisten = vi.fn();
    const listen = vi.fn((name, h) => {
      handlers[name] = h;
      return Promise.resolve(unlisten);
    });
    installTauri(vi.fn(), listen);
    const seen = [];
    const stop = onUpdateAvailable((s) => seen.push(s));
    expect(listen).toHaveBeenCalledTimes(1);
    const status = { ...NO_UPDATE, available: true, version: '0.2.0' };
    handlers['update-available']({ payload: status });
    expect(seen).toEqual([status]);
    await Promise.resolve();
    stop();
    expect(unlisten).toHaveBeenCalledTimes(1);
  });

  it('is a no-op without the event API (never throws)', () => {
    installTauri(vi.fn()); // no event.listen
    expect(() => onUpdateAvailable(() => {})).not.toThrow();
  });

  it('swallows a rejected listen registration', async () => {
    const listen = vi.fn(() => Promise.reject(new Error('acl denied')));
    installTauri(vi.fn(), listen);
    expect(() => onUpdateAvailable(() => {})).not.toThrow();
    await Promise.resolve(); // let the rejection settle - must not surface
  });
});

it('keeps a safe install failure available after reading update status', async () => {
  const { updateDiagnostics } = await import('./desktop-update');
  const invoke = vi.fn();
  installTauri(invoke);
  invoke.mockRejectedValueOnce({
    code: 'update_install_failed',
    message: 'Update could not be installed: 404 Not Found https://private/token',
    category: 'not_found',
    http_status: 404,
  });
  await expect(installUpdate()).rejects.toThrow('404');
  invoke.mockResolvedValueOnce(NO_UPDATE);
  await updateStatus();
  expect(updateDiagnostics()).toEqual({ operation: 'install', status: 'failed', error: 'not_found' });
});

it('classifies a JS-origin error without reading its message', async () => {
  const { updateDiagnostics } = await import('./desktop-update');
  installTauri(vi.fn().mockRejectedValue(new Error('404 Not Found https://private/token')));
  await expect(installUpdate()).rejects.toThrow('404');
  expect(updateDiagnostics()).toEqual({ operation: 'install', status: 'failed', error: 'unclassified_error' });
});

it.each(['offline', 'rejected', 'invalid_manifest', 'unavailable'])('records a check that ended %s as failed, never completed', async (outcome) => {
  const { updateDiagnostics } = await import('./desktop-update');
  installTauri(vi.fn().mockResolvedValue({ ...NO_UPDATE, outcome }));
  await checkUpdate();
  expect(updateDiagnostics()).toEqual({ operation: 'check', status: 'failed', error: outcome });
});

it('records a failed check as failed even when an earlier update is still offered', async () => {
  const { updateDiagnostics } = await import('./desktop-update');
  installTauri(vi.fn().mockResolvedValue({ ...NO_UPDATE, available: true, version: '0.2.0', outcome: 'offline' }));
  await checkUpdate();
  expect(updateDiagnostics()).toEqual({ operation: 'check', status: 'failed', error: 'offline' });
});

it('records a successful check as completed and an unsupported install as skipped', async () => {
  const { updateDiagnostics } = await import('./desktop-update');
  installTauri(vi.fn().mockResolvedValue(NO_UPDATE));
  await checkUpdate();
  expect(updateDiagnostics()).toEqual({ operation: 'check', status: 'completed', error: null });
  installTauri(vi.fn().mockResolvedValue({ ...NO_UPDATE, support: 'appimage_required', outcome: 'not_checked' }));
  await checkUpdate();
  expect(updateDiagnostics()).toEqual({ operation: 'check', status: 'skipped', error: null });
});

it('loads installed notes locally and acknowledges the exact displayed version', async () => {
  const { updateNotes, acknowledgeUpdateNotes, updateNotesCanPresent } = await import('./desktop-update');
  const fixture = (await import('../../../tests/fixtures/update-notes/status.json')).default;
  const invoke = vi.fn().mockResolvedValueOnce(fixture).mockResolvedValueOnce(true).mockResolvedValueOnce(undefined);
  installTauri(invoke);
  expect(await updateNotes()).toEqual(fixture);
  expect(await updateNotesCanPresent()).toBe(true);
  await acknowledgeUpdateNotes(fixture.current_version);
  expect(invoke.mock.calls).toEqual([['update_notes'], ['update_notes_can_present'], ['acknowledge_update_notes', { version: '0.7.103' }]]);
});
