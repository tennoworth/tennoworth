// The one value every page gives an item: what a copy would likely sell for
// (`market_domain::math::sell_priority::sale_value`). Null when the snapshot
// has no figure for it.
import type { MarketItemEntry } from '../contracts/data';
import { native } from './native';

type Figures = Partial<Pick<MarketItemEntry, 'low_sell' | 'avg' | 'vol' | 'median_now' | 'median_90d' | 'thin_median'>>;

const num = (value: unknown): number => Number(value) || 0;

export function saleValue(m: Figures | null | undefined): number | null {
  const value = native().web_sale_value(num(m?.low_sell), num(m?.avg), num(m?.vol), num(m?.median_now), num(m?.median_90d), num(m?.thin_median));
  return Number.isNaN(value) ? null : value;
}
