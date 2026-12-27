import { render, screen, within } from '@testing-library/svelte';
import { afterEach, expect, it, vi } from 'vitest';
import Toast, { type ToastMessage } from './Toast.svelte';

afterEach(() => { document.body.innerHTML = ''; vi.restoreAllMocks(); });

async function frame(): Promise<void> {
  await new Promise(resolve => requestAnimationFrame(() => resolve(undefined)));
}

function page() {
  const main = document.createElement('main');
  main.className = 'workspace';
  main.innerHTML = '<h2>My orders</h2><button data-order="a">✎</button>';
  document.body.append(main);
  vi.spyOn(main.querySelector('h2')!, 'getClientRects').mockReturnValue([{}] as unknown as DOMRectList);
  return main;
}

const error: ToastMessage = { id: 1, kind: 'error', text: 'Couldn’t update the price', about: 'a:price' };
const success: ToastMessage = { id: 2, kind: 'success', text: 'Volt Prime deleted', about: 'b:delete' };

it('returns focus to what a dismissed error was about, never to a toast that fades', async () => {
  const main = page();
  const subject = (about: string | undefined) => main.querySelector<HTMLElement>(`[data-order="${about?.split(':')[0]}"]`);
  const ondismiss = vi.fn();
  const view = render(Toast, { props: { toasts: [error, success], ondismiss, subject } });

  const dismiss = screen.getAllByRole('button', { name: 'Dismiss' })[0];
  dismiss.focus();
  dismiss.click();
  expect(ondismiss).toHaveBeenCalledWith(1);
  await view.rerender({ toasts: [success], ondismiss, subject });
  await frame();
  expect(document.activeElement).toBe(main.querySelector('[data-order="a"]'));
});

it('falls back to the view when the control is gone, also when a success clears the error', async () => {
  const main = page();
  const view = render(Toast, { props: { toasts: [error], subject: () => null } });
  screen.getByRole('button', { name: 'Dismiss' }).focus();
  await view.rerender({ toasts: [success], subject: () => null });
  await frame();
  expect(document.activeElement).toBe(main.querySelector('h2'));
});

it('leaves focus alone when a toast goes while the player is elsewhere', async () => {
  const main = page();
  const elsewhere = main.querySelector<HTMLElement>('[data-order="a"]')!;
  const view = render(Toast, { props: { toasts: [error], subject: () => null } });
  elsewhere.focus();
  await view.rerender({ toasts: [], subject: () => null });
  await frame();
  expect(document.activeElement).toBe(elsewhere);
});

it('gives a message its own words in the accessibility tree, beside Dismiss', () => {
  page();
  render(Toast, { props: { toasts: [error] } });
  expect(within(screen.getByRole('alert')).getByRole('paragraph').textContent).toBe(error.text);
});
