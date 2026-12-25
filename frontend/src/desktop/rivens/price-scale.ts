// Rivens sell from a few plat to thousands, so a linear scale flattens every
// median against the left edge. The range column and the offer check share this
// log scale, so a bar means the same in both.
const PRICE_SCALE_MAX = 10_000;

/** Where a price sits on the shared 1p-10,000p scale, in percent. A price past
 *  either end sits at that end. */
export function pricePosition(price: number): number {
  return (Math.log10(Math.min(Math.max(price, 1), PRICE_SCALE_MAX)) / Math.log10(PRICE_SCALE_MAX)) * 100;
}
