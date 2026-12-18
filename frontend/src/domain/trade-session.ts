// The Trade Session's lot and trade-count rules are native
// (market_domain::trade_session), as is its selection; this file is their
// call shape and the modes the pane offers.
import type { MarketItemEntry } from '../contracts/data';
import { call, jsNumber, native } from './native';
import type { AllocatedSet, OrderQuantity, PriceOff, SessionBudget, SessionCopies } from '../contracts/generated/web';

export type SessionMode = 'fast' | 'per-trade' | 'clear' | 'max';
export const SESSION_MODES: Array<{ id: SessionMode; name: string; description: string }> = [
  { id: 'fast', name: 'Fast Cash', description: 'Liquid singles at credible asking prices.' },
  { id: 'per-trade', name: 'Plat per Trade', description: 'Valuable exchanges, spread across items.' },
  { id: 'clear', name: 'Clear Inventory', description: 'Clear safe spare stacks that have demand.' },
  { id: 'max', name: 'Max Value', description: 'Larger valuable positions; patience may be needed.' },
];

export interface SessionCandidate {
  key: string;
  slug: string;
  name: string;
  owned: number;
  sellable: number;
  leveled: number;
  subtype?: string | null;
  type: string;
  hold: boolean;
  bulk: boolean;
  supported?: boolean;
  market: MarketItemEntry;
  components?: Record<string, number>;
  /** Copies on the item's own live order, which a send replaces: the row
   *  starts from them. */
  listed?: number;
  /** The copies one trade of that order moves. */
  listed_per_trade?: number;
  /** The most that order can list; above it the order is over-listed. */
  holds?: number | null;
  /** Whether that order is hidden: off the plan it uses no trades. */
  listed_hidden?: boolean;
  /** The verdict on that order; a flagged one is left to My orders. */
  verdict?: OrderQuantity | null;
  /** Whether the item waits in an interrupted batch, so is not planned again. */
  waiting?: boolean;
}

export interface SessionRow extends SessionCandidate {
  component_limits: Record<string, number>;
  quantity: number;
  per_trade: number;
  platinum: number;
  trades: number;
  reason: string;
  bid: number | null;
  /** The listing review's caution on a price more than the band under or over the 48h average. */
  price_off?: PriceOff;
}

/** What the native Trade Session selection returns (market_domain::trade_session), with each row's market restored from its candidate. */
export interface SessionPlan {
  rows: SessionRow[];
  /** New trades: the trades of the copies the rows add. */
  trades: number;
  /** The rest of the rows' trades, for the copies already listed on them. */
  listed_trades: number;
  /** Live listings on no row, which may also use trades today; null when the orders are unread. */
  other_listings: number | null;
  total: number;
  excluded: Array<{ name: string; reason: string }>;
  target: number | null;
  shortfall: number | null;
}

/** What the pane plans a batch from, and the review plans it again from
 *  when a listing changed (trade_session::SessionRequest). */
export interface SessionRequest {
  candidates: SessionCandidate[];
  mode: SessionMode;
  budget: number;
  target: number | null;
  /** Today's trades left; null when unknown. */
  remaining: number | null;
  /** The account's live sell orders; null when unread. */
  listings: number | null;
}

/** The native Trade Session selection (trade_session::select_session), run
 *  in the page: the review plans a batch again with it when a listing
 *  changed under it. Each row keeps its candidate's market. */
export function selectSession(request: SessionRequest): SessionPlan {
  const result = call({ op: 'select_session', input: {
    ...request,
    candidates: request.candidates.map((row) => ({ ...row, subtype: row.subtype ?? undefined, holds: row.holds ?? undefined, verdict: row.verdict ?? undefined })),
    remaining: request.remaining ?? undefined,
    listings: request.listings ?? undefined,
  } });
  const candidates = new Map(request.candidates.map((row) => [row.key, row]));
  return { ...result, rows: result.rows.map((row) => ({ ...candidates.get(row.key)!, ...row, market: candidates.get(row.key)!.market })) } as SessionPlan;
}

/** A plan's candidates with the listings the review just read and the
 *  copies counted with them (trade_session::refresh_candidates). */
export function refreshCandidates(candidates: SessionCandidate[], copies: Record<string, SessionCopies>,
  orders: ReadonlyArray<{ slug: string; rank?: number | null; subtype?: string | null; quantity: number; per_trade?: number | null; visible?: boolean | null }>): SessionCandidate[] {
  const refreshed = call({ op: 'refresh_candidates', input: {
    candidates: candidates.map((row) => ({ ...row, subtype: row.subtype ?? undefined, holds: row.holds ?? undefined, verdict: row.verdict ?? undefined })),
    copies,
    orders: orders.map((o) => ({ slug: o.slug, rank: o.rank ?? null, subtype: o.subtype ?? null, quantity: o.quantity, per_trade: o.per_trade ?? null, visible: o.visible !== false })),
  } });
  return refreshed.map((row, i) => ({ ...row, market: candidates[i].market } as SessionCandidate));
}

/** The trades one listing of `quantity` copies at `unitPrice` each takes, in
 *  the lot warframe.market will be sent (trade_session::listing_lot). Not a
 *  whole number of copies → 0. */
export function listingTrades(quantity: number, bulk: boolean, unitPrice: number): number {
  return native().web_listing_trades(quantity, bulk ? 1 : 0, unitPrice);
}

export interface TradeSplit<T> { today: T[]; later: T[]; used: number; laterTrades: number }

/** Splits a best-first list at today's trades left. Rows stay in rank order: the
 *  first row that no longer fits starts the after-the-reset part, even when a
 *  smaller row further down would still fit, so the list never reorders. An
 *  unknown allowance (`null`) is not treated as zero or as unlimited: nothing splits. */
export function splitByTrades<T>(rows: T[], trades: (row: T) => number, remaining: number | null): TradeSplit<T> {
  const { cut, used, laterTrades } = call({ op: 'split_by_trades', input: {
    trades: rows.map((row) => jsNumber(trades(row))), remaining: remaining == null ? null : jsNumber(remaining),
  } });
  return { today: rows.slice(0, cut), later: rows.slice(cut), used, laterTrades };
}

/** Each set's owned count, parts reference (what one set's worth of its
 *  parts asks) and whether it sells better than its parts, by the rule Sell
 *  and Set picks answer with (planners::allocate_sets, sells_as_set). The
 *  verdict reads the cached snapshot as theirs do, so a live check on one
 *  part cannot turn the set's answer around here alone. The copies a set may
 *  offer are counted natively with the session's state
 *  (trade_session::session_copies), not here. */
export function sessionSetReferences(parts: readonly SessionCandidate[], recipes: Record<string, Record<string, number>>, items: Record<string, MarketItemEntry | undefined>): AllocatedSet[] {
  return call({ op: 'allocate_sets', input: {
    sets: Object.entries(recipes).map(([slug, components]) => ({ slug, parts: components, takes_copies: true,
      set_low_sell: items[slug]?.low_sell ?? undefined, set_vol: items[slug]?.vol ?? undefined })),
    parts: parts.filter((part) => !part.subtype).map((part) => ({ slug: part.slug, owned: part.owned, available: part.sellable, low_sell: items[part.slug]?.low_sell ?? undefined })),
  } }).sets;
}

/** The budget once today's allowance is read again (trade_session::session_budget):
 *  the default on the first allowance with trades left, then the player's own,
 *  cut to the batch cap. */
export function sessionBudget(input: { budget: number | null; last_positive: number | null; remaining: number | null; initialized: boolean }): SessionBudget {
  return call({ op: 'session_budget', input: {
    budget: input.budget == null ? null : jsNumber(input.budget),
    last_positive: input.last_positive == null ? null : jsNumber(input.last_positive),
    remaining: input.remaining == null ? null : jsNumber(input.remaining),
    initialized: input.initialized,
  } });
}

/** Whether a budget can be planned: 1 to the batch cap (trade_session::budget_fits). */
export function budgetFits(budget: number | null | undefined, cap: number): boolean {
  return native().web_session_budget_fits(budget ?? Number.NaN, cap) === 1;
}

/** A typed budget as the field keeps it: whole trades from 1 to the cap. */
export function clampBudget(budget: number, cap: number): number {
  return native().web_clamp_session_budget(budget, cap);
}
