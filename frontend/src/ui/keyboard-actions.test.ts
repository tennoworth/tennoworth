import { flushSync } from 'svelte';
import { afterEach, expect, it, vi } from 'vitest';
import { attachTo, reactiveBox } from '../dev/testing/controller-test-root.svelte';
import { busy, closeOnFocusOut, focusLater, roving } from './keyboard-actions';

afterEach(() => { document.body.innerHTML = ''; });

function shown(...elements: Element[]) {
  for (const el of elements) vi.spyOn(el, 'getClientRects').mockReturnValue([{}] as unknown as DOMRectList);
}

it('busy keeps a control focusable but ignores clicks, Enter and Space until it is done', () => {
  document.body.innerHTML = '<button>Save</button>';
  const button = document.querySelector('button')!;
  const clicked = vi.fn();
  button.addEventListener('click', clicked);
  const saving = reactiveBox(true);
  attachTo(button, busy(() => saving.value));
  button.focus();

  button.click();
  const enter = new KeyboardEvent('keydown', { key: 'Enter', cancelable: true });
  button.dispatchEvent(enter);
  expect(clicked).not.toHaveBeenCalled();
  expect(enter.defaultPrevented).toBe(true);
  expect(button.disabled).toBe(false);
  expect(button.getAttribute('aria-disabled')).toBe('true');
  expect(document.activeElement).toBe(button);

  saving.value = false;
  flushSync();
  button.click();
  expect(clicked).toHaveBeenCalledOnce();
  expect(button.hasAttribute('aria-disabled')).toBe(false);
});

it('busy makes a text field read-only rather than disabled', () => {
  document.body.innerHTML = '<input type="number">';
  const input = document.querySelector('input')!;
  const saving = reactiveBox(true);
  attachTo(input, busy(() => saving.value));
  expect(input.readOnly).toBe(true);
  expect(input.disabled).toBe(false);
  saving.value = false;
  flushSync();
  expect(input.readOnly).toBe(false);
});

it('busy follows its control through several saves without being installed again', () => {
  document.body.innerHTML = '<button>Save</button>';
  const button = document.querySelector('button')!;
  const added = vi.spyOn(button, 'addEventListener');
  const removed = vi.spyOn(button, 'removeEventListener');
  const saving = reactiveBox(false);
  const detach = attachTo(button, busy(() => saving.value));
  const installed = added.mock.calls.length;
  for (const on of [true, false, true]) {
    saving.value = on;
    flushSync();
    expect(button.getAttribute('aria-disabled')).toBe(on ? 'true' : null);
  }
  expect(added).toHaveBeenCalledTimes(installed);
  expect(removed).not.toHaveBeenCalled();
  detach();
  expect(removed).toHaveBeenCalledTimes(installed);
});

it('roving gives a row one Tab stop and moves focus with arrows without pressing', () => {
  document.body.innerHTML = '<div><button>A</button><button aria-pressed="true">B</button><button>C</button></div>';
  const group = document.querySelector('div')!;
  const [a, b, c] = [...document.querySelectorAll('button')];
  shown(a, b, c);
  const pressed = vi.fn();
  for (const button of [a, b, c]) button.addEventListener('click', pressed);
  attachTo(group, roving());
  expect([a.tabIndex, b.tabIndex, c.tabIndex]).toEqual([-1, 0, -1]);

  b.focus();
  b.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true }));
  expect(document.activeElement).toBe(c);
  c.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true, cancelable: true }));
  expect(document.activeElement).toBe(a);
  a.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true, cancelable: true }));
  expect(document.activeElement).toBe(c);
  expect([a.tabIndex, b.tabIndex, c.tabIndex]).toEqual([-1, -1, 0]);
  expect(pressed).not.toHaveBeenCalled();
});

it('closeOnFocusOut closes when focus leaves the popover and its trigger only', () => {
  document.body.innerHTML = '<button id="t">Menu</button><div id="pop"><button>Inside</button></div><button id="out">Elsewhere</button>';
  const trigger = document.getElementById('t')!;
  const pop = document.getElementById('pop')!;
  const close = vi.fn();
  attachTo(pop, closeOnFocusOut({ trigger: () => trigger, close }));
  const inside = pop.querySelector('button')!;
  inside.focus();
  trigger.focus();
  expect(close).not.toHaveBeenCalled();
  inside.focus();
  document.getElementById('out')!.focus();
  expect(close).toHaveBeenCalledOnce();
});

const frame = () => new Promise((resolve) => requestAnimationFrame(resolve));

it('focusLater sends focus that fell to the page to the view when its target is gone', async () => {
  document.body.innerHTML = '<main class="workspace"><h2>Sell</h2></main><button id="gone">Dismiss</button>';
  shown(document.querySelector('h2')!);
  const gone = document.getElementById('gone')!;
  gone.focus();
  gone.remove();
  focusLater(() => document.getElementById('missing'));
  await frame();
  expect(document.activeElement).toBe(document.querySelector('h2'));
});

it('focusLater with no target leaves focus that is still somewhere usable alone', async () => {
  document.body.innerHTML = '<main class="workspace"><h2>Sell</h2></main><button id="kept">Kept</button>';
  const kept = document.getElementById('kept')!;
  kept.focus();
  focusLater();
  await frame();
  expect(document.activeElement).toBe(kept);
});

it('focusLater ifDropped moves focus only when it fell to the page', async () => {
  document.body.innerHTML = '<main class="workspace"><h2>Sell</h2></main><button id="a">A</button><button id="b">B</button>';
  const [a, b] = [document.getElementById('a')!, document.getElementById('b')!];
  a.focus();
  focusLater(() => b, { ifDropped: true });
  await frame();
  expect(document.activeElement).toBe(a);
  (document.activeElement as HTMLElement).blur();
  focusLater(() => b, { ifDropped: true });
  await frame();
  expect(document.activeElement).toBe(b);
});
