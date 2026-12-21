import { native } from './native';

/** Whether an Avg price is the 90-day median standing in for the 48-hour
 *  average (market_domain::math::avg_is_90d_median). `vol` must be the 48h
 *  volume of the same tier the price belongs to. */
export function avgIsMedian(avg: number, vol: number): boolean {
  return native().web_avg_is_median(Number(avg) || 0, Number(vol)) !== 0;
}
