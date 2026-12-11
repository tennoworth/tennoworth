import { untrack, tick } from 'svelte';
  import { WfmAccessController } from './controller.svelte';
  import { LiveTopController } from './live-top.svelte';

  import { DesktopCmdError } from '../../contracts/errors';

import { ALLOWANCE_CHANGED_EVENT } from '../../contracts/events';

import { type LiveTop, type DesktopCapabilities } from '../../contracts/desktop';
  
  import type { ItemResult, SessionConstraint, ReviewedOrder, MarketItemEntry, Market } from '../../contracts/data';
  import { rankEvidence, type PriceRule } from '../../domain/price-rule';
  import { listingPrice } from './listing-price';
  import { reviewPlan, reviewVerdicts, type PlanProblem, type RowBounds, type RowVerdict } from '../../domain/listing-plan';
  import { isDefaultRule } from '../settings/pricing.svelte';
  import { ruleText } from '../settings/price-rule-text';
  import { MAX_PER_TRADE, MAX_PLAN_ITEMS, MAX_PLATINUM, MIN_PLATINUM } from '../../domain/limits';
  import { humanError } from '../../contracts/errors';
  import { variantEntry } from '../../domain/market';

  /** Row shape the selling controller passes in (see openListingFlow). */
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
    reference_low_sell: number;
    avg: number;
    per_trade: number;
    bulk: boolean;
    /** Copies on the open order a send replaces; its rank stays fixed. */
    listed: number;
    /** The quantity the row opened with, before any edit or orders read. */
    planned: number;
    /** Planned session copies left out so the lot stays whole, with the lot
     *  and quantity that left them out: the note holds only while both do. */
    trimmed: { count: number; lot: number; quantity: number } | null;
    session?: SessionConstraint;
    /** The calendar advisor says to hold this item. */
    held: boolean;
    /** What the planner offered, before any orders read: the session caps
     *  are recomputed from it on each read, so a listing raised and then put
     *  back gives its copies back. */
    base: { sellable: number; limits?: Record<string, number> };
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
  }

/** A row on its way into the review, from any of the ways in. The snapshot
 *  lets the review tell a stale inventory; bulk status lets it show the lot;
 *  copies on the row's own open order are added back, because a send
 *  replaces that order's quantity - for a fish size, that size's order.
 *  Native holdings report those copies per row (`own_listed`). */
export function reviewRow(row: InputRow, context: { snapshotId: number | null; bulkSlugs: ReadonlySet<string> | null; listedFor: (row: InputRow) => number }): InputRow {
  return {
    ...row,
    inventory_snapshot_id: context.snapshotId ?? undefined,
    bulk: row.bulk ?? context.bulkSlugs?.has(row.slug) ?? false,
    listed: row.components || row.session ? 0 : context.listedFor(row),
  };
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

  function evidenceFor(r: { slug: string; subtype?: string | null; bulk?: boolean; market?: MarketItemEntry; rank?: number | null }) {
    return rankEvidence(r.market ?? variantEntry(input.market?.items?.[r.slug], r.subtype), r.rank, r.bulk ?? false);
  }
  let ownRule = $derived(input.priceRule && !isDefaultRule(input.priceRule) ? ruleText(input.priceRule) : null);

  function initialPlanFor(rows: InputRow[]): PlanRow[] {
    return rows.map((r) => {
      // A batch keeps the rows the advisor says to hold, so the player can
      // overrule it, but does not send them unless the player does. A row
      // listed on its own was chosen, so it starts ticked.
      const held = r.advice === 'hold';
      const platinum = listingPrice(r, input.priceRule, input.market);
      // Cap using sellable (owned minus the "Keep copies" reserve), not raw
      // owned - this is the last line of defense against listing a copy the
      // user asked to hold back. Copies on the row's own open order count
      // again, read with sellable from one orders read (own_listed). A Trade
      // Session row's are added once its reviewed order is read.
      const listed = r.session ? 0 : r.listed ?? 0;
      const sellable = r.sellable + listed;
      return {
        inventory_snapshot_id: r.inventory_snapshot_id,
        key: r.key ?? r.slug,
        components: r.components,
        component_limits: r.component_limits ? { ...r.component_limits } : undefined,
        slug: r.slug,
        subtype: r.subtype ?? null,
        variant: r.variant ?? null,
        name: r.name,
        include: !held || rows.length === 1,
        held,
        platinum,
        prefill: platinum,
        // Every copy the player can sell, so the review totals what the pick
        // quoted; a Trade Session row brings its own quantity and lot.
        quantity: r.proposed_quantity ?? Math.max(1, sellable),
        planned: r.proposed_quantity ?? Math.max(1, sellable),
        listed,
        trimmed: null,
        per_trade: r.per_trade ?? 1,
        bulk: r.bulk ?? false,
        session: r.session,
        market: r.market,
        owned: r.owned,
        sellable,
        base: { sellable, limits: r.component_limits ? { ...r.component_limits } : undefined },
        leveled: r.leveled ?? 0,
        // The scan row's rank: 0 for unranked copies, or the rank of a ranked
        // row's copies. The review never changes it, so the price it opened
        // with is that rank's and the send names copies the scan holds.
        rank: r.rank ?? 0,
        max_rank: (r.market ?? input.market?.items?.[r.slug])?.max_rank ?? null,
        in_use: r.in_use ?? null,
        used_by: r.used_by ?? null,
        reference_low_sell: r.low_sell || 0,
        avg: r.avg_price,
      };
    });
  }

  // Re-initialize when the modal OPENS - and only then.
  //
  // `rows` is read through untrack() deliberately. The caller passes
  // `reviewRowsOverride ?? listableRows.slice(0, MAX_PLAN_ITEMS)`, and that .slice() mints
  // a fresh array identity every time the `listableRows` derived recomputes.
  // Tracking it meant any background recompute while the modal was open
  // re-ran this init and threw away the user's in-flight price and quantity
  // edits, mid-review, on a whole batch of listings. The rows to review are
  // whatever they were when the modal opened; nothing here wants live updates.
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

  /** The session's copies of each item, listed ones included, from its last read. */
  let sessionQuantities: Record<string, number> = {};
  let sessionSupported: string[] | null = null;
  /** A session row's caps from the planner's offer, the session's last read
   *  and the listings the review last read. The listed copies are the
   *  session's own, so they come back on top of the offer, up to the session
   *  count. A component's free copies can be no more than the session's
   *  copies less every listed copy read: a listing raised since the planner
   *  ran takes its copies out of the pool, and one put back returns them. */
  function sessionSellable(row: PlanRow): number {
    if (sessionSupported && !sessionSupported.includes(row.slug)) return 0;
    return Math.min(row.base.sellable + row.listed, sessionQuantities[row.slug] ?? 0);
  }
  function applySessionCaps(): void {
    const listed = new Map<string, number>();
    for (const row of plan) for (const [slug, count] of Object.entries(row.components ?? { [row.slug]: 1 })) {
      listed.set(slug, (listed.get(slug) ?? 0) + count * row.listed);
    }
    for (const row of plan) {
      if (!row.session) continue;
      row.sellable = sessionSellable(row);
      const limits = row.base.limits;
      if (limits) row.component_limits = Object.fromEntries(Object.entries(limits).map(([slug, limit]) =>
        [slug, Math.max(0, Math.min(limit, (sessionQuantities[slug] ?? 0) - (listed.get(slug) ?? 0)))]));
    }
  }

  async function refreshSession(): Promise<boolean> {
    if (!hasSession) return true;
    const epoch = reviewEpoch;
    try {
      const state = await desktopTradeSessionState();
      if (!input.open || epoch !== reviewEpoch) return false;
      const context = plan[0]?.session;
      sessionRemaining = state.allowance.remaining;
      sessionQuantities = state.quantities;
      sessionSupported = state.supported_slugs ?? null;
      for (const row of plan) row.bulk = state.bulk_slugs.includes(row.slug);
      applySessionCaps();
      sessionProblem = context && state.allowance.snapshot_id === context.snapshot_id && state.allowance.utc_day === context.utc_day
        ? null : t('listing.dayChanged');
      await tick();
      return sessionProblem == null;
    } catch (e) { if (input.open && epoch === reviewEpoch) sessionProblem = humanError(e); return false; }
  }

  async function refreshReviewOrders(confirm: boolean): Promise<boolean> {
    if (!hasSession) return true;
    const epoch = reviewEpoch;
    ordersBusy = true;
    try {
      if (!await refreshSession()) return false;
      const orders: OwnOrder[] = await input.transport.fetchOrders();
      if (!input.open || epoch !== reviewEpoch) return false;
      let changed = false;
      for (const row of plan) {
        const matches = orders.filter(o => o.side === 'sell' && o.slug === row.slug && (o.rank ?? 0) === row.rank && (o.subtype ?? null) === row.subtype);
        if (matches.length > 1) throw new Error(t('listing.orderAmbiguous', { item: row.name }));
        const prior = matches[0];
        if (prior && (typeof prior.id !== 'string' || typeof prior.visible !== 'boolean' || !Number.isSafeInteger(prior.platinum) || !Number.isSafeInteger(prior.quantity)
          || (prior.per_trade != null && (!Number.isSafeInteger(prior.per_trade) || prior.per_trade < 1 || prior.per_trade > MAX_PER_TRADE)))) {
          throw new Error(t('listing.orderIncomplete', { item: row.name }));
        }
        const next: ReviewedOrder = prior ? { state: 'existing', id: prior.id, platinum: prior.platinum,
          quantity: prior.quantity, per_trade: prior.per_trade, visible: prior.visible as boolean } : { state: 'new' };
        const untouched = row.reviewed_order === undefined && row.quantity - row.listed === row.planned;
        if (JSON.stringify(row.reviewed_order) !== JSON.stringify(next)) changed = true;
        row.reviewed_order = next;
        // A send replaces this order's quantity, and the session's offer left
        // its copies out: keep them, and the session's copies on top.
        const kept = next.state === 'existing' ? next.quantity : 0;
        row.quantity += kept - row.listed;
        row.listed = kept;
        // The session's count already holds the listed copies: a listing
        // raised since the planner ran adds none.
        row.sellable = sessionSellable(row);
        // The planner sized the lot for the offered copies alone. Drop a part
        // lot the kept copies leave over, so the review starts sendable with
        // the planned trades. Only on the first read and only the planner's
        // own quantity: a value the player typed, before or after a read, is
        // never rounded, and an uneven lot then shows for them to fix.
        const whole = row.quantity - row.quantity % row.per_trade;
        // A trim that still leaves the row over its copies fits nothing, so
        // it would only name copies left out of a row the send refuses.
        if (untouched && whole !== row.quantity && whole >= Math.max(1, kept) && whole <= row.sellable) {
          row.trimmed = { count: row.quantity - whole, lot: row.per_trade, quantity: whole };
          row.quantity = whole;
        }
      }
      applySessionCaps();
      ordersReady = true;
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

  // ---- Live prices (desktop only) ----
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

  /** Each row's price against the 48h average (a prefill far off it deserves
   *  a second look) and the live book, judged by the player's rule and
   *  tolerance, with what a click on the live ask sets. */
  let verdicts: RowVerdict[] = $derived(reviewVerdicts({
    rows: plan.map((r) => {
      const { median, ...evidence } = evidenceFor(r);
      const m = r.session ? r.market : undefined;
      return {
        platinum: r.platinum, prefill: r.prefill, avg: r.avg, evidence, median, live: liveFor(r) ?? null, session: !!r.session,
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
      component_limits: r.component_limits ?? null, reference_low_sell: r.reference_low_sell || null,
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
      case 'under-reference': return t('review.refuse.underReference', { ask: row.reference_low_sell, min: b?.min_price ?? MIN_PLATINUM });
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

  /** A price that looks wrong, worded with what it was judged against. */
  function priceOffText(i: number): string | null {
    const off = plan[i]?.include ? verdicts[i]?.price_off : null;
    if (!off) return null;
    return off.anchor === 'suggested'
      ? t('review.priceOffSuggested', { pct: off.percent, price: off.reference })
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
      .flatMap((r, i) => r.include ? [{ r, lot: lots[i] }] : [])
      .map(({ r, lot }) => ({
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
        reference_low_sell: r.reference_low_sell || undefined,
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
    get estimatedTrades() { return estimatedTrades; },
    get totalPlat() { return totalPlat; },
    get allocationProblem() { return allocationProblem; },
    get canSubmit() { return canSubmit; },
    get review() { return review; },
    get sendNote() { return sendNote; },
    get refusals() { return refusals; },
    priceOffText,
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
