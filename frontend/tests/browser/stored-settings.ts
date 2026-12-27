import type { Page } from '@playwright/test';

/** The desktop's settings store as the last run left it; null is never saved. */
export const storedSettings = (page: Page, saved: Record<string, string | null>) => page.addInitScript((stored) => {
  type Invoke = (command: string, args?: { key?: string }) => Promise<unknown>;
  type Runtime = { invoke?: Invoke; core?: { invoke: Invoke } };
  const seeded = (invoke: Invoke): Invoke => (command, args) => command === 'get_setting' && args?.key != null && args.key in stored ? Promise.resolve(stored[args.key]) : invoke(command, args);
  for (const key of ['__TAURI_INTERNALS__', '__TAURI__']) {
    let value: Runtime | undefined;
    Object.defineProperty(window, key, {
      configurable: true,
      get: () => value,
      set: (next?: Runtime) => {
        value = next && { ...next, ...(next.invoke ? { invoke: seeded(next.invoke) } : {}), ...(next.core ? { core: { ...next.core, invoke: seeded(next.core.invoke) } } : {}) };
      },
    });
  }
}, saved);
