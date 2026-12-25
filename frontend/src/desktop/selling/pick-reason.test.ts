import { expect, it } from 'vitest';
import { pickReason } from './pick-reason';
import { rowAdvice } from './advice';
import { t } from '../../i18n/i18n.svelte';
import type { SellRow } from '../../contracts/selling';
import type { Cause } from '../../contracts/generated/domain';

const pick = (row: Partial<SellRow>) => ({ clearing_price: 20, low_sell: 20, delta_90d_pct: null, timing: 'neutral', row_advice: null, ...row }) as SellRow;
const calendar = (act: 'sell_now' | null, cause: Cause) => ({ row_advice: { act, basis: 'calendar', overruled: false }, advice_cause: cause } as Partial<SellRow>);

// The calendar's sell-now rows rank ahead of every score, so their reason is
// the event; a price move alone ("Down 14%") reads as a reason to wait.
it('leads with the calendar event that ranked the pick, then the price move', () => {
  const unvaulted = calendar('sell_now', { kind: 'unvaulted', date: '2026-12-10', days: 13 });
  expect(pickReason(pick({ ...unvaulted, delta_90d_pct: -14.2 }))).toBe('Unvaulted 13 d ago: supply is growing · down 14%');
  expect(pickReason(pick({ ...unvaulted, delta_90d_pct: 0.4 }))).toBe('Unvaulted 13 d ago: supply is growing');
  expect(pickReason(pick({ ...calendar('sell_now', { kind: 'released', days: 5 }), delta_90d_pct: -48 }))).toBe('Released 5 d ago: new primes lose value · down 48%');
  expect(pickReason(pick({ ...calendar('sell_now', { kind: 'reprint', until: '2027-01-08' }), delta_90d_pct: -36 }))).toBe('Resurgence until Jan 8: supply is growing · down 36%');
  expect(pickReason(pick({ ...calendar('sell_now', { kind: 'relic_reprint', until: '2027-01-08' }), timing: 'drop', delta_90d_pct: -36 }))).toBe('Resurgence relics until Jan 8: supply is growing · falling on heavy selling');
  expect(pickReason(pick({ ...calendar('sell_now', { kind: 'year_high', pct: 96, high: 50 }), timing: 'peak', delta_90d_pct: 12 }))).toBe('At 96% of its 1-year high · up 12%');
});

it('keeps the expected sale price on a calendar pick', () => {
  expect(pickReason(pick({ ...calendar('sell_now', { kind: 'unvaulted', date: '2026-12-10', days: 13 }), low_sell: 3, delta_90d_pct: -14 }))).toBe('Unvaulted 13 d ago: supply is growing · down 14% · clears around 20p');
});

// A reprint whose price holds gives no order and does not move the pick up,
// so the price stays first.
it('names a reprint that did not rank the pick after its price', () => {
  expect(pickReason(pick({ ...calendar(null, { kind: 'reprint', until: '2027-01-08' }), delta_90d_pct: 5 }))).toBe('Up 5% vs its 90-day baseline · Resurgence until Jan 8');
});

it('words the price alone when the price is the reason', () => {
  expect(pickReason(pick({ timing: 'peak', delta_90d_pct: 14, row_advice: { act: 'sell_now', basis: 'price', overruled: false } }))).toBe('Near its 90-day high, up 14% - a good moment to list');
  expect(pickReason(pick({ delta_90d_pct: -14 }))).toBe('Down 14% vs its 90-day baseline');
});

// The odds are measured by price: under 100p about half of such dips rose and
// one in six fell, from there on it was close to even (timing.json).
it('quotes no odds of a recovery for a dear item near its low', () => {
  const dip = (median_90d: number) => rowAdvice({ row_advice: { act: 'wait', basis: 'price', overruled: false }, median_90d })?.title;
  expect(dip(99)).toMatch(/about half .* 1 in 6/);
  expect(dip(100)).toMatch(/coin flip/);
  expect(dip(100)).not.toMatch(/about half/);
});

it('gives one figure for a price falling on heavy selling, wherever it is named', () => {
  for (const key of ['sell.reasonDrop', 'table.badge.drop', 'table.pill.drop.what', 'table.help.advice'] as const) expect(t(key)).toMatch(/fewer than half/);
});
