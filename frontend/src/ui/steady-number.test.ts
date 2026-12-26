import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { steadyNumber } from './steady-number';

// While the page is still scrolling Chromium sends wheels that cannot be
// cancelled and steps the focused number itself: a plain input event, unlike
// typing. The browser suite turns a real wheel; here is what it must spare.
let field: HTMLInputElement;
let detach: () => void;
const told = vi.fn();
const wheel = (cancelable = false) => field.dispatchEvent(new WheelEvent('wheel', { deltaY: 100, cancelable }));
const step = (value: string) => { field.value = value; field.dispatchEvent(new Event('input', { bubbles: true })); };
const type = (value: string) => { field.value = value; field.dispatchEvent(new InputEvent('input', { bubbles: true, inputType: 'insertText' })); };

beforeEach(() => {
  vi.useFakeTimers();
  document.body.innerHTML = '<input type="number" value="10">';
  field = document.querySelector('input')!;
  field.addEventListener('input', () => told(field.value));
  detach = steadyNumber(field) as () => void;
  field.focus();
});
afterEach(() => { detach(); told.mockReset(); vi.useRealTimers(); });

it('takes back the step of a wheel that cannot be cancelled, and tells nobody', () => {
  for (const value of ['9', '11']) { wheel(); step(value); expect(field.value).toBe('10'); }
  expect(told).not.toHaveBeenCalled();
});

it('keeps what is typed, or stepped with an arrow key, right after such a wheel', () => {
  wheel();
  type('105');
  expect(field.value).toBe('105');
  wheel();
  field.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowUp' }));
  step('106');
  expect(field.value).toBe('106');
  wheel();
  vi.runAllTimers();
  step('107');
  expect(field.value).toBe('107');
  expect(told.mock.calls).toEqual([['105'], ['106'], ['107']]);
});

it('never touches whether the field can be edited, and a field removed meanwhile is harmless', () => {
  const observer = new MutationObserver(() => {});
  observer.observe(field, { attributes: true });
  field.readOnly = true;
  observer.takeRecords();
  wheel();
  detach();
  field.remove();
  vi.runAllTimers();
  expect(observer.takeRecords()).toEqual([]);
  expect(field.readOnly).toBe(true);
  expect(field.value).toBe('10');
});
