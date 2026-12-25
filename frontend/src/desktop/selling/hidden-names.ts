import type { OwnOrder } from '../../contracts/generated/desktop';
import { listNames, tierText } from '../../ui/format';
import { t } from '../../i18n/i18n.svelte';

const NAMED = 3;

/** The hidden listings by name, so showing them is never a blind press. A
 *  long list names the first and counts the `more`. */
export function hiddenNames(orders: readonly OwnOrder[]): { text: string; more: number } {
  const names = orders.map((o) => [o.name || o.slug || o.item_id, tierText(o.rank, o.subtype)].filter(Boolean).join(' '));
  const more = names.length > NAMED ? names.length - NAMED + 1 : 0;
  return { text: listNames(more ? [...names.slice(0, NAMED - 1), t('listing.moreItems', { count: more })] : names), more };
}
