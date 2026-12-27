import type { Market, OwnedRecord } from '../../contracts/data';
import { call } from '../../domain/native';
import type { ReadStart } from '../orders/controller.svelte';
import type { DesktopServices } from '../../contracts/services';
import type { AccountOrders } from '../../contracts/generated/desktop';
import { t } from '../../i18n/i18n.svelte';
import type { Allocation, KeepSettings, ProtectionPlan, ProtectionState, ProtectionInventory } from '../../contracts/protection';
import { changedItems } from './previous-scan.svelte';
import { humanError } from '../../contracts/errors';
import { type AccessStatus, ALLOWANCE_CHANGED_EVENT, INVENTORY_CHANGED_EVENT, TRADE_DETECTED_EVENT, WFM_ACCESS_EVENT } from '../../contracts/generated/desktop';

/**
 * Native changes that can move listed or available quantities: the trade
 * allowance, a trade the game confirmed, the game saying the inventory changed
 * (the scan then vouches for nothing), and market access policy changes. A new
 * inventory arrives through `setInventory`, and the app's own saves refresh
 * themselves.
 */
export const PROTECTION_REFRESH_EVENTS = [ALLOWANCE_CHANGED_EVENT, TRADE_DETECTED_EVENT, INVENTORY_CHANGED_EVENT, WFM_ACCESS_EVENT] as const;

/**
 * The backstop for listings changed outside the app, on the website or another
 * client. Each refresh reads the user's orders from warframe.market, and every
 * listing submission reads them again natively, so this only keeps the shown
 * quantities current.
 */
export const PROTECTION_BACKSTOP_MS = 5 * 60_000;

/**
 * How long after a read of the orders failed they are asked for again: the
 * change that asked for them (a sale, a send) will not ask twice, and a listing
 * it closed would stay on screen until the backstop. The transport has already
 * retried by then, so this is the two minutes native lets a failed read stand
 * (`FAILED_READ`), and a market that is down costs one request in that time.
 */
export const PROTECTION_RETRY_MS = 2 * 60_000;

/**
 * While a listing review or Trade Session is open, the quantities refresh this
 * often instead: that is how an open review learns the native snapshot moved
 * under it and blocks sending. A review is short and watched, so the cost is
 * bounded.
 */
export const PROTECTION_REVIEW_MS = 30_000;

export interface ProtectionSchedule {
  listen: DesktopServices['listenForTauriEvent'];
  document: Pick<Document, 'hidden' | 'addEventListener' | 'removeEventListener'>;
  setInterval: (fn: () => void, ms: number) => number;
  clearInterval: (id: number) => void;
  now: () => number;
  /** Whether a listing review or Trade Session is open. */
  reviewing: () => boolean;
}

/** The items a keep rule can name when native has not answered (a failed or
 *  pending read), by the rule native's `protectable` follows: unranked copies
 *  of a market item that is not a set or relic, a fish by the fish. Native
 *  checks every saved rule again; tests/fixtures/holdings pins the two
 *  together. */
export function keepable(owned: Iterable<{ slug: string; rank?: number | null }>, market: { items: Record<string, unknown> } | null | undefined): string[] {
  return [...new Set([...owned].filter(row => row.rank == null && sellableItem(row.slug, market)).map(row => row.slug))].sort();
}

const sellableItem = (slug: string, market: { items: Record<string, unknown> } | null | undefined) =>
  !slug.endsWith('_set') && !slug.endsWith('_relic') && !!market?.items[slug];

/** Whether Copies of every item already keeps what an item's own rule asks
 *  for. The larger number applies, and `onTop` (its leveled copies and the
 *  parts the set needs) adds to the rule alone: native's `allocate`, pinned by
 *  tests/fixtures/keep-settings/larger-number.json. */
export function coveredByEvery(every: number, onTop: number, rule: number): boolean {
  return onTop + rule <= every;
}

/** What Copies of every item keeps among an item's unranked copies: all of it,
 *  or with ranked copies covered, what the `ranked` ones owned leave. Native's
 *  `ranked_kept`, pinned by tests/fixtures/keep-settings/new-rule-start.json. */
export function everyUnranked(every: number, coversRanked: boolean, ranked: number): number {
  return coversRanked ? Math.max(0, every - ranked) : every;
}

/** The owned rows native holdings will name listable, by native's own rule
 *  (`market_domain::holdings::row_identities`). Before holdings answer, only
 *  these count as rows whose copies are not known yet. */
export function pendingListableKeys(owned: ReadonlyMap<string, OwnedRecord>, market: Pick<Market, 'items'> | null | undefined): string[] {
  const rows = [...owned];
  const items = Object.fromEntries([...new Set(rows.map(([, row]) => row.slug))].flatMap(slug => {
    const item = market?.items[slug];
    return item ? [[slug, { subtypes: item.subtypes ?? [], ranked: item.ranked ?? null }]] : [];
  }));
  const identities = call({ op: 'row_identities', input: { rows: rows.map(([, row]) => ({ slug: row.slug, subtype: row.subtype ?? null, rank: row.rank ?? null })), items } });
  return rows.filter((_, index) => identities[index] === 'listable').map(([key]) => key);
}

/** Where the account's orders go that each holdings read comes with. */
export interface OrdersSink {
  /** Before a read is asked for; `adopt` takes it back with the answer. */
  begin(): ReadStart;
  adopt(read: AccountOrders, began: ReadStart): void;
  /** Asks for the orders alone, when holdings could not answer at all; false
   *  when the market could not be reached. */
  refresh(): Promise<boolean>;
}

export class ProtectionController {
  constructor(private port: Pick<DesktopServices, 'desktopProtectionState' | 'desktopKeepSettings' | 'desktopSaveProtectionPlan'>, private orders?: OrdersSink) {}
  state = $state<ProtectionState | null>(null);
  savedPlan = $state<ProtectionPlan | null>(null);
  /** Whether the stored copies of every item cover ranked mods and arcanes. */
  savedRanked = $state(false);
  loading = $state(false);
  saving = $state(false);
  error = $state<string | null>(null);
  /** Counts requests to open the Keep editor from outside it (a listing
   *  blocked on the goal); the editor on screen opens for each one. */
  editRequests = $state(0);
  suggestCopies: number | null = null;
  private input = $state.raw<{ owned: Map<string, OwnedRecord>; snapshotId: number | null; request: ProtectionInventory } | null>(null);
  private request = 0;
  /** The last read could not reach the orders of an unlocked session. */
  private ordersFailed = false;

  matchesInventory(owned: Map<string, OwnedRecord>, snapshotId: number | null) {
    return this.input?.owned === owned && this.input.snapshotId === snapshotId;
  }

  /** `suggestCopies` fills in Copies of every item, unsaved. */
  requestEdit(suggestCopies: number | null = null) {
    this.suggestCopies = suggestCopies;
    this.editRequests++;
  }

  /** `previous` is the scan before, whose changed items native values beside
   *  the current rows. */
  async setInventory(owned: Map<string, OwnedRecord>, snapshotId: number | null, previous: Map<string, OwnedRecord> | null = null) {
    this.request++;
    // Row by row, keyed as the Sell view keys them: native shares each
    // item's copies among its rows (a fish's sizes) and confirms the rows are
    // its scan's.
    const held = (rows: Map<string, OwnedRecord>): ProtectionInventory['rows'] => [...rows].filter(([, row]) => !row.slug.endsWith('_set') && !row.slug.endsWith('_relic'))
      .map(([key, row]) => ({ key, slug: row.slug, subtype: row.subtype ?? null, rank: row.rank ?? null, count: row.count,
        leveled: row.rank != null ? 0 : row.leveled ?? 0, in_use: row.rank != null ? row.in_use ?? row.count : 0 }));
    const changed = previous ? changedItems(owned, previous) : null;
    const before = previous && changed?.size ? held(new Map([...previous].filter(([, row]) => changed.has(row.slug)))) : [];
    this.input = { owned, snapshotId, request: { snapshot_id: snapshotId, rows: held(owned), ...(before.length ? { previous: before } : {}) } };
    this.state = null;
    await this.refresh();
  }

  private disposed = false;
  private refreshTask: { input: object; started: boolean; again: boolean; promise: Promise<void> } | null = null;

  refresh(): Promise<void> {
    const input = this.input;
    if (!input || this.disposed) return Promise.resolve();
    const running = this.refreshTask;
    if (running?.input === input) {
      if (running.started) {
        running.again = true;
        this.request++;
      }
      return running.promise;
    }
    this.loading = true;
    const task = { input, started: false, again: false, promise: Promise.resolve() };
    this.refreshTask = task;
    // Events delivered together share one read; changes during that read get
    // one trailing read so an older observation cannot grant sale permission.
    task.promise = Promise.resolve().then(async () => {
      try {
        do {
          if (this.disposed || this.input !== input) return;
          task.again = false;
          task.started = true;
          await this.read(input.request);
        } while (task.again);
      } finally { if (this.refreshTask === task) this.refreshTask = null; }
    });
    return task.promise;
  }

  private async read(input: ProtectionInventory) {
    const request = ++this.request;
    this.loading = true;
    const began = this.orders?.begin();
    try {
      const { account, ...state } = await this.port.desktopProtectionState(input).catch((error: unknown) => {
        if (!this.disposed) void this.orders?.refresh().then(read => { if (request === this.request) this.ordersFailed = !read; });
        throw error;
      });
      if (this.disposed) return;
      this.ordersFailed = account?.status === 'failed' && account.error.code !== 'needs_login' && account.error.code !== 'needs_unlock';
      if (account && began) this.orders?.adopt(account, began);
      if (request !== this.request || this.disposed) return;
      if (!state?.plan || !state.items || !Array.isArray(state.issues)) throw new Error(t('listing.protectedUnavailable'));
      const quantity = (value: unknown): value is number => typeof value === 'number' && Number.isSafeInteger(value) && value >= 0 && value <= 0xffff_ffff;
      const invalid = (row: Allocation | undefined) =>
        !row || !quantity(row.owned) || !quantity(row.protected) || (row.listed != null && !quantity(row.listed))
        || (row.estimated != null && (!quantity(row.estimated) || row.estimated > row.owned))
        || (row.available != null && (!quantity(row.available) || row.available > row.owned));
      const ranked = Object.values(state.ranked ?? {}).flatMap(ranks => Object.values(ranks ?? {}));
      if ((state.snapshot_id != null && (!Number.isSafeInteger(state.snapshot_id) || state.snapshot_id <= 0))
        || Object.values(state.items).some(invalid) || ranked.some(invalid)) throw new Error(t('listing.protectedInvalid'));
      // Unchanged polling results must not reset native calculations or disable
      // the listing trigger while the review restores keyboard focus.
      if (JSON.stringify(this.state) !== JSON.stringify(state)) this.state = state;
      this.savedPlan = state.plan;
      this.savedRanked = state.keep_ranked ?? false;
      this.error = null;
    } catch (error) {
      if (request === this.request && !this.disposed) { this.state = null; this.error = humanError(error); }
    } finally { if (request === this.request && !this.disposed) this.loading = false; }
  }

  /** The saved settings the Keep editor opens on, or null when the store does
   *  not answer. */
  async readSettings(): Promise<KeepSettings | null> {
    try { return await this.port.desktopKeepSettings(); }
    catch (error) { console.warn('Keep settings unreadable:', error); return null; }
  }

  /** Saves the Keep editor's rules, its copies of every item and whether those
   *  cover ranked copies together (null leaves that part as stored). Returns why nothing was saved, or null once
   *  it was: the quantities are read again behind it, and until they answer
   *  nothing is offered. */
  async save(plan: ProtectionPlan | null, keepCopies: number | null, keepRanked: boolean | null): Promise<string | null> {
    this.saving = true;
    try {
      await this.port.desktopSaveProtectionPlan(plan, keepCopies, keepRanked);
      if (plan) this.savedPlan = plan;
      if (keepRanked !== null) this.savedRanked = keepRanked;
      this.state = null;
      void this.refresh();
      return null;
    } catch (error) { return humanError(error) || t('keep.saveFailed'); }
    finally { this.saving = false; }
  }

  /**
   * Keep the quantities current: on native changes, when the window is shown
   * again, every 30 seconds while a review is open, and otherwise on a slow
   * backstop. Timed refreshes skip while the window is hidden. Returns the
   * teardown.
   */
  start(schedule: ProtectionSchedule): () => void {
    const idle = () => !this.loading && !this.saving;
    let last = schedule.now();
    const refresh = () => { last = schedule.now(); void this.refresh(); };
    let accessKey: string | undefined;
    const stops = PROTECTION_REFRESH_EVENTS.map(event => event === WFM_ACCESS_EVENT
      ? schedule.listen<AccessStatus>(event, status => {
        // A quantity read changes the request counters itself. Refreshing on
        // those changes feeds another read back into the shared market queue.
        const key = JSON.stringify([status.revision, status.cooldown_until_ms, status.restrictions, status.cooldown_until_ms > schedule.now()]);
        if (key === accessKey) return;
        accessKey = key;
        refresh();
      })
      : schedule.listen(event, refresh));
    const onVisibility = () => { if (!schedule.document.hidden && idle()) refresh(); };
    schedule.document.addEventListener('visibilitychange', onVisibility);
    const timer = schedule.setInterval(() => {
      if (schedule.document.hidden || !idle()) return;
      if (schedule.reviewing() || schedule.now() - last >= (this.ordersFailed ? PROTECTION_RETRY_MS : PROTECTION_BACKSTOP_MS)) refresh();
    }, PROTECTION_REVIEW_MS);
    return () => {
      schedule.clearInterval(timer);
      schedule.document.removeEventListener('visibilitychange', onVisibility);
      for (const stop of stops) stop();
    };
  }

  destroy() { this.disposed = true; this.request++; }
}
