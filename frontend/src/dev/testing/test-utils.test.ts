import { describe, expect, it } from 'vitest';
import { ipcAnswer } from './test-utils';

describe('ipcAnswer', () => {
  it('answers with objects from this window, as parsed IPC JSON is', () => {
    const answer = ipcAnswer({ categories: { trades: { enabled: true } }, changes: [{ id: 'a' }] });
    expect(Object.getPrototypeOf(answer)).toBe(Object.prototype);
    expect(Object.getPrototypeOf(answer.categories.trades)).toBe(Object.prototype);
    expect(Object.getPrototypeOf(answer.changes)).toBe(Array.prototype);
  });

  it('is how the suites answer, not structuredClone', () => {
    // Under the VM pool structuredClone returns another realm's objects, which
    // $state leaves unproxied; a mock built with it tests a component the app
    // never runs. Adapters and shared UI mount components too, so every suite
    // is checked except those whose subject is a pure function with no $state.
    const pure = [
      /^\/src\/domain\//,
      /^\/src\/site\/pages\/model\.test\.ts$/,
      /^\/src\/dev\/testing\/test-utils\.test\.ts$/,
    ];
    const sources = import.meta.glob('/src/**/*.test.{ts,svelte}', { query: '?raw', import: 'default', eager: true });
    const files = Object.keys(sources);
    expect(files.filter(file => file.startsWith('/src/adapters/')).length).toBeGreaterThan(3);
    expect(files.filter(file => !pure.some(rule => rule.test(file)) && String(sources[file]).includes('structuredClone('))).toEqual([]);
  });
});
