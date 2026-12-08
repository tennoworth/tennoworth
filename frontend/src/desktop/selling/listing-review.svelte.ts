import { untrack, tick } from 'svelte';
  import { WfmAccessController } from './controller.svelte';
  import { LiveTopController } from './live-top.svelte';

  import { DesktopCmdError } from '../../contracts/errors';

import { ALLOWANCE_CHANGED_EVENT } from '../../contracts/events';

import { type LiveTop, type DesktopCapabilities } from '../../contracts/desktop';
  
  import type { ItemResult, SessionConstraint, ReviewedOrder, MarketItemEntry, Market } from '../../contracts/data';
  import { rankEvidence, reasonableLowestAsk, type LiveAskRead, type PriceRule } from '../../domain/price-rule';
  import { listingPrice, ruledPrice } from './listing-price';
  import { isDefaultRule } from '../settings/pricing.svelte';
  import { ruleText } from '../settings/price-rule-text';
  import { listingTrades, validSessionLot } from '../../domain/trade-session';
  import { clearingPrice } from '../../domain/sell-priority';
  import { MAX_PLATINUM, MIN_PLATINUM, MAX_PLAN_ITEMS, MAX_PER_TRADE } from '../../domain/limits';
  import { humanError } from '../../contracts/errors';
  import { variantEntry } from '../../domain/market';

  /** Row shape passed in from ResultsTable / App.svelte. */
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
    quantity: number;
    owned: number;
    sellable: number;
    leveled: number;
    rank: number;
    in_use: number | null;
    used_by: UsedBy | null;
    reference_low_sell: number;
    avg: number;
    per_trade: number;
    bulk: boolean;
    /** Copies already on the open order a send replaces. */
    listed: number;
    session?: SessionConstraint;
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
    /** The snapshot, for the rule's bases on rows that do not carry their entry. */
    market?: Market | null;
  }

/** A row on its way into the review, from any of the ways in. The snapshot
 *  lets the review tell a stale inventory; bulk status lets it show the lot. */
export function reviewRow(row: InputRow, context: { snapshotId: number | null; bulkSlugs: ReadonlySet<string> | null }): InputRow {
  return {
    ...row,
    inventory_snapshot_id: context.snapshotId ?? undefined,
    bulk: row.bulk ?? context.bulkSlugs?.has(row.slug) ?? false,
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
  function byRule(lowestAsk: number, r: PlanRow): number {
    return ruledPrice(lowestAsk, r, input.priceRule, input.market);
  }
  let ownRule = $derived(input.priceRule && !isDefaultRule(input.priceRule) ? ruleText(input.priceRule) : null);

  function initialPlanFor(rows: InputRow[]): PlanRow[] {
    return rows.map((r) => {
      // Cap using sellable (owned minus the "Keep copies" reserve), not raw
      // owned - this is the last line of defense against listing a copy the
      // user asked to hold back. Falls back to owned for callers that
      // predate the reserve field. Copies already listed are added once the
      // open orders are read (refreshListed).
      const sellable = r.sellable ?? r.owned;
      return {
        inventory_snapshot_id: r.inventory_snapshot_id,
        key: r.key ?? r.slug,
        components: r.components,
        component_limits: r.component_limits ? { ...r.component_limits } : undefined,
        slug: r.slug,
        subtype: r.subtype ?? null,
        variant: r.variant ?? null,
        name: r.name,
        include: true,
        platinum: listingPrice(r, input.priceRule, input.market),
        // Every copy the player can sell, so the review totals what the pick
        // quoted; a Trade Session row brings its own quantity and lot.
        quantity: r.proposed_quantity ?? Math.max(1, sellable),
        listed: 0,
        per_trade: r.per_trade ?? 1,
        bulk: r.bulk ?? false,
        session: r.session,
        market: r.market,
        owned: r.owned,
        sellable,
        leveled: r.leveled ?? 0,
        // The row's own rank: 0 for unranked copies, or the rank of a ranked
        // row's copies. Editable so a leveled copy can be listed at its real
        // rank; the app only sends rank for items WFM ranks (mods/arcanes),
        // so a non-zero rank on a rankless item is ignored server-side.
        rank: r.rank ?? 0,
        in_use: r.in_use ?? null,
        used_by: r.used_by ?? null,
        reference_low_sell: r.low_sell || 0,
        avg: r.avg_price,
      };
    });
  }

  // Prefill sanity flag: a suggested price far off the 48h average deserves
  // a second look before it goes out in a 50-item batch.
  function priceOff(r: PlanRow): boolean {
    return r.avg > 0 && (r.platinum > r.avg * 1.3 || r.platinum < r.avg * 0.7);
  }

  // Re-initialize when the modal OPENS - and only then.
  //
  // `rows` is read through untrack() deliberately. The caller passes
  // `reviewRowsOverride ?? listableRows.slice(0, 50)`, and that .slice() mints
  // a fresh array identity every time the `listableRows` derived recomputes.
  // Tracking it meant any background recompute while the modal was open
  // re-ran this init and threw away the user's in-flight price and quantity
  // edits, mid-review, on a batch of up to 50 listings. The rows to review are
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
        else void refreshListed(false);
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

  let selectedCount = $derived(plan.filter((r) => r.include).length);
  let reviewEpoch = 0;
  let hasSession = $derived(plan.some(r => r.session));
  let ordersReady = $state(false);
  let ordersBusy = $state(false);
  let sessionRemaining = $state<number | null>(null);
  let sessionProblem = $state<string | null>(null);
  let estimatedTrades = $derived(plan.filter(r => r.include).every(r => validSessionLot(r.quantity, r.per_trade, r.bulk))
    ? plan.filter(r => r.include).reduce((sum, r) => sum + r.quantity / r.per_trade, 0) : null);

  async function refreshSession(): Promise<boolean> {
    if (!hasSession) return true;
    const epoch = reviewEpoch;
    try {
      const state = await desktopTradeSessionState();
      if (!input.open || epoch !== reviewEpoch) return false;
      const context = plan[0]?.session;
      sessionRemaining = state.allowance.remaining;
      for (const row of plan) {
        row.sellable = Math.min(row.sellable, state.quantities[row.slug] ?? 0);
        if (row.component_limits) for (const slug of Object.keys(row.component_limits)) {
          row.component_limits[slug] = Math.min(row.component_limits[slug], state.quantities[slug] ?? 0);
        }
        if (state.supported_slugs && !state.supported_slugs.includes(row.slug)) row.sellable = 0;
        row.bulk = state.bulk_slugs.includes(row.slug);
      }
      sessionProblem = context && state.allowance.snapshot_id === context.snapshot_id && state.allowance.utc_day === context.utc_day
        ? null : t('listing.dayChanged');
      await tick();
      return sessionProblem == null;
    } catch (e) { if (input.open && epoch === reviewEpoch) sessionProblem = humanError(e); return false; }
  }

  // A send replaces an open order's quantity rather than adding to it, so a
  // row whose item is already listed starts at those copies plus the sellable
  // ones. Read from the order with the row's exact identity - not the
  // allocation's listed count, which also counts set orders split into their
  // parts. Read on open so the review shows it, and again before sending.
  async function refreshListed(confirm: boolean): Promise<boolean> {
    if (hasSession || !plan.length) return true;
    const epoch = reviewEpoch;
    try {
      const orders: OwnOrder[] = await input.transport.fetchOrders();
      if (!input.open || epoch !== reviewEpoch) return false;
      let changed = false;
      for (const row of plan) {
        const matches = orders.filter(o => o.side === 'sell' && o.slug === row.slug && (o.rank ?? 0) === row.rank && (o.subtype ?? null) === row.subtype);
        if (matches.length > 1) throw new Error(`${row.name} has ambiguous existing orders. Resolve them in My orders first.`);
        const listed = matches[0]?.quantity ?? 0;
        if (!Number.isSafeInteger(listed) || listed < 0) throw new Error(t('listing.orderIncomplete', { item: row.name }));
        if (listed === row.listed) continue;
        changed = true;
        const untouched = row.quantity === Math.max(1, row.sellable);
        row.sellable += listed - row.listed;
        row.listed = listed;
        if (untouched) row.quantity = Math.max(1, row.sellable);
      }
      if (confirm && changed) {
        networkError = t('listing.ordersChanged');
        return false;
      }
      return true;
    } catch (e) {
      // On open this is a courtesy; before sending it is a gate.
      if (!confirm || !input.open || epoch !== reviewEpoch) return false;
      if (!handleAuthCode(e)) networkError = humanError(e);
      return false;
    }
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
        if (matches.length > 1) throw new Error(`${row.name} has ambiguous existing orders. Resolve them in My orders first.`);
        const prior = matches[0];
        if (prior && (typeof prior.id !== 'string' || typeof prior.visible !== 'boolean' || !Number.isSafeInteger(prior.platinum) || !Number.isSafeInteger(prior.quantity)
          || (prior.per_trade != null && (!Number.isSafeInteger(prior.per_trade) || prior.per_trade < 1 || prior.per_trade > MAX_PER_TRADE)))) {
          throw new Error(t('listing.orderIncomplete', { item: row.name }));
        }
        const next: ReviewedOrder = prior ? { state: 'existing', id: prior.id, platinum: prior.platinum,
          quantity: prior.quantity, per_trade: prior.per_trade, visible: prior.visible as boolean } : { state: 'new' };
        if (JSON.stringify(row.reviewed_order) !== JSON.stringify(next)) changed = true;
        row.reviewed_order = next;
      }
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
  // The prefill comes from the 2-hourly snapshot. One click asks WFM for the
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

  /** The cheapest live ask worth competing with; a troll undercut is skipped. */
  function liveAsk(row: PlanRow): LiveAskRead | null {
    const t = liveFor(row);
    if (!t || t.error) return null;
    return t.sells.length ? reasonableLowestAsk(t.sells, evidenceFor(row).median) : { ask: t.low_sell, ignored: null };
  }
  /** What a click on the live ask sets: the rule applied to that ask. */
  function livePrice(row: PlanRow): number | null {
    const t = liveFor(row);
    const read = liveAsk(row);
    if (!t || read?.ask == null) return null;
    return Math.max(MIN_PLATINUM, Math.ceil(row.session && row.market
      ? clearingPrice({ ...row.market, low_sell: t.low_sell ?? read.ask }) : byRule(read.ask, row)));
  }
  function useLive(i: number): void {
    const price = livePrice(plan[i]);
    if (price != null) plan[i].platinum = price;
  }
  function useLiveAll(): void {
    plan.forEach((_, i) => { if (plan[i].include) useLive(i); });
  }
  /** How the row's price sits against the live book: over the lowest ask
   *  (won't sell first), under the top bid (leaving plat on the table), or ok. */
  function liveVerdict(row: PlanRow): 'above' | 'below-bid' | 'ok' | null {
    const t = liveFor(row);
    if (!t || t.error) return null;
    const ask = liveAsk(row)?.ask;
    if (ask != null && row.platinum > ask) return 'above';
    if (t.top_buy != null && row.platinum < t.top_buy) return 'below-bid';
    return 'ok';
  }
  let totalPlat = $derived(
    plan
      .filter((r) => r.include)
      .reduce((s, r) => s + r.platinum * r.quantity, 0)
  );
  let allocationProblem = $derived.by(() => {
    const used = new Map<string, number>();
    const limits = new Map<string, number>();
    for (const row of plan.filter(row => row.include && row.component_limits)) {
      for (const [slug, count] of Object.entries(row.components ?? { [row.slug]: 1 })) {
        used.set(slug, (used.get(slug) ?? 0) + count * row.quantity);
        limits.set(slug, Math.min(limits.get(slug) ?? Infinity, row.component_limits?.[slug] ?? 0));
      }
    }
    return [...used].some(([slug, count]) => !Number.isSafeInteger(count) || count > (limits.get(slug) ?? 0))
      ? t('listing.componentsOver') : null;
  });
  /** The copies one trade moves. Outside a Trade Session a bulk listing goes
   *  out in the lot the Sell pane counted its trades with
   *  (trade_session::listing_lot), which follows the quantity. */
  function lotOf(r: Pick<PlanRow, 'session' | 'per_trade' | 'bulk' | 'quantity' | 'platinum'>): number {
    if (r.session) return r.per_trade;
    const trades = r.bulk ? listingTrades(r.quantity, true, r.platinum) : 0;
    return trades > 0 ? r.quantity / trades : 1;
  }
  let canSubmit = $derived(!reviewBlockReason &&
    !allocationProblem && selectedCount > 0 && selectedCount <= MAX_PLAN_ITEMS && plan.every(
      (r) => !r.include || (Number.isSafeInteger(r.platinum) && r.platinum >= MIN_PLATINUM && r.platinum <= MAX_PLATINUM && Number.isSafeInteger(r.quantity) && r.quantity >= 1 && r.quantity <= r.sellable
        && (!r.session || validSessionLot(r.quantity, r.per_trade, r.bulk)) && r.platinum * lotOf(r) <= MAX_PLATINUM)
    ) && (!hasSession || (ordersReady && !ordersBusy && !sessionProblem && estimatedTrades != null && estimatedTrades <= (sessionRemaining ?? 0) && estimatedTrades <= (plan[0]?.session?.budget ?? 0)))
  );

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
    try { if (hasSession ? !await refreshReviewOrders(true) : !await refreshListed(true)) return; } finally { validatingSend = false; }
    await tick();
    if (!canSubmit) { networkError = t('listing.reviewFirst'); return; }
    phase = 'sending';
    cancellationRequested = false;
    networkError = null;
    const items = plan
      .filter((r) => r.include)
      .map((r) => ({
        inventory_snapshot_id: r.inventory_snapshot_id,
        slug: r.slug,
        platinum: r.platinum,
        quantity: r.quantity,
        per_trade: r.session || r.bulk ? lotOf(r) : undefined,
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
    priceOff,
    refreshSession,
    refreshReviewOrders,
    dispose,
    liveFor,
    checkLivePrices,
    useLive,
    liveAsk,
    livePrice,
    get ownRule() { return ownRule; },
    useLiveAll,
    liveVerdict,
    lotOf,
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
