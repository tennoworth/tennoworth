import type { OwnOrder } from '../../contracts/generated/desktop';
import { listNames, tierText } from '../../ui/format';
import { NAMED_MAX } from '../orders/hidden-listings.svelte';
import { t } from '../../i18n/i18n.svelte';

/** The hidden listings by name, each with the copies and price buyers would
 *  see. A list too long for that names the first ones and counts the rest. */
export function hiddenNames(orders: readonly OwnOrder[]): string {
  const name = (o: OwnOrder) => [o.name || o.slug || o.item_id, tierText(o.rank, o.subtype)].filter(Boolean).join(' · ');
  if (orders.length > NAMED_MAX) return listNames([...orders.slice(0, NAMED_MAX - 1).map(name), t('listing.moreItems', { count: orders.length - NAMED_MAX + 1 })]);
  return listNames(orders.map((o) => t('sell.hiddenNamed', { item: name(o), quantity: o.quantity, price: o.platinum }) + ((o.per_trade ?? 1) > 1 ? t('orders.units', { count: o.per_trade ?? 1 }) : '')));
}
