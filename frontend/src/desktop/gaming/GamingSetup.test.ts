import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import GamingSetup from './GamingSetup.svelte';

afterEach(cleanup);

function mount(wfmStatus: { logged_in: boolean; unlocked: boolean } | null, onsignout = vi.fn(async () => {})) {
  const onconnect = vi.fn();
  render(GamingSetup, { props: { scanning: false, scanText: 'Scanned', autoScanOn: null, overlay: null, wfmStatus, onscan: vi.fn(), onautoscan: vi.fn(), onoverlay: vi.fn(), onconnect, onsignout, ondesktop: vi.fn() } });
  return { onconnect, onsignout, row: () => screen.getByRole('button', { name: /^warframe\.market/ }) };
}

// Signing back in means the on-screen keyboard, so one stray A must not do it.
it('signs out only on a second press, and leaving the row disarms it', async () => {
  const { onsignout, row } = mount({ logged_in: true, unlocked: true });
  expect(row().textContent).toContain('Sign out');
  await fireEvent.click(row());
  expect(onsignout).not.toHaveBeenCalled();
  expect(row().textContent).toContain('Press A again to sign out');
  expect(row().textContent).toContain('Confirm sign out');
  await fireEvent.blur(row());
  expect(row().textContent).not.toContain('Confirm sign out');
  await fireEvent.click(row());
  await fireEvent.click(row());
  expect(onsignout).toHaveBeenCalledOnce();
});

it('says why signing out failed', async () => {
  const { row } = mount({ logged_in: true, unlocked: true }, vi.fn(async () => { throw new Error('Resume or discard the saved batch first.'); }));
  await fireEvent.click(row());
  await fireEvent.click(row());
  await waitFor(() => expect(row().textContent).toContain('Couldn’t sign out: Resume or discard the saved batch first.'));
});

it.each([
  [{ logged_in: false, unlocked: false }, 'Sign in to warframe.market'],
  [{ logged_in: true, unlocked: false }, 'Unlock warframe.market'],
])('opens sign-in or unlock in one press when there is no open session (%o)', async (status, verb) => {
  const { onconnect, onsignout, row } = mount(status);
  expect(row().textContent).toContain(verb);
  await fireEvent.click(row());
  expect(onconnect).toHaveBeenCalledOnce();
  expect(onsignout).not.toHaveBeenCalled();
});
