import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import DesktopUpdateBanner from './DesktopUpdateBanner.svelte';
import { UpdateController } from './update-controller.svelte';
import { UPDATE_CHECK_INTERVAL_MS, type UpdateProgress, type UpdateStatus } from '../../contracts/update';
import type { SettingKey, SettingsStore } from '../../contracts/state-store';

const available: UpdateStatus = {
  checked: true,
  outcome: 'ok',
  available: true,
  support: 'supported',
  version: '0.8.0',
  current_version: '0.7.107',
  notes: null,
} as UpdateStatus;

function settings(initial: Partial<Record<SettingKey, string>> = {}): SettingsStore {
  const values = new Map(Object.entries(initial));
  return {
    mode: 'tauri',
    hydrate: async () => {},
    getSetting: (key) => values.get(key) ?? null,
    setSetting: vi.fn(async (key: SettingKey, value: string) => { values.set(key, value); }),
  };
}

function mount(installUpdate: () => Promise<void>, store?: SettingsStore, before?: (updates: UpdateController) => void) {
  const services = {
    updateStatus: vi.fn(async () => available),
    checkUpdate: vi.fn(async () => available),
    installUpdate: vi.fn(installUpdate),
    restartApp: vi.fn(async () => {}),
    onUpdateAvailable: vi.fn(() => () => {}),
    onUpdateProgress: vi.fn((cb: (p: UpdateProgress) => void) => { progress = cb; return () => {}; }),
  };
  const updates = new UpdateController(services, store);
  before?.(updates);
  const stop = updates.start();
  render(DesktopUpdateBanner, { props: { updates } });
  stops.push(stop);
  return { services, updates };
}

const stops: Array<() => void> = [];
let progress: ((p: UpdateProgress) => void) | null = null;
afterEach(() => { stops.splice(0).forEach((stop) => stop()); cleanup(); vi.restoreAllMocks(); });

describe('desktop update banner install failures', () => {
  it('turns a rejected signature into a one-time manual download, not a raw error', async () => {
    mount(async () => { throw new Error('Signature verification failed'); });
    await fireEvent.click(await screen.findByRole('button', { name: 'Install update' }));
    const note = await screen.findByTestId('update-manual-install');
    expect(note.textContent).toContain('Download it once');
    const link = note.querySelector('a');
    expect(link?.getAttribute('href')).toBe('https://github.com/tennoworth/tennoworth/releases/latest');
    expect(link?.getAttribute('target')).toBe('_blank');
    expect(screen.queryByText('Signature verification failed')).toBeNull();
  });

  it('keeps showing other install failures as they are', async () => {
    mount(async () => { throw new Error('download failed: connection reset'); });
    await fireEvent.click(await screen.findByRole('button', { name: 'Install update' }));
    expect(await screen.findByText('download failed: connection reset')).toBeTruthy();
    expect(screen.queryByTestId('update-manual-install')).toBeNull();
  });
});

describe('update check results', () => {
  const none: UpdateStatus = { ...available, available: false, version: null };

  async function announce(result: UpdateStatus) {
    const { services, updates } = mount(async () => {});
    updates.info = null;
    services.checkUpdate.mockResolvedValue(result);
    await updates.check({ announce: true });
    return (await screen.findByTestId('update-banner')).textContent;
  }

  it('says up to date only when the check worked', async () => {
    expect(await announce(none)).toContain('You’re up to date · v0.7.107');
    cleanup();
    for (const outcome of ['offline', 'rejected', 'invalid_manifest', 'unavailable'] as const) {
      const text = await announce({ ...none, outcome });
      expect(text).toContain('Couldn’t check for updates');
      expect(text).not.toContain('up to date');
      expect(screen.getByRole('button', { name: 'Check again' })).toBeTruthy();
      cleanup();
    }
  });

  it('keeps an update found earlier installable after a failed check', async () => {
    const { services, updates } = mount(async () => {});
    await screen.findByRole('button', { name: 'Install update' });
    services.checkUpdate.mockResolvedValue({ ...available, outcome: 'offline' });
    await updates.check();
    await fireEvent.click(screen.getByRole('button', { name: 'Install update' }));
    expect(services.installUpdate).toHaveBeenCalledTimes(1);
  });

  it('does not reopen a dismissed banner when a periodic check fails', async () => {
    vi.useFakeTimers();
    try {
      const { services, updates } = mount(async () => {});
      await vi.advanceTimersByTimeAsync(0);
      updates.dismissed = true;
      services.checkUpdate.mockResolvedValue({ ...available, outcome: 'offline' });
      await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
      expect(services.checkUpdate).toHaveBeenCalledTimes(1);
      expect(updates.dismissed).toBe(true);
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('automatic updates', () => {
  it('downloads nothing until the user clicks while the setting is off, the default', async () => {
    const { services } = mount(async () => {}, settings());
    const install = await screen.findByRole('button', { name: 'Install update' });
    await Promise.resolve();
    expect(services.installUpdate).not.toHaveBeenCalled();
    await fireEvent.click(install);
    expect(services.installUpdate).toHaveBeenCalledTimes(1);
  });

  it('installs an offered update by itself once the user turned it on', async () => {
    const { services } = mount(async () => {}, settings({ 'auto-update': 'on' }));
    await waitFor(() => expect(services.installUpdate).toHaveBeenCalledTimes(1));
    expect(await screen.findByRole('button', { name: 'Restart now' })).toBeTruthy();
  });

  it('turning it on installs an update already offered, and saves the choice', async () => {
    const store = settings();
    const { services, updates } = mount(async () => {}, store);
    await screen.findByRole('button', { name: 'Install update' });
    expect(services.installUpdate).not.toHaveBeenCalled();
    await updates.setAutomatic(true);
    expect(store.setSetting).toHaveBeenCalledWith('auto-update', 'on');
    await waitFor(() => expect(services.installUpdate).toHaveBeenCalledTimes(1));
  });

  it('waits out a listing flow, and tries a failing version only once', async () => {
    const { services, updates } = mount(async () => { throw new Error('download failed: connection reset'); }, settings({ 'auto-update': 'on' }), (u) => u.hold(true));
    await screen.findByRole('button', { name: 'Install update' });
    expect(services.installUpdate).not.toHaveBeenCalled();
    updates.hold(false);
    expect(await screen.findByText('download failed: connection reset')).toBeTruthy();
    await updates.check();
    updates.hold(false);
    expect(services.installUpdate).toHaveBeenCalledTimes(1);
  });
});

describe('download progress', () => {
  it('draws the bar and the speed over the last few seconds, then the install', async () => {
    let finish!: () => void;
    const { updates } = mount(() => new Promise<void>((resolve) => { finish = resolve; }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Install update' }));
    updates.report({ downloaded: 0, total: 50_000_000, finished: false }, 0);
    expect((await screen.findByTestId('update-progress')).textContent).toContain('measuring speed');
    updates.report({ downloaded: 2_000_000, total: 50_000_000, finished: false }, 1000);
    updates.report({ downloaded: 6_000_000, total: 50_000_000, finished: false }, 2000);
    await waitFor(() => expect(screen.getByTestId('update-progress').textContent).toContain('6 MB of 50 MB · 3 MB/s'));
    expect(screen.getByRole('meter').getAttribute('aria-valuenow')).toBe('6000000');
    // Samples older than the window drop out, so a slowdown shows.
    updates.report({ downloaded: 7_000_000, total: 50_000_000, finished: false }, 5500);
    updates.report({ downloaded: 7_500_000, total: 50_000_000, finished: false }, 6000);
    expect(updates.progress?.rate).toBeLessThan(1_000_000);
    updates.report({ downloaded: 50_000_000, total: 50_000_000, finished: true }, 9000);
    await waitFor(() => expect(screen.getByTestId('update-progress').textContent).toContain('50 MB downloaded'));
    finish();
    await waitFor(() => expect(screen.queryByTestId('update-progress')).toBeNull());
  });

  it('comes through the Rust event, and is ignored when nothing is installing', async () => {
    const { updates } = mount(() => new Promise<void>(() => {}));
    progress!({ downloaded: 1, total: 2, finished: false });
    expect(updates.progress).toBeNull();
    await fireEvent.click(await screen.findByRole('button', { name: 'Install update' }));
    progress!({ downloaded: 1, total: 2, finished: false });
    expect(updates.progress?.downloaded).toBe(1);
  });

  it('says an offered update will install by itself only when automatic updates are on', async () => {
    mount(() => new Promise<void>(() => {}), settings(), (updates) => { updates.hold(true); });
    expect((await screen.findByTestId('update-banner')).textContent).toContain('Nothing downloads until you install');
    cleanup();
    mount(() => new Promise<void>(() => {}), settings({ 'auto-update': 'on' }), (updates) => { updates.hold(true); });
    const banner = await screen.findByTestId('update-banner');
    expect(banner.textContent).toContain('installs by itself');
    expect(banner.textContent).not.toContain('Nothing downloads');
  });
});
