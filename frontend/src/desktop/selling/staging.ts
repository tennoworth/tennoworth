import type { SellRow } from '../../contracts/selling';
import { MAX_PLAN_ITEMS } from '../../domain/limits';
import { bestByScore, offeredCopies } from '../../domain/sell-priority';

/** What the Sell table reports: the rows its name filter and badge chips
 *  leave, in the order on screen, and whether either filter is active. */
export interface TableView {
  rows: SellRow[];
  active: boolean;
}

const keyOf = (row: SellRow) => row.key ?? row.slug;

/** The rows "List on WFM" stages. The filters choose the candidates: the rows
 *  a table filter leaves when one is active, else all results, minus rows
 *  with no spare copy. A row native does not list (a relic, which usually
 *  sells for less than cracking it, an unpriced rank or an item off the
 *  market) has none: its share of native holdings is 0. A set row has the
 *  copies its parts give it, and a part whose every copy makes a set that sells
 *  better whole waits for the player to list it by hand. The score chooses the
 *  batch, the best MAX_PLAN_ITEMS of them, so a sort clicked to read the table
 *  never changes what goes out. The screen sets their order: native's column
 *  order, or the order a scan's hold keeps until the player re-sorts. */
export function stagedRows(results: SellRow[], view: TableView): SellRow[] {
  const place = new Map(view.rows.map((row, i) => [keyOf(row), i]));
  const at = (row: SellRow) => place.get(keyOf(row)) ?? place.size;
  const visible = view.active ? results.filter((row) => place.has(keyOf(row))) : results;
  const candidates = [...visible].sort((a, b) => at(a) - at(b)).filter((row) => offeredCopies(row) > 0);
  return bestByScore(candidates, MAX_PLAN_ITEMS);
}
