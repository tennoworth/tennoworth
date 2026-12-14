import type { Market } from '../../contracts/data';
import type { ListingCandidate } from '../../contracts/listing';
import { call } from '../../domain/native';
import type { PriceRule } from '../../domain/price-rule';

/** The per-copy price a new listing of this row starts at, for `quantity`
 *  copies (market_domain::listing::listing_price). The listing review
 *  prefills it, and every surface that quotes what a pick will list for shows
 *  it, so the figure a player sees is the one that is sent. The start is the
 *  clamped clearing price rather than the raw low ask, which inherits every
 *  troll listing (a lone 100p ask on a 10p item, a 1p undercut). */
export function listingPrice(
  row: Pick<ListingCandidate, 'slug' | 'subtype' | 'market' | 'rank' | 'session' | 'clearing_price'>,
  lot: { quantity: number; bulk: boolean },
  rule: PriceRule | null | undefined,
  market: Market | null | undefined,
): number {
  const item = row.market ?? market?.items?.[row.slug] ?? null;
  return call({
    op: 'listing_price',
    input: {
      ask: row.clearing_price,
      rule: rule ?? null,
      session: row.session != null,
      bulk: lot.bulk,
      quantity: lot.quantity,
      item,
      apply_variant: row.market == null,
      subtype: row.subtype ?? undefined,
      rank: row.rank ?? undefined,
    },
  });
}
