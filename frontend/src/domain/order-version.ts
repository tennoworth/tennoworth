import type { OwnOrder } from '../contracts/generated/desktop';

/** The version a listing is matched to an inventory row by. A mod that also
 *  comes as an Atragraph card is sold as "regular", which the scan never names,
 *  so such a listing belongs to the row without a version. */
export function orderVersion(order: Pick<OwnOrder, 'rank' | 'subtype'>): string | null {
  return order.rank != null && order.subtype === 'regular' ? null : order.subtype ?? null;
}
