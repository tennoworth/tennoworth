import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import WindowControls from './WindowControls.svelte';
import type { WindowChrome } from '../../adapters/window';

afterEach(cleanup);

function chrome(maximized = false) {
  let resized: () => void = () => {};
  const state = { maximized };
  const api: WindowChrome = {
    minimize: vi.fn(async () => {}),
    toggleMaximize: vi.fn(async () => { state.maximized = !state.maximized; }),
    close: vi.fn(async () => {}),
    isMaximized: vi.fn(async () => state.maximized),
    onResized: vi.fn((cb: () => void) => { resized = cb; return () => {}; }),
  };
  return { api, state, resize: () => resized() };
}

describe('window controls', () => {
  it('minimize, maximize and close the window', async () => {
    const { api } = chrome();
    render(WindowControls, { chrome: api });
    await fireEvent.click(screen.getByRole('button', { name: 'Minimize' }));
    await fireEvent.click(await screen.findByRole('button', { name: 'Maximize' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(api.minimize).toHaveBeenCalledOnce();
    expect(api.toggleMaximize).toHaveBeenCalledOnce();
    expect(api.close).toHaveBeenCalledOnce();
  });

  it('offers Restore while maximized, including when the window manager maximized it', async () => {
    const { api, state, resize } = chrome();
    render(WindowControls, { chrome: api });
    await fireEvent.click(await screen.findByRole('button', { name: 'Maximize' }));
    expect(await screen.findByRole('button', { name: 'Restore' })).toBeTruthy();
    // A double-click on the strip or a snap maximizes without these buttons.
    state.maximized = false;
    resize();
    await waitFor(() => expect(screen.getByRole('button', { name: 'Maximize' })).toBeTruthy());
  });

  it('are not a drag handle', () => {
    const { api } = chrome();
    const { container } = render(WindowControls, { chrome: api });
    expect(container.querySelector('.window-controls')?.getAttribute('data-tauri-drag-region')).toBe('false');
  });
});
