import { DesktopCmdError } from '../../contracts/errors';

  import { LiveTopController } from '../selling/live-top.svelte';

import { type LiveTop, type DesktopCapabilities, type TradeDetected } from '../../contracts/desktop';
  
  import { MAX_PLATINUM, MIN_PLATINUM } from '../../domain/limits';
  import { humanError } from '../../contracts/errors';
  import { selectDrifted, type DriftRow } from '../../domain/order-drift';
  import { assessListings, type HealthIssue, type HealthPrefs } from '../../domain/listing-health';
  import type { ItemResult, Market, MarketItemEntry } from '../../contracts/data';
  import { orderUnitPrice, orderLotPrice } from '../../domain/order-prices';
  import { crowdAsk } from '../../domain/book-depth';
  import { resolveMarketTiers } from '../../domain/market';

  import { ALLOWANCE_CHANGED_EVENT, INVENTORY_CHANGED_EVENT, INVENTORY_SCANNED_EVENT, LEDGER_CHANGED_EVENT, RECORDING_CHANGED_EVENT, TRADE_DETECTED_EVENT, type AccountOrders, type Gap, type OrderVerdicts, type OwnOrder, type OwnOrders, type QuantityKind, type UnreadOrder } from '../../contracts/generated/desktop';

import { untrack } from 'svelte';
import { SvelteMap } from 'svelte/reactivity';
import { tierText } from '../../ui/format';
import { formatLocale, t } from '../../i18n/i18n.svelte';
import { isDefaultRule } from '../settings/pricing.svelte';
import { ruleText } from '../settings/price-rule-text';

// Bulk lots give fractional unit prices; two decimal places are enough to read.
function plat(value: number): number {
  return Number(value.toFixed(2));
}
import { createToastQueue } from '../../ui/toast-queue.svelte';

import type { DesktopServices } from '../../contracts/services';
  export interface OrdersInput {
    transport: DesktopCapabilities;
    /** Price reference for the drift check. Null on a snapshot-less load -
     *  the drift section simply does not render. */
    market?: Market | null;
    /** Bumped by the parent when the WFM session unlocks - re-fetches so a
     *  fetch gated on needs_login/needs_unlock retries automatically. */
    sessionEpoch?: number;
    /** Asks for a new session's orders through the holdings read, which hands
     *  them to `adopt`; absent, they are fetched here. */
    onsession?: () => void;
    /** Bumped when the account may have changed (a sign-in or unlock, a
     *  sign-out): the listings on hand are then no longer this account's. */
    accountEpoch?: number;
    /** Desktop lock-state rejection → parent opens the saved sign-in, or the
     *  sign-in dialog when there is none. */
    onauthrequired?: (code: 'needs_login' | 'needs_unlock') => void;
    /** Fired with `summary` whenever it changes. */
    onsummary?: (s: OrdersSummary | null) => void;
    /** Whether an orders view is on screen. Each return refreshes, with the
     *  last rows kept in view. */
    active?: boolean;
    /** The player's price rule and health filters; absent = built-in verdicts. */
    healthPrefs?: HealthPrefs;
    /** Fired after every fetch the player's view asked for and every change
     *  made here, so the parent re-reads native holdings for the Keep status. */
    onchanged?: () => void;
    /** The player hid these listings here, so they are hidden on purpose. */
    onhidden?: (ids: string[]) => void;
    /** Opens the Keep editor, for a listing that sells kept copies: keeping
     *  fewer is the other way to fix it. Absent while the keep rules cannot
     *  be edited to any effect (a crafting goal that does not resolve). */
    onkeeprules?: () => void;
    /** The wall clock, epoch ms; tests inject one. */
    now?: () => number;
  }

/** When a read of the orders was asked: its place among reads and changes, and
 *  the wall clock. */
export interface ReadStart { mark: number; at: number }

/** The sell listings the account has open, and how many of them need a fix:
 *  the one count Sell, the navigation, My orders and Gaming Mode show. */
export interface OrdersSummary { live: number; issues: number }

/** What the scan says of one listing: `wrong` when it is certain the listing
 *  sells copies the player lacks, or keeps; `unchecked` when the scan cannot
 *  say, or only that it may be wrong, and `pending` until it answers for the listing as it now stands. */
export type Judged = 'pending' | 'unchecked' | 'wrong' | 'fine';

export type OrdersController = ReturnType<typeof createOrdersController>;

export function createOrdersController(input: OrdersInput, services: Pick<DesktopServices, 'desktopLiveTopPrices' | 'listenForTauriEvent' | 'desktopOrderVerdicts'>) {
  const liveTop = new LiveTopController(services);
  type Phase = 'idle' | 'loading' | 'locked' | 'done' | 'error';
  let phase = $state<Phase>('idle');
  // Which dialog the locked state needs, so the panel can offer it.
  let authCode = $state<'needs_login' | 'needs_unlock' | null>(null);
  // The session the dialog last opened by itself for. A saved sign-in the
  // keyring will not open fails the same way on every load, so asking again
  // on each visit and Refresh only put the same dialog back in the way.
  let askedFor: number | null = null;
  let error = $state<string | null>(null);
  let orders = $state<OwnOrder[]>([]);
  // Listings warframe.market holds that this version cannot read.
  let unread = $state.raw<UnreadOrder[]>([]);
  let busyIds = $state<Set<string>>(new Set());
  let editingId = $state<string | null>(null);
  let editValue = $state(0);
  // Inline delete confirmation - the destructive click is one tap, the row
  // tints and the button becomes "Confirm"; a second tap (or the ×) resolves.
  let confirmId = $state<string | null>(null);
  // The same inline confirmation for the health queue's destructive fix. Kept
  // apart from `confirmId` on purpose: one order can appear in both the queue
  // and the table, and arming one must not arm the other.
  let healthConfirmId = $state<string | null>(null);
  // Which row's Delete button should take focus back once a cancel replaces the
  // confirmation. Null everywhere else, so an ordinary render cannot steal it.
  let restoreFocusTo = $state<string | null>(null);
  let bulkBusy = $state(false);

  const toastQueue = createToastQueue(4500);
  const pushToast = toastQueue.push;
  const dismissToast = toastQueue.dismiss;

  function dispose() {
    liveTop.dispose();
    toastQueue.dispose();
  }

  // Only the newest load may commit: an older GET /orders landing second
  // would overwrite the newer one.
  let loadGen = 0;
  // Orders the player's own view asked for, which the parent is told about.
  let asking = false;
  let viewLoads = $state(0);
  // The orders are on their way with the holdings read, so `adopt` ends the
  // load instead of a fetch.
  let delegated = false;

  // Reads and changes are marked in the order they happen, so what one read
  // says can be weighed against a change made since it began.
  let clock = 0;
  const mark = () => ++clock;
  const begin = (): ReadStart => ({ mark: mark(), at: (input.now ?? Date.now)() });
  let readFrom = $state(0);
  const changedAt = new SvelteMap<string, number>();
  let lastChange = 0;
  // When the read `orders` came from was asked, on the wall clock.
  let readAt = $state(0);
  // Orders a read has shown or the app itself took down: once one of these is
  // missing from a read, it is gone.
  const seen = new Set<string>();
  function asOf(orderId: string | null): number {
    return Math.max(readFrom, orderId === null ? 0 : changedAt.get(orderId) ?? 0);
  }
  /** Puts a change WFM confirmed on the order as it stands now, or takes the
   *  order away. */
  function confirmChange(id: string, change: Partial<OwnOrder> | null): void {
    if (!orders.some((o) => o.id === id) && change) return;
    orders = change ? orders.map((o) => (o.id === id ? { ...o, ...change } : o)) : orders.filter((o) => o.id !== id);
    if (!change) seen.add(id);
    changedAt.set(id, mark());
  }

  /** Takes a read that `began` then, unless the orders on hand are newer. */
  function commit(read: OwnOrders, began: ReadStart): void {
    if (began.mark < readFrom) return;
    if (JSON.stringify(orders) !== JSON.stringify(read.orders)) orders = read.orders;
    unread = read.unread;
    for (const o of read.orders) seen.add(o.id);
    readFrom = began.mark;
    readAt = began.at;
    changedAt.clear();
  }

  /** Takes the orders the holdings read saw; `began` is from before it
   *  was asked. An answer older than the orders on hand or than a change
   *  made here says nothing new: every change asks for holdings again. */
  function adopt(read: AccountOrders, began: ReadStart): void {
    if ((input.accountEpoch ?? 0) !== account || began.mark < Math.max(accountFrom, readFrom, lastChange)) return;
    // A load the player asked for here still ends itself.
    const ends = delegated || !asking;
    const awaited = delegated && asking;
    if (read.status === 'failed') {
      if (!ends) return;
      delegated = false;
      const { code, message } = read.error;
      loadFailed(new DesktopCmdError(code, message), awaited);
      return;
    }
    commit(read, began);
    if (ends) {
      // The view on screen said the load failed; these orders are its load.
      const recovered = phase === 'error' && (input.active ?? true);
      delegated = false;
      phase = 'done';
      error = null;
      if (awaited) asking = false;
      if (awaited || recovered) viewLoads += 1;
    }
    loadVerdicts();
  }

  function loadOrders(): Promise<unknown> { return load(true); }
  /** Re-reads the orders without disturbing a view that shows them: a list
   *  or a locked notice stays up meanwhile, and a failure changes nothing. False
   *  when the market could not be reached. */
  function refresh(): Promise<boolean> { return load(false); }

  /** Says so on screen, and to the player when a view waited for it. `ask`
   *  lets it open the sign-in. */
  function loadFailed(e: unknown, ask: boolean): boolean {
    const quiet = !asking && phase !== 'loading';
    asking = false;
    // A locked/no-login session is an auth hand-off, not a load error: a
    // cancelled dialog leaves an actionable "unlock required" state, and
    // the sessionEpoch bump re-fires this fetch on success.
    if (e instanceof DesktopCmdError && (e.code === 'needs_login' || e.code === 'needs_unlock')) {
      phase = 'locked';
      authCode = e.code;
      // A hidden view never asks for sign-in: the user may have just
      // signed out elsewhere. Returning to it loads again and asks then,
      // once per session; after that the panel offers the dialog.
      if (ask && (input.active ?? true) && askedFor !== (input.sessionEpoch ?? 0)) {
        askedFor = input.sessionEpoch ?? 0;
        input.onauthrequired?.(e.code);
      }
      return true;
    }
    if (quiet) { console.warn('Background orders refresh failed', e); return false; }
    error = humanError(e);
    phase = 'error';
    return false;
  }

  function load(foreground: boolean): Promise<boolean> {
    const gen = ++loadGen;
    delegated = false;
    asking ||= foreground;
    if (asking || (phase !== 'done' && phase !== 'locked')) { phase = 'loading'; error = null; }
    const began = begin();
    return input.transport.fetchOrders()
      .then((r) => {
        if (gen !== loadGen) return true;
        // Answered before a change made here since it was asked: that answer
        // would undo the change on screen, so it is asked again.
        if (lastChange > began.mark) return load(false);
        commit(r, began);
        phase = 'done';
        loadVerdicts();
        if (asking) { asking = false; viewLoads += 1; input.onchanged?.(); }
        return true;
      })
      .catch((e: unknown) => gen !== loadGen || loadFailed(e, true));
  }

  let account = untrack(() => input.accountEpoch ?? 0);
  let accountFrom = 0;
  // Every view has to know, so it is heard off screen too.
  $effect(() => services.listenForTauriEvent<TradeDetected>(TRADE_DETECTED_EVENT, (trade) => {
    if (!trade?.closed?.length) return;
    for (const id of trade.closed) confirmChange(id, null);
    lastChange = mark();
  }));
  // Only sessionEpoch triggers a load: the transport is read untracked, so a
  // parent re-passing its props cannot refetch. A locked session is refused
  // natively before any market request, so off screen it costs nothing.
  $effect(() => {
    void input.sessionEpoch;
    untrack(() => {
      // Live quotes are per account (platform, own-order exclusion): a new
      // session must not inherit the old one's, finished or still in flight.
      liveTop.reset();
      if ((input.accountEpoch ?? 0) !== account) {
        account = input.accountEpoch ?? 0;
        accountFrom = mark();
        orders = [];
        unread = [];
        seen.clear();
        readFrom = readAt = 0;
        changedAt.clear();
        verdictGen += 1;
        verdicts = null;
        verdictsFailed = false;
        editingId = confirmId = healthConfirmId = null;
        phase = 'idle';
      }
      if (!input.onsession) { void load(input.active ?? true); return; }
      // Nothing asked before the session changed answers for the new one.
      loadGen += 1;
      lastChange = mark();
      delegated = true;
      asking ||= input.active ?? true;
      if (asking || (phase !== 'done' && phase !== 'locked')) { phase = 'loading'; error = null; }
      input.onsession();
    });
  });
  let wasActive = input.active ?? true;
  $effect(() => {
    const active = input.active ?? true;
    untrack(() => {
      // A first read already on its way serves the view that came for it.
      if (active && !wasActive) { if (phase === 'loading') asking = true; else void loadOrders(); }
      wasActive = active;
    });
  });

  /** Every change here ends by saying so, whatever WFM answered: a failed or
   *  uncertain one may still have changed the order, and a listing's verdict
   *  can rest on the others (a set and its parts). */
  function changeEnded(): void {
    lastChange = mark();
    input.onchanged?.();
    if (phase === 'done') loadVerdicts();
  }
  function markBusy(id: string, on: boolean): void {
    const next = new Set(busyIds);
    if (on) next.add(id); else next.delete(id);
    busyIds = next;
    if (!on) changeEnded();
  }

  /** Visibility changes confirmed outside this controller (the review, or a
   *  receipt's Make visible). */
  function confirmVisibility(results: readonly ItemResult[], visible: boolean): Set<string> {
    const confirmed = new Set(results.filter((r) => r.status === 'ok' && r.order_id).map((r) => r.order_id as string));
    for (const id of confirmed) confirmChange(id, { visible });
    lastChange = mark();
    return confirmed;
  }

  // WFM rejections arrive as a per-order {status:"error", message} body, not a
  // throw; treating no throw as success would desync the row from WFM.
  function assertOrderOk(r: unknown): void {
    const res = r as { status?: string; message?: string } | null;
    // Only a literal 'ok' is WFM accepting the change. 'pending' and
    // 'uncertain_mutation' mean the outcome is unknown; letting those fall through
    // as success is the same silent desync in a different disguise.
    if (res?.status === 'ok') return;
    if (res?.status === 'error') throw new Error(res.message || t('orders.rejected'));
    throw new Error(res?.status ? t('orders.notConfirmedStatus', { status: res.status }) : t('orders.notConfirmed'));
  }

  async function toggleVisible(o: OwnOrder): Promise<void> {
    if (o.visible == null) return;
    if (o.visible) input.onhidden?.([o.id]);
    markBusy(o.id, true);
    try {
      assertOrderOk(await input.transport.updateOrder(o.id, { visible: !o.visible }));
      confirmChange(o.id, { visible: !o.visible });
      toastQueue.resolve(`${o.id}:visibility`);
    } catch (e) {
      pushToast(t('orders.toggleFailed', { error: humanError(e) }), 'error', { about: `${o.id}:visibility` });
    } finally {
      markBusy(o.id, false);
    }
  }

  function startEdit(o: OwnOrder): void {
    editingId = o.id;
    editValue = o.platinum;
  }

  /** The line beside a price being typed over a crowded book, from the live
   *  ask once checked. A row whose price already has a fix or a caution names
   *  its own target, so it gets no second one. */
  let editNote = $derived.by((): string | null => {
    const o = orders.find((order) => order.id === editingId);
    if (!o || o.side === 'buy' || queue.some((q) => q.id === o.id && namesPrice(q))) return null;
    const [tier] = resolveMarketTiers([{ mode: 'order', item: input.market?.items?.[itemSlug(o)] ?? null, subtype: o.subtype ?? undefined, rank: o.rank || undefined, bulk: false, apply_variant: false }]);
    const [unit] = resolveMarketTiers([{ mode: 'unit', item: tier?.entry ?? null, bulk: (o.per_trade ?? 1) > 1, apply_variant: false }]);
    const book = unit?.entry as MarketItemEntry | undefined;
    const live = liveForOrder(o);
    const ask = crowdAsk(editValue, o.per_trade, live && !live.error ? live.low_sell : book?.low_sell, book);
    return ask == null ? null : t('review.crowdAsk', { ask });
  });
  function namesPrice(q: QueueRow): boolean {
    return q.kind === 'drift' || q.h.kind === 'overpriced' || q.h.kind === 'underpriced' || q.h.kind === 'underbid';
  }

  async function saveEdit(o: OwnOrder): Promise<void> {
    const newPrice = Number(editValue);
    // The edited value is the lot total, so the per-unit floor scales with the lot.
    const floor = orderLotPrice(MIN_PLATINUM, o.per_trade) ?? MIN_PLATINUM;
    if (!Number.isInteger(newPrice) || newPrice < 1) {
      pushToast(t('orders.priceWhole', { floor }), 'error', { about: `${o.id}:price`, fade: true });
      return;
    }
    if (newPrice > MAX_PLATINUM) {
      pushToast(t('orders.priceCap', { price: newPrice, cap: MAX_PLATINUM }), 'error', { about: `${o.id}:price`, fade: true });
      return;
    }
    if (newPrice < floor) {
      pushToast(t('orders.priceFloor', { price: newPrice, floor }), 'error', { about: `${o.id}:price`, fade: true });
      return;
    }
    markBusy(o.id, true);
    try {
      assertOrderOk(await input.transport.updateOrder(o.id, { platinum: newPrice }));
      confirmChange(o.id, { platinum: newPrice });
      editingId = null;
      toastQueue.resolve(`${o.id}:price`);
    } catch (e) {
      pushToast(t('orders.updateFailed', { error: humanError(e) }), 'error', { about: `${o.id}:price` });
    } finally {
      markBusy(o.id, false);
    }
  }

  async function removeOne(o: OwnOrder): Promise<void> {
    if (confirmId !== o.id) {
      confirmId = o.id;
      return;
    }
    confirmId = null;
    markBusy(o.id, true);
    try {
      await input.transport.deleteOrder(o.id);
      confirmChange(o.id, null);
      // The order is gone, so no error about any of its actions still applies.
      pushToast(t('orders.deleted', { item: itemName(o) }), 'success', { about: o.id });
    } catch (e) {
      pushToast(t('orders.deleteFailed', { error: humanError(e) }), 'error', { about: `${o.id}:delete` });
    } finally {
      markBusy(o.id, false);
    }
  }

  async function bulkSetVisible(visible: boolean): Promise<void> {
    if (bulkBusy) return;
    const ids = orders.filter((o) => o.visible != null && o.visible !== visible).map((o) => o.id);
    if (ids.length === 0) return;
    if (!visible) input.onhidden?.(ids);
    bulkBusy = true;
    try {
      const resp = await input.transport.bulkVisibility(ids, visible);
      // The server can skip rows (already in that state, gone since fetch), so the
      // count comes from the per-order results rather than ids.length - and only a
      // confirmed row may have its local state changed, or a failed row renders as
      // done while the live listing is untouched.
      const ok = confirmVisibility(resp?.results ?? [], visible).size;
      pushToast(
        t(visible ? 'orders.madeVisible' : 'orders.madeHidden', { count: ok }),
        'success',
        { about: 'bulk-visibility' },
      );
    } catch (e) {
      pushToast(t('orders.visibilityFailed', { error: humanError(e) }), 'error', { about: 'bulk-visibility' });
    } finally {
      bulkBusy = false;
      changeEnded();
    }
  }

  // The market snapshot keys on slug, so an order that never resolves to one
  // cannot be price-checked.
  function itemSlug(o: OwnOrder): string {
    return o.slug ?? '';
  }

  // Orders whose price has drifted from the input.market. Recomputed whenever the
  // orders list or the snapshot changes - repricing one row drops it out.
  // A rank or a version (a radiant relic) the snapshot does not describe has
  // no reference and waits for Check live. The snapshot tier and bulk-book normalisation resolve natively.
  let drifted = $derived.by((): DriftRow[] => {
    const market = input.market;
    if (!market?.items) return [];
    return selectDrifted(
      orders
        .filter((o) => o.side !== 'buy')
        .map((o) => {
          const slug = itemSlug(o);
          const entry = slug && market.items[slug] ? market.items[slug] : null;
          return {
            id: o.id,
            slug,
            name: itemName(o),
            platinum: orderUnitPrice(o.platinum, o.per_trade) ?? NaN,
            type: o.side,
            item: entry,
            rank: o.rank ?? undefined,
            subtype: o.subtype,
            per_trade: o.per_trade,
          };
        })
        .filter((r) => r.slug !== '' && Number.isFinite(r.platinum)),
      input.healthPrefs,
    );
  });

  // "Check live" asks WFM for the exact-tier top-of-book of every SELL listing
  // with the user's own order already excluded (wfm-trading does that by
  // username), then `assessListings` turns it plus the last scan's owned
  // counts into concrete fixes.
  let fixAllBusy = $state(false);

  function liveForOrder(o: OwnOrder): LiveTop | null {
    return liveTop.get({ slug: itemSlug(o), rank: o.rank, subtype: o.subtype }) ?? null;
  }

  async function checkLive(): Promise<void> {
    const targets = orders.filter((o) => o.side !== 'buy' && itemSlug(o) !== '');
    await liveTop.check(targets.map((o) => ({ slug: itemSlug(o), rank: o.rank ?? 0, subtype: o.subtype ?? null })));
  }

  // Each order's verdict against the latest scan, native (`order_verdicts`):
  // read after every orders load, and again when a trade, a scan, the trade
  // allowance or the game saying the inventory changed may have changed what
  // the scan vouches for, and when a watched scan grows too old to. Null until
  // read, and while it cannot be: no listing is then measured.
  let verdicts = $state.raw<OrderVerdicts | null>(null);
  // The last read failed or answered nothing readable, as against not read yet.
  let verdictsFailed = $state(false);
  let verdictGen = 0;
  // The copies each order listed when the verdicts on hand were asked for.
  let judgedAt = $state.raw<ReadonlyMap<string, number>>(new Map());
  let verdictRead: Promise<void> = Promise.resolve();
  function loadVerdicts(): void {
    const gen = ++verdictGen;
    const asked = new Map(untrack(() => orders).map((o) => [o.id, o.quantity]));
    verdictRead = services.desktopOrderVerdicts().then((found) => {
      if (gen !== verdictGen) return;
      // An answer of another shape is no verdict, never "nothing wrong".
      const readable = !!found?.evidence && typeof found.orders === 'object' && found.orders !== null;
      if (!readable) console.error('Order verdicts could not be read.', found);
      verdicts = readable ? found : null;
      judgedAt = asked;
      verdictsFailed = !readable;
    }, () => {
      if (gen !== verdictGen) return;
      verdicts = null;
      verdictsFailed = true;
    });
  }
  function judged(o: OwnOrder): Judged {
    if (!verdicts) return verdictsFailed ? 'unchecked' : 'pending';
    if (judgedAt.get(o.id) !== o.quantity) return 'pending';
    const verdict = verdicts.orders[o.id];
    // Native gives every order a null kind when the scan vouches for nothing.
    if (!verdict || verdicts.evidence.kind === 'none' || (verdict.kind && !verdict.certain)) return 'unchecked';
    return verdict.kind === 'not_owned' || verdict.kind === 'excess' || verdict.kind === 'kept' ? 'wrong' : 'fine';
  }
  /** Reads the orders with `read` and waits for the verdicts on them; false
   *  when either did not arrive. */
  async function recheck(read: () => Promise<unknown>): Promise<boolean> {
    const from = mark();
    await read();
    if (phase !== 'done' || readFrom < from) return false;
    for (let gen = -1; gen !== verdictGen;) { gen = verdictGen; await verdictRead; }
    return verdicts !== null;
  }
  $effect(() => {
    if (!(input.active ?? true)) return;
    const reload = () => { if (untrack(() => phase) === 'done') loadVerdicts(); };
    const offs = [LEDGER_CHANGED_EVENT, TRADE_DETECTED_EVENT, INVENTORY_SCANNED_EVENT, INVENTORY_CHANGED_EVENT, ALLOWANCE_CHANGED_EVENT, RECORDING_CHANGED_EVENT].map((event) => services.listenForTauriEvent(event, reload));
    return () => { for (const off of offs) off(); };
  });
  // Nothing announces the scan turning too old: a second past it, native
  // gives the verdicts as advice instead.
  $effect(() => {
    const until = verdicts?.watched_until;
    if (until == null || !(input.active ?? true)) return;
    const reload = () => { if (untrack(() => phase) === 'done') loadVerdicts(); };
    const timer = setTimeout(reload, Math.max(until - (input.now ?? Date.now)(), 0) + 1000);
    // A timer does not count time the machine slept, and a window that
    // stayed focused through it hears no return: the wall clock is asked
    // every minute too.
    const onReturn = () => { if (!document.hidden && (input.now ?? Date.now)() > until) reload(); };
    const watch = setInterval(onReturn, 60_000);
    document.addEventListener('visibilitychange', onReturn);
    window.addEventListener('focus', onReturn);
    return () => { clearTimeout(timer); clearInterval(watch); document.removeEventListener('visibilitychange', onReturn); window.removeEventListener('focus', onReturn); };
  });

  // Nothing to assess before a live check or a verdict; the tally is still native.
  let healthReport = $derived.by(() => {
    const judged = verdicts?.orders ?? {};
    const checked = liveTop.quotes.size > 0 || Object.keys(judged).length > 0;
    return assessListings(
      (checked ? orders : [])
        .filter((o) => o.side !== 'buy')
        .map((o) => {
          const slug = itemSlug(o);
          const entry = slug ? input.market?.items?.[slug] : undefined;
          return {
            id: o.id, slug, name: itemName(o),
            platinum: orderUnitPrice(o.platinum, o.per_trade) ?? NaN, quantity: o.quantity, type: 'sell' as const,
            perTrade: o.per_trade,
            live: slug ? liveForOrder(o) : null,
            verdict: judged[o.id],
            item: entry ?? null,
            rank: o.rank ?? undefined,
            subtype: o.subtype,
          };
        })
        .filter((r) => r.slug !== '' && Number.isFinite(r.platinum)),
      input.healthPrefs,
    );
  });
  let health: HealthIssue[] = $derived(healthReport.issues);
  let healthSummary = $derived(healthReport.summary);
  function liveUnread(o: OwnOrder): boolean {
    const live = liveForOrder(o);
    return !live || !!live.error;
  }
  /** Why a live check says nothing about a sell listing's price: `unread` when
   *  it could not price it, or it was listed since; `unjudged` when the
   *  player's rule has no figure for that version, or the item is not in the
   *  catalogue to be asked for. */
  function unpriced(o: OwnOrder): 'unread' | 'unjudged' | null {
    if (o.side === 'buy') return null;
    if (itemSlug(o) === '') return 'unjudged';
    if (liveTop.quotes.size === 0) return null;
    return liveUnread(o) ? 'unread' : unjudgedIds.has(o.id) ? 'unjudged' : null;
  }
  let unjudgedIds = $derived(new Set(healthReport.unjudged));
  let livePricesMissing = $derived(orders.filter((o) => o.side !== 'buy' && itemSlug(o) !== '' && liveUnread(o)).length);
  // Known while the account's orders are; a refresh under way keeps the last.
  let summary = $derived.by((): OrdersSummary | null =>
    readFrom > 0 && (phase === 'done' || phase === 'loading') ? { live: counts.sell, issues: counts.issues } : null);
  $effect(() => { input.onsummary?.(summary); });
  // Why no listing was measured against the scan: the scan's own gap, or
  // listings the app could not place (an unread or partly read book, or a
  // verdict the page could not read). Never shown as "nothing wrong".
  let uncheckedWhy = $derived.by((): Gap | 'orders_unread' | null => {
    if (phase !== 'done' || !orders.some((o) => o.side !== 'buy')) return null;
    if (!verdicts) return verdictsFailed ? 'orders_unread' : null;
    if (verdicts.evidence.kind === 'none') return verdicts.evidence.gap;
    return Object.keys(verdicts.orders).length === 0 || healthReport.verdictsDropped ? 'orders_unread' : null;
  });

  const UNCHECKED: Record<Gap | 'orders_unread', () => string> = {
    orders_unread: () => t('orders.unchecked.orders_unread'),
    no_scan: () => t('orders.unchecked.no_scan'),
    not_latest: () => t('orders.unchecked.not_latest'),
    attempt_failed: () => t('orders.unchecked.attempt_failed'),
    other_account: () => t('orders.unchecked.other_account'),
    inventory_changed: () => t('orders.unchecked.inventory_changed'),
  };
  const QUANTITY_FIX: Partial<Record<HealthIssue['kind'], QuantityKind>> = { 'not-owned': 'not_owned', 'excess-qty': 'excess', 'kept-qty': 'kept' };

  /** Applies one fix. `report` off is for Fix all, which reports its
   *  failures together; the result says whether this one worked. */
  async function applyFix(issue: HealthIssue, report = true): Promise<boolean> {
    const o = orders.find((x) => x.id === issue.id);
    if (!o) return false;
    const about = `${issue.id}:fix`;
    markBusy(issue.id, true);
    try {
      const quantityKind = QUANTITY_FIX[issue.kind];
      if (quantityKind) {
        // Native judges the verdict again on a fresh read before it changes
        // anything, so the orders are read back rather than assumed.
        healthConfirmId = null;
        try {
          assertOrderOk(await input.transport.applyQuantityFix(issue.id, quantityKind, issue.suggested));
        } catch (e) {
          if (e instanceof DesktopCmdError && e.code === 'verdict_changed') {
            if (report) pushToast(t('orders.scanNoLongerHolds', { item: issue.name }), 'error', { about });
            loadVerdicts();
            return false;
          }
          throw e;
        }
        confirmChange(issue.id, issue.kind === 'not-owned' ? null : { quantity: issue.suggested });
        pushToast(issue.kind === 'not-owned' ? t('orders.deleted', { item: issue.name }) : t('orders.qtySet', { item: issue.name, count: issue.suggested }), 'success', { about: issue.kind === 'not-owned' ? issue.id : about });
        await loadOrders();
        return true;
      }
      if (issue.kind === 'overpriced' || issue.kind === 'underbid' || issue.kind === 'underpriced') {
        const p = issue.suggestedLot ?? orderLotPrice(Math.max(MIN_PLATINUM, issue.suggested), o.per_trade);
        if (p == null || p > MAX_PLATINUM) throw new Error(t('orders.lotTooHigh'));
        assertOrderOk(await input.transport.updateOrder(issue.id, { platinum: p }));
        confirmChange(issue.id, { platinum: p });
        pushToast(t('orders.repriced', { item: issue.name, total: p }), 'success', { about });
        // The Fix all summary names the rows it left; once each has been
        // fixed on its own, it no longer applies.
        if (fixAllLeft.delete(issue.id) && fixAllLeft.size === 0) toastQueue.resolve('fix-all');
      }
      return true;
    } catch (e) {
      if (report) pushToast(t('orders.fixFailed', { item: issue.name, error: humanError(e) }), 'error', { about });
      return false;
    } finally {
      markBusy(issue.id, false);
    }
  }

  /** Apply every PRICE fix (match lowest ask / meet the bid). Quantity and
   *  delete fixes stay one-click-each - those change what's for sale - and so
   *  does raising an underpriced ask: a raise slows a sale the player may have
   *  priced low on purpose. Failures are reported once, with their count:
   *  one error at a time would otherwise show only the last of them. The
   *  failed rows keep their Fix button. */
  let fixAllLeft = new Set<string>();
  async function fixAllPrices(): Promise<void> {
    if (fixAllBusy) return;
    fixAllBusy = true;
    try {
      const issues = health.filter((i) => i.kind === 'overpriced' || i.kind === 'underbid');
      const failed: string[] = [];
      fixAllLeft = new Set();
      for (const issue of issues) {
        if (!(await applyFix(issue, false))) { failed.push(issue.name); fixAllLeft.add(issue.id); }
      }
      if (failed.length) pushToast(t('orders.fixAllFailed', { count: failed.length, total: issues.length, items: new Intl.ListFormat(formatLocale(), { type: 'unit' }).format(failed) }), 'error', { about: 'fix-all' });
      else toastQueue.resolve('fix-all');
    } finally {
      fixAllBusy = false;
    }
  }

  // A missing catalogue entry still leaves the validated item id visible.
  function itemName(o: OwnOrder): string {
    return (
      o.name ||
      o.slug ||
      o.item_id ||
      'unknown'
    );
  }

  type Show = 'all' | 'sell' | 'buy' | 'hidden' | 'issues';
  let show = $state<Show>('all');
  let nameFilter = $state('');
  // Orders with a live or scan health issue, so the "Issues" segment narrows
  // to them. Snapshot drift is not one: a days-old price only says the
  // listing may be off, until a live check says it is.
  let issueIds = $derived(new Set(health.map((h) => h.id)));
  let counts = $derived({
    all: orders.length,
    sell: orders.filter((o) => o.side !== 'buy').length,
    buy: orders.filter((o) => o.side === 'buy').length,
    hidden: orders.filter((o) => o.visible === false).length,
    issues: issueIds.size,
  });
  let shown = $derived.by(() => {
    const f = nameFilter.trim().toLowerCase();
    return orders.filter((o) => {
      if (show === 'sell' && o.side === 'buy') return false;
      if (show === 'buy' && o.side !== 'buy') return false;
      if (show === 'hidden' && o.visible !== false) return false;
      if (show === 'issues' && !issueIds.has(o.id)) return false;
      return !f || itemName(o).toLowerCase().includes(f);
    });
  });
  let listedValue = $derived(orders.filter((o) => o.side !== 'buy').reduce((a, o) => a + (orderUnitPrice(o.platinum, o.per_trade) ?? 0) * o.quantity, 0));

  // The fix queue: live/scan health issues first, then the snapshot-drift
  // fallback for the sell orders without a live price. Listing health covers
  // the others with exact figures, so one order never shows both.
  type QueueRow =
    | { key: string; id: string; name: string; slug: string; kind: 'health'; h: HealthIssue }
    | { key: string; id: string; name: string; slug: string; kind: 'drift'; d: DriftRow };
  let queue = $derived.by((): QueueRow[] => {
    const rows: QueueRow[] = health.map((h) => ({ key: `h:${h.id}:${h.kind}`, id: h.id, name: h.name, slug: h.slug, kind: 'health', h }));
    for (const d of drifted) {
      const o = orderById(d.id);
      if (o && liveUnread(o)) rows.push({ key: `d:${d.id}`, id: d.id, name: d.name, slug: d.slug, kind: 'drift', d });
    }
    return rows;
  });
  // Listings of one item differ only by these, so rows and control names both
  // carry them.
  function itemTier(o: OwnOrder): string {
    return tierText(o.rank, o.subtype);
  }
  function itemLabel(o: OwnOrder): string {
    return [itemName(o), itemTier(o)].filter(Boolean).join(' · ');
  }
  function orderById(id: string): OwnOrder | undefined {
    return orders.find((o) => o.id === id);
  }
  function healthAction(h: HealthIssue): string {
    return t(h.kind === 'not-owned' ? 'orders.action.delete' : h.kind === 'excess-qty' || h.kind === 'kept-qty' ? 'orders.action.setQty' : 'orders.action.reprice');
  }
  /** A quantity verdict the app cannot vouch for: one to check, never fixed
   *  in one click. */
  function uncertain(h: HealthIssue): boolean {
    return h.certain === false;
  }
  /** A listing that sells ranked copies the player keeps. The scan can miss
   *  ranked copies, so native never vouches for it, but the count it did find
   *  and the keep rules are the whole reason: scanning again clears nothing. */
  function sellsKeptRanked(h: HealthIssue): boolean {
    return h.kind === 'kept-qty' && (orderById(h.id)?.rank ?? 0) > 0;
  }
  // A rule of the player's own is named wherever the default would say
  // "the lowest other ask", which would then be untrue.
  let ownRule = $derived(input.healthPrefs && !isDefaultRule(input.healthPrefs.rule) ? ruleText(input.healthPrefs.rule) : null);
  function healthWhy(h: HealthIssue): string {
    switch (h.kind) {
      case 'overpriced': {
        const why = h.floored
          ? (ownRule ? t('orders.why.overRuleFloor', { rule: ownRule, floor: MIN_PLATINUM, price: h.current }) : t('orders.why.overFloor', { floor: MIN_PLATINUM, price: h.current }))
          : ownRule
          ? t('orders.why.overRule', { rule: ownRule, target: h.suggested, price: h.current })
          : t('orders.why.overpriced', { ask: h.suggested, price: h.current });
        return h.ignoredAsk != null ? `${why} ${t('orders.why.ignoredAsk', { ask: h.ignoredAsk })}` : why;
      }
      case 'underbid': return t('orders.why.underbid', { bid: h.suggested, price: h.current });
      case 'underpriced': {
        const target = plat(h.suggested);
        const gain = plat(h.suggested - h.current);
        return ownRule
          ? t('orders.why.underRule', { rule: ownRule, target, price: plat(h.current), gain })
          : t('orders.why.underpriced', { ask: target, price: plat(h.current), gain });
      }
      case 'rank-short': return t('orders.why.rankShort', { listed: h.current, free: h.suggested });
      default: {
        const why = h.kind === 'not-owned' ? t('orders.why.notOwned')
          : h.kind === 'excess-qty' ? t('orders.why.excess', { listed: h.current, owned: h.suggested })
          : h.kind === 'kept-qty' ? t('orders.why.kept', { listed: h.current, free: h.suggested })
          : t('orders.why.overListed', { listed: h.current, free: h.suggested });
        return uncertain(h) && !sellsKeptRanked(h) ? `${why} ${t('orders.why.mayCheck')}` : why;
      }
    }
  }
  // The queue's destructive fix arms first, matching the table's inline delete.
  // A repricing or quantity fix is reversible, so it stays single-click.
  // A quantity fix is offered only where native says one click may make it
  // (`fixable`): never on a verdict the app cannot vouch for, a listing that
  // sells only kept copies, or listings that together list more than owned.
  function canFix(h: HealthIssue): boolean {
    return h.fixable ?? true;
  }
  /** Whether a listing's fix can also be a change to the keep rules. */
  function keepRulesFor(h: HealthIssue): (() => void) | null {
    return h.kind === 'kept-qty' && (!uncertain(h) || sellsKeptRanked(h)) ? input.onkeeprules ?? null : null;
  }
  function armOrFix(h: HealthIssue): void {
    if (!canFix(h)) return;
    if (h.kind === 'not-owned') {
      restoreFocusTo = null;
      healthConfirmId = h.id;
      return;
    }
    void applyFix(h);
  }
  function cancelDelete(id: string): void {
    healthConfirmId = null;
    restoreFocusTo = id;
  }
  // Arming replaces the control the user activated, and cancelling replaces it
  // back. Focus follows the replacement so a keyboard user keeps their place
  // instead of being dropped on the document body.

  function driftWhy(d: DriftRow): string {
    // delta_pct is a fraction of your ask, not of the snapshot price, so the
    // sentence has to name the ask as its basis.
    if (ownRule) return d.floored
      ? t('orders.why.overRuleFloor', { rule: ownRule, floor: MIN_PLATINUM, price: plat(d.listed) })
      : t('orders.drift.whyRule', { rule: ownRule, target: plat(d.suggested), price: plat(d.listed) });
    if (d.floored) return t('orders.drift.whyFloor', { floor: MIN_PLATINUM, price: d.listed });
    const pct = Math.round(d.delta_pct * 100);
    const why = t(d.kind === 'overpriced' ? 'orders.drift.whyOver' : 'orders.drift.whyUnder', { price: plat(d.suggested), pct });
    return d.slow_vol == null ? why : `${why} ${t('table.slow.why', { count: d.slow_vol })}`;
  }
  function driftText(d: DriftRow): string {
    const pct = Math.round(d.delta_pct * 100);
    if (d.kind === 'overpriced') return t(ownRule ? 'orders.drift.overRule' : 'orders.drift.over', { pct });
    return t(ownRule ? 'orders.drift.underRule' : 'orders.drift.under', { pct });
  }
  /** Opens the dialog the locked state needs; `needs_login` for Sign in again. */
  function requestAuth(code: 'needs_login' | 'needs_unlock' | null = authCode): void {
    if (code) input.onauthrequired?.(code);
  }

  return {
    requestAuth,
    get authCode() { return authCode; },
    dismissToast,
    dispose,
    loadOrders,
    refresh,
    begin,
    adopt,
    confirmVisibility,
    judged,
    recheck,
    mark,
    asOf,
    /** Whether a read has shown this order, or the app took it down itself. */
    known: (id: string) => seen.has(id),
    get readAt() { return readAt; },
    /** Listings the last read could not make out. */
    get unread() { return unread; },
    /** Says so, naming the items it can; null when every listing was read. */
    get unreadText() {
      if (!unread.length) return null;
      const names = [...new Set(unread.flatMap((o) => o.name ?? []))];
      const text = t('orders.unread', { count: unread.length });
      return names.length ? `${text} · ${new Intl.ListFormat(formatLocale(), { type: 'unit' }).format(names)}` : text;
    },
    toggleVisible,
    startEdit,
    saveEdit,
    removeOne,
    bulkSetVisible,
    liveForOrder,
    checkLive,
    applyFix,
    keepRulesFor,
    fixAllPrices,
    itemName,
    itemTier,
    itemLabel,
    orderById,
    healthAction,
    canFix,
    armOrFix,
    cancelDelete,
    driftWhy,
    driftText,
    healthWhy,
    uncertain,
    get phase() { return phase; },
    get error() { return error; },
    get orders() { return orders; },
    /** Loads the player's own view asked for and got. */
    get viewLoads() { return viewLoads; },
    get summary() { return summary; },
    get busyIds() { return busyIds; },
    get editingId() { return editingId; },
    set editingId(value: typeof editingId) { editingId = value; },
    get editNote() { return editNote; },
    get editValue() { return editValue; },
    set editValue(value: typeof editValue) { editValue = value; },
    get confirmId() { return confirmId; },
    set confirmId(value: typeof confirmId) { confirmId = value; },
    get healthConfirmId() { return healthConfirmId; },
    set healthConfirmId(value: typeof healthConfirmId) { healthConfirmId = value; },
    get restoreFocusTo() { return restoreFocusTo; },
    set restoreFocusTo(value: typeof restoreFocusTo) { restoreFocusTo = value; },
    get bulkBusy() { return bulkBusy; },
    get toasts() { return toastQueue.toasts; },
    get drifted() { return drifted; },
    get fixAllBusy() { return fixAllBusy; },
    get health() { return health; },
    get healthSummary() { return healthSummary; },
    /** Listings native measured against the scan, of those it could: the
     *  Keep status says the same. */
    get measured() { return verdicts?.checked ?? { count: 0, of: 0 }; },
    /** Whether a listing was measured against a scan that is evidence. */
    get ownedChecked() { return healthReport.ownedChecked; },
    /** Whether the last live check answered for any listing on sale. */
    get livePricesRead() { return orders.some((o) => o.side !== 'buy' && !liveUnread(o)); },
    get livePricesMissing() { return livePricesMissing; },
    get pricesUnjudged() { return orders.filter((o) => unpriced(o) === 'unjudged').length; },
    unpriced,
    /** Why no listing was measured against the scan, when the app says. */
    get uncheckedWhy() { return uncheckedWhy; },
    /** The panel line for `uncheckedWhy`. */
    get uncheckedText() { return uncheckedWhy ? UNCHECKED[uncheckedWhy]() : null; },
    get overpricedText() { return t(ownRule ? 'orders.health.overRule' : 'orders.health.overpriced'); },
    get underpricedText() { return t(ownRule ? 'orders.health.underRule' : 'orders.health.underpriced'); },
    get fixAllTitle() { return ownRule ? t('orders.fixAllTitleRule', { rule: ownRule }) : t('orders.fixAllTitle'); },
    get show() { return show; },
    set show(value: typeof show) { show = value; },
    get nameFilter() { return nameFilter; },
    set nameFilter(value: typeof nameFilter) { nameFilter = value; },
    get counts() { return counts; },
    /** The account's orders were read, so a count of 0 means none. */
    get counted() { return readFrom > 0; },
    /** Something judged the listings to sell, the only ones checked, or there
     *  are none: no issue then means none found. */
    get issuesCounted() { return readFrom > 0 && (counts.sell === 0 || (verdicts?.checked.count ?? 0) > 0 || (liveTop.quotes.size > 0 && orders.some((o) => o.side !== 'buy' && unpriced(o) === null))); },
    get shown() { return shown; },
    get listedValue() { return listedValue; },
    get queue() { return queue; },
    get liveTop() { return liveTop; },
  };
}
