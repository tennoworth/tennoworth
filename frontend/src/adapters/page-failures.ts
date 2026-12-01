import type { FrontendFailure } from '../contracts/generated/desktop';
import { resolveInvoke } from './runtime';

const sent = new Set<FrontendFailure>();

/** Tell the app which kind of failure happened and nothing else. Never throws
 *  or rejects, because a failure here must not cause another. */
export function reportPageFailure(failure: FrontendFailure): void {
  if (sent.has(failure)) return;
  sent.add(failure);
  void Promise.resolve().then(() => resolveInvoke()('report_frontend_failure', { failure })).catch(() => {});
}

/** For the desktop main window only. */
export function watchPageFailures(page: Window): void {
  page.addEventListener('error', (event) => {
    // A resource that fails to load, and browser notices such as a
    // ResizeObserver loop, carry no error object.
    if (event instanceof ErrorEvent && event.error != null) reportPageFailure('unhandled_error');
  });
  page.addEventListener('unhandledrejection', () => reportPageFailure('unhandled_rejection'));
}

const REPORT_URL = 'https://github.com/tennoworth/tennoworth/issues/new?template=bug-report.yml';

/** Shown when the app could not start, so it needs no Svelte, WASM, IPC, text
 *  catalog or stylesheet. Always in English, as no catalog may have loaded. */
export function showStartupFailure(target: HTMLElement): void {
  const add = <K extends keyof HTMLElementTagNameMap>(parent: HTMLElement, tag: K, text = '') => {
    const element = document.createElement(tag);
    element.textContent = text;
    parent.append(element);
    return element;
  };
  const page = document.createElement('main');
  page.lang = 'en';
  page.dataset.testid = 'startup-failure';
  // The window is see-through on Linux, so the page needs its own ground.
  Object.assign(page.style, {
    boxSizing: 'border-box', minHeight: '100dvh', padding: '2rem', overflowWrap: 'anywhere',
    background: 'var(--bg, Canvas)', color: 'var(--fg, CanvasText)', font: '1rem/1.5 var(--font-body, system-ui)',
  });
  add(page, 'h1', 'TennoWorth could not start');
  const what = add(page, 'p', 'Part of the app did not load. Try again. If that does not help, quit TennoWorth from its tray icon or end it in your system’s task manager, then open it again.');
  what.setAttribute('role', 'alert');
  const retry = add(page, 'button', 'Try again');
  retry.type = 'button';
  retry.className = 'btn primary';
  retry.addEventListener('click', () => location.reload());
  add(page, 'p', 'If it keeps happening, copy this address into your browser to report it:');
  const link = add(page, 'code', REPORT_URL);
  link.style.userSelect = 'text';
  link.style.setProperty('-webkit-user-select', 'text');
  target.replaceChildren(page);
  retry.focus();
}
