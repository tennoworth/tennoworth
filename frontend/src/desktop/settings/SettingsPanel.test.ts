// Settings is the only place the theme can be changed inside the shell, so a
// regression here leaves a user with no way to override the OS scheme in the app.
import { describe, it, expect, vi, afterEach, beforeEach } from 'vitest';
import { screen, fireEvent, cleanup, waitFor, within, act } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import SettingsPanel from './SettingsPanel.svelte';
import type { ModePref, ThemeController } from '../../ui/theme';
import type { DesktopCapabilities } from '../../contracts/desktop';
import { AUTO_SCAN_CADENCE_CHOICES, OVERLAY_CARD_SCALE_MAX, OVERLAY_CARD_SCALE_MIN, type AutoScanSettings, type AutoScanStatus } from '../../contracts/desktop';
import { AutoScanController } from '../inventory/auto-scan.svelte';
import type { OverlaySettings } from '../../contracts/data';
import { installTauri, removeTauri } from '../../dev/testing/test-utils';
import { AppIconController } from './app-icon.svelte';
import { LocalStorageStateStore, LOCAL_SETTING_KEYS } from '../../adapters/state-store';
import { UpdateController } from '../updates/update-controller.svelte';
import { createDesktopServices } from '../../adapters/services';
import { PricingController } from './pricing.svelte';

vi.mock('../../adapters/desktop', async (importOriginal) => ({
  ...await importOriginal<typeof import('../../adapters/desktop')>(),
  desktopNotificationPreferences: vi.fn(async () => ({ popups: true, categories: Object.fromEntries(['trades', 'watches', 'baro', 'calendar', 'digest', 'announcements'].map(k => [k, { enabled: true, native: true }])) })),
}));

afterEach(() => {
  cleanup();
  removeTauri();
});

beforeEach(() => {
  // jsdom has no matchMedia; ThemeSwitcher subscribes to it on mount.
  vi.stubGlobal('matchMedia', () => ({
    matches: false,
    addEventListener: () => {},
    removeEventListener: () => {},
  }));
});

// The status strip repeats each state above the page, so section assertions
// read the section itself.
const account = () => within(screen.getByRole('region', { name: 'warframe.market account' }));
const scanning = () => within(screen.getByRole('region', { name: 'Automatic scan' }));

function fakeTheme(pref: ModePref = 'system') {
  const setModePref = vi.fn();
  return {
    theme: { modePref: pref, setModePref, destroy: () => {} } as unknown as ThemeController,
    setModePref,
  };
}

describe('SettingsPanel', () => {
  function pollingTransport() {
    const settings: OverlaySettings = { enabled: false, autoDetect: true, shortcut: 'Ctrl+Shift+O', scale: 1,
      livePrices: true, showOwned: true, diagnostics: false, ocrLanguage: 'auto' };
    const status = { state: 'disabled', backend: 'x11-window', presentationBackend: 'tauri-window', placement: 'anchored', ocrReady: true, ocrLanguage: 'en' };
    let resolve!: (value: typeof status) => void;
    let reject!: (error: Error) => void;
    const pending = new Promise<typeof status>((yes, no) => { resolve = yes; reject = no; });
    const overlayStatus = vi.fn().mockResolvedValueOnce(status).mockReturnValueOnce(pending).mockResolvedValue(status);
    const transport = { getOverlaySettings: async () => settings, overlayStatus,
      updateOverlaySettings: async (next: OverlaySettings) => next,
      setupOverlayCapture: async () => ({ ...status, state: 'watching' }),
      getDiagnostics: async () => ({ available: false, enabled: false, saved: false, entries: [] }),
      getUsagePreferences: async () => ({ enabled: false, available: false }),
      getPriceReportPreferences: async () => ({ enabled: false, available: false, sent_this_week: 0 }),
    } as unknown as DesktopCapabilities;
    return { transport, overlayStatus, resolve, reject, status };
  }

  it('does not poll a selected Settings pane while its document is hidden', async () => {
    vi.useFakeTimers();
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    try {
      const { transport, overlayStatus } = pollingTransport();
      render(SettingsPanel, { props: { theme: fakeTheme().theme, transport } });
      await act(async () => {});
      await act(() => vi.advanceTimersByTimeAsync(5000));
      expect(overlayStatus).toHaveBeenCalledTimes(1);
      hidden.mockReturnValue(false);
      await fireEvent(document, new Event('visibilitychange'));
      await act(async () => {});
      expect(overlayStatus).toHaveBeenCalledTimes(2);
    } finally { hidden.mockRestore(); cleanup(); vi.useRealTimers(); }
  });

  it('waits for both status reads when overlay polling fails before auto scan finishes', async () => {
    vi.useFakeTimers();
    let finish!: () => void;
    try {
      const { transport, overlayStatus, reject } = pollingTransport();
      const refreshStatus = vi.fn().mockReturnValueOnce(new Promise<void>(resolve => { finish = resolve; })).mockResolvedValue(undefined);
      const autoScan = { settings: null, status: null, loading: false, error: null, refreshStatus } as unknown as AutoScanController;
      render(SettingsPanel, { props: { theme: fakeTheme().theme, transport, autoScan } });
      await act(async () => {});
      await act(() => vi.advanceTimersByTimeAsync(1000));
      await act(async () => { reject(new Error('Status unavailable')); });
      await act(() => vi.advanceTimersByTimeAsync(3000));
      expect(refreshStatus).toHaveBeenCalledTimes(1);
      expect(overlayStatus).toHaveBeenCalledTimes(2);
      await act(async () => { finish(); });
      await act(() => vi.advanceTimersByTimeAsync(1000));
      expect(refreshStatus).toHaveBeenCalledTimes(2);
      expect(overlayStatus).toHaveBeenCalledTimes(3);
    } finally { finish?.(); cleanup(); vi.useRealTimers(); }
  });

  it('keeps one polling read in flight and retries after a failed status read', async () => {
    vi.useFakeTimers();
    try {
      const { transport, overlayStatus, reject } = pollingTransport();
      render(SettingsPanel, { props: { theme: fakeTheme().theme, transport } });
      await act(async () => {});
      await act(() => vi.advanceTimersByTimeAsync(3000));
      expect(overlayStatus).toHaveBeenCalledTimes(2);
      await act(async () => { reject(new Error('Status unavailable')); });
      await act(() => vi.advanceTimersByTimeAsync(1000));
      expect(overlayStatus).toHaveBeenCalledTimes(3);
    } finally { cleanup(); vi.useRealTimers(); }
  });

  it('pauses status polling while hidden and resumes on return', async () => {
    vi.useFakeTimers();
    try {
      const { transport, overlayStatus } = pollingTransport();
      const panel = render(SettingsPanel, { props: { theme: fakeTheme().theme, transport } });
      await act(async () => {});
      await panel.rerender({ active: false });
      await act(() => vi.advanceTimersByTimeAsync(5000));
      expect(overlayStatus).toHaveBeenCalledTimes(1);
      await panel.rerender({ active: true });
      await act(() => vi.advanceTimersByTimeAsync(1000));
      expect(overlayStatus).toHaveBeenCalledTimes(2);
    } finally { cleanup(); vi.useRealTimers(); }
  });

  it('does not overwrite the enabled overlay status with an earlier poll', async () => {
    vi.useFakeTimers();
    try {
      const { transport, resolve, status } = pollingTransport();
      render(SettingsPanel, { props: { theme: fakeTheme().theme, transport } });
      await act(async () => {});
      await act(() => vi.advanceTimersByTimeAsync(1000));
      await fireEvent.click(screen.getByRole('checkbox', { name: /Enable local screen recognition/ }));
      await act(async () => {});
      expect(screen.getByText('watching · OCR ready', { selector: 'strong' })).toBeTruthy();
      await act(async () => { resolve(status); });
      expect(screen.getByText('watching · OCR ready', { selector: 'strong' })).toBeTruthy();
    } finally { cleanup(); vi.useRealTimers(); }
  });

  it('renders the Appearance section with the three modes and the System note', () => {
    const { theme } = fakeTheme();
    render(SettingsPanel, { props: { theme } });
    expect(screen.getByRole('heading', { name: 'Settings' })).toBeTruthy();
    expect(screen.getByRole('heading', { name: 'Appearance' })).toBeTruthy();
    for (const label of ['Light', 'Dark', 'System']) {
      expect(screen.getByRole('radio', { name: label })).toBeTruthy();
    }
    expect(screen.getByText(/System follows your operating system/)).toBeTruthy();
  });

  it('marks the stored preference and writes a change through the controller', async () => {
    const { theme, setModePref } = fakeTheme('system');
    render(SettingsPanel, { props: { theme } });
    expect(screen.getByRole('radio', { name: 'System' }).getAttribute('aria-checked')).toBe('true');
    await fireEvent.click(screen.getByRole('radio', { name: 'Dark' }));
    expect(setModePref).toHaveBeenCalledWith('dark');
    expect(screen.getByRole('radio', { name: 'Dark' }).getAttribute('aria-checked')).toBe('true');
    expect(screen.getByRole('radio', { name: 'System' }).getAttribute('aria-checked')).toBe('false');
  });

  it('there is no look picker left - the mode is the only choice', () => {
    const { theme } = fakeTheme();
    render(SettingsPanel, { props: { theme } });
    expect(screen.queryByRole('radiogroup', { name: 'Look' })).toBeNull();
    expect(screen.getAllByRole('radio')).toHaveLength(3);
  });

  function overlayTransport(settings: OverlaySettings, updateOverlaySettings = vi.fn(async (next: OverlaySettings) => next)) {
    return {
      getDiagnostics: async () => ({ available: false, enabled: false, saved: false, entries: [] }),
      getUsagePreferences: vi.fn(async () => ({ enabled: false, available: true })),
      getPriceReportPreferences: vi.fn(async () => ({ enabled: false, available: true, sent_this_week: 0 })),
      setUsagePreferences: vi.fn(async (enabled: boolean) => ({ enabled, available: true })),
      getOverlaySettings: vi.fn(async () => settings),
      updateOverlaySettings,
      overlayStatus: vi.fn(async () => ({ state: 'disabled', backend: 'x11-window', presentationBackend: 'tauri-window', placement: 'anchored', ocrReady: true, ocrLanguage: 'en' })),
      setupOverlayCapture: vi.fn(async () => ({ state: 'watching', backend: 'x11-window', presentationBackend: 'tauri-window', placement: 'anchored', ocrReady: true, ocrLanguage: 'en' })),
      previewRelicOverlay: vi.fn(async () => {}),
      scanOverlayNow: vi.fn(async () => {}),
      openOverlayDiagnostics: vi.fn(async () => {}),
      clearOverlayDiagnostics: vi.fn(async () => {}),
    } as unknown as DesktopCapabilities;
  }

  const overlayOff: OverlaySettings = {
    enabled: false, autoDetect: true, shortcut: 'Ctrl+Shift+O', scale: 1,
    livePrices: true, showOwned: true,
    diagnostics: false, ocrLanguage: 'auto',
  };

  it('requires an explicit desktop opt-in and persists it through the transport', async () => {
    const { theme } = fakeTheme();
    const settings = overlayOff;
    const updateOverlaySettings = vi.fn(async (next: OverlaySettings) => next);
    render(SettingsPanel, { props: { theme, transport: overlayTransport(settings, updateOverlaySettings) } });

    const consent = await screen.findByRole('checkbox', { name: /Enable local screen recognition/ });
    expect((consent as HTMLInputElement).checked).toBe(false);
    await fireEvent.click(consent);
    expect(updateOverlaySettings).toHaveBeenCalledWith({ ...settings, enabled: true });

    const diagnostics = screen.getByRole('checkbox', { name: /Save local recognition diagnostics/ });
    // Settings ignore changes while the previous one is still saving.
    await waitFor(() => expect(diagnostics.getAttribute('aria-disabled')).toBeNull());
    await fireEvent.click(diagnostics);
    expect(await screen.findByText(/Diagnostic captures may contain player or game information/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Open diagnostics' })).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Clear diagnostics' })).toBeTruthy();
  });

  it('offers exactly the card-scale range Rust clamps a stored scale to', async () => {
    const { theme } = fakeTheme();
    render(SettingsPanel, { props: { theme, transport: overlayTransport(overlayOff) } });
    const scale = await screen.findByLabelText('Card scale') as HTMLInputElement;
    expect([scale.min, scale.max]).toEqual([String(OVERLAY_CARD_SCALE_MIN), String(OVERLAY_CARD_SCALE_MAX)]);
  });

  it('saves the reward name language and says why recognition still reads English', async () => {
    const { theme } = fakeTheme();
    const settings: OverlaySettings = {
      enabled: true, autoDetect: true, shortcut: 'Ctrl+Shift+O', scale: 1,
      livePrices: true, showOwned: true, diagnostics: false, ocrLanguage: 'auto',
    };
    const note = 'Preparing the fr reward-name model; until then names are read in English.';
    const updateOverlaySettings = vi.fn(async (next: OverlaySettings) => next);
    const transport = {
      getDiagnostics: async () => ({ available: false, enabled: false, saved: false, entries: [] }),
      getUsagePreferences: vi.fn(async () => ({ enabled: false, available: true })),
      getPriceReportPreferences: vi.fn(async () => ({ enabled: false, available: true, sent_this_week: 0 })),
      getOverlaySettings: vi.fn(async () => settings),
      updateOverlaySettings,
      overlayStatus: vi.fn(async () => ({ state: 'watching', backend: 'x11-window', presentationBackend: 'tauri-window', placement: 'anchored', ocrReady: true, ocrLanguage: 'en', ocrLanguageNote: note })),
    } as unknown as DesktopCapabilities;
    render(SettingsPanel, { props: { theme, transport } });

    expect(await screen.findByText(note)).toBeTruthy();
    const field = screen.getByRole('combobox', { name: 'Reward name language' });
    expect(field.textContent).toContain('Same as the game');
    await fireEvent.click(field);
    await fireEvent.click(screen.getByRole('option', { name: 'Français' }));
    expect(updateOverlaySettings).toHaveBeenCalledWith({ ...settings, ocrLanguage: 'fr' });
  });

  it('checks for desktop updates on demand and reports the current version', async () => {
    const { theme } = fakeTheme();
    const invoke = vi.fn(async (command: string) => {
      if (command === 'check_update') {
        return { checked: true, outcome: 'ok', available: false, support: 'supported', current_version: '0.6.1', version: null, notes: null };
      }
      throw new Error(`unexpected command: ${command}`);
    });
    installTauri(invoke, undefined);
    render(SettingsPanel, { props: { theme, updates: new UpdateController(createDesktopServices()) } });

    await fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(invoke).toHaveBeenCalledWith('check_update');
    expect(await screen.findByText('You’re up to date · v0.6.1')).toBeTruthy();
  });

  it.each([
    ['offline', /Check your connection/],
    ['rejected', /Try again later/],
    ['invalid_manifest', /Try again later/],
    ['unavailable', /Try again later/],
  ])('does not call an install up to date after a check that ended %s', async (outcome, advice) => {
    const { theme } = fakeTheme();
    installTauri(vi.fn().mockResolvedValue({
      checked: true, outcome, available: false, support: 'supported', current_version: '0.6.1', version: null, notes: null,
    }), undefined);
    render(SettingsPanel, { props: { theme, updates: new UpdateController(createDesktopServices()) } });

    await fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect((await screen.findByText(/Couldn’t check for updates/)).textContent).toMatch(advice);
    expect(screen.queryByText(/You’re up to date/)).toBeNull();
    expect(screen.getByRole('button', { name: 'Check for updates' })).toBeTruthy();
  });

  it('offers automatic updates off by default and saves the choice', async () => {
    const { theme } = fakeTheme();
    const values = new Map<string, string>();
    const store = { mode: 'tauri' as const, hydrate: async () => {}, getSetting: (key: string) => values.get(key) ?? null, setSetting: vi.fn(async (key: string, value: string) => { values.set(key, value); }) };
    installTauri(vi.fn(async (command: string) => { throw new Error(`unexpected command: ${command}`); }), undefined);
    render(SettingsPanel, { props: { theme, updates: new UpdateController(createDesktopServices(), store) } });

    const toggle = screen.getByLabelText('Automatic updates') as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    await fireEvent.click(toggle);
    expect(store.setSetting).toHaveBeenCalledWith('auto-update', 'on');
    await fireEvent.click(toggle);
    expect(store.setSetting).toHaveBeenLastCalledWith('auto-update', 'off');
  });

  it('does not call an unsupported non-AppImage Linux install up to date', async () => {
    const { theme } = fakeTheme();
    installTauri(vi.fn().mockResolvedValue({
      checked: true,
      outcome: 'not_checked',
      available: false,
      support: 'appimage_required',
      current_version: '0.6.1',
      version: null,
      notes: null,
    }), undefined);
    render(SettingsPanel, { props: { theme, updates: new UpdateController(createDesktopServices()) } });

    await fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText(/This install can’t update itself/)).toBeTruthy();
    expect(screen.queryByText(/You’re up to date/)).toBeNull();
  });

  it('warns Linux players which glibc this build needs before any check', async () => {
    const { theme } = fakeTheme();
    installTauri(vi.fn(async (command: string) => {
      if (command === 'update_status') {
        return {
          checked: false, outcome: 'not_checked', available: false, support: 'supported', current_version: '0.9.103', version: null, notes: null,
          linux_requirement: { glibc_required: '2.39', glibc_found: '2.41' },
        };
      }
      throw new Error(`unexpected command: ${command}`);
    }), undefined);
    const updates = new UpdateController(createDesktopServices());
    const stop = updates.start();
    render(SettingsPanel, { props: { theme, updates } });

    const warning = await screen.findByTestId('settings-linux-requirement');
    expect(warning.textContent).toContain('needs glibc 2.39 or newer');
    expect(warning.textContent).toContain('can’t start it. This system has glibc 2.41.');
    stop();
  });

  it('shows no Linux requirement on Windows', async () => {
    const { theme } = fakeTheme();
    installTauri(vi.fn(async (command: string) => {
      if (command === 'update_status') {
        return { checked: false, outcome: 'not_checked', available: false, support: 'supported', current_version: '0.9.103', version: null, notes: null, linux_requirement: null };
      }
      throw new Error(`unexpected command: ${command}`);
    }), undefined);
    const updates = new UpdateController(createDesktopServices());
    const stop = updates.start();
    render(SettingsPanel, { props: { theme, updates } });

    await screen.findByRole('button', { name: 'Check for updates' });
    await Promise.resolve();
    expect(screen.queryByTestId('settings-linux-requirement')).toBeNull();
    stop();
  });

  it('labels the branch-only OCR package as a test build', async () => {
    const { theme } = fakeTheme();
    installTauri(vi.fn().mockResolvedValue({
      checked: true,
      outcome: 'not_checked',
      available: false,
      support: 'disabled_test_build',
      current_version: '0.6.1',
      version: null,
      notes: null,
    }), undefined);
    render(SettingsPanel, { props: { theme, updates: new UpdateController(createDesktopServices()) } });

    await fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText('Updates are disabled in this test build.')).toBeTruthy();
    expect(screen.queryByText(/You’re up to date/)).toBeNull();
  });

  it('installs a found update in place and offers the restart there', async () => {
    const { theme } = fakeTheme();
    const invoke = vi.fn(async (command: string) => {
      if (command === 'check_update') {
        return { checked: true, outcome: 'ok', available: true, support: 'supported', current_version: '0.8.99', version: '0.8.100', notes: null };
      }
      if (command === 'install_update') return null;
      throw new Error(`unexpected command: ${command}`);
    });
    installTauri(invoke, undefined);
    render(SettingsPanel, { props: { theme, updates: new UpdateController(createDesktopServices()) } });

    await fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    expect(await screen.findByText(/Version 0\.8\.100 is available/)).toBeTruthy();
    expect(invoke).not.toHaveBeenCalledWith('install_update');
    await fireEvent.click(screen.getByRole('button', { name: 'Install update' }));
    expect(invoke).toHaveBeenCalledWith('install_update');
    expect(await screen.findByRole('button', { name: 'Restart now' })).toBeTruthy();
    expect(screen.getByText(/Version 0\.8\.100 is installed/)).toBeTruthy();
  });

  it('shows a failed in-place install beside the update controls', async () => {
    const { theme } = fakeTheme();
    installTauri(vi.fn(async (command: string) => {
      if (command === 'check_update') {
        return { checked: true, outcome: 'ok', available: true, support: 'supported', current_version: '0.8.99', version: '0.8.100', notes: null };
      }
      throw new Error('download failed: connection reset');
    }), undefined);
    render(SettingsPanel, { props: { theme, updates: new UpdateController(createDesktopServices()) } });

    await fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Install update' }));
    expect((await screen.findByRole('alert')).textContent).toContain('download failed: connection reset');
    expect(screen.getByRole('button', { name: 'Install update' })).toBeTruthy();
  });

  it('keeps the sign-out question open with the reason when removing the sign-in fails', async () => {
    const { theme } = fakeTheme();
    const onwfmlogout = vi.fn().mockRejectedValue(new Error('permission denied'));
    render(SettingsPanel, { props: { theme, wfmStatus: { logged_in: true, unlocked: false }, onwfmlogout } });
    await fireEvent.click(account().getByRole('button', { name: 'Sign out' }));
    await fireEvent.click(within(account().getByRole('group')).getByRole('button', { name: 'Sign out now' }));
    expect((await screen.findByRole('alert')).textContent).toContain('Couldn’t sign out: permission denied');
    // Looked up again: a captured node would answer even after it left the page.
    expect(within(account().getByRole('group')).getByRole('button', { name: 'Sign out now' })).toBeTruthy();
  });

  it('distinguishes locked and signed-out session states', async () => {
    const { theme } = fakeTheme();
    render(SettingsPanel, { props: { theme, wfmStatus: { logged_in: true, unlocked: false } } });
    expect(account().getByText('Signed in · locked')).toBeTruthy();
    cleanup();
    render(SettingsPanel, { props: { theme, wfmStatus: { logged_in: false, unlocked: false } } });
    expect(account().getByText('Signed out')).toBeTruthy();
    expect(account().queryByRole('button', { name: 'Sign out' })).toBeNull();
  });
});

describe('SettingsPanel automatic scanning', () => {
  async function autoScan(settings: AutoScanSettings, status: Partial<AutoScanStatus> = {}) {
    const port = {
      getAutoScanSettings: vi.fn(async () => settings),
      updateAutoScanSettings: vi.fn(async (next: AutoScanSettings) => next),
      autoScanStatus: vi.fn(async () => ({
        enabled: true, cadenceMinutes: 30, adoptAutomatically: true, held: false,
        gameRunning: true, lastScanAt: null, lastError: null, lastFailure: null, nextCheckAt: null, awaitingLoad: false,
        ...status,
      }) as AutoScanStatus),
      setAutoScanHold: vi.fn(async () => {}),
      listenForTauriEvent: vi.fn(() => () => {}),
    };
    const controller = new AutoScanController({
      settings: port as never,
      listen: port.listenForTauriEvent as never,
      parse: (raw) => ({ data: {}, snapshotId: raw.snapshot_id }) as never,
      adopt: vi.fn(),
      isInteractive: () => false,
    });
    await controller.load();
    return { controller, port };
  }

  it('is off with the cadence hidden, and turns on through the transport', async () => {
    const { theme } = fakeTheme();
    const { controller, port } = await autoScan({ enabled: false, cadenceMinutes: 30, adoptAutomatically: true });
    render(SettingsPanel, { props: { theme, autoScan: controller } });

    const toggle = screen.getByRole('checkbox', { name: /Scan automatically while Warframe is running/ }) as HTMLInputElement;
    expect(toggle.checked).toBe(false);
    expect(screen.queryByRole('combobox', { name: /Scan every/ })).toBeNull();

    await fireEvent.click(toggle);
    expect(port.updateAutoScanSettings).toHaveBeenCalledWith({ enabled: true, cadenceMinutes: 30, adoptAutomatically: true });
    expect(await screen.findByRole('combobox', { name: /Scan every/ })).toBeTruthy();
  });

  it('says the scan waits for the game to load the inventory, not when the wait gives up', async () => {
    const { theme } = fakeTheme();
    const { controller } = await autoScan(
      { enabled: true, cadenceMinutes: 30, adoptAutomatically: true },
      { awaitingLoad: true, nextCheckAt: null },
    );
    render(SettingsPanel, { props: { theme, autoScan: controller } });
    expect((await screen.findAllByText(/Next scan when the game loads your inventory/)).length).toBeGreaterThan(0);
    expect(screen.queryByText(/Next scan around/)).toBeNull();
  });

  it('offers exactly the cadences the loop accepts', async () => {
    const { theme } = fakeTheme();
    const { controller, port } = await autoScan({ enabled: true, cadenceMinutes: 15, adoptAutomatically: true });
    render(SettingsPanel, { props: { theme, autoScan: controller } });

    await fireEvent.click(screen.getByRole('combobox', { name: /Scan every/ }));
    expect(screen.getAllByRole('option').map((option) => option.textContent)).toEqual(AUTO_SCAN_CADENCE_CHOICES.map((minutes) => `every ${minutes} minutes`));
    await fireEvent.click(screen.getByRole('option', { name: 'every 60 minutes' }));
    expect(port.updateAutoScanSettings).toHaveBeenCalledWith({ enabled: true, cadenceMinutes: 60, adoptAutomatically: true });
  });

  it('writes the adopt preference, which covers any background scan', async () => {
    const { theme } = fakeTheme();
    const { controller, port } = await autoScan({ enabled: true, cadenceMinutes: 30, adoptAutomatically: true });
    render(SettingsPanel, { props: { theme, autoScan: controller } });

    await fireEvent.click(screen.getByRole('checkbox', { name: /Update the open app automatically/ }));
    expect(port.updateAutoScanSettings).toHaveBeenCalledWith({ enabled: true, cadenceMinutes: 30, adoptAutomatically: false });
  });

  it('puts a control back when its save fails', async () => {
    const { theme } = fakeTheme();
    const { controller, port } = await autoScan({ enabled: true, cadenceMinutes: 30, adoptAutomatically: true });
    port.updateAutoScanSettings.mockRejectedValue(new Error('database is locked'));
    render(SettingsPanel, { props: { theme, autoScan: controller } });

    const adopt = screen.getByRole('checkbox', { name: /Update the open app automatically/ }) as HTMLInputElement;
    await fireEvent.click(adopt);
    await screen.findByText(/database is locked/);
    expect(adopt.checked).toBe(true);

    const select = screen.getByRole('combobox', { name: /Scan every/ });
    await fireEvent.click(select);
    await fireEvent.click(screen.getByRole('option', { name: 'every 60 minutes' }));
    expect(port.updateAutoScanSettings).toHaveBeenLastCalledWith({ enabled: true, cadenceMinutes: 60, adoptAutomatically: true });
    await waitFor(() => expect(select.textContent).toContain('every 30 minutes'));
  });

  it('reports what the loop is doing, including a failure and a paused scan', async () => {
    const { theme } = fakeTheme();
    const waiting = await autoScan({ enabled: true, cadenceMinutes: 30, adoptAutomatically: true }, { gameRunning: false });
    render(SettingsPanel, { props: { theme, autoScan: waiting.controller } });
    expect(scanning().getByText(/Waiting for Warframe/)).toBeTruthy();

    cleanup();
    const failed = await autoScan({ enabled: true, cadenceMinutes: 30, adoptAutomatically: true }, { gameRunning: true, lastError: 'No accountId/nonce pair found in WF memory.' });
    render(SettingsPanel, { props: { theme, autoScan: failed.controller } });
    expect(scanning().getByText(/No accountId\/nonce pair found/)).toBeTruthy();

    cleanup();
    const held = await autoScan({ enabled: true, cadenceMinutes: 30, adoptAutomatically: true }, { held: true });
    render(SettingsPanel, { props: { theme, autoScan: held.controller } });
    expect(scanning().getByText(/paused while a listing review or Trade Session/)).toBeTruthy();
  });

  it('leads with a status strip that links each state to its section', async () => {
    const { theme } = fakeTheme();
    const { controller } = await autoScan({ enabled: true, cadenceMinutes: 15, adoptAutomatically: true }, { gameRunning: false });
    render(SettingsPanel, { props: { theme, autoScan: controller, wfmStatus: { logged_in: true, unlocked: false } } });
    const strip = within(screen.getByLabelText('Current state'));
    const scan = strip.getByRole('link', { name: /Automatic scan/ });
    expect(scan.getAttribute('href')).toBe('#settings-scan');
    expect(scan.textContent).toContain('On · every 15 min');
    expect(scan.textContent).toContain('Waiting for Warframe');
    expect(strip.getByRole('link', { name: /warframe.market/ }).textContent).toContain('Locked');
    expect(document.getElementById('settings-scan')).toBe(screen.getByRole('region', { name: 'Automatic scan' }));
  });
});

describe('App icon setting', () => {
  function appIconFor(mode: 'light' | 'dark', windowIcon = true) {
    localStorage.clear();
    const setAppIcon = vi.fn(async (_colour: string) => ({ windowIcon }));
    const appIcon = new AppIconController({
      store: new LocalStorageStateStore(),
      theme: { mode, subscribe: () => () => {} },
      native: { setAppIcon },
    });
    return { appIcon, setAppIcon };
  }
  const group = () => within(screen.getByRole('radiogroup', { name: 'App icon' }));

  it('offers the four colours under Colour mode, classic blue chosen by default', () => {
    const { appIcon } = appIconFor('light');
    render(SettingsPanel, { props: { theme: fakeTheme().theme, appIcon } });
    const names = group().getAllByRole('radio').map((radio) => radio.closest('label')?.querySelector('.name')?.textContent);
    expect(names).toEqual(['Classic blue', 'Match colour mode', 'Ink', 'Rag']);
    expect((group().getByRole('radio', { name: /^Classic blue/ }) as HTMLInputElement).checked).toBe(true);
    expect(group().getByRole('radio', { name: /^Rag/ }).closest('label')?.textContent).toContain('Hard to see on light taskbars.');
    expect(screen.getByText(/Your desktop shortcut and the installer keep the classic icon/)).toBeTruthy();
  });

  it('applies the resolved colour when a card is chosen', async () => {
    const { appIcon, setAppIcon } = appIconFor('dark');
    render(SettingsPanel, { props: { theme: fakeTheme().theme, appIcon } });
    await fireEvent.click(group().getByRole('radio', { name: /^Match colour mode/ }));
    await waitFor(() => expect(setAppIcon).toHaveBeenLastCalledWith('rag'));
    expect((group().getByRole('radio', { name: /^Match colour mode/ }) as HTMLInputElement).checked).toBe(true);
    expect(localStorage.getItem(LOCAL_SETTING_KEYS['app-icon'])).toBe('match');
  });

  it('says when this session cannot show a window icon, and reports failures', async () => {
    const { appIcon, setAppIcon } = appIconFor('light', false);
    render(SettingsPanel, { props: { theme: fakeTheme().theme, appIcon } });
    await fireEvent.click(group().getByRole('radio', { name: /^Ink/ }));
    await waitFor(() => expect(screen.getByText(/only the tray follows this setting/)).toBeTruthy());
    setAppIcon.mockRejectedValueOnce(new Error('no tray'));
    await fireEvent.click(group().getByRole('radio', { name: /^Rag/ }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('no tray'));
  });

  it('is absent where no controller is given (not a desktop build)', () => {
    render(SettingsPanel, { props: { theme: fakeTheme().theme } });
    expect(screen.queryByRole('radiogroup', { name: 'App icon' })).toBeNull();
  });
});

describe('Settings deep links after the first visit', () => {
  it('shows and acknowledges a section requested while the page is already mounted', async () => {
    const shown = vi.fn();
    const scroll = vi.fn();
    HTMLElement.prototype.scrollIntoView = scroll;
    const theme = { modePref: 'system', setModePref() {} } as unknown as ThemeController;
    const panel = render(SettingsPanel, { props: { theme, section: null, onsectionshown: shown } });
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 10)); });
    expect(shown).not.toHaveBeenCalled();
    // Settings stays mounted when the user leaves it, so the inbox's settings
    // link or the account shortcut arrives as a prop change.
    await panel.rerender({ section: 'account' });
    await act(async () => { await new Promise((resolve) => setTimeout(resolve, 10)); });
    expect(shown).toHaveBeenCalledTimes(1);
    expect(scroll).toHaveBeenCalled();
  });
});

it('acknowledges an initial Settings section once', async () => {
  const shown = vi.fn();
  render(SettingsPanel, { props: { theme: fakeTheme().theme, section: 'account', onsectionshown: shown } });
  await waitFor(() => expect(shown).toHaveBeenCalledTimes(1));
  await act(async () => {});
  expect(shown).toHaveBeenCalledTimes(1);
});

describe('Settings sections fold and remember it', () => {
  const store = () => new LocalStorageStateStore();
  const body = (id: string) => document.getElementById(`settings-${id}-body`) as HTMLElement;
  beforeEach(() => localStorage.clear());

  it('groups the page into sections, every one open on a first visit', () => {
    render(SettingsPanel, { props: { theme: fakeTheme().theme, store: store(), pricing: new PricingController(store()), transport: pollingTransportForSections() } });
    const titles = screen.getAllByRole('region').map((region) => region.getAttribute('id'));
    expect(titles).toEqual(['settings-selling', 'settings-overlay', 'settings-notifications', 'settings-account', 'settings-appearance', 'settings-updates', 'settings-privacy']);
    for (const toggle of screen.getAllByRole('button', { name: /^Hide / })) expect(toggle.getAttribute('aria-expanded')).toBe('true');
  });

  it('folds a section, keeps its controls mounted, and restores the fold next visit', async () => {
    render(SettingsPanel, { props: { theme: fakeTheme().theme, store: store() } });
    const toggle = screen.getByRole('button', { name: 'Hide Appearance' });
    const modes = screen.getByRole('radio', { name: 'Dark' });
    await fireEvent.click(toggle);
    expect(toggle.getAttribute('aria-expanded')).toBe('false');
    expect(toggle.textContent).toContain('Show');
    expect(body('appearance').hidden).toBe(true);
    expect(body('appearance').contains(modes)).toBe(true);
    expect(localStorage.getItem(LOCAL_SETTING_KEYS['settings-collapsed'])).toBe('["appearance"]');

    cleanup();
    render(SettingsPanel, { props: { theme: fakeTheme().theme, store: store() } });
    expect(body('appearance').hidden).toBe(true);
    expect(body('updates').hidden).toBe(false);
    await fireEvent.click(screen.getByRole('button', { name: 'Show Appearance' }));
    expect(body('appearance').hidden).toBe(false);
    expect(localStorage.getItem(LOCAL_SETTING_KEYS['settings-collapsed'])).toBe('[]');
  });

  it('unfolds a section a summary card or a deep link points into', async () => {
    HTMLElement.prototype.scrollIntoView = vi.fn();
    localStorage.setItem(LOCAL_SETTING_KEYS['settings-collapsed'], '["notifications","account"]');
    const panel = render(SettingsPanel, { props: { theme: fakeTheme().theme, store: store(), section: null } });
    expect(body('account').hidden).toBe(true);
    await fireEvent.click(within(screen.getByLabelText('Current state')).getByRole('link', { name: /warframe.market/ }));
    expect(body('account').hidden).toBe(false);
    await panel.rerender({ section: 'notifications' });
    await waitFor(() => expect(body('notifications').hidden).toBe(false));
  });
});

describe('Suggested price rule', () => {
  beforeEach(() => localStorage.clear());
  const setup = () => {
    const pricing = new PricingController(new LocalStorageStateStore());
    render(SettingsPanel, { props: { theme: fakeTheme().theme, pricing } });
    return { pricing, offset: screen.getByRole('spinbutton', { name: /Adjust by/ }) as HTMLInputElement };
  };
  const saved = () => localStorage.getItem(LOCAL_SETTING_KEYS['price-rule']);

  it('starts at the lowest ask with nothing added, and says what that suggests', () => {
    const { offset } = setup();
    expect(screen.getByRole('combobox', { name: 'Suggested price' }).textContent).toContain('Lowest ask');
    expect(offset.value).toBe('0');
    expect(screen.getByTestId('price-rule-example').textContent).toBe('Lowest ask at 20p → suggests 20p.');
    expect(screen.queryByRole('button', { name: 'Match the lowest ask' })).toBeNull();
  });

  it('saves a basis and an offset, and offers the default back', async () => {
    const { pricing, offset } = setup();
    await fireEvent.click(screen.getByRole('combobox', { name: 'Suggested price' }));
    await fireEvent.click(screen.getByRole('option', { name: '90-day median sale' }));
    offset.value = '2';
    await fireEvent.change(offset);
    await waitFor(() => expect(saved()).toBe('{"basis":"median-90d","offset":2}'));
    expect(pricing.healthPrefs.rule).toEqual({ basis: 'median-90d', offset: 2 });
    expect(screen.getByTestId('price-rule-example').textContent).toBe('90-day median sale at 20p → suggests 22p.');
    await fireEvent.click(screen.getByRole('button', { name: 'Match the lowest ask' }));
    await waitFor(() => expect(saved()).toBe('{"basis":"lowest-ask","offset":0}'));
  });

  it('saves a price tolerance and the listing checks to show', async () => {
    const { pricing } = setup();
    const tolerance = screen.getByRole('spinbutton', { name: 'Price tolerance' }) as HTMLInputElement;
    expect(tolerance.value).toBe('0');
    tolerance.value = '3';
    await fireEvent.change(tolerance);
    await waitFor(() => expect(localStorage.getItem(LOCAL_SETTING_KEYS['listing-health'])).toBe('{"tolerance":3,"muted":[]}'));
    const underpriced = screen.getByRole('checkbox', { name: 'Priced well below the market' }) as HTMLInputElement;
    expect(underpriced.checked).toBe(true);
    await fireEvent.click(underpriced);
    await waitFor(() => expect(pricing.healthPrefs).toMatchObject({ tolerance: 3, muted: ['underpriced'] }));
    expect(underpriced.checked).toBe(false);
    expect(screen.getByRole('group', { name: 'Listing checks' })).toBeTruthy();
    tolerance.value = '101';
    await fireEvent.change(tolerance);
    expect(screen.getByRole('alert').textContent).toBe('Enter a whole number from 0 to 100.');
    expect(tolerance.value).toBe('3');
  });

  it('refuses an offset outside the range and keeps the saved one', async () => {
    const { offset } = setup();
    offset.value = '51';
    await fireEvent.change(offset);
    expect(screen.getByRole('alert').textContent).toBe('Enter a whole number from -50 to 50.');
    expect(offset.value).toBe('0');
    expect(saved()).toBeNull();
  });
});

function pollingTransportForSections() {
  const settings: OverlaySettings = { enabled: false, autoDetect: true, shortcut: 'Ctrl+Shift+O', scale: 1,
    livePrices: true, showOwned: true, diagnostics: false, ocrLanguage: 'auto' };
  return {
    getOverlaySettings: async () => settings,
    overlayStatus: async () => ({ state: 'disabled', backend: 'x11-window', presentationBackend: 'tauri-window', placement: 'anchored', ocrReady: true, ocrLanguage: 'en' }),
    getDiagnostics: async () => ({ available: false, enabled: false, saved: false, entries: [] }),
    getUsagePreferences: async () => ({ enabled: false, available: false }),
    getPriceReportPreferences: async () => ({ enabled: false, available: false, sent_this_week: 0 }),
  } as unknown as DesktopCapabilities;
}

describe('warframe.market account', () => {
  const theme = () => fakeTheme().theme;
  const account = () => screen.getByRole('region', { name: 'warframe.market account' });

  it('offers Sign in when signed out, and says what it is for', async () => {
    const onwfmauth = vi.fn();
    render(SettingsPanel, { props: { theme: theme(), wfmStatus: { logged_in: false, unlocked: false }, onwfmauth } });
    const glance = screen.getByLabelText('Current state');
    expect(glance.textContent).toContain('Sign in to list and show your status');
    expect(within(account()).queryByRole('button', { name: 'Sign out' })).toBeNull();
    await fireEvent.click(within(account()).getByRole('button', { name: 'Sign in' }));
    expect(onwfmauth).toHaveBeenCalledWith('needs_login');
  });

  it('offers Unlock beside Sign out while locked, and never calls the session unlocked', async () => {
    const onwfmauth = vi.fn();
    render(SettingsPanel, { props: { theme: theme(), wfmStatus: { logged_in: true, unlocked: false }, onwfmauth } });
    const glance = screen.getByLabelText('Current state');
    expect(glance.textContent).toContain('Locked');
    expect(glance.textContent).not.toMatch(/unlocked/i);
    const buttons = within(account()).getAllByRole('button').map((b) => b.textContent?.trim()).filter((name) => name === 'Unlock' || name === 'Sign out');
    expect(buttons).toEqual(['Unlock', 'Sign out']);
    await fireEvent.click(within(account()).getByRole('button', { name: 'Unlock' }));
    expect(onwfmauth).toHaveBeenCalledWith('needs_unlock');
  });

  it('asks before signing out, starts on Cancel, and Escape backs out', async () => {
    const onwfmlogout = vi.fn(async () => {});
    render(SettingsPanel, { props: { theme: theme(), wfmStatus: { logged_in: true, unlocked: true }, onwfmlogout } });
    const signOut = within(account()).getByRole('button', { name: 'Sign out' });
    await fireEvent.click(signOut);
    const question = within(account()).getByRole('group', { name: 'Sign out of warframe.market on this device?' });
    const cancel = within(question).getByRole('button', { name: 'Cancel' });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    await fireEvent.keyDown(cancel, { key: 'Escape' });
    await waitFor(() => expect(within(account()).queryByRole('group')).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(signOut));
    expect(onwfmlogout).not.toHaveBeenCalled();
    // Escape on the button that opened the question closes it too.
    await fireEvent.click(signOut);
    await fireEvent.keyDown(signOut, { key: 'Escape' });
    await waitFor(() => expect(within(account()).queryByRole('group')).toBeNull());
    await fireEvent.click(signOut);
    await fireEvent.click(within(within(account()).getByRole('group')).getByRole('button', { name: 'Sign out now' }));
    await waitFor(() => expect(onwfmlogout).toHaveBeenCalledOnce());
  });

  it('keeps a failed sign-out’s reason on screen when the status is read again', async () => {
    const view = render(SettingsPanel, { props: { theme: theme(), wfmStatus: { logged_in: true, unlocked: true }, onwfmlogout: async () => {
      await view.rerender({ wfmStatus: { logged_in: true, unlocked: true } });
      throw new Error('Resume or discard the saved batch first.');
    } } });
    await fireEvent.click(within(account()).getByRole('button', { name: 'Sign out' }));
    await fireEvent.click(within(within(account()).getByRole('group')).getByRole('button', { name: 'Sign out now' }));
    expect((await within(account()).findByRole('alert')).textContent).toMatch(/Couldn’t sign out: .*saved batch/);
    expect(within(account()).getByRole('group', { name: 'Sign out of warframe.market on this device?' })).toBeTruthy();
  });
});
