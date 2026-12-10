// The Trade Session's lot and trade-count rules are native
// (market_domain::trade_session), as is its selection; this file is their
// call shape and the modes the pane offers.
import type { MarketItemEntry } from '../contracts/data';
import { call, jsNumber, native } from './native';
import type { AllocatedSet, SessionBudget } from '../contracts/generated/web';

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
}

export interface SessionRow extends SessionCandidate {
  component_limits: Record<string, number>;
  quantity: number;
  per_trade: number;
  platinum: number;
  trades: number;
  reason: string;
  bid: number | null;
}

export function validSessionLot(quantity: number, lot: number, bulk: boolean): boolean {
  return native().web_valid_session_lot(quantity, lot, bulk ? 1 : 0) === 1;
}

/** What the native Trade Session selection returns (market_domain::trade_session), with each row's market restored from its candidate. */
export interface SessionPlan {
  rows: SessionRow[];
  trades: number;
  total: number;
  excluded: Array<{ name: string; reason: string }>;
  target: number | null;
  shortfall: number | null;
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

/** The sets the session's parts make, each with the copies it may offer, by
 *  the rule Sell counts its sets with (planners::allocate_sets). The parts'
 *  copies are the ones before any set takes them, and every set takes copies
 *  here, because a set sells in one trade where its parts take several; the
 *  selection then shares each part between its set and itself. */
export function sessionSets(parts: readonly SessionCandidate[], recipes: Record<string, Record<string, number>>): AllocatedSet[] {
  return call({ op: 'allocate_sets', input: {
    sets: Object.entries(recipes).map(([slug, components]) => ({ slug, parts: components, takes_copies: true })),
    parts: parts.filter((part) => !part.subtype).map((part) => ({ slug: part.slug, owned: part.owned, available: part.sellable, low_sell: part.market.low_sell })),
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
