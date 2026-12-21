import { cleanup, screen } from '@testing-library/svelte';
import { createRawSnippet } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { renderDesktop } from '../../dev/preview/render-desktop';
import StatusStrip from './StatusStrip.svelte';

afterEach(() => { cleanup(); vi.unstubAllGlobals(); });

it('measures one strip when the first scan turns the landing into the workspace', async () => {
  let watching = 0;
  let created = 0;
  vi.stubGlobal('ResizeObserver', class { constructor() { created++; } observe() { watching++; } disconnect() { watching--; } });
  vi.stubGlobal('matchMedia', () => ({ matches: true, addEventListener() {}, removeEventListener() {} }));
  const clearance = () => document.documentElement.style.getPropertyValue('--sticky-header-clearance');
  const props = {
    inShell: false, inventory: { inventoryName: '', restored: true, pullingInventory: false }, listing: {}, filters: {},
    unresolvedCount: 0, unresolvedSummary: '', inventoryFreshness: 'unknown', inventoryStaleness: null, inventoryTimestamp: null,
    marketFreshness: 'unknown', marketStaleness: null, baroState: null, unreadNotifications: 0, wfmLabel: '',
    projectLinkAnchors: createRawSnippet(() => ({ render: () => '<span></span>' })),
    onexport() {}, onimport() {}, onclear() {}, onupdates() {}, onfeedback() {}, onauth() {},
  };
  const { rerender, unmount } = renderDesktop(StatusStrip, { props: props as never });
  const strip = screen.getByRole('banner');
  strip.style.position = 'sticky';
  expect([clearance(), strip.dataset.fit, created]).toEqual(['', undefined, 2]);

  await rerender({ inShell: true } as never);
  expect(clearance()).toBe('0px');
  expect(strip.dataset.fit).toBeDefined();
  expect(created).toBe(2);

  await rerender({ inShell: false } as never);
  expect([clearance(), strip.dataset.fit, created]).toEqual(['', undefined, 2]);
  unmount();
  expect(watching).toBe(0);
});
