import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { UpdateStatus } from '../contracts/update';
import { LATEST_RELEASE_URL, UPDATE_CHECK_INTERVAL_MS } from '../contracts/update';
import type { SettingsStore } from '../contracts/state-store';
import { failedStartPage, settleFailedStart } from '../domain/failed-start';
import { showStartupFailure } from './startup-failure';

type Answers = Record<string, (args?: Record<string, unknown>) => unknown>;
let answers: Answers;
let calls: Array<[string, Record<string, unknown> | undefined]>;
let settings: Record<string, string>;
const reload = vi.fn();
const report = vi.fn();
let leaving: boolean;
let leave: (() => void) | undefined;

const none: UpdateStatus = { checked: true, outcome: 'ok', available: false, support: 'supported', current_version: '1.0.0', version: null, notes: null };
const offered = (version = '1.0.1'): UpdateStatus => ({ ...none, available: true, version });
const named = (command: string) => calls.filter(([name]) => name === command);
const settle = () => vi.advanceTimersByTimeAsync(300);
const page = () => document.querySelector<HTMLElement>('[data-testid=startup-failure]')!;
const button = (name: string) => [...page().querySelectorAll('button')].find((b) => b.textContent === name && !b.hidden);

function start(): void {
  const target = document.createElement('div');
  target.textContent = 'old page';
  document.body.append(target);
  leave = showStartupFailure(target, { leaving: () => leaving, report, reload });
}

beforeEach(() => {
  vi.useFakeTimers();
  calls = [];
  settings = {};
  leaving = false;
  answers = {
    get_setting: (args) => settings[String(args?.key)] ?? null,
    set_setting: (args) => { settings[String(args?.key)] = String(args?.value); return null; },
    update_status: () => none,
    check_update: () => none,
    install_update: () => null,
    restart_app: () => null,
  };
  vi.stubGlobal('__TAURI_INTERNALS__', {
    invoke: async (command: string, args?: Record<string, unknown>) => { calls.push([command, args]); return answers[command]!(args); },
  });
});
afterEach(() => {
  leave?.();
  leave = undefined;
  reload.mockReset();
  report.mockReset();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
  vi.useRealTimers();
  document.body.replaceChildren();
  sessionStorage.clear();
});

it('explains a failed start and gives both addresses with no way to reach the app', async () => {
  vi.stubGlobal('__TAURI_INTERNALS__', undefined);
  start();
  await settle();
  expect(document.body.textContent).not.toContain('old page');
  expect(page().lang).toBe('en');
  expect(page().querySelector('[role=alert]')?.textContent).toContain('did not load');
  const addresses = [...page().querySelectorAll('code')].map((code) => code.textContent);
  expect(addresses).toEqual([LATEST_RELEASE_URL, expect.stringContaining('/issues/new')]);
  expect(document.activeElement).toBe(button('Try again'));
  expect(button('Install update')).toBeUndefined();
  button('Try again')!.click();
  await settle();
  expect(reload).toHaveBeenCalledTimes(1);
});

it('remembers which page the start failed on, and leaves the stored page alone', async () => {
  settings.view = 'meta';
  start();
  await settle();
  expect(settings).toEqual({ view: 'meta', 'failed-start': 'meta' });
  expect(report).toHaveBeenCalledTimes(1);
});

it('marks and reports nothing when a quit or a reload cut the start off', async () => {
  settings.view = 'meta';
  start();
  leaving = true;
  await settle();
  expect(settings).toEqual({ view: 'meta' });
  expect(report).not.toHaveBeenCalled();
  // The way out stays on screen should the page not leave after all.
  expect(button('Try again')).toBeDefined();
});

it('has nothing to skip when the start failed on Sell or with no stored page', async () => {
  for (const view of [undefined, 'sell']) {
    if (view) settings.view = view;
    start();
    await settle();
    expect(named('set_setting')).toEqual([]);
    leave?.();
  }
});

it('carries the skip across Try again when it cannot be saved', async () => {
  settings.view = 'meta';
  answers.set_setting = () => Promise.reject(new Error('disk full'));
  start();
  await settle();
  const store: SettingsStore = { mode: 'tauri', hydrate: async () => {}, getSetting: (key) => settings[key] ?? null, setSetting: async () => { throw new Error('disk full'); } };
  expect(failedStartPage(store)).toBe('meta');
  await settleFailedStart(store);
  // Said once, and gone after the start that worked.
  expect(failedStartPage(store)).toBeNull();
});

it('carries the skip past an older mark for another page', async () => {
  settings.view = 'meta';
  settings['failed-start'] = 'baro';
  answers.set_setting = () => Promise.reject(new Error('disk full'));
  start();
  await settle();
  const store: SettingsStore = { mode: 'tauri', hydrate: async () => {}, getSetting: (key) => settings[key] ?? null, setSetting: async (key, value) => { settings[key] = value; } };
  expect(failedStartPage(store)).toBe('meta');
  await settleFailedStart(store);
  expect(settings).toEqual({ view: 'sell', 'failed-start': '' });
  expect(failedStartPage(store)).toBeNull();
});

it('says on Windows that the app closes to install', async () => {
  answers.check_update = () => offered();
  start();
  await settle();
  expect(page().textContent).not.toContain('closes');
  leave?.();
  document.body.replaceChildren();
  vi.spyOn(navigator, 'userAgent', 'get').mockReturnValue('Mozilla/5.0 (Windows NT 10.0; Win64; x64)');
  answers.install_update = () => new Promise(() => {});
  start();
  await settle();
  const said = () => page().querySelector('[role=status]')?.textContent;
  expect(said()).toContain('TennoWorth closes to install it, then opens again');
  button('Install update')!.click();
  await settle();
  expect(said()).toContain('TennoWorth closes to install it, then opens again');
});

it('stops offering an update that was withdrawn, and keeps focus on the page', async () => {
  answers.check_update = () => offered();
  start();
  await settle();
  button('Install update')!.focus();
  // A check that failed says nothing about the update.
  answers.check_update = () => ({ ...offered(), outcome: 'offline' });
  await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
  expect(button('Install update')).toBeDefined();
  answers.check_update = () => ({ ...none, checked: true, outcome: 'offline' });
  await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
  expect(button('Install update')).toBeDefined();
  answers.check_update = () => none;
  await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
  expect(button('Install update')).toBeUndefined();
  expect(page().querySelector('[role=status]')?.textContent).toBe('');
  expect(document.activeElement).toBe(button('Try again'));
  answers.check_update = () => offered();
  await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
  expect(button('Install update')).toBeDefined();
});

it('ends a native message with one period', async () => {
  answers.check_update = () => offered();
  answers.install_update = () => Promise.reject({ code: 'no_pending', message: 'No update is pending - check for updates first.' });
  start();
  await settle();
  button('Install update')!.click();
  await settle();
  expect(page().querySelector('[role=status]')?.textContent).toBe('No update is pending - check for updates first. Try again, or install it by hand from the download address below.');
  // The native message asks to try again too, which the page says itself.
  answers.install_update = () => Promise.reject({ code: 'update_install_failed', message: 'Update could not be installed: the connection stopped responding. Try again.' });
  button('Install update')!.click();
  await settle();
  expect(page().querySelector('[role=status]')?.textContent).toBe('Update could not be installed: the connection stopped responding. Try again, or install it by hand from the download address below.');
});

it('waits for the page to be remembered before it tries again, but not for ever', async () => {
  settings.view = 'meta';
  answers.set_setting = () => new Promise(() => {});
  start();
  await settle();
  button('Try again')!.click();
  await settle();
  expect(reload).not.toHaveBeenCalled();
  await vi.advanceTimersByTimeAsync(2000);
  expect(reload).toHaveBeenCalledTimes(1);
});

it('offers a known update, installs it only on a click, then restarts on a click', async () => {
  answers.update_status = () => offered();
  answers.check_update = () => offered();
  start();
  await settle();
  expect(page().querySelector('[role=status]')?.textContent).toContain('1.0.1');
  expect(document.activeElement).toBe(button('Try again'));
  await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
  expect(named('install_update')).toEqual([]);
  const install = button('Install update')!;
  install.focus();
  install.click();
  install.click();
  await settle();
  expect(named('install_update')).toHaveLength(1);
  expect(named('restart_app')).toEqual([]);
  expect(document.activeElement).toBe(button('Restart now'));
  button('Restart now')!.click();
  await settle();
  expect(named('restart_app')).toHaveLength(1);
});

it('finds an update the launch check missed or that came out later', async () => {
  answers.update_status = () => ({ ...none, checked: false, outcome: 'not_checked' });
  answers.check_update = () => Promise.reject(new Error('IPC failed'));
  start();
  await settle();
  expect(button('Install update')).toBeUndefined();
  answers.check_update = () => offered('1.0.2');
  await vi.advanceTimersByTimeAsync(UPDATE_CHECK_INTERVAL_MS);
  expect(button('Install update')).toBeDefined();
});

it('installs by itself only when automatic updates are on, once per version, and never restarts', async () => {
  answers.check_update = () => offered();
  answers.install_update = () => Promise.reject({ code: 'update_install_failed', message: 'Update could not be installed: timeout' });
  for (const [value, installs] of [[undefined, 0], ['off', 0], ['on', 1]] as const) {
    calls = [];
    if (value) settings['auto-update'] = value;
    start();
    await vi.advanceTimersByTimeAsync(3 * UPDATE_CHECK_INTERVAL_MS);
    expect(named('install_update')).toHaveLength(installs);
    expect(named('restart_app')).toEqual([]);
    leave?.();
    document.body.replaceChildren();
  }
});

it('says why an install failed, keeps focus and can be asked again', async () => {
  answers.check_update = () => offered();
  answers.install_update = () => Promise.reject({ code: 'update_install_failed', message: 'Update could not be installed: timeout' });
  start();
  await settle();
  const install = button('Install update')!;
  install.focus();
  install.click();
  await settle();
  expect(page().querySelector('[role=status]')?.textContent).toContain('timeout');
  expect(document.activeElement).toBe(button('Install update'));
  // A release signed by another key can only be installed by hand.
  answers.install_update = () => Promise.reject({ code: 'update_install_failed', message: 'signature mismatch' });
  install.click();
  await settle();
  expect(page().querySelector('[role=status]')?.textContent).toContain('by hand');
  expect(page().querySelector('[role=status]')?.textContent).not.toContain('mismatch');
});
