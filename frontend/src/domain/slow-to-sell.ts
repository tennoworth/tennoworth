import { native } from './native';

/** Whether an item sells too rarely in 48 hours to expect a quick buyer
 *  (market_domain::math::sell_priority::slow_to_sell). */
export function slowToSell(volume48h: number | null | undefined): boolean {
  return native().web_slow_to_sell(Number(volume48h) || 0) !== 0;
}
