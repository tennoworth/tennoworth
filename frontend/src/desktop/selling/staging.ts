import type { SellRow } from '../../contracts/selling';
import { MAX_PLAN_ITEMS } from '../../domain/limits';

/** What the Sell table reports: the rows its name filter and badge chips
 *  leave, in the order on screen, and whether either filter is active. */
export interface TableView {
  rows: SellRow[];
  active: boolean;
}

const keyOf = (row: SellRow) => row.key ?? row.slug;

/** The rows "List on WFM" stages, at most MAX_PLAN_ITEMS, in the order on
 *  screen: native's column order, or the order a scan's hold keeps until the
 *  player re-sorts. The rows a table filter leaves when one is active, else all
 *  results - minus relics (subtyped rows other than a fish's sizes), since
 *  selling an intact relic at a few plat usually loses to cracking it (the
 *  Relic planner ranks those), and rows with no spare copy. */
export function stagedRows(results: SellRow[], view: TableView): SellRow[] {
  const place = new Map(view.rows.map((row, i) => [keyOf(row), i]));
  const at = (row: SellRow) => place.get(keyOf(row)) ?? place.size;
  const visible = view.active ? results.filter((row) => place.has(keyOf(row))) : results;
  return [...visible].sort((a, b) => at(a) - at(b)).filter((row) => (!row.subtype || row.variant) && row.sellable > 0).slice(0, MAX_PLAN_ITEMS);
}
