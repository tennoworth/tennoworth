// @ts-nocheck
import { describe, it, expect } from 'vitest';
import { totals, since, describeItems, itemSegments, ledgerSets, ledgerShares, tradeLines, rankSellers, topSellers, weekBounds, medianWeek } from './ledger.js';

const t = (kind, plat, at, items) => ({ id: at, at, partner: 'P', kind, plat, items, log_stamp: null, wfm_closed: false });
const g = (name, qty = 1) => ({ name, qty, direction: 'given' });
const r = (name, qty = 1) => ({ name, qty, direction: 'received' });

describe('ledger', () => {
  const trades = [
    t('sale', 40, 1000, [g('Primed Flow')]),
    t('sale', 30, 2000, [g('Lith C5 Relic', 3)]),
    t('purchase', 25, 3000, [r('Ash Prime Blueprint')]),
    t('trade', 0, 4000, [g('A'), r('B')]),
    t('sale', 90, 5000, [g('Primed Flow'), g('Lith C5 Relic', 2)]),
  ];

  it('totals sales/purchases plat and net', () => {
    expect(totals(trades)).toEqual({ sales: 3, purchases: 1, platIn: 160, platOut: 25, net: 135 });
    expect(totals([])).toEqual({ sales: 0, purchases: 0, platIn: 0, platOut: 0, net: 0 });
  });

  it('since() slices by age', () => {
    expect(since(trades, 1, 4000 + 86400).map((x) => x.at)).toEqual([4000, 5000]);
  });

  it('ranks sellers by plat, then by name', () => {
    const row = (name, plat) => ({ name, qty: 1, plat, trades: 1 });
    expect(rankSellers([row('B', 3), row('C', 90), row('A', 3)]).map((s) => s.name)).toEqual(['C', 'A', 'B']);
  });

  it('describeItems shows the side that matters', () => {
    expect(describeItems(t('sale', 1, 1, [g('Primed Flow'), g('Lith C5 Relic', 3)]))).toBe('Primed Flow, Lith C5 Relic ×3');
    expect(describeItems(t('purchase', 1, 1, [r('Ash Prime Blueprint', 2)]))).toBe('Ash Prime Blueprint ×2');
    expect(describeItems(t('trade', 0, 1, [g('A'), r('B')]))).toBe('A');
    expect(describeItems(t('sale', 0, 1, []))).toBe('-');
  });
});

describe('ledger sets', () => {
  const market = {
    catalog: {
      'pyrana prime barrel': 'pyrana_prime_barrel', 'pyrana prime blueprint': 'pyrana_prime_blueprint', 'pyrana prime receiver': 'pyrana_prime_receiver',
      'dual kamas prime blade': 'dual_kamas_prime_blade', 'dual kamas prime blueprint': 'dual_kamas_prime_blueprint', 'dual kamas prime handle': 'dual_kamas_prime_handle',
    },
    set_to_parts: {
      pyrana_prime_set: { name: 'Pyrana Prime', parts: [
        { slug: 'pyrana_prime_barrel', component_name: 'Barrel', quantity: 1 },
        { slug: 'pyrana_prime_blueprint', component_name: 'Blueprint', quantity: 1 },
        { slug: 'pyrana_prime_receiver', component_name: 'Receiver', quantity: 1 },
      ] },
      dual_kamas_prime_set: { name: 'Dual Kamas Prime', parts: [
        { slug: 'dual_kamas_prime_blade', component_name: 'Blade', quantity: 2 },
        { slug: 'dual_kamas_prime_blueprint', component_name: 'Blueprint', quantity: 1 },
        { slug: 'dual_kamas_prime_handle', component_name: 'Handle', quantity: 2 },
      ] },
    },
  };
  const sets = ledgerSets(market);
  const pyrana = [g('Pyrana Prime Barrel'), g('Pyrana Prime Blueprint'), g('Pyrana Prime Receiver')];

  it('reads a complete set traded as its parts as the set', () => {
    expect(describeItems(t('sale', 90, 1, pyrana), sets)).toBe('Pyrana Prime Set');
    const [lines] = tradeLines([t('sale', 90, 1, [g('Dual Kamas Prime Blade', 2), g('Dual Kamas Prime Blueprint'), g('Dual Kamas Prime Handle', 2), g('Primed Flow')])], sets);
    expect(itemSegments('sale', lines)).toEqual([
      { label: 'Dual Kamas Prime Set', parts: 'Blade ×2, Blueprint, Handle ×2' },
      { label: 'Primed Flow', parts: null },
    ]);
  });

  it('keeps the parts when the snapshot is missing or a part is', () => {
    expect(ledgerSets(null)).toEqual([]);
    expect(ledgerSets({ catalog: market.catalog })).toEqual([]);
    expect(describeItems(t('sale', 90, 1, pyrana))).toBe('Pyrana Prime Barrel, Pyrana Prime Blueprint, Pyrana Prime Receiver');
    expect(describeItems(t('sale', 60, 1, pyrana.slice(1)), sets)).toBe('Pyrana Prime Blueprint, Pyrana Prime Receiver');
    expect(tradeLines([], sets)).toEqual([]);
  });

  it('reads a purchase by what was received', () => {
    expect(describeItems(t('purchase', 70, 1, pyrana.map((i) => ({ ...i, direction: 'received' }))), sets)).toBe('Pyrana Prime Set');
  });
});

describe('trade readings', () => {
  const sale = (plat, items, reading) => ({ ...t('sale', plat, 1000, items), reading });

  it('a hidden trade leaves the totals', () => {
    const rows = [sale(40, [g('A')], null), sale(500, [g('A')], { as_parts: false, shares: null, hidden: true })];
    expect(totals(rows).platIn).toBe(40);
  });

  it('the edit form starts from whole plat, or from the user\'s shares', () => {
    const items = [g('A'), g('B', 2)];
    expect(ledgerShares(sale(91, items, null), [])).toEqual([{ name: 'A', plat: 30 }, { name: 'B', plat: 61 }]);
    const edited = sale(91, items, { as_parts: false, shares: { A: 90, B: 1 }, hidden: false });
    expect(ledgerShares(edited, [])).toEqual([{ name: 'A', plat: 90 }, { name: 'B', plat: 1 }]);
  });
});

describe('ledger charts', () => {
  // Built from local dates so the expectations hold in any time zone.
  const at = (y, m, d, h = 12) => new Date(y, m - 1, d, h).getTime();
  const days = (bounds) => bounds.map((b) => new Date(b).toDateString());

  it('bounds local Monday weeks, oldest first, ending with the end of the running week', () => {
    const want = [new Date(2026, 9, 19), new Date(2026, 9, 26), new Date(2026, 10, 2)].map((d) => d.toDateString());
    // The week turns at local midnight on Monday, not before.
    expect(days(weekBounds(2, at(2026, 10, 26, 0)))).toEqual(want);
    expect(days(weekBounds(2, at(2026, 11, 2, 0) - 1))).toEqual(want);
    expect(days(weekBounds(2, at(2026, 11, 2, 0)))[1]).toBe(want[2]);
  });

  // Only a zone with daylight saving can fail this (TZ=America/New_York does
  // when weeks step by fixed milliseconds); under UTC it always passes.
  it('steps weeks by calendar date across a daylight-saving change', () => {
    const bounds = weekBounds(6, at(2026, 11, 4));
    expect(bounds).toHaveLength(7);
    for (const bound of bounds) {
      expect(new Date(bound).getDay()).toBe(1);
      expect(new Date(bound).getHours()).toBe(0);
    }
  });

  it('takes the median of finished weeks only', () => {
    const w = (plat, partial = false) => ({ start: 0, plat, sales: 0, partial });
    expect(medianWeek([w(10), w(30), w(20), w(500, true)])).toBe(20);
    expect(medianWeek([w(10), w(30)])).toBe(20);
    expect(medianWeek([w(9, true)])).toBeNull();
  });

  it('folds the tail of top sellers into one Other row', () => {
    const rows = [1, 2, 3, 4].map((n) => ({ name: `I${n}`, qty: 1, plat: 10 * n, trades: 1 }));
    expect(topSellers(rows, 2)).toEqual({ top: rows.slice(0, 2), other: { items: 2, plat: 70 } });
    expect(topSellers(rows, 8).other).toBeNull();
  });
});
