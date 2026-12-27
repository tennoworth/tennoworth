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
