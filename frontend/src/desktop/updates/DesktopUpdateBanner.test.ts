import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import DesktopUpdateBanner from './DesktopUpdateBanner.svelte';
import { UpdateController } from './update-controller.svelte';
import type { UpdateStatus } from '../../contracts/update';
import type { SettingKey, SettingsStore } from '../../contracts/state-store';

const available: UpdateStatus = {
  checked: true,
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
  };
  const updates = new UpdateController(services, store);
  before?.(updates);
  const stop = updates.start();
  render(DesktopUpdateBanner, { props: { updates } });
  stops.push(stop);
  return { services, updates };
}

const stops: Array<() => void> = [];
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
