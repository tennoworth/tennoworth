import type { Allocation, ProtectionState } from '../../contracts/protection';
import type { SellRow } from '../../contracts/selling';

type Quantity = Pick<Allocation, 'estimated' | 'available' | 'protected'>;

/**
 * The copies a Sell row can offer, as its Own cell reads them. A set has no
 * allocation of its own, a part a set row sells has fewer copies left than its
 * allocation says, and a fish size shares its fish's allocation with the other
 * sizes: all three read the row.
 */
export function rowQuantity(r: SellRow, allocation: ProtectionState | null | undefined): Quantity | undefined {
  if (r.set) return { estimated: r.sellable, available: r.sellable, protected: 0 };
  if (r.in_use != null) return r.rank ? allocation?.ranked?.[r.slug]?.[r.rank] : undefined;
  const item = allocation?.items[r.slug];
  if ((r.in_sets || r.variant) && item) return { ...item, estimated: r.sellable, available: r.sellable };
  return item;
}
