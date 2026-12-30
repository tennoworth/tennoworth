import { orderVersion } from '../../domain/order-version';
import { untrack, tick } from 'svelte';
  import { WfmAccessController } from './controller.svelte';
  import { LiveTopController } from './live-top.svelte';

  import { DesktopCmdError } from '../../contracts/errors';

import { ALLOWANCE_CHANGED_EVENT } from '../../contracts/events';

import { type LiveTop, type DesktopCapabilities } from '../../contracts/desktop';
  
  import type { ItemResult, SessionConstraint, ReviewedOrder, MarketItemEntry, Market, TradeSessionState } from '../../contracts/data';
  import { refreshCandidates, selectSession, type SessionRequest, type SessionRow } from '../../domain/trade-session';
  import type { PriceRule } from '../../domain/price-rule';
  import { listingPrice } from './listing-price';
  import { reviewPlan, reviewVerdicts, type PlanProblem, type RowBounds, type RowVerdict } from '../../domain/listing-plan';
  import { offeredCopies } from '../../domain/sell-priority';
  import { isDefaultRule } from '../settings/pricing.svelte';
  import { ruleText } from '../settings/price-rule-text';
  import { MAX_PER_TRADE, MAX_PLAN_ITEMS, MAX_PLATINUM, MIN_PLATINUM } from '../../domain/limits';
  import { humanError } from '../../contracts/errors';

  import type { ListingCandidate as InputRow } from '../../contracts/listing';

  interface PlanRow {
    inventory_snapshot_id?: number;
    components?: Record<string, number>;
    component_limits?: Record<string, number>;
    key: string;
    slug: string;
    subtype: string | null;
    variant: string | null;
    name: string;
    include: boolean;
    platinum: number;
    /** The price the review suggested when it opened. */
    prefill: number;
    quantity: number;
    owned: number;
    sellable: number;
    leveled: number;
    rank: number;
    /** warframe.market's top rank for the item, when the snapshot says. */
    max_rank: number | null;
    in_use: number | null;
    used_by: UsedBy | null;
    /** The snapshot's clearing price, five-ask average and lowest ask. */
    clearing_price: number;
    low5_avg: number;
    /** How many asks that average is over, at the row's own rank or size. */
    sells: number | null;
    low_sell: number;
    avg: number;
    vol: number | null;
    per_trade: number;
    bulk: boolean;
    /** Copies on the open order a send replaces; its rank stays fixed. A
     *  Trade Session row's are the ones its plan started from. */
    listed: number;
    /** The copies one trade of that order moves, as the plan read it. */
    listed_per_trade: number;
    /** The quantity the row opened with, before any edit. */
    planned: number;
    session?: SessionConstraint;
    /** Copies that make a set which sells better whole. */
    breaks_set: number;
    /** The Advice column says to wait on this item. */
    held: boolean;
    /** The copies a session send may list now, once they fell below the
     *  row's own listing: no quantity sends then, so the row is left out. */
    over_listed: number | null;
    reviewed_order?: ReviewedOrder;
    market?: MarketItemEntry;
  }

  import type { OwnOrder } from '../../contracts/generated/desktop';

import type { DesktopServices } from '../../contracts/services';
import type { UsedBy } from '../../contracts/generated/domain';
import { t } from '../../i18n/i18n.svelte';
  export interface ListingReviewInput {
    open: boolean;
    rows: InputRow[];
    /** The app's boot-selected transport - Tauri IPC into wfm-trading. */
    transport: DesktopCapabilities;
    /** Desktop only: a listing call came back `needs_login` / `needs_unlock`.
     *  The app opens the matching auth dialog on top of this modal; the user
     *  resends after authenticating. */
    onauthrequired?: (code: 'needs_login' | 'needs_unlock') => void;
    onclose?: () => void;
    /** Wraps the send so the caller can track it as in-flight and re-read the
     *  saved batch once it settles. Passed in rather than known here: this
     *  component sends, it does not own the batch's lifecycle. */
    sendThrough: <T>(send: () => Promise<T>) => Promise<T>;
    /** Confirmed send results, so the row that was listed can show it. */
    onsent?: (sent: { slug: string; subtype?: string; rank?: number; platinum: number; quantity: number }[], results: ItemResult[]) => void;
    /** Confirmed visibility changes from "Make N visible". */
    onvisible?: (results: ItemResult[]) => void;
    listingBlockReason?: string | null;
    onrecheck?: () => void;
    listingActionLabel?: string;
    currentSnapshotId?: number | null;
    /** Bumped when the WFM session changes; live prices belong to one account. */
    sessionEpoch?: number;
    /** Settings → Selling. Absent means match the lowest ask. */
    priceRule?: PriceRule;
    /** Platinum a price may sit over the rule's live price before it is
     *  flagged; the health check's tolerance, so both judge alike. */
    priceTolerance?: number;
    /** The snapshot, for the rule's bases on rows that do not carry their entry. */
    market?: Market | null;
    /** What a Trade Session batch was planned from, to plan it again when a
     *  listing changes under it. */
    sessionRequest?: SessionRequest | null;
  }

/** A row on its way into the review, from any of the ways in. The snapshot
 *  lets the review tell a stale inventory; bulk status lets it show the lot;
 *  copies on the row's own open order are added back, because a send
 *  replaces that order's quantity - for a fish size, that size's order.
 *  Native holdings report those copies per row (`own_listed`). Copies that
 *  make a set which sells better whole are left for the player to add. */
export function reviewRow(row: InputRow, context: { snapshotId: number | null; bulkSlugs: ReadonlySet<string> | null; listedFor: (row: InputRow) => number }): InputRow {
  const listed = row.components ? 0 : context.listedFor(row);
  const offered = row.breaks_set ? offeredCopies(row) : 0;
  return {
    ...row,
    ...(offered > 0 ? { proposed_quantity: offered + listed } : {}),
    inventory_snapshot_id: context.snapshotId ?? undefined,
    bulk: row.bulk ?? context.bulkSlugs?.has(row.slug) ?? false,
    listed,
  };
}

/** A Trade Session plan's rows on their way into the review: each keeps the
 *  copies its own listing already holds, which the plan started from. */
export function sessionReviewRows(rows: readonly SessionRow[], context: { snapshotId: number | null; session: SessionConstraint }): InputRow[] {
  return rows.map((r) => ({
    ...r, inventory_snapshot_id: context.snapshotId ?? undefined, proposed_quantity: r.quantity, clearing_price: r.platinum,
    low_sell: r.market.low_sell, low5_avg: r.market.low5_avg, sells: r.market.sells, avg_price: r.market.avg, volume_48h: r.market.vol, listed: r.listed ?? 0, session: context.session,
  }));
}

/** A Trade Session's trades as the pane and the review both word them: the
 *  new ones, the ones of copies already listed, and today's left. */
export function sessionTradeLine(trades: number | null, listed: number | null, remaining: number | null): string {
  if (trades == null || listed == null) return t('review.invalidLot');
  return remaining == null
    ? t('session.tradeLineUnknown', { trades, listed })
    : t('session.tradeLine', { trades, listed, remaining });
}

export function createListingReview(input: ListingReviewInput, services: Pick<DesktopServices, 'desktopAccessStatus' | 'desktopLiveTopPrices' | 'desktopTradeSessionState' | 'listenForTauriEvent'>) {
  const { desktopTradeSessionState, listenForTauriEvent } = services;
  const liveTop = new LiveTopController(services);
  const marketAccess = new WfmAccessController(services);
  function start() { return marketAccess.start(); }
  let plan = $state<PlanRow[]>([]);
  let reviewBlockReason = $derived(input.listingBlockReason ?? (input.currentSnapshotId !== undefined && plan.some(row => row.inventory_snapshot_id !== input.currentSnapshotId)
    ? t('listing.inventoryChanged') : null));
  type Phase = 'review' | 'sending' | 'results' | 'error';
  let phase = $state<Phase>('review');
  let validatingSend = $state(false);
  let cancellationRequested = $state(false);
  let serverResults = $state<ItemResult[]>([]);
  let networkError = $state<string | null>(null);
  let durabilityError = $state<string | null>(null);

  let ownRule = $derived(input.priceRule && !isDefaultRule(input.priceRule) ? ruleText(input.priceRule) : null);

  function initialPlanFor(rows: InputRow[]): PlanRow[] {
    return rows.map((r) => {
      // A batch keeps the rows the Advice column says to wait on, so the
      // player can overrule it, but does not send them unless the player
      // does. A row listed on its own, or chosen against that advice, starts
      // ticked.
      const held = r.row_advice?.act === 'wait';
      // Cap using sellable (owned minus the copies kept), not raw
      // owned - this is the last line of defense against listing a copy the
      // user asked to hold back. Copies on the row's own open order count
      // again, read with sellable from one orders read (own_listed); a Trade
      // Session row's are the ones its plan started from.
      const listed = r.listed ?? 0;
      const sellable = r.sellable + listed;
      const quantity = r.proposed_quantity ?? Math.max(1, sellable);
      const platinum = listingPrice(r, { quantity, bulk: r.bulk ?? false }, input.priceRule, input.market);
      return {
        inventory_snapshot_id: r.inventory_snapshot_id,
        key: r.key ?? r.slug,
        components: r.components,
        component_limits: r.component_limits ? { ...r.component_limits } : undefined,
        slug: r.slug,
        subtype: r.subtype ?? null,
        variant: r.variant ?? null,
        name: r.name,
        include: !held || rows.length === 1 || r.chosen === true,
        held,
        platinum,
        prefill: platinum,
        // Every copy the player can sell, so the review totals what the pick
        // quoted; a Trade Session row brings its own quantity and lot.
        quantity,
        planned: quantity,
        listed,
        listed_per_trade: r.listed_per_trade ?? 0,
        over_listed: null,
        per_trade: r.per_trade ?? 1,
        bulk: r.bulk ?? false,
        session: r.session,
        market: r.market,
        owned: r.owned,
        sellable,
        breaks_set: r.breaks_set ?? 0,
        leveled: r.leveled ?? 0,
        // The scan row's rank: 0 for unranked copies, or the rank of a ranked
        // row's copies. The review never changes it, so the price it opened
        // with is that rank's and the send names copies the scan holds.
        rank: r.rank ?? 0,
        max_rank: (r.market ?? input.market?.items?.[r.slug])?.max_rank ?? null,
        in_use: r.in_use ?? null,
        used_by: r.used_by ?? null,
        clearing_price: r.clearing_price,
        low5_avg: r.low5_avg ?? 0,
        sells: r.sells ?? null,
        low_sell: r.low_sell,
        avg: r.avg_price,
        vol: r.volume_48h ?? null,
      };
    });
  }

  // Re-initialize only when the modal opens. `rows` is read untracked: a
  // background recompute mints a fresh array, and tracking it would throw away
  // the user's in-flight price and quantity edits mid-review.
  $effect(() => {
    if (input.open) {
      reviewEpoch++;
      plan = initialPlanFor(untrack(() => input.rows) ?? []);
      phase = 'review';
      serverResults = [];
      networkError = null;
      durabilityError = null;
      ordersReady = false;
      sessionRemaining = null;
      sessionProblem = null;
      sessionOutdated = false;
      planNote = null;
      replannedWithOrders = false;
      untrack(() => {
        // The modal stays mounted between reviews; quotes from an earlier batch
        // (or a check still running for it) describe a moment that has passed.
        liveTop.reset();
        if (plan.some(r => r.session)) void refreshReviewOrders(false);
      });
    }
  });

  let quotesEpoch = untrack(() => input.sessionEpoch);
  $effect(() => {
    const epoch = input.sessionEpoch;
    untrack(() => {
      if (epoch === quotesEpoch) return;
      quotesEpoch = epoch;
      liveTop.reset();
    });
  });

  let reviewEpoch = 0;
  let hasSession = $derived(plan.some(r => r.session));
  let ordersReady = $state(false);
  let ordersBusy = $state(false);
  let sessionRemaining = $state<number | null>(null);
  let sessionProblem = $state<string | null>(null);
  /** A day or snapshot change makes the batch out of date, a caution like a
   *  changed inventory; only a failed read is an error. */
  let sessionOutdated = $state(false);

  /** Said once a listing changed under the batch and the plan was made again. */
  let planNote = $state<string | null>(null);
  let sessionState: TradeSessionState | null = null;
  /** Whether the batch has been planned with orders read since it opened. */
  let replannedWithOrders = false;

  async function refreshSession(): Promise<boolean> {
    if (!hasSession) return true;
    const epoch = reviewEpoch;
    try {
      const state = await desktopTradeSessionState();
      if (!input.open || epoch !== reviewEpoch) return false;
      const context = plan[0]?.session;
      sessionState = state;
      sessionRemaining = state.allowance.remaining;
      for (const row of plan) row.bulk = state.bulk_slugs.includes(row.slug);
      capRows(state);
      sessionOutdated = !(context && state.allowance.snapshot_id === context.snapshot_id && state.allowance.utc_day === context.utc_day);
      sessionProblem = sessionOutdated ? t('listing.dayChanged') : null;
      await tick();
      return sessionProblem == null;
    } catch (e) { if (input.open && epoch === reviewEpoch) { sessionOutdated = false; sessionProblem = humanError(e); } return false; }
  }

  /** Caps each session row at the copies its send may list now, counted
   *  natively (`SessionCopies::cap`): a copy traded mid-review marks only
   *  its own row over its copies, not the whole batch at Send. */
  function capRows(state: TradeSessionState): void {
    for (const row of plan) {
      const copies = row.session && !row.subtype ? state.copies[row.slug] : undefined;
      if (!copies) continue;
      row.sellable = copies.cap;
      // Copies sold from the listing itself leave it listing more than the
      // account holds. A send may neither lower it nor list over the copies,
      // so the row is left out with what fixes it, not two refusals at once.
      if (copies.cap < row.listed) {
        if (row.over_listed == null) row.include = false;
        row.over_listed = copies.cap;
      } else row.over_listed = null;
    }
  }

  /** The order a send for `row` replaces, from `orders`. */
  function orderFor(row: PlanRow, orders: OwnOrder[]): ReviewedOrder {
    const matches = orders.filter(o => o.side === 'sell' && o.slug === row.slug && (o.rank ?? 0) === row.rank && orderVersion(o) === row.subtype);
    if (matches.length > 1) throw new Error(t('listing.orderAmbiguous', { item: row.name }));
    const prior = matches[0];
    if (prior && (typeof prior.id !== 'string' || typeof prior.visible !== 'boolean' || !Number.isSafeInteger(prior.platinum) || !Number.isSafeInteger(prior.quantity)
      || (prior.per_trade != null && (!Number.isSafeInteger(prior.per_trade) || prior.per_trade < 1 || prior.per_trade > MAX_PER_TRADE)))) {
      throw new Error(t('listing.orderIncomplete', { item: row.name }));
    }
    return prior ? { state: 'existing', id: prior.id, platinum: prior.platinum,
      quantity: prior.quantity, per_trade: prior.per_trade, visible: prior.visible as boolean } : { state: 'new' };
  }

  /** Whether the listing under `row` is the one its plan, or the review's
   *  last read, went on: the same order with the same copies and lot. */
  function sameListing(row: PlanRow, next: ReviewedOrder): boolean {
    const quantity = next.state === 'existing' ? next.quantity : 0;
    const lot = next.state === 'existing' ? next.per_trade ?? 1 : 0;
    const seen = row.reviewed_order;
    if (seen) return seen.state === next.state && (seen.state === 'new' || (next.state === 'existing' && seen.id === next.id && seen.quantity === next.quantity));
    return quantity === row.listed && (quantity === 0 || lot === row.listed_per_trade);
  }

  /** Plans the batch again with the pane's request, the orders just read
   *  and the copies counted with them (trade_session::refresh_candidates and
   *  select_session through the page's module). Every row keeps whether the
   *  player chose to send it; rows whose listing did not change keep what
   *  was typed on them too. Whether the rows changed. */
  function replan(state: TradeSessionState, orders: OwnOrder[], unchanged: ReadonlySet<string>): boolean {
    const request = input.sessionRequest;
    const context = plan[0]?.session;
    if (!request || !context) return false;
    const candidates = refreshCandidates(request.candidates, state.copies,
      orders.flatMap((o) => o.side === 'sell' && o.slug != null ? [{ ...o, slug: o.slug }] : []));
    const next = selectSession({ ...request, candidates, remaining: state.allowance.remaining ?? null, listings: state.listings ?? null });
    const before = new Map(plan.map((row) => [row.key, row]));
    const rows = initialPlanFor(sessionReviewRows(next.rows, { snapshotId: plan[0]?.inventory_snapshot_id ?? null, session: context })).map((row) => {
      const prior = before.get(row.key);
      if (!prior) return row;
      if (!unchanged.has(row.key)) return { ...row, include: prior.include };
      return {
        ...row, include: prior.include,
        platinum: prior.platinum === prior.prefill ? row.platinum : prior.platinum,
        quantity: prior.quantity === prior.planned ? row.quantity : prior.quantity,
      };
    });
    const shape = (list: PlanRow[]) => JSON.stringify(list.map((r) => [r.key, r.quantity, r.per_trade, r.listed]));
    const changed = shape(rows) !== shape(plan);
    plan = rows;
    capRows(state);
    return changed;
  }

  async function refreshReviewOrders(confirm: boolean): Promise<boolean> {
    if (!hasSession) return true;
    const epoch = reviewEpoch;
    ordersBusy = true;
    try {
      // The orders first: the session's copies are counted on this same read.
      const { orders, unread } = await input.transport.fetchOrders();
      if (!input.open || epoch !== reviewEpoch) return false;
      // A send replaces the listing it finds, so it needs to know them all.
      if (unread.length) throw new Error(t('listing.ordersUnread', { count: unread.length }));
      if (!await refreshSession() || !sessionState) return false;
      let changed = false;
      const unchanged = new Set<string>();
      for (const row of plan) {
        const next = orderFor(row, orders);
        if (sameListing(row, next)) unchanged.add(row.key);
        if (row.reviewed_order && JSON.stringify(row.reviewed_order) !== JSON.stringify(next)) changed = true;
      }
      // A plan made while the orders were unread, or one a listing moved
      // under, is made again; never sent in the click that found it.
      const planned = input.sessionRequest?.listings != null || replannedWithOrders;
      const attempt = unchanged.size < plan.length || !planned;
      const replanned = attempt && replan(sessionState, orders, unchanged);
      if (attempt) replannedWithOrders = true;
      for (const row of plan) {
        row.reviewed_order = orderFor(row, orders);
        // A send replaces the listing, so a row never starts below it, planned again or not.
        row.listed = row.reviewed_order.state === 'existing' ? row.reviewed_order.quantity : 0;
      }
      // A plan made without the orders changed for reading them, not for a
      // listing that moved.
      if (replanned) planNote = t(planned ? 'listing.planUpdated' : 'listing.planRead');
      ordersReady = true;
      if (confirm && replanned) return false;
      if (confirm && changed) {
        networkError = t('listing.ordersChanged');
        return false;
      }
      return true;
    } catch (e) {
      if (!input.open || epoch !== reviewEpoch) return false;
      ordersReady = false;
      if (!handleAuthCode(e)) networkError = humanError(e);
      return false;
    } finally { if (epoch === reviewEpoch) ordersBusy = false; }
  }

  $effect(() => {
    if (!input.open || !hasSession) return;
    return listenForTauriEvent(ALLOWANCE_CHANGED_EVENT, () => {
      if (phase === 'review') void refreshSession();
    });
  });

  // The prefill comes from the 3-hourly snapshot. One click asks WFM for the
  // ≤5 best ONLINE asks/bids for each selected row's exact tier (rank /
  // relic refinement) - the price you'd actually be competing with right
  // now. A shared request budget makes batch progress useful.
  function dispose() { liveTop.dispose(); }

  function liveFor(row: PlanRow): LiveTop | undefined {
    return liveTop.get(row);
  }

  async function checkLivePrices(): Promise<void> {
    await liveTop.check(plan.filter((r) => r.include).map((r) => ({ slug: r.slug, rank: r.rank, subtype: r.subtype })));
  }

  /** Each row's price against the 48h average, or the 90-day median of an
   *  item with no trade in 48h (a prefill far off it deserves
   *  a second look) and the live book, judged by the player's rule and
   *  tolerance, with what a click on the live ask sets. */
  let verdicts: RowVerdict[] = $derived(reviewVerdicts({
    rows: plan.map((r) => {
      const m = r.session ? r.market : undefined;
      const item = r.market ?? input.market?.items?.[r.slug] ?? null;
      return {
        platinum: r.platinum, prefill: r.prefill, avg: r.avg, vol: r.vol, clearing_price: r.clearing_price, low_sell: r.low_sell,
        item, apply_variant: r.market == null, subtype: r.subtype ?? undefined, rank: r.rank ?? undefined,
        live: liveFor(r) ?? null, session: !!r.session,
        session_market: m ? { vol: m.vol, avg: m.avg, median_now: m.median_now, median_90d: m.median_90d, thin_median: m.thin_median ?? null } : null,
        quantity: r.quantity, bulk: r.bulk,
      };
    }),
    rule: input.priceRule ?? null,
    tolerance: input.priceTolerance ?? 0,
  }));
  function useLive(i: number): void {
    const price = verdicts[i]?.live_price;
    if (price != null) plan[i].platinum = price;
  }
  function useLiveAll(): void {
    const prices = verdicts.map((v) => v.live_price);
    plan.forEach((row, i) => { const price = prices[i]; if (row.include && price != null) row.platinum = price; });
  }
  /** Whether the batch can go, and why not: the same refusals the send would
   *  meet, so Send is not offered for a batch that would be turned back
   *  (market_domain::review::review_plan). Also its trades, total and the lot
   *  each row goes out in. */
  let review = $derived(reviewPlan({
    rows: plan.map((r) => ({
      include: r.include, platinum: r.platinum, quantity: r.quantity, sellable: r.sellable, per_trade: r.per_trade,
      bulk: r.bulk, session: !!r.session, slug: r.slug, components: r.components ?? null,
      component_limits: r.component_limits ?? null, clearing_price: r.clearing_price, low5_avg: r.low5_avg, sells: r.sells,
      rank: r.rank, max_rank: r.max_rank, listed: r.listed,
    })),
    session: hasSession ? { remaining: sessionRemaining, budget: plan[0]?.session?.budget ?? 0 } : null,
  }));
  let selectedCount = $derived(review.selected);
  let estimatedTrades = $derived(review.trades);
  let totalPlat = $derived(review.total);
  /** A row's share of the total: a session row counts the copies it adds. */
  function subtotal(i: number): number { return review.subtotals[i] ?? 0; }
  let allocationProblem = $derived(review.problems.includes('components-over') ? t('listing.componentsOver') : null);
  let canSubmit = $derived(!reviewBlockReason && review.problems.length === 0
    && (!hasSession || (ordersReady && !ordersBusy && !sessionProblem)));

  /** Why the send would refuse a row's field, with what would pass. */
  function refusalText(problem: PlanProblem, row: PlanRow, bounds: RowBounds | undefined, lot: number): string | null {
    const b = bounds;
    switch (problem) {
      case 'price': return t('review.refuse.price', { min: MIN_PLATINUM, max: MAX_PLATINUM });
      case 'under-reference': return t('review.refuse.underReference', { ask: b?.reference ?? 0, min: b?.min_price ?? MIN_PLATINUM });
      case 'lot-total': return t('review.refuse.lotTotal', { lot, cap: MAX_PLATINUM, max: b?.max_price ?? 0 });
      case 'quantity': return t('review.refuse.quantity');
      case 'over-sellable': return t('review.refuse.overSellable', { max: b?.max_quantity ?? 0 });
      case 'below-listed': return t('review.refuse.belowListed', { listed: row.listed });
      case 'lot': return t('review.refuse.lot', { max: b?.max_lot ?? 1 });
      case 'rank': return t('review.refuse.rank', { rank: row.rank, max: b?.max_rank ?? 0 });
      default: return null;
    }
  }
  type Field = 'price' | 'quantity' | 'lot' | 'rank';
  const FIELD: Partial<Record<PlanProblem, Field>> = {
    price: 'price', 'under-reference': 'price', 'lot-total': 'price',
    quantity: 'quantity', 'over-sellable': 'quantity', 'below-listed': 'quantity', lot: 'lot', rank: 'rank',
  };
  /** Each row's refusals by field: the first one on each, worded. */
  let refusals = $derived(plan.map((row, i) => {
    const out: Partial<Record<Field, string>> = {};
    for (const problem of review.row_problems[i] ?? []) {
      const field = FIELD[problem];
      if (!field || out[field]) continue;
      const text = refusalText(problem, row, review.bounds[i], review.lots[i] ?? 1);
      if (text) out[field] = text;
    }
    return out;
  }));
  /** Why Send is off, worded: one reason, with the row it is on. A session
   *  review shows its component and quantity problems above the table. */
  function problemText(problems: readonly PlanProblem[], shownAbove: readonly PlanProblem[] = []): string | null {
    const first = problems.find((p) => p !== 'nothing-selected' && !shownAbove.includes(p));
    if (!first) return null;
    const trades = review.trades ?? 0;
    switch (first) {
      case 'too-many-items': return t('review.batchCap', { max: MAX_PLAN_ITEMS });
      case 'components-over': return t('listing.componentsOver');
      case 'over-budget': return t('review.refuse.overBudget', { trades, budget: plan[0]?.session?.budget ?? 0 });
      case 'over-allowance': return sessionRemaining == null ? t('review.refuse.allowanceUnknown')
        : t('review.refuse.overAllowance', { trades, remaining: sessionRemaining });
    }
    const i = review.row_problems.findIndex((row) => row.includes(first));
    const row = plan[i];
    const text = row ? refusalText(first, row, review.bounds[i], review.lots[i] ?? 1) : null;
    return text ? t('review.refuse.onRow', { item: row.name, reason: text }) : t('listing.reviewFirst');
  }
  let sendNote = $derived(problemText(review.problems, hasSession ? ['components-over', 'over-sellable'] : []));

  /** Why a price deserves a second look: far from what it was judged
   *  against, or well under the cheapest seller. */
  function cautionText(i: number): string | null {
    const row = plan[i];
    if (!row?.include) return null;
    const off = priceOffText(i);
    const under = underAskText(i, row.platinum);
    return off && under ? t('review.twoCautions', { first: off, second: under }) : off ?? under;
  }
  /** What the lowest ask says about the price, shown in the row so the choice
   *  is seen unasked: the ask beside what the item has sold for, when the
   *  price sits well under it, or the ask to match, when the price sits above
   *  it in a crowded book. Native never gives both. */
  function lowestAskNote(i: number): string | null {
    const verdict = plan[i]?.include ? verdicts[i] : null;
    if (verdict?.crowd_ask != null) return t('review.crowdAsk', { ask: verdict.crowd_ask });
    const under = verdict?.under_ask;
    if (!under) return null;
    if (under.sold == null) return t('review.lowestAsk', { ask: under.ask });
    return t('review.lowestAskSold', { ask: under.ask, sold: Number(under.sold.toFixed(under.sold < 1 ? 1 : 0)) });
  }
  function underAskText(i: number, price: number): string | null {
    const under = verdicts[i]?.under_ask;
    if (!under) return null;
    if (under.sold == null) return t('review.underAsk', { price, ask: under.ask });
    return t(under.anchor === 'median-90d' ? 'review.underAskSoldMedian' : 'review.underAskSold',
      { price, ask: under.ask, sold: Number(under.sold.toFixed(1)) });
  }
  function priceOffText(i: number): string | null {
    const off = verdicts[i]?.price_off;
    if (!off) return null;
    if (off.anchor === 'suggested') return t('review.priceOffSuggested', { pct: off.percent, price: off.reference });
    return off.anchor === 'median-90d'
      ? t('review.priceOffMedian', { pct: off.percent, median: off.reference.toFixed(0) })
      : t('review.priceOff', { pct: off.percent, avg: off.reference.toFixed(0) });
  }

  function close(): void {
    input.open = false;
    input.onclose?.();
  }

  /** Desktop lock-state rejection → hand off to the auth dialogs and return to
   *  review so Send is one click away once the session unlocks. */
  function handleAuthCode(e: unknown): boolean {
    if (e instanceof DesktopCmdError && (e.code === 'needs_login' || e.code === 'needs_unlock')) {
      phase = 'review';
      input.onauthrequired?.(e.code);
      return true;
    }
    return false;
  }

  async function send(): Promise<void> {
    if (phase === 'sending' || validatingSend || marketAccess.mutationsBlocked || reviewBlockReason) return;
    validatingSend = true;
    try { if (hasSession && !await refreshReviewOrders(true)) return; } finally { validatingSend = false; }
    await tick();
    if (!canSubmit) { networkError = problemText(review.problems) ?? sessionProblem ?? t('listing.reviewFirst'); return; }
    phase = 'sending';
    cancellationRequested = false;
    networkError = null;
    const lots = review.lots;
    const items = plan
      .flatMap((r, i) => r.include ? [{ r, lot: lots[i], reference: review.bounds[i]?.reference }] : [])
      .map(({ r, lot, reference }) => ({
        inventory_snapshot_id: r.inventory_snapshot_id,
        slug: r.slug,
        platinum: r.platinum,
        quantity: r.quantity,
        per_trade: r.session || r.bulk ? lot : undefined,
        session: r.session,
        reviewed_order: r.session ? r.reviewed_order : undefined,
        order_type: 'sell' as const,
        visible: false,
        rank: r.rank > 0 ? r.rank : undefined,
        subtype: r.subtype || undefined,
        reference_low_sell: reference ?? undefined,
      }));
    try {
      const resp = await input.sendThrough(() => input.transport.submitPlan(items));
      serverResults = resp.results || [];
      durabilityError = resp.durability_error ?? null;
      phase = 'results';
      input.onsent?.(items.map(({ slug, subtype, rank, platinum, quantity }) => ({ slug, subtype, rank, platinum, quantity })), serverResults);
    } catch (e) {
      if (handleAuthCode(e)) return;
      networkError = humanError(e);
      phase = 'error';
    }
  }

  async function stopSending() {
    if (cancellationRequested) return;
    cancellationRequested = true;
    try { await input.transport.cancelPlan(); } catch (error) { cancellationRequested = false; networkError = humanError(error); }
  }

  let updatedCount = $derived(
    serverResults.filter((r) => r.status === 'ok' && r.action === 'updated').length,
  );
  let okCount = $derived(
    serverResults.filter((r) => r.status === 'ok').length - updatedCount,
  );
  let pendingCount = $derived(serverResults.filter(r => r.status === 'pending' || r.status === 'uncertain_mutation').length);
  let errCount = $derived(serverResults.filter(r => r.status !== 'ok' && r.status !== 'pending' && r.status !== 'uncertain_mutation').length);

  // The results table only carries slugs; map back to human names so the
  // "what did I just list" review isn't a wall of snake_case.
  let planNameBySlug = $derived(
    new Map(plan.map((r) => [r.slug, r.name])),
  );

  let visibilityBusy = $state(false);
  let visibilityDone = $state(false);
  let visibilityResults = $state<ItemResult[]>([]);

  function setAll(include: boolean): void {
    for (let i = 0; i < plan.length; i++) plan[i].include = include;
  }

  async function makeAllVisible(): Promise<void> {
    // Only freshly-created orders: updated ones keep the visibility the user
    // chose on WFM (matches the "N created" count on the button).
    const ids = serverResults
      .filter((r) => r.status === 'ok' && r.action !== 'updated' && r.order_id)
      .map((r) => r.order_id as string);
    if (ids.length === 0) return;
    visibilityBusy = true;
    try {
      const resp = await input.transport.bulkVisibility(ids, true);
      visibilityResults = resp?.results || [];
      input.onvisible?.(visibilityResults);
      // "Buyers can see them now" is a claim that WFM accepted the toggle, so it
      // takes at least one confirmed row: the call returning is not the change
      // landing. The counts beside it already report how many failed.
      visibilityDone = visibilityResults.some((r) => r.status === 'ok');
    } catch (e) {
      // A lock-state rejection here (desktop logout between send and toggle)
      // must not dump the user to the error phase and lose the results table.
      if (e instanceof DesktopCmdError && (e.code === 'needs_login' || e.code === 'needs_unlock')) {
        input.onauthrequired?.(e.code);
      } else {
        networkError = humanError(e);
        phase = 'error';
      }
    } finally {
      visibilityBusy = false;
    }
  }

  let visibleOkCount = $derived(visibilityResults.filter((r) => r.status === 'ok').length);
  let visibleErrCount = $derived(visibilityResults.filter((r) => r.status !== 'ok').length);

  return {
    refreshSession,
    refreshReviewOrders,
    dispose,
    liveFor,
    checkLivePrices,
    useLive,
    get verdicts() { return verdicts; },
    get ownRule() { return ownRule; },
    useLiveAll,
    subtotal,
    close,
    send,
    stopSending,
    setAll,
    makeAllVisible,
    start,
    get plan() { return plan; },
    get reviewBlockReason() { return reviewBlockReason; },
    get phase() { return phase; },
    set phase(value: typeof phase) { phase = value; },
    get validatingSend() { return validatingSend; },
    get cancellationRequested() { return cancellationRequested; },
    get serverResults() { return serverResults; },
    get networkError() { return networkError; },
    get durabilityError() { return durabilityError; },
    get selectedCount() { return selectedCount; },
    get hasSession() { return hasSession; },
    get ordersReady() { return ordersReady; },
    get ordersBusy() { return ordersBusy; },
    get sessionRemaining() { return sessionRemaining; },
    get sessionProblem() { return sessionProblem; },
    get sessionOutdated() { return sessionOutdated; },
    get planNote() { return planNote; },
    /** The batch's trades, worded as the pane words its plan's. */
    get tradeLine() { return sessionTradeLine(review.trades ?? null, review.listed_trades ?? null, sessionRemaining); },
    get estimatedTrades() { return estimatedTrades; },
    get totalPlat() { return totalPlat; },
    get allocationProblem() { return allocationProblem; },
    get canSubmit() { return canSubmit; },
    get review() { return review; },
    get sendNote() { return sendNote; },
    get refusals() { return refusals; },
    cautionText,
    lowestAskNote,
    get updatedCount() { return updatedCount; },
    get okCount() { return okCount; },
    get pendingCount() { return pendingCount; },
    get errCount() { return errCount; },
    get planNameBySlug() { return planNameBySlug; },
    get visibilityBusy() { return visibilityBusy; },
    get visibilityDone() { return visibilityDone; },
    get visibilityResults() { return visibilityResults; },
    get visibleOkCount() { return visibleOkCount; },
    get visibleErrCount() { return visibleErrCount; },
    get liveTop() { return liveTop; },
    get marketAccess() { return marketAccess; },
  };
}
