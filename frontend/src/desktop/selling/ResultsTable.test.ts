import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import ResultsTable from './ResultsTable.svelte';
import type { SellRow } from '../../contracts/selling';

afterEach(cleanup);

import SOURCE from './ResultsTable.svelte?raw';
import { PRESETS } from '../../domain/presets';
import { DUCAT_DEAL_PLAT_PER_100D } from '../../contracts/generated/web';

/**
 * The results table is `table-layout: fixed`, so a column is exactly as wide
 * as its `width` says and its content is clipped, never expanded. Every column
 * declares a width, the widest real content of a column fits inside it, and
 * the table's horizontal floor is the visible widths plus Item's floor.
 */
const ITEM_FLOOR_REM = 20;

function columnBlock(): string {
  const block = SOURCE.slice(SOURCE.indexOf('const COLUMN_DEFS'));
  return block.slice(0, block.indexOf('];'));
}

function columnWidths(): { key: string; width: number }[] {
  return [...columnBlock().matchAll(/key:\s*'(\w+)'[^}]*?width:\s*([\d.]+)/g)].map((m) => ({
    key: m[1],
    width: Number(m[2]),
  }));
}

const ROW: SellRow = {
  slug: 'part', subtype: null, name: 'Part', owned: 2, sellable: 2, leveled: 0,
  type: 'Weapon', kept_lvl: null, ducats: 15, plat_per_100d: 10,
  avg_price: 10, low_sell: 10, clearing_price: 10, low5_avg: 10, top_buy: 8, volume_48h: 20,
  ratio: 1, potential_plat: 20, raw_value: 20, sell_score: 20,
  advice: 'hold', patience: false, crowded: false, timing: 'neutral', medians_7d: [],
  median_90d: null, delta_90d_pct: null, tags: [], is_augment: false, vault_status: null,
};

function renderedFloor(columns: string[], withFacts = true): number {
  const { container, unmount } = render(ResultsTable, {
    results: [{ ...ROW, advice: withFacts ? 'hold' : null }],
    deltas: withFacts ? new Map([['part', 1]]) : new Map(),
    visibleColumns: columns,
  });
  const table = container.querySelector('table');
  expect(table).not.toBeNull();
  const floor = table!.style.minWidth;
  expect(floor).toMatch(/^\d+(?:\.\d+)?rem$/);
  unmount();
  return Number.parseFloat(floor);
}

describe('column width budget', () => {
  it('gives every column a declared width', () => {
    // A column with no width in a fixed-layout table is sized by the browser
    // from the FIRST row it sees, which makes the grid jump between pages.
    const declared = [...columnBlock().matchAll(/key:\s*'(\w+)'/g)].map((m) => m[1]);
    expect(columnWidths().map((c) => c.key)).toEqual(declared);
  });

  it('gives the Played column room for its widest real content', () => {
    // Measured in Firefox at the cell's own type: "12.3% ↑ cheap" is 95.3px
    // and the 100%-share extreme is 103.1px, plus 12px of td padding - 7.19rem
    // all in.
    const played = columnWidths().find((c) => c.key === 'usage');
    expect(played?.width).toBeGreaterThanOrEqual(7.2);
  });
});

describe('the table floor', () => {
  it('is derived from the visible columns, never a fixed stylesheet value', () => {
    // A static `min-width` on the table rule would apply to every preset and
    // both tables.
    const tableRule = SOURCE.match(/\n {2}table \{[^}]*\}/s)?.[0] ?? '';
    expect(tableRule).not.toMatch(/min-width/);
    expect(SOURCE).toMatch(/let floorRem = \$derived\(/);
    expect(SOURCE).toContain(`const ITEM_FLOOR_REM = ${ITEM_FLOOR_REM};`);
  });

  it('leaves Item its floor on the full sixteen-column view', () => {
    const all = columnWidths().map((c) => c.key);
    expect(renderedFloor(all)).toBeCloseTo(
      columnWidths().reduce((a, c) => a + c.width, 0) + ITEM_FLOOR_REM,
      2,
    );
  });

  it('shrinks for a preset instead of charging it for columns it never shows', () => {
    // The six-column Ducats preset must not carry the everything-view's floor.
    const all = renderedFloor(columnWidths().map((c) => c.key));
    for (const [name, preset] of Object.entries(PRESETS)) {
      if (!preset.columns) continue;
      const floor = renderedFloor(preset.columns);
      expect(floor, `${name} should not pay the full-view floor`).toBeLessThan(all);
      // And it still has to cover what it does render.
      const widths = columnWidths().filter(column => preset.columns!.includes(column.key));
      expect(floor).toBeCloseTo(widths.reduce((sum, column) => sum + column.width, ITEM_FLOOR_REM), 5);
    }
  });

  it('charges only rendered facts when delta and advice are unavailable', () => {
    expect(renderedFloor(['name', 'owned', 'delta', 'advice'], false)).toBe(27);
    expect(renderedFloor(['name', 'owned', 'delta', 'advice'])).toBe(35.25);
  });

  it('never charges a preset for the Played column, which no preset shows', () => {
    for (const [name, preset] of Object.entries(PRESETS)) {
      expect(preset.columns ?? [], name).not.toContain('usage');
    }
  });
});

describe('a scan that lands while the table is on screen', () => {
  const row = (slug: string, score: number): SellRow => ({ ...ROW, slug, name: slug.toUpperCase(), sell_score: score });
  const names = (container: HTMLElement) => [...container.querySelectorAll('div.wrap.results tbody tr td.col-name')].map((td) => td.textContent?.trim().slice(0, 1));

  it('keeps the row order until the user re-sorts, then applies it', async () => {
    const onfiltered = vi.fn();
    const reported = () => (onfiltered.mock.lastCall?.[0] as SellRow[]).map((r) => r.slug);
    const { container, rerender, getByRole, queryByRole } = render(ResultsTable, {
      results: [row('a', 30), row('b', 20), row('c', 10)],
      deltas: new Map(),
      visibleColumns: ['name', 'sell_score'],
      onfiltered,
    });
    expect(names(container)).toEqual(['A', 'B', 'C']);
    // New scan: C now ranks first, so native returns it first. The rows must
    // not move under the pointer.
    await rerender({ results: [row('c', 99), row('a', 30), row('b', 20)], deltas: new Map([['c', 2]]) });
    expect(names(container)).toEqual(['A', 'B', 'C']);
    // List on WFM stages what is on screen, not the order behind it.
    expect(reported()).toEqual(['a', 'b', 'c']);
    const resort = getByRole('button', { name: 'Re-sort' });
    await resort.click();
    await Promise.resolve();
    expect(names(container)).toEqual(['C', 'A', 'B']);
    expect(reported()).toEqual(['c', 'a', 'b']);
    expect(queryByRole('button', { name: 'Re-sort' })).toBeNull();
  });

  it('offers no Re-sort when the scan did not change the order', async () => {
    const { container, rerender, queryByRole } = render(ResultsTable, {
      results: [row('a', 30), row('b', 20)], deltas: new Map(), visibleColumns: ['name', 'sell_score'],
    });
    await rerender({ results: [row('a', 31), row('b', 20)], deltas: new Map([['a', 1]]) });
    expect(names(container)).toEqual(['A', 'B']);
    expect(queryByRole('button', { name: 'Re-sort' })).toBeNull();
  });
});

it('releases a held scan order when the preset changes the sort', async () => {
  const row = (slug: string, price: number, score: number): SellRow => ({ ...ROW, slug, name: slug.toUpperCase(), low_sell: price, sell_score: score });
  const names = (container: HTMLElement) => [...container.querySelectorAll('div.wrap.results tbody tr td.col-name')].map((td) => td.textContent?.trim().slice(0, 1));
  const sorted = (container: HTMLElement) => container.querySelector('div.wrap.results thead th[aria-sort="descending"]')?.textContent?.trim();
  const { container, rerender } = render(ResultsTable, {
    results: [row('a', 2, 30), row('b', 10, 20)], deltas: new Map(), visibleColumns: ['name', 'low_sell', 'sell_score'], presetSort: { key: 'sell_score', dir: -1 },
  });
  await rerender({ results: [row('b', 10, 40), row('a', 2, 10)], deltas: new Map([['a', 1]]) });
  expect(names(container)).toEqual(['A', 'B']);
  await rerender({ presetSort: { key: 'low_sell', dir: -1 } });
  expect(sorted(container)).toMatch(/^Low ask/);
  expect(names(container)).toEqual(['B', 'A']);
});

it('shows the rows in the order they arrive and leaves the order to its caller', async () => {
  const row = (slug: string, price: number): SellRow => ({ ...ROW, slug, name: slug.toUpperCase(), low_sell: price, sell_score: price });
  const names = (container: HTMLElement) => [...container.querySelectorAll('div.wrap.results tbody tr td.col-name')].map((td) => td.textContent?.trim().slice(0, 1));
  const written: unknown[] = [];
  const onfiltered = vi.fn();
  const { container, getByRole } = render(ResultsTable, {
    results: [row('a', 2), row('b', 10)], deltas: new Map(), visibleColumns: ['name', 'low_sell', 'sell_score'], onfiltered,
    get sort() { return { key: 'sell_score', dir: -1 } as const; }, set sort(value) { written.push(value); },
  });
  // Low ask descending would put B first; the table asks for that order and
  // leaves the rows as they came until its caller sends them sorted.
  await getByRole('button', { name: /^Low ask/ }).click();
  expect(written).toEqual([{ key: 'low_sell', dir: -1 }]);
  expect(names(container)).toEqual(['A', 'B']);
  expect(onfiltered).toHaveBeenLastCalledWith([expect.objectContaining({ slug: 'a' }), expect.objectContaining({ slug: 'b' })], false);
});

describe('the name filter', () => {
  const row = (slug: string, name: string): SellRow => ({ ...ROW, slug, name });
  const names = (container: HTMLElement) => [...container.querySelectorAll('div.wrap.results tbody tr td.col-name')].map((td) => td.textContent?.trim().split(/\s/)[0]);
  afterEach(() => { vi.useRealTimers(); });

  it('narrows the table once typing pauses, not on every key', async () => {
    vi.useFakeTimers();
    const { container, getByLabelText } = render(ResultsTable, {
      results: [row('alpha', 'Alpha'), row('beta', 'Beta'), row('bezel', 'Bezel')], deltas: new Map(), visibleColumns: ['name'],
    });
    const box = getByLabelText('Filter by name') as HTMLInputElement;
    await fireEvent.input(box, { target: { value: 'be' } });
    await vi.advanceTimersByTimeAsync(100);
    await fireEvent.input(box, { target: { value: 'bet' } });
    await vi.advanceTimersByTimeAsync(149);
    flushSync();
    expect(box.value).toBe('bet');
    expect(names(container)).toEqual(['Alpha', 'Beta', 'Bezel']);
    await vi.advanceTimersByTimeAsync(1);
    flushSync();
    expect(names(container)).toEqual(['Beta']);
  });
});

describe('plat cells', () => {
  it('group whole plat like every other price, while scores stay plain', () => {
    const grouped = new Intl.NumberFormat().format(2500);
    expect(grouped).not.toBe('2500');
    const { container } = render(ResultsTable, {
      results: [{ ...ROW, avg_price: 2500.4, potential_plat: 2500, raw_value: 2500, sell_score: 2500 }],
      deltas: new Map(),
      visibleColumns: ['name', 'avg_price', 'potential_plat', 'raw_value', 'sell_score'],
    });
    const cells = [...container.querySelectorAll('tbody td')].map(cell => cell.textContent?.trim() ?? '');
    expect(cells.filter(text => text.startsWith(grouped)).length).toBeGreaterThanOrEqual(3);
    expect(cells).toContain('2500');
  });
});

describe('the ducat Deal badge', () => {
  it('marks a row at the native deal line and not one just above it', () => {
    const { container } = render(ResultsTable, {
      results: [
        { ...ROW, slug: 'at', name: 'At the line', plat_per_100d: DUCAT_DEAL_PLAT_PER_100D },
        { ...ROW, slug: 'above', name: 'Just above', plat_per_100d: DUCAT_DEAL_PLAT_PER_100D + 0.01 },
      ],
      deltas: new Map(),
      visibleColumns: ['name', 'ducats', 'plat_per_100d'],
    });
    const badges = [...container.querySelectorAll('tbody tr')].map(row => [row.textContent?.includes('At the line') ? 'at' : 'above', !!row.querySelector('.ducat-badge')]);
    expect(Object.fromEntries(badges)).toEqual({ at: true, above: false });
  });
});

describe('set rows', () => {
  const setRow: SellRow = {
    ...ROW, slug: 'x_prime_set', name: 'X Prime Set', owned: 1, sellable: 1, low_sell: 63, advice: null,
    set: { parts: 'Barrel, Blueprint, Receiver', partsLowSell: 42, gap: 21, setWins: true, setVol: 42 },
  };
  const part: SellRow = { ...ROW, slug: 'x_prime_barrel', name: 'X Prime Barrel', owned: 1, sellable: 0, advice: null, in_sets: 1 };

  it('names the parts, prices them under the set, and says which sells better', () => {
    const { getByText, container } = render(ResultsTable, { results: [setRow, part], deltas: new Map(), visibleColumns: ['name', 'owned', 'low_sell', 'advice'] });
    expect(getByText('Barrel, Blueprint, Receiver')).toBeTruthy();
    expect(getByText('parts 42')).toBeTruthy();
    expect(container.querySelector('.set-verdict')?.textContent).toBe('set');
    expect(container.querySelector('.set-verdict')?.classList.contains('set-wins')).toBe(true);
    expect(getByText('+21p')).toBeTruthy();
    expect(getByText('in set')).toBeTruthy();
    expect(container.querySelector('.tag.set')?.textContent).toBe('set');
  });

  it('reads parts when the set loses, with the reason in its tooltip', () => {
    const losing = { ...setRow, sellable: 0, set: { ...setRow.set!, gap: -12, setWins: false } };
    const { getByText } = render(ResultsTable, { results: [losing], deltas: new Map(), visibleColumns: ['name', 'advice'] });
    const tag = getByText('parts');
    expect(tag.classList.contains('set-wins')).toBe(false);
    expect(getByText('+12p')).toBeTruthy();
    expect(tag.getAttribute('title')).toBe('Its parts ask 12p more than the set: sell the parts.');
  });
});

describe('rank and size', () => {
  it('follow the name: rank 0 for a ranked item, and a fish size', () => {
    const { container } = render(ResultsTable, {
      results: [
        { ...ROW, key: 'arcane_energize|', slug: 'arcane_energize', name: 'Arcane Energize', advice: null, rank: 0 },
        { ...ROW, key: 'yogwun|large', slug: 'yogwun', subtype: 'large', name: 'Yogwun', advice: null, variant: 'large' },
        { ...ROW, key: 'axi_k2_relic|radiant', slug: 'axi_k2_relic', subtype: 'radiant', name: 'Axi K2 Relic (Radiant)', advice: null },
      ],
      deltas: new Map(),
    });
    const names = [...container.querySelectorAll('.name-text')].map((cell) => cell.textContent?.replace(/\s+/g, ' ').trim());
    expect(names).toContain('Arcane Energize · rank 0');
    expect(names).toContain('Yogwun · large');
    // A relic already names its refinement.
    expect(names.find((name) => name?.startsWith('Axi K2 Relic (Radiant)'))).not.toContain('·');
  });

  it('a size counts its own share of the fish\'s allocation', () => {
    const { container } = render(ResultsTable, {
      results: [
        { ...ROW, key: 'yogwun|small', slug: 'yogwun', subtype: 'small', name: 'Yogwun', advice: null, variant: 'small', owned: 6, sellable: 6 },
        { ...ROW, key: 'yogwun|large', slug: 'yogwun', subtype: 'large', name: 'Yogwun', advice: null, variant: 'large', owned: 2, sellable: 2 },
      ],
      allocation: { plan: { reserves: {}, goal: null }, snapshot_id: 1, issues: [], conflicts: false, rows: {}, protectable: [], unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false, listings_checked: { count: 0, of: 0 }, unchecked_why: null, own_sets: {},
        items: { yogwun: { owned: 8, protected: 0, estimated: 8, listed: 0, available: 8 } } },
      quantityStatus: true,
      deltas: new Map(),
    });
    expect([...container.querySelectorAll('.quantity-note')].map((note) => note.textContent?.trim())).toEqual(['/ sell 6', '/ sell 2']);
  });
});

// Missing is not zero: a value the snapshot or the allocation does not give
// is a dash with its reason, never a 0 a player would read as worthless.
describe('unknown values', () => {
  const columns = ['name', 'low_sell', 'top_buy', 'sell_score', 'potential_plat', 'raw_value'];
  const cell = (container: HTMLElement, key: string) => container.querySelector(`tbody td.col-${key}`)!;

  it('shows a missing ask and bid as a reasoned dash', () => {
    const { container } = render(ResultsTable, { results: [{ ...ROW, low_sell: 0, top_buy: 0 }], deltas: new Map(), visibleColumns: columns });
    expect(cell(container, 'low_sell').querySelector('[title="No sell orders in this snapshot"]')?.textContent).toContain('-');
    expect(cell(container, 'top_buy').querySelector('[title="No buy orders in this snapshot"]')?.textContent).toContain('-');
    expect(cell(container, 'low_sell').textContent).not.toMatch(/\b0\b/);
  });

  it('shows Priority, Stack value and Raw value as unknown when no allocation places the copies', () => {
    const { container } = render(ResultsTable, { results: [{ ...ROW, quantity_unknown: true }], deltas: new Map(), visibleColumns: columns });
    for (const key of ['sell_score', 'potential_plat', 'raw_value']) {
      expect(cell(container, key).querySelector('[title="Unknown until the copies you can sell are known"]'), key).not.toBeNull();
      expect(cell(container, key).textContent, key).not.toMatch(/\d/);
    }
  });

  // Nothing left to sell at a known 40p ask is a real 0; only a row with no
  // price at all is missing.
  it('keeps a real zero raw value apart from a missing price', () => {
    const { container, unmount } = render(ResultsTable, { results: [{ ...ROW, sellable: 0, low_sell: 40, low5_avg: 40, raw_value: 0 }], deltas: new Map(), visibleColumns: columns });
    expect(cell(container, 'raw_value').querySelector('.missing')).toBeNull();
    expect(cell(container, 'raw_value').textContent).toMatch(/\b0\b/);
    unmount();
    const none = render(ResultsTable, { results: [{ ...ROW, low_sell: 0, low5_avg: 0, avg_price: 0, raw_value: 0 }], deltas: new Map(), visibleColumns: columns });
    expect(cell(none.container, 'raw_value').querySelector('[title="No sell orders in this snapshot"]')).not.toBeNull();
  });

  it('gives a missing ducat value its reason', () => {
    const { container, unmount } = render(ResultsTable, { results: [{ ...ROW, ducats: null, plat_per_100d: null }], deltas: new Map(), visibleColumns: ['name', 'ducats', 'plat_per_100d'] });
    for (const key of ['ducats', 'plat_per_100d']) expect(cell(container, key).querySelector('[title="Baro Ki’Teer does not take this item for ducats"]'), key).not.toBeNull();
    unmount();
    // Ducats but no price: nothing to divide, which is not Baro refusing it.
    const priced = render(ResultsTable, { results: [{ ...ROW, ducats: 45, plat_per_100d: null }], deltas: new Map(), visibleColumns: ['name', 'ducats', 'plat_per_100d'] });
    expect(cell(priced.container, 'plat_per_100d').querySelector('[title="No sell orders in this snapshot"]')).not.toBeNull();
  });

  it('shows the values once the copies are known', () => {
    const { container } = render(ResultsTable, { results: [ROW], deltas: new Map(), visibleColumns: columns });
    expect(cell(container, 'low_sell').textContent).toContain('10');
    expect(cell(container, 'sell_score').textContent).toContain('20');
    expect(container.querySelector('tbody [title]')?.getAttribute('title') ?? '').not.toContain('Unknown');
  });
});
