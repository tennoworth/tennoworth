import { afterEach, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import CrashNotice from './CrashNotice.svelte';
afterEach(() => { cleanup(); document.body.replaceChildren(); });

const notice = () => screen.queryByRole('region', { name: 'TennoWorth crashed last time' });

it('asks only once it can be shown, and only once', async () => {
  const take = vi.fn(async () => true);
  const props = { take, onreview: () => {} };
  const { rerender } = render(CrashNotice, { ...props, active: false });
  await Promise.resolve();
  expect(take).not.toHaveBeenCalled();
  await rerender({ ...props, active: true });
  await waitFor(() => expect(notice()).not.toBeNull());
  await rerender({ ...props, active: false });
  expect(notice()).toBeNull();
  await rerender({ ...props, active: true });
  expect(notice()).not.toBeNull();
  expect(take).toHaveBeenCalledTimes(1);
});

it('stays away after no crash or a failed answer', async () => {
  for (const take of [async () => false, async () => { throw new Error('no'); }]) {
    render(CrashNotice, { take, onreview: () => {}, active: true });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(notice()).toBeNull();
    cleanup();
  }
});

it('moves focus to the view before it opens the report or closes', async () => {
  const main = document.createElement('main');
  main.className = 'workspace';
  document.body.append(main);
  const onreview = vi.fn(() => { expect(document.activeElement).toBe(main); });
  for (const name of ['Review report', 'Not now']) {
    render(CrashNotice, { take: async () => true, onreview, active: true });
    const button = await screen.findByRole('button', { name });
    button.focus();
    await fireEvent.click(button);
    expect(notice()).toBeNull();
    expect(document.activeElement).toBe(main);
    cleanup();
    main.blur();
  }
  expect(onreview).toHaveBeenCalledTimes(1);
});
