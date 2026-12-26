import type { SettingsStore } from '../contracts/state-store';

/** The stored page, when the last start failed while opening it. */
export function failedStartPage(store: SettingsStore): string | null {
  const failed = store.getSetting('failed-start');
  return failed && failed === store.getSetting('view') ? failed : null;
}

/** After a start that worked. The player's stored page is replaced only when
 *  this start skipped it; otherwise it would fail again on the start after. */
export async function settleFailedStart(store: SettingsStore): Promise<void> {
  if (!store.getSetting('failed-start')) return;
  try {
    if (failedStartPage(store)) await store.setSetting('view', 'sell');
    await store.setSetting('failed-start', '');
  } catch (error) {
    console.error('The failed start is still marked, so the next start opens Sell too:', error);
  }
}
