import { afterEach, beforeEach, expect, it, vi } from 'vitest';

const invoke = vi.fn();
vi.mock('./runtime', () => ({ resolveInvoke: () => invoke }));

let failures: typeof import('./page-failures');
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
beforeEach(async () => {
  vi.resetModules();
  invoke.mockReset().mockResolvedValue(null);
  failures = await import('./page-failures');
});
afterEach(() => document.body.replaceChildren());

it('sends the kind alone, once, even when sending fails', async () => {
  invoke.mockRejectedValue(new Error('IPC is down'));
  const page = new EventTarget();
  failures.watchPageFailures(page as Window);
  for (let i = 0; i < 3; i++) {
    page.dispatchEvent(new ErrorEvent('error', { error: new Error('/home/someone'), message: 'secret', filename: 'secret' }));
    page.dispatchEvent(new Event('unhandledrejection'));
    await settle();
  }
  expect(invoke.mock.calls).toEqual([
    ['report_frontend_failure', { failure: 'unhandled_error' }],
    ['report_frontend_failure', { failure: 'unhandled_rejection' }],
  ]);
});

it('ignores resources that fail to load and browser notices', async () => {
  const page = new EventTarget();
  failures.watchPageFailures(page as Window);
  page.dispatchEvent(new Event('error'));
  page.dispatchEvent(new ErrorEvent('error', { message: 'ResizeObserver loop limit exceeded' }));
  await settle();
  expect(invoke).not.toHaveBeenCalled();
});

it('never throws when there is no way to send', async () => {
  invoke.mockImplementation(() => { throw new Error('no IPC'); });
  expect(() => failures.reportPageFailure('render_failed')).not.toThrow();
  await settle();
});

it('explains a failed start without the app', () => {
  const target = document.createElement('div');
  target.textContent = 'old page';
  document.body.append(target);
  failures.showStartupFailure(target);
  expect(target.textContent).not.toContain('old page');
  expect(target.querySelector('main')?.lang).toBe('en');
  expect(target.querySelector('[role=alert]')?.textContent).toContain('did not load');
  expect(target.querySelector('code')?.textContent).toContain('https://github.com/');
  expect(document.activeElement).toBe(target.querySelector('button'));
});
