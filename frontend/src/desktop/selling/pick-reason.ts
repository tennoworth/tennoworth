import { t } from '../../i18n/i18n.svelte';
import type { SellRow } from '../../contracts/selling';
import { causeDay, causeText } from './advice';

function calendarReason(p: SellRow): string | null {
  const cause = p.advice_cause;
  switch (cause?.kind) {
    case 'released': return t('sell.why.released', { days: cause.days });
    case 'unvaulted': return t('sell.why.unvaulted', { days: cause.days });
    case 'reprint': return t('sell.why.reprint', { date: causeDay(cause.until) });
    case 'relic_reprint': return t('sell.why.relicReprint', { date: causeDay(cause.until) });
    case 'year_high': return t('sell.why.yearHigh', { pct: cause.pct });
    default: return null;
  }
}

function move(p: SellRow): string | null {
  if (p.timing === 'drop') return t('table.why.drop');
  const d = Math.round(p.delta_90d_pct ?? 0);
  return d >= 1 ? t('sell.move.up', { pct: d }) : d <= -1 ? t('sell.move.down', { pct: -d }) : null;
}

// The calendar's sell-now rows rank ahead of every score (select_picks), so for
// them the reason is the event, and the price move follows it: "Down 14%" alone
// reads as a reason to wait. Every other pick is ranked on price and demand, so
// its reason puts into words the 90-day move that the Trend sparkline beside it
// draws, and names a running reprint after it. Low ask and Vol 48h are already
// on the row; the clearing price is named only when the troll-undercut clamp
// made it differ from the low ask the row shows.
export function pickReason(p: SellRow): string {
  const price = Math.round(p.clearing_price);
  const clamp = price !== Math.round(p.low_sell) ? t('sell.reasonClears', { price }) : '';
  const calendar = p.row_advice?.basis === 'calendar' ? p.row_advice : null;
  const event = calendar?.act === 'sell_now' ? calendarReason(p) : null;
  if (event) return [event, move(p)].filter(Boolean).join(' · ') + clamp;
  const reprint = calendar && !calendar.act ? causeText(p.advice_cause) : null;
  return priceReason(p) + (reprint ? ` · ${reprint}` : '') + clamp;
}

function priceReason(p: SellRow): string {
  const d = p.delta_90d_pct;
  if (p.timing === 'drop') return t('sell.reasonDrop');
  if (p.timing === 'peak') return d != null && d > 0 ? t('sell.reasonPeakUp', { pct: Math.round(d) }) : t('sell.reasonPeak');
  if (d != null && d >= 1) return t('sell.reasonUp', { pct: Math.round(d) });
  if (d != null && d <= -1) return t('sell.reasonDown', { pct: Math.abs(Math.round(d)) });
  return t('sell.reasonFlat');
}
