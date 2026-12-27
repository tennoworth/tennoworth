import { afterEach, expect, it, vi } from 'vitest';
import { createToastQueue } from './toast-queue.svelte';

afterEach(() => { vi.useRealTimers(); });

it.each([4500, 5000])('expires each confirmation independently after %i ms', duration => {
  vi.useFakeTimers();
  const queue = createToastQueue(duration);
  queue.push('first');
  vi.advanceTimersByTime(1000);
  queue.push('second');
  vi.advanceTimersByTime(duration - 1001);
  expect(queue.toasts).toHaveLength(2);
  vi.advanceTimersByTime(1);
  expect(queue.toasts.map(toast => toast.text)).toEqual(['second']);
  vi.advanceTimersByTime(1000);
  expect(queue.toasts).toEqual([]);
  expect(vi.getTimerCount()).toBe(0);
});

it('keeps an error until it is dismissed', () => {
  vi.useFakeTimers();
  const queue = createToastQueue(4500);
  queue.push('Couldn’t update the price', 'error');
  vi.advanceTimersByTime(60_000);
  expect(queue.toasts.map(toast => toast.kind)).toEqual(['error']);
  expect(vi.getTimerCount()).toBe(0);
  queue.dismiss(queue.toasts[0].id);
  expect(queue.toasts).toEqual([]);
});

it('shows one error at a time: a new error replaces the old one', () => {
  vi.useFakeTimers();
  const queue = createToastQueue(4500);
  queue.push('saved');
  queue.push('Couldn’t hide the order', 'error', { about: 'a:visibility' });
  queue.push('Couldn’t delete Volt Prime', 'error', { about: 'b:delete' });
  expect(queue.toasts.map(toast => toast.text)).toEqual(['saved', 'Couldn’t delete Volt Prime']);
  expect(queue.toasts[1].about).toBe('b:delete');
  expect(vi.getTimerCount()).toBe(1);
});

it('lets an input check fade, and brings back the failure it covered', () => {
  vi.useFakeTimers();
  const queue = createToastQueue(4500);
  queue.push('Couldn’t delete the order', 'error', { about: 'a:delete' });
  queue.push('Price 1000000 is over the cap', 'error', { about: 'b:price', fade: true });
  expect(queue.toasts.map(toast => toast.text)).toEqual(['Price 1000000 is over the cap']);
  vi.advanceTimersByTime(4500);
  expect(queue.toasts.map(toast => toast.text)).toEqual(['Couldn’t delete the order']);
  expect(vi.getTimerCount()).toBe(0);

  queue.push('Price 1000000 is over the cap', 'error', { about: 'b:price', fade: true });
  queue.dismiss(queue.toasts[0].id);
  expect(queue.toasts.map(toast => toast.text)).toEqual(['Couldn’t delete the order']);

  // A newer lasting failure replaces it for good.
  queue.push('Price 1000000 is over the cap', 'error', { about: 'b:price', fade: true });
  queue.push('Couldn’t hide the order', 'error', { about: 'c:visibility' });
  vi.advanceTimersByTime(4500);
  expect(queue.toasts.map(toast => toast.text)).toEqual(['Couldn’t hide the order']);
});

it('clears an error once the same action succeeds, and leaves other actions alone', () => {
  const queue = createToastQueue(4500);
  queue.push('Couldn’t hide the order', 'error', { about: 'a:visibility' });
  queue.push('Repriced Volt Prime', 'success', { about: 'a:fix' });
  expect(queue.toasts.map(toast => toast.kind)).toEqual(['error', 'success']);
  queue.push('Shown again', 'success', { about: 'a:visibility' });
  expect(queue.toasts.every(toast => toast.kind === 'success')).toBe(true);
  // A bare subject (the order was deleted) clears every action's error on it.
  queue.push('Couldn’t update the price', 'error', { about: 'a:price' });
  queue.resolve('b');
  expect(queue.toasts.some(toast => toast.kind === 'error')).toBe(true);
  queue.resolve('a');
  expect(queue.toasts.some(toast => toast.kind === 'error')).toBe(false);
  queue.dispose();
});

it('does not bring back a covered failure once its action has worked', () => {
  vi.useFakeTimers();
  const queue = createToastQueue(4500);
  queue.push('Couldn’t delete the order', 'error', { about: 'a:delete' });
  queue.push('Price 1000000 is over the cap', 'error', { about: 'b:price', fade: true });
  queue.resolve('a');
  vi.advanceTimersByTime(4500);
  expect(queue.toasts).toEqual([]);
});

it('cancels a manually dismissed timer without affecting other toasts', () => {
  vi.useFakeTimers();
  const queue = createToastQueue(4500);
  queue.push('first');
  queue.push('second');
  queue.dismiss(queue.toasts[0].id);
  queue.dismiss(-1);
  expect(queue.toasts.map(toast => toast.text)).toEqual(['second']);
  expect(vi.getTimerCount()).toBe(1);
  queue.dispose();
  expect(vi.getTimerCount()).toBe(0);
});

it('cancels all timers on disposal and ignores late async notifications', () => {
  vi.useFakeTimers();
  const queue = createToastQueue(5000);
  queue.push('first');
  queue.push('second');
  queue.dispose();
  queue.dispose();
  queue.push('late');
  expect(vi.getTimerCount()).toBe(0);
  expect(queue.toasts.map(toast => toast.text)).toEqual(['first', 'second']);
});

it('brings back a covered failure when the check that covered it is resolved', () => {
  vi.useFakeTimers();
  const queue = createToastQueue(4500);
  queue.push('Couldn’t toggle: offline', 'error', { about: 'a:visibility' });
  queue.push('Price 99999999 is over the cap', 'error', { about: 'a:price', fade: true });
  queue.resolve('a:price');
  expect(queue.toasts.map(toast => toast.text)).toEqual(['Couldn’t toggle: offline']);
  expect(vi.getTimerCount()).toBe(0);
  // It is not held back to reappear after some later, unrelated check.
  queue.push('Price 99999999 is over the cap', 'error', { about: 'c:price', fade: true });
  vi.advanceTimersByTime(4500);
  expect(queue.toasts.map(toast => toast.text)).toEqual(['Couldn’t toggle: offline']);
});

it('keeps every lasting message until it is dismissed, and lets a success fade', () => {
  vi.useFakeTimers();
  const queue = createToastQueue(4500, { lasting: true });
  queue.push('first closed report', 'error');
  queue.push('second closed report', 'error');
  queue.push('sent without its picture', 'info');
  queue.push('sent', 'success');
  vi.advanceTimersByTime(60_000);
  expect(queue.toasts.map(toast => toast.text)).toEqual(['first closed report', 'second closed report', 'sent without its picture']);
  queue.dismiss(queue.toasts[0].id);
  expect(queue.toasts).toHaveLength(2);
});
