import type { BaroRow } from '../contracts/generated/domain';
import type { DucatBasket } from '../contracts/generated/web';
import { call, jsNumber } from './native';

/**
 * What his stock costs, and how far your spare parts would go toward it -
 * coverage, never affordability: a scan cannot see a ducat balance.
 */
export function ducatBasket(rows: BaroRow[], scrapPotential: number): DucatBasket {
  return call({ op: 'ducat_basket', input: {
    rows: rows.map((r) => ({ verdict: r.verdict, ducats: r.ducats ?? null, baseline: r.baseline ?? null, price: r.price ?? null })),
    scrap_potential: jsNumber(scrapPotential),
  } });
}

export function baroPhase(
  activation: string | undefined,
  expiry: string | undefined,
  now: number,
): { phase: 'here' | 'incoming' | 'unknown'; windowMs: number | null } {
  return call({ op: 'baro_phase', input: {
    activation_ms: jsNumber(activation ? Date.parse(activation) : NaN),
    expiry_ms: jsNumber(expiry ? Date.parse(expiry) : NaN),
    now_ms: jsNumber(now),
  } });
}

/**
 * Whether the stock on screen belongs to the visit on screen. A snapshot can
 * carry a past visit's stock (one built before worldState, or carried through a
 * DE outage), and showing last rotation's stock as if it were this one is
 * exactly the sort of confidently wrong output the board exists to avoid.
 */
export function stockIsCurrent(
  inventoryFor: string | undefined,
  activation: string | undefined,
): boolean {
  if (!inventoryFor || !activation) return false;
  return inventoryFor === activation;
}
