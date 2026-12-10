import { describe, expect, it } from 'vitest';
import { ipcAnswer } from './test-utils';

describe('ipcAnswer', () => {
  it('answers with objects from this window, as parsed IPC JSON is', () => {
    const answer = ipcAnswer({ categories: { trades: { enabled: true } }, changes: [{ id: 'a' }] });
    expect(Object.getPrototypeOf(answer)).toBe(Object.prototype);
    expect(Object.getPrototypeOf(answer.categories.trades)).toBe(Object.prototype);
    expect(Object.getPrototypeOf(answer.changes)).toBe(Array.prototype);
  });

  it('is how the desktop suites answer, not structuredClone', () => {
    // Under the VM pool structuredClone returns another realm's objects, which
    // $state leaves unproxied; a desktop mock built with it tests a component
    // the app never runs.
    const sources = import.meta.glob('/src/desktop/**/*.test.{ts,svelte}', { query: '?raw', import: 'default', eager: true });
    const files = Object.keys(sources);
    expect(files.length).toBeGreaterThan(10);
    expect(files.filter(file => String(sources[file]).includes('structuredClone('))).toEqual([]);
  });
});
