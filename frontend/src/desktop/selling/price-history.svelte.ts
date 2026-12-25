import { untrack } from 'svelte';
import type { MarketCapability } from '../../contracts/desktop';
import type { History } from '../../domain/history';

/** How long Top picks wait for the price history before ranking without it. */
const HISTORY_WAIT_MS = 2_000;
/** The history is rebuilt daily. A copy older than this (the app was closed for
 *  a while) would call an old fall a current one, so the download goes first. */
const HISTORY_CURRENT_MS = 3 * 86_400_000;

/** What Sell, Set picks and Trade Session say when advice has no price history
 *  behind it: still loading past the wait, or none to be had. */
export type HistoryNote = 'loading' | 'missing' | null;

/** The year of daily prices the advisor reads, loaded with the app so the first
 *  Top picks already use it. `needed` says a ranking is waiting on it. */
export function createPriceHistory({ load, needed, getNow }: { load: MarketCapability['loadHistory']; needed: () => boolean; getNow: () => number }) {
  let value = $state.raw<History | null>(null);
  let loading = $state(true);
  let waited = $state(false);
  let request = 0;

  function reload() {
    const current = ++request;
    loading = true;
    // The same day's file again is no change, so it does not ask for advice again.
    const adopt = (history: History | null) => { if (current === request && history && history.generated_at !== value?.generated_at) value = history; };
    void load((cached) => { if (getNow() - Date.parse(cached.generated_at) < HISTORY_CURRENT_MS) adopt(cached); })
      .catch(() => null)
      .then((history) => { adopt(history); if (current === request) loading = false; });
  }
  untrack(reload);

  let settled = $derived(value !== null || !loading || waited);
  $effect(() => {
    if (settled || !needed()) return;
    const timer = setTimeout(() => { waited = true; }, HISTORY_WAIT_MS);
    return () => clearTimeout(timer);
  });

  return {
    reload,
    get value() { return value; },
    get settled() { return settled; },
    get note(): HistoryNote { return value ? null : !loading ? 'missing' : waited ? 'loading' : null; },
  };
}
