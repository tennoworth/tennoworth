import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { cleanup, screen, waitFor, within } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import { installTauri, removeTauri } from '../../dev/testing/test-utils';
import WfmAuthDialogs from './WfmAuthDialogs.svelte';

const shown = vi.fn();

beforeEach(() => {
  shown.mockClear();
  Object.defineProperty(HTMLDialogElement.prototype, 'showModal', {
    configurable: true,
    value() { shown(this.dataset.testid); this.setAttribute('open', ''); },
  });
  Object.defineProperty(HTMLDialogElement.prototype, 'close', {
    configurable: true,
    value() { this.removeAttribute('open'); },
  });
});

afterEach(() => {
  cleanup();
  removeTauri();
});

function mount(unlock: () => unknown) {
  const invoke = vi.fn(async (command: string) => (command === 'unlock_jwt' ? unlock() : null));
  installTauri(invoke, undefined);
  const onunlocked = vi.fn();
  return { ...render(WfmAuthDialogs, { props: { onunlocked } }), onunlocked, invoke };
}

const isOpen = (id: string) => screen.getByTestId(id).hasAttribute('open');

it('a saved sign-in opens with nothing on screen', async () => {
  const { component, onunlocked, invoke } = mount(() => null);
  await component.open('needs_unlock', 'list');
  expect(invoke).toHaveBeenCalledWith('unlock_jwt');
  expect(onunlocked).toHaveBeenCalledWith('list');
  expect(shown).not.toHaveBeenCalled();
});

it('a sign-in that can no longer open goes straight to signing in', async () => {
  const { component, onunlocked } = mount(() => { throw { code: 'needs_login', message: 'Log in.' }; });
  await component.open('needs_unlock');
  await waitFor(() => expect(isOpen('wfm-login-dialog')).toBe(true));
  expect(isOpen('wfm-unlock-dialog')).toBe(false);
  expect(onunlocked).not.toHaveBeenCalled();
});

it('a keyring that did not answer says so and can retry', async () => {
  let answer: () => unknown = () => { throw { code: 'keyring_unavailable', message: 'Your system keyring didn’t answer.' }; };
  const { component, onunlocked } = mount(() => answer());
  await component.open('needs_unlock');
  await waitFor(() => expect(isOpen('wfm-unlock-dialog')).toBe(true));
  const dialog = within(screen.getByTestId('wfm-unlock-dialog'));
  // Plain words and the next step, with the system's own text kept for support.
  const error = dialog.getByTestId('wfm-auth-error');
  expect(error.textContent).toMatch(/password store .* didn’t answer\. Start or unlock it, then Try again/);
  expect(error.querySelector('details')?.textContent).toMatch(/keyring didn.t answer/);
  expect(error.querySelector('details')?.hasAttribute('open')).toBe(false);
  expect(dialog.queryByText('Report a bug')).toBeNull();
  // The disclosure comes first in the dialog, but Try again is the step.
  expect(document.activeElement?.textContent?.trim()).toBe('Try again');
  expect(dialog.getByRole('button', { name: 'Try again' }).classList.contains('primary')).toBe(true);
  expect(dialog.getByRole('button', { name: 'Sign in again' })).toBeTruthy();

  answer = () => null;
  dialog.getByRole('button', { name: 'Try again' }).click();
  await waitFor(() => expect(onunlocked).toHaveBeenCalled());
  expect(isOpen('wfm-unlock-dialog')).toBe(false);
});

it('signing in asks for no passphrase and starts on Continue', async () => {
  const { component } = mount(() => null);
  await component.open('needs_login');
  expect(isOpen('wfm-login-dialog')).toBe(true);
  expect(document.activeElement?.textContent?.trim()).toBe('Continue to warframe.market');
  expect(document.activeElement?.classList.contains('primary')).toBe(true);
  expect(screen.getByTestId('wfm-login-dialog').querySelector('input[type="password"]')).toBeNull();
});

it('names the Gaming Mode cause when its keyring does not answer', async () => {
  const invoke = vi.fn(async (command: string) => { if (command === 'unlock_jwt') throw { code: 'keyring_unavailable', message: 'org.freedesktop.secrets was not provided' }; return null; });
  installTauri(invoke, undefined);
  const { component } = render(WfmAuthDialogs, { props: { onunlocked: vi.fn(), gaming: true } });
  await component.open('needs_unlock');
  await waitFor(() => expect(isOpen('wfm-unlock-dialog')).toBe(true));
  expect(within(screen.getByTestId('wfm-unlock-dialog')).getByTestId('wfm-auth-error').textContent).toMatch(/Steam Gaming Mode usually runs no password store/);
});

it('names only the password store this system has', async () => {
  const invoke = vi.fn(async (command: string) => { if (command === 'unlock_jwt') throw { code: 'keyring_unavailable', message: 'Your system keyring didn’t answer (no backend).' }; return null; });
  installTauri(invoke, undefined);
  const { component } = render(WfmAuthDialogs, { props: { onunlocked: vi.fn(), platform: 'windows' } });
  await component.open('needs_unlock');
  await waitFor(() => expect(isOpen('wfm-unlock-dialog')).toBe(true));
  const text = within(screen.getByTestId('wfm-unlock-dialog')).getByTestId('wfm-auth-error').textContent ?? '';
  expect(text).toMatch(/^Windows Credential Manager didn’t answer/);
  expect(text).not.toMatch(/GNOME|KWallet/);
});

it('tells an unreadable key file apart from a password store that did not answer', async () => {
  const { component } = mount(() => { throw { code: 'key_file_unreadable', message: 'The sign-in key file couldn’t be read (reading /home/x/key: permission denied).' }; });
  await component.open('needs_unlock');
  await waitFor(() => expect(isOpen('wfm-unlock-dialog')).toBe(true));
  const error = within(screen.getByTestId('wfm-unlock-dialog')).getByTestId('wfm-auth-error');
  expect(error.textContent).toMatch(/couldn’t read the file that holds the key.*Sign in again to replace it/);
  expect(error.textContent).not.toMatch(/password store|GNOME|KWallet/);
  expect(error.querySelector('details')?.textContent).toMatch(/permission denied/);
});

