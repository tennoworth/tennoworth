import type { SellRow } from '../../contracts/selling';
import { MAX_PLAN_ITEMS } from '../../domain/limits';

/** What the Sell table reports: the rows its name filter and badge chips
 *  leave, and whether either is active. */
export interface TableView {
  rows: SellRow[];
  active: boolean;
}

const keyOf = (row: SellRow) => row.key ?? row.slug;

/** The rows "List on WFM" stages, at most MAX_PLAN_ITEMS, in the table's
 *  order: the rows a table filter leaves when one is active, else all
 *  results - minus relics (subtyped rows other than a fish's sizes), since
 *  selling an intact relic at a few plat usually loses to cracking it (the
 *  Relic planner ranks those), and rows with no spare copy. */
export function stagedRows(results: SellRow[], view: TableView): SellRow[] {
  const shown = view.active ? new Set(view.rows.map(keyOf)) : null;
  const visible = shown ? results.filter((row) => shown.has(keyOf(row))) : results;
  return visible.filter((row) => (!row.subtype || row.variant) && row.sellable > 0).slice(0, MAX_PLAN_ITEMS);
}
