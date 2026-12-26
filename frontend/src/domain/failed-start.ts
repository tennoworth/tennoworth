import type { SettingsStore } from '../contracts/state-store';

const CARRIED = 'tennoworth:failed-start';

/** Keep the skip for Try again, should saving it fail. */
export function carryFailedPage(page: string): void {
  try { sessionStorage.setItem(CARRIED, page); } catch { /* The saved mark still stands. */ }
}

function carriedPage(): string | null {
  try { return sessionStorage.getItem(CARRIED); } catch { return null; }
}

/** The stored page, when the last start failed while opening it. */
export function failedStartPage(store: SettingsStore): string | null {
  const stored = store.getSetting('view');
  return stored && (stored === store.getSetting('failed-start') || stored === carriedPage()) ? stored : null;
}

/** After a start that worked. The player's stored page is replaced only when
 *  this start skipped it; otherwise it would fail again on the start after. */
export async function settleFailedStart(store: SettingsStore): Promise<void> {
  const skipped = failedStartPage(store);
  try { sessionStorage.removeItem(CARRIED); } catch { /* It could not have been kept either. */ }
  try {
    if (skipped) await store.setSetting('view', 'sell');
    if (store.getSetting('failed-start')) await store.setSetting('failed-start', '');
  } catch (error) {
    console.error('The skipped page could not be saved, so the next start may fail or skip it again:', error);
  }
}
