import type { Market } from '../../contracts/data';
import type { ListingCandidate } from '../../contracts/listing';
import { MIN_PLATINUM } from '../../domain/limits';
import { variantEntry } from '../../domain/market';
import { priceFromRule, rankEvidence, type PriceRule } from '../../domain/price-rule';

/** The rule's price for one row, from a starting ask. Trade Session rows are
 *  priced by the session's own plan, whose totals assume those prices, so the
 *  rule leaves them alone. */
export function ruledPrice(lowestAsk: number, row: Pick<ListingCandidate, 'slug' | 'subtype' | 'market' | 'rank' | 'bulk' | 'session'>, rule: PriceRule | null | undefined, market: Market | null | undefined): number {
  if (!rule || row.session) return lowestAsk;
  const entry = row.market ?? variantEntry(market?.items?.[row.slug], row.subtype);
  return priceFromRule(rule, { ...rankEvidence(entry, row.rank, row.bulk ?? false), lowestAsk }) ?? lowestAsk;
}

/** The per-copy price a new listing of this row starts at. The listing review
 *  prefills it, and every surface that quotes what a pick will list for shows
 *  it, so the figure a player sees is the one that is sent. The start is the
 *  clamped clearing price rather than the raw low ask, which inherits every
 *  troll listing (a lone 100p ask on a 10p item, a 1p undercut). */
export function listingPrice(row: ListingCandidate, rule: PriceRule | null | undefined, market: Market | null | undefined): number {
  const start =
    (row.clearing_price ?? 0) > 0 ? Math.ceil(row.clearing_price as number)
    : row.low_sell > 0 ? row.low_sell
    : Math.round(row.avg_price);
  return Math.max(MIN_PLATINUM, Math.ceil(ruledPrice(start, row, rule, market)));
}
