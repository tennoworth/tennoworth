import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import WindowControls from './WindowControls.svelte';
import ResizeEdges from './ResizeEdges.svelte';
import type { WindowChrome } from '../../adapters/window';

afterEach(cleanup);

function chrome(maximized = false) {
  let resized: () => void = () => {};
  const state = { maximized };
  const api: WindowChrome = {
    minimize: vi.fn(async () => {}),
    toggleMaximize: vi.fn(async () => { state.maximized = !state.maximized; }),
    close: vi.fn(async () => {}),
    startResize: vi.fn(async () => {}),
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

describe('resize edges', () => {
  it('inset the page while the window is not maximized, unless told not to', async () => {
    const { api, state, resize } = chrome();
    const first = render(ResizeEdges, { chrome: api });
    await waitFor(() => expect(document.documentElement.hasAttribute('data-window-inset')).toBe(true));
    state.maximized = true;
    resize();
    await waitFor(() => expect(document.documentElement.hasAttribute('data-window-inset')).toBe(false));
    first.unmount();
    state.maximized = false;
    render(ResizeEdges, { chrome: api, inset: false });
    await waitFor(() => expect(api.isMaximized).toHaveBeenCalled());
    expect(document.documentElement.hasAttribute('data-window-inset')).toBe(false);
  });

  it('start a resize from the grabbed edge, and only with the primary button', async () => {
    const { api } = chrome();
    const { container } = render(ResizeEdges, { chrome: api });
    await waitFor(() => expect(container.querySelectorAll('.resize-edge')).toHaveLength(8));
    await fireEvent.pointerDown(container.querySelector('[data-edge="SouthEast"]')!, { button: 2 });
    expect(api.startResize).not.toHaveBeenCalled();
    await fireEvent.pointerDown(container.querySelector('[data-edge="SouthEast"]')!, { button: 0 });
    expect(api.startResize).toHaveBeenCalledWith('SouthEast');
  });

  it('are gone while the window is maximized, and back when it is restored', async () => {
    const { api, state, resize } = chrome(true);
    const { container } = render(ResizeEdges, { chrome: api });
    await waitFor(() => expect(api.isMaximized).toHaveBeenCalled());
    await Promise.resolve();
    expect(container.querySelectorAll('.resize-edge')).toHaveLength(0);
    state.maximized = false;
    resize();
    await waitFor(() => expect(container.querySelectorAll('.resize-edge')).toHaveLength(8));
  });
});
