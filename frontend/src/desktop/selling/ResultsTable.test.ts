import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import { createRawSnippet, flushSync } from 'svelte';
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
  advice: 'hold', row_advice: { act: 'wait', basis: 'calendar', overruled: false }, patience: false, crowded: false, timing: 'neutral', medians_7d: [],
  median_90d: null, delta_90d_pct: null, tags: [], is_augment: false, vault_status: null,
};

function renderedFloor(columns: string[], withFacts = true): number {
  const { container, unmount } = render(ResultsTable, {
    results: [{ ...ROW, advice: withFacts ? 'hold' : null, row_advice: withFacts ? ROW.row_advice : null }],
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
    expect(renderedFloor(['name', 'owned', 'delta', 'advice'])).toBe(39.25);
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

it('restores the preset sort when the preset is pressed again and when its column arrives', async () => {
  const sorted = (container: HTMLElement) => container.querySelector('div.wrap.results thead th[aria-sort="descending"]')?.textContent?.trim();
  const wait = { act: 'wait', basis: 'price', overruled: false } as const;
  const columns = ['name', 'owned', 'advice', 'low_sell'];
  // Before the rows that fill Advice arrive, the column is absent and the
  // table sorts by the first column it can.
  const { container, getByRole, rerender } = render(ResultsTable, {
    results: [{ ...ROW, row_advice: null, advice: null }], deltas: new Map(), visibleColumns: columns, presetSort: { key: 'advice', dir: -1 },
  });
  expect(sorted(container)).toMatch(/^Own/);
  await rerender({ results: [{ ...ROW, row_advice: wait }] });
  expect(sorted(container)).toMatch(/^Advice/);
  // Pressing the preset again, after a header click, puts its order back.
  await getByRole('button', { name: /^Low ask/ }).click();
  expect(sorted(container)).toMatch(/^Low ask/);
  await rerender({ presetSort: { key: 'advice', dir: -1 } });
  expect(sorted(container)).toMatch(/^Advice/);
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

describe('an Avg that is the 90-day median', () => {
  it('is marked, named and explained when its own 48h volume is zero', () => {
    const { container } = render(ResultsTable, {
      results: [
        { ...ROW, slug: 'quiet', key: 'quiet', name: 'Quiet', avg_price: 40, volume_48h: 0 },
        { ...ROW, slug: 'busy', key: 'busy', name: 'Busy', avg_price: 30, volume_48h: 3 },
      ],
      deltas: new Map(),
      visibleColumns: ['name', 'avg_price', 'volume_48h'],
    });
    const avg = (name: string) => [...container.querySelectorAll('tbody tr')]
      .find((tr) => tr.textContent?.includes(name))!.querySelector('td.col-avg_price')!;
    expect(avg('Quiet').querySelector('.median-avg')?.textContent).toBe('40*, 90-day median: no trade in the last 48 hours');
    expect(avg('Busy').querySelector('.median-avg')).toBeNull();
    expect(avg('Busy').textContent?.trim()).toBe('30');
    expect(container.querySelector('.table-note')?.textContent).toBe('* 90-day median: no trade in the last 48 hours');
  });

  it('adds no footnote when no row on the page is marked, or Avg is not shown', () => {
    const quiet = { ...ROW, avg_price: 40, volume_48h: 0 };
    const busy = render(ResultsTable, { results: [ROW], deltas: new Map(), visibleColumns: ['name', 'avg_price'] });
    expect(busy.container.querySelector('.table-note')).toBeNull();
    busy.unmount();
    const hidden = render(ResultsTable, { results: [quiet], deltas: new Map(), visibleColumns: ['name', 'volume_48h'] });
    expect(hidden.container.querySelector('.table-note')).toBeNull();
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
    set: { parts: 'Barrel, Blueprint, Receiver', partsPrice: 42, gap: 21, setWins: true, setVol: 42 },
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

  // Ash Prime on 22 December: a part's price stops at 1.5 times what buyers
  // paid, which need not be whole platinum.
  it('prices the parts in whole platinum', () => {
    const { getByText } = render(ResultsTable, { results: [{ ...setRow, set: { ...setRow.set!, partsPrice: 38.65 } }], deltas: new Map(), visibleColumns: ['name', 'low_sell'] });
    expect(getByText('parts 39')).toBeTruthy();
  });

  it('reads parts when the set loses, with the reason in its tooltip', () => {
    const losing = { ...setRow, sellable: 0, set: { ...setRow.set!, gap: -12, setWins: false } };
    const { getByText } = render(ResultsTable, { results: [losing], deltas: new Map(), visibleColumns: ['name', 'advice'] });
    const tag = getByText('parts');
    expect(tag.classList.contains('set-wins')).toBe(false);
    expect(getByText('+12p')).toBeTruthy();
    expect(tag.getAttribute('title')).toBe('Its parts would sell for 12p more than the set: sell the parts.');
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

  // The spare is held by the player's own number, not by a loadout.
  it.each([
    [{ keep_ranked: true }, 1, 2, 'sell 1, 1 in use · keep 1'],
    [{ keep_ranked: true }, 0, 1, 'sell 2, keep 1'],
    [{ keep_ranked: true }, 1, 1, 'sell 2, 1 in use'],
    [{}, 1, 1, 'sell 2, 1 in use'],
  ])('tells ranked spares the player keeps from copies in use: %o, %i in use, %i held', (ranked, in_use, held, label) => {
    const { container } = render(ResultsTable, {
      results: [{ ...ROW, key: 'arcane_energize||5', slug: 'arcane_energize', name: 'Arcane Energize', advice: null, rank: 5, in_use, owned: 3, sellable: 3 - held }],
      allocation: { plan: { reserves: {}, goal: null }, ...ranked, snapshot_id: 1, issues: [], conflicts: false, rows: {}, protectable: [], unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false, listings_checked: { count: 0, of: 0 }, unchecked_why: null, own_sets: {},
        items: {}, ranked: { arcane_energize: { 5: { owned: 3, protected: held, estimated: 3 - held, listed: 0, available: 3 - held } } } },
      quantityStatus: true,
      deltas: new Map(),
    });
    expect(container.querySelector('.quantity-note')!.getAttribute('aria-label')).toBe(label);
  });
});

describe('Top picks', () => {
  const pick = (slug: string, medians: number[]): SellRow => ({ ...ROW, slug, name: slug.toUpperCase(), medians_7d: medians, median_90d: 12, delta_90d_pct: -16 });

  it('draw the Trend sparkline of the table below, hiding it before Vol 48h', () => {
    const { container } = render(ResultsTable, {
      results: [ROW], deltas: new Map(), visibleColumns: ['name'],
      picks: [pick('a', [14, 13, 12, 11, 10]), pick('b', [])],
    });
    const table = container.querySelector('table.picks-table')!;
    const heads = [...table.querySelectorAll('thead th')];
    const trend = heads.find((th) => th.textContent === 'Trend')!;
    const vol = heads.find((th) => th.textContent === 'Vol 48h')!;
    expect(heads.indexOf(trend)).toBe(heads.findIndex((th) => th.textContent === 'Low ask') + 1);
    expect(trend.getAttribute('data-drop')).toBe('1');
    expect(vol.getAttribute('data-drop')).toBe('2');
    const cells = [...table.querySelectorAll('tbody td.col-medians_7d')];
    expect(cells).toHaveLength(2);
    expect(cells[0].querySelector('svg')).not.toBeNull();
    expect(cells[1].querySelector('svg')).toBeNull();
    // Starts-with rather than equality: a dash may carry a visually hidden reason after it.
    expect(cells[1].textContent!.trim()).toMatch(/^-/);
  });

  it('keep the loading placeholder and the trade-cut row in step with the real table', () => {
    const shape = (table: Element) => ({
      widths: [...table.querySelectorAll('colgroup col')].map((c) => (c as HTMLElement).style.width),
      drops: [...table.querySelectorAll('thead th')].map((th) => th.getAttribute('data-drop')),
    });
    const pending = render(ResultsTable, { results: [ROW], deltas: new Map(), visibleColumns: ['name'], picksPending: true });
    const skeleton = shape(pending.container.querySelector('table.picks-table.pending')!);
    pending.unmount();

    const cutRow = createRawSnippet(() => ({ render: () => '<span>after reset</span>' }));
    const { container } = render(ResultsTable, {
      results: [ROW], deltas: new Map(), visibleColumns: ['name'],
      picks: [pick('a', [14, 13, 12]), pick('b', [12, 11, 10])], picksCut: 1, picksCutRow: cutRow,
    });
    const table = container.querySelector('table.picks-table:not(.pending)')!;
    expect(shape(table)).toEqual(skeleton);
    expect(Number(table.querySelector('tr.pick-cut td')!.getAttribute('colspan'))).toBe(table.querySelectorAll('thead th').length);
  });
});

describe('one answer per row', () => {
  // Native decides each row's answer (sell_filter::row_advice); the table
  // words it. A second row with an answer keeps the column on screen.
  const sell = { act: 'sell_now', basis: 'price', overruled: false } as const;
  const advice = (over: Partial<SellRow>) => {
    const { container, unmount } = render(ResultsTable, {
      results: [{ ...ROW, advice: null, advice_reasons: [], row_advice: null, ...over }, { ...ROW, slug: 'other', key: 'other', sell_score: 0, row_advice: sell }],
      deltas: new Map(),
      visibleColumns: ['name', 'low_sell', 'advice'],
    });
    const row = container.querySelector('tbody tr')!;
    const cell = row.querySelector('td.col-advice')!;
    const out = {
      verdict: cell.querySelector('.verdict')?.textContent ?? null,
      lines: [...cell.querySelectorAll('.why')].map((line) => line.textContent),
      title: cell.querySelector('.advice')?.getAttribute('title') ?? null,
      text: cell.textContent?.trim(),
      nameTags: [...row.querySelectorAll('td.col-name .tag')].map((tag) => tag.textContent),
    };
    unmount();
    return out;
  };
  const released = ['released 9 d ago - new-prime prices decay toward a floor over the first weeks', '30 d move -4%'];
  const calendar = (act: 'sell_now' | 'wait' | null, overruled = false) => ({ act, basis: 'calendar', overruled }) as const;

  it('words the calendar cause from its numbers and keeps the detail in the tooltip', () => {
    const a = advice({ row_advice: calendar('sell_now'), advice_cause: { kind: 'released', days: 9 }, advice_reasons: released });
    expect(a.verdict).toBe('Sell now');
    expect(a.lines).toEqual(['released 9 d ago']);
    expect(a.title).toBe(released.join(' · '));
    const wait = advice({ row_advice: calendar('wait'), advice_cause: { kind: 'vault_soon', date: '2026-09-01', days: 12 }, advice_reasons: ['vault expected ~2026-09-01 (12 d) - prices typically climb'] });
    expect(wait).toMatchObject({ verdict: 'Wait', lines: ['vaults in ~12 d'] });
    // A cause the page has no words for keeps the advisor's English cause.
    expect(advice({ row_advice: calendar('wait'), advice_reasons: ['vaulted 21 d ago - the post-vault ramp typically runs for months'] }).lines).toEqual(['vaulted 21 d ago']);
  });

  it('gives the price position its reason when the price answers', () => {
    expect(advice({ row_advice: sell })).toMatchObject({ verdict: 'Sell now', lines: ['near 90-day high'] });
    expect(advice({ row_advice: { act: 'wait', basis: 'price', overruled: false } })).toMatchObject({ verdict: 'Wait', lines: ['dip near 90-day low'] });
  });

  it('says the price alone would sell now when the calendar overrules it', () => {
    const wait = advice({ row_advice: calendar('wait', true), advice_cause: { kind: 'post_vault', days: 21 }, advice_reasons: ['vaulted 21 d ago'] });
    expect(wait.verdict).toBe('Wait');
    expect(wait.lines).toEqual(['vaulted 21 d ago', 'price alone: sell now']);
    expect(advice({ row_advice: calendar('sell_now'), advice_cause: { kind: 'released', days: 9 }, advice_reasons: released }).lines).toEqual(['released 9 d ago']);
  });

  it('gives a falling price and a holding reprint a reason but no verdict', () => {
    const falling = advice({ row_advice: { act: null, basis: 'price', overruled: false } });
    expect(falling.verdict).toBeNull();
    expect(falling.lines).toEqual(['falling on heavy selling']);
    expect(falling.title).toMatch(/fewer than half/);
    const reprint = advice({ row_advice: calendar(null), advice_cause: { kind: 'reprint', until: '2026-09-01' }, advice_reasons: ['Prime Resurgence is reprinting it until 2026-09-01', 'price holding so far (-2% / 30 d)'] });
    expect(reprint.verdict).toBeNull();
    expect(reprint.lines).toEqual(['Resurgence until Sep 1']);
    expect(reprint.title).toMatch(/^Prime Resurgence is reprinting it/);
  });

  it('leaves the cell empty when the row has no answer', () => {
    expect(advice({ advice: 'neutral', advice_reasons: ['not vaulted'], timing: 'neutral' }).text).toBe('');
  });

  it('shows a set row its answer beside the name, since its Advice cell holds set or parts', () => {
    const a = advice({ row_advice: { act: 'wait', basis: 'price', overruled: false }, set: { parts: 'Barrel, Blueprint', partsPrice: 42, gap: 21, setWins: true, setVol: 42 } });
    expect(a.text).toMatch(/^set/i);
    expect(a.nameTags.map((tag) => tag?.replace(/:.*/, ''))).toEqual(['Wait', 'set']);
  });

  it('keeps only facts beside the name', () => {
    const a = advice({ row_advice: sell, timing: 'peak', volume_48h: 4, crowded: false });
    expect(a.nameTags).toEqual(['slow to sell']);
  });

  it('says a row is slow to sell once: under its sales, or beside the name where that column is not shown', () => {
    const rows = [{ ...ROW, slug: 'slow', key: 'slow', volume_48h: 4 }, { ...ROW, slug: 'busy', key: 'busy', volume_48h: 5 }, { ...ROW, slug: 'none', key: 'none', volume_48h: 0 }];
    const read = (visibleColumns: string[]) => {
      const { container, unmount } = render(ResultsTable, { results: rows, deltas: new Map(), visibleColumns });
      const out = [...container.querySelectorAll('tbody tr')].map((tr) => ({
        name: tr.querySelector('td.col-name')!.textContent!.includes('slow to sell'),
        volume: tr.querySelector('td.col-volume_48h')?.textContent?.replace(/\s+/g, ' ').trim(),
        why: tr.querySelector('.slow')?.getAttribute('title'),
      }));
      unmount();
      return out;
    };
    const why = ['4 sales in 48 hours. Expect to wait for a buyer, and treat the price as a guess.', undefined, 'No sales in 48 hours. Expect to wait for a buyer, and treat the price as a guess.'];
    expect(read(['name', 'volume_48h'])).toEqual([
      { name: false, volume: '4 slow to sell', why: why[0] }, { name: false, volume: '5', why: undefined }, { name: false, volume: '0 slow to sell', why: why[2] }]);
    expect(read(['name', 'low_sell'])).toEqual([
      { name: true, volume: undefined, why: why[0] }, { name: false, volume: undefined, why: undefined }, { name: true, volume: undefined, why: why[2] }]);
  });

  it('explains the label and the Played words in the column guide with one set of words and limits', async () => {
    const { getByRole, container } = render(ResultsTable, { results: [ROW], deltas: new Map(), visibleColumns: ['name', 'sell_score', 'volume_48h', 'usage'] });
    HTMLDialogElement.prototype.showModal ??= () => {};
    await fireEvent.click(getByRole('button', { name: 'Column guide' }));
    const guide = container.ownerDocument.body.textContent!;
    expect(guide).toContain('Items below 3 trades / 48 h keep their priority but stay out of Top Picks.');
    expect(guide).toContain('Under 5, the item is slow to sell');
    expect(guide).toMatch(/“niche” sells though few players used it that year, and “slow” has under 5 sales in 48 hours/);
    expect(guide).not.toMatch(/slow seller|thin/i);
  });

  it('filters by the label, and leaves crowded its own chip and tag', async () => {
    const { container, getByRole } = render(ResultsTable, {
      results: [{ ...ROW, slug: 'slow', key: 'slow', name: 'Slow', volume_48h: 3 }, { ...ROW, slug: 'many', key: 'many', name: 'Many', volume_48h: 90, crowded: true }],
      deltas: new Map(), visibleColumns: ['name', 'volume_48h'],
    });
    expect(getByRole('button', { name: /^crowded 1/ })).toBeTruthy();
    expect(container.querySelector('tbody .tag.crowded')?.textContent).toBe('crowded');
    await fireEvent.click(getByRole('button', { name: /^slow to sell 1/ }));
    expect([...container.querySelectorAll('tbody td.col-name a')].map((a) => a.textContent)).toEqual(['Slow']);
  });

  it('moves the answer beside the name where the Advice column is not shown, in a tag slot of its own', () => {
    const facts = { vault_status: 'vaulted', is_augment: true, set: undefined } as const;
    const { container } = render(ResultsTable, {
      results: [
        { ...ROW, row_advice: { act: 'wait', basis: 'price', overruled: false }, ...facts },
        { ...ROW, slug: 'b', key: 'b', row_advice: { act: null, basis: 'price', overruled: false } },
        { ...ROW, slug: 'c', key: 'c', row_advice: calendar(null), advice_cause: { kind: 'reprint', until: '2026-09-01' } },
        { ...ROW, slug: 'd', key: 'd', row_advice: null, ...facts },
      ],
      deltas: new Map(),
      visibleColumns: ['name', 'low_sell'],
    });
    const tags = [...container.querySelectorAll('tbody td.col-name')].map((cell) => [...cell.querySelectorAll('.tag')].map((tag) => tag.firstChild?.textContent));
    // Two slots: the verdict and one fact, the rest behind "+1".
    expect(tags).toEqual([['Wait', 'vaulted', '+1'], ['falling'], ['reprint'], ['vaulted', 'aug']]);
  });

  // Every answer the cell can give, the calendar's and the price's, beside a
  // price position that says otherwise: the filter follows the cell.
  const answers: Partial<SellRow>[] = [
    { slug: 'cal-sell', timing: 'drop', row_advice: { act: 'sell_now', basis: 'calendar', overruled: false } },
    { slug: 'high', timing: 'peak', row_advice: { act: 'sell_now', basis: 'price', overruled: false } },
    { slug: 'cal-wait', timing: 'neutral', row_advice: { act: 'wait', basis: 'calendar', overruled: true } },
    { slug: 'dip', timing: 'hold', row_advice: { act: 'wait', basis: 'price', overruled: false } },
    { slug: 'fall', timing: 'drop', row_advice: { act: null, basis: 'price', overruled: false } },
    { slug: 'again', timing: 'neutral', row_advice: { act: null, basis: 'calendar', overruled: false }, advice_cause: { kind: 'reprint', until: '2026-09-01' } },
    { slug: 'quiet', timing: 'neutral', row_advice: null },
  ];
  const listed = (rows: Partial<SellRow>[]) => rows.map((r) => ({ ...ROW, vault_status: null, ...r, key: r.slug!, name: r.slug! }));
  const names = (container: HTMLElement) => [...container.querySelectorAll('tbody td.col-name a')].map((a) => a.textContent);
  async function pick(getByRole: (role: string, options: { name: string | RegExp }) => HTMLElement, option: RegExp) {
    await fireEvent.click(getByRole('combobox', { name: 'Advice' }));
    await fireEvent.click(getByRole('option', { name: option }));
  }

  it('filters by the answer each row shows, for every answer', async () => {
    const { container, getByRole, queryByRole } = render(ResultsTable, { results: listed(answers), deltas: new Map(), visibleColumns: ['name', 'advice'] });
    for (const [option, kept, shows] of [
      [/^Sell now · 2$/, ['cal-sell', 'high'], 'Sell now'], [/^Wait · 2$/, ['cal-wait', 'dip'], 'Wait'],
      [/^falling · 1$/, ['fall'], 'falling on heavy selling'], [/^reprint · 1$/, ['again'], 'Resurgence until Sep 1'],
    ] as const) {
      await pick(getByRole, option);
      expect(names(container)).toEqual(kept);
      for (const cell of container.querySelectorAll('tbody td.col-advice')) expect(cell.textContent).toContain(shows);
    }
    await pick(getByRole, /^Any$/);
    expect(names(container)).toHaveLength(answers.length);
    for (const old of [/^near high/, /^dip/, /^falling/]) expect(queryByRole('button', { name: old })).toBeNull();
  });

  // Each count is what picking it would leave, so nothing offered is empty.
  it('counts answers over the rows the chips and the name search leave, and chips over the rows the answer leaves', async () => {
    vi.useFakeTimers();
    try {
      const rows = listed([
        { slug: 'vault-wait', row_advice: calendar('wait'), vault_status: 'vaulted' },
        { slug: 'vault-wait-2', row_advice: calendar('wait'), vault_status: 'vaulted', is_augment: true },
        { slug: 'plain-sell', row_advice: calendar('sell_now') },
        { slug: 'aug-sell', row_advice: calendar('sell_now'), is_augment: true },
      ]);
      const { container, getByRole, getAllByRole, queryByRole } = render(ResultsTable, { results: rows, deltas: new Map(), visibleColumns: ['name', 'advice'] });
      const offered = async () => {
        await fireEvent.click(getByRole('combobox', { name: 'Advice' }));
        const out = getAllByRole('option').map((o) => o.getAttribute('data-value') === 'any' ? 'Any' : o.textContent!.trim());
        await fireEvent.keyDown(getByRole('combobox', { name: 'Advice' }), { key: 'Escape' });
        return out;
      };
      const chips = () => [...container.querySelectorAll('.pill-chip')].map((c) => c.textContent!.trim());
      const search = async (text: string) => {
        await fireEvent.input(getByRole('textbox'), { target: { value: text } });
        await vi.advanceTimersByTimeAsync(200);
      };
      expect(await offered()).toEqual(['Any', 'Sell now · 2', 'Wait · 2']);
      expect(chips()).toEqual(['vaulted 2', 'aug 2']);

      await fireEvent.click(getByRole('button', { name: /^vaulted/ }));
      expect(await offered()).toEqual(['Any', 'Wait · 2']);
      // Chips widen each other, so one being on takes nothing from the next.
      expect(chips()).toEqual(['vaulted 2', 'aug 2']);
      await fireEvent.click(getByRole('button', { name: /^vaulted/ }));

      await pick(getByRole, /^Sell now/);
      expect(chips()).toEqual(['aug 1']);
      expect(await offered()).toEqual(['Any', 'Sell now · 2', 'Wait · 2']);
      await search('plain');
      expect(chips()).toEqual([]);
      expect(await offered()).toEqual(['Any', 'Sell now · 1']);
      await pick(getByRole, /^Any$/);
      await search('vault');
      expect(await offered()).toEqual(['Any', 'Wait · 2']);
      expect(chips()).toEqual(['vaulted 2', 'aug 1']);
      // The control stays while a search leaves no answer, so it cannot jump.
      await search('nothing');
      expect(queryByRole('combobox', { name: 'Advice' })).not.toBeNull();
    } finally { vi.useRealTimers(); }
  });

  // A chip another filter left with no rows goes away once it is off.
  it('keeps keyboard focus beside a chip that disappears when it is switched off', async () => {
    const rows = listed([
      { slug: 'vault-wait', row_advice: calendar('wait'), vault_status: 'vaulted' },
      { slug: 'aug-sell', row_advice: calendar('sell_now'), is_augment: true },
      { slug: 'aug-crowded', row_advice: calendar('sell_now'), is_augment: true, crowded: true },
    ]);
    const { getByRole, queryByRole } = render(ResultsTable, { results: rows, deltas: new Map(), visibleColumns: ['name', 'advice'] });
    const chip = (name: RegExp) => getByRole('button', { name });
    const press = async (el: HTMLElement) => { el.focus(); await fireEvent.click(el); await new Promise((done) => requestAnimationFrame(done)); };
    await press(chip(/^vaulted/));
    await press(chip(/^aug/));
    await pick(getByRole, /^Sell now/);
    await press(chip(/^vaulted 0/));
    expect(queryByRole('button', { name: /^vaulted/ })).toBeNull();
    expect(document.activeElement).toBe(chip(/^aug/));
    // A chip that stays keeps its focus.
    await press(chip(/^aug/));
    expect(document.activeElement).toBe(chip(/^aug/));
  });

  it('hands focus to the Advice list when no chip is left', async () => {
    const rows = listed([{ slug: 'a', row_advice: calendar('wait'), is_augment: true }, { slug: 'b', row_advice: calendar('sell_now'), is_augment: true }, { slug: 'c', row_advice: calendar('sell_now') }]);
    const { getByRole, rerender } = render(ResultsTable, { results: rows, deltas: new Map(), visibleColumns: ['name', 'advice'] });
    const aug = () => getByRole('button', { name: /^aug/ });
    await fireEvent.click(aug());
    await rerender({ results: rows.slice(2) });
    aug().focus();
    await fireEvent.click(aug());
    await new Promise((done) => requestAnimationFrame(done));
    expect(document.activeElement).toBe(getByRole('combobox', { name: 'Advice' }));
  });

  it('gives a part whose copies all go into a set no answer, in the filter and beside its name', async () => {
    const used = { slug: 'used', row_advice: calendar('sell_now'), in_sets: 2, sellable: 0 };
    const rows = listed([used, { ...used, slug: 'spare', sellable: 1 }]);
    const { container, getByRole, unmount } = render(ResultsTable, { results: rows, deltas: new Map(), visibleColumns: ['name', 'advice'] });
    expect(container.querySelector('tbody td.col-advice')!.textContent).toContain('in set');
    await pick(getByRole, /^Sell now · 1$/);
    expect(names(container)).toEqual(['spare']);
    unmount();
    const hidden = render(ResultsTable, { results: rows, deltas: new Map(), visibleColumns: ['name', 'low_sell'] });
    expect([...hidden.container.querySelectorAll('tbody td.col-name')].map((c) => c.textContent!.includes('Sell now'))).toEqual([false, true]);
  });

  it('explains falling and reprint in the list, where they are picked', async () => {
    const { getByRole } = render(ResultsTable, { results: listed(answers), deltas: new Map(), visibleColumns: ['name', 'advice'] });
    await fireEvent.click(getByRole('combobox', { name: 'Advice' }));
    const about = (name: RegExp) => document.getElementById(getByRole('option', { name }).getAttribute('aria-describedby') ?? '')?.textContent;
    expect(about(/^falling · 1$/)).toBe('Near its low on heavy selling, so waiting may not pay');
    expect(about(/^reprint · 1$/)).toBe('Back in Prime Resurgence, so more copies are coming');
    expect(about(/^Wait/)).toBeUndefined();
  });

  it('narrows the tag chips instead of widening them, and clears with them', async () => {
    const rows = listed([{ ...answers[0], vault_status: 'vaulted' }, answers[1]!, { ...answers[2], vault_status: 'vaulted' }]);
    const onfiltered = vi.fn();
    const { container, getByRole, rerender } = render(ResultsTable, { results: rows, deltas: new Map(), visibleColumns: ['name', 'advice'], onfiltered });
    await fireEvent.click(getByRole('button', { name: /^vaulted/ }));
    await pick(getByRole, /^Sell now/);
    expect(names(container)).toEqual(['cal-sell']);
    expect(onfiltered).toHaveBeenLastCalledWith([expect.objectContaining({ slug: 'cal-sell' })], true);
    // Only a rescan can leave the pair with no row; one button drops both.
    await rerender({ results: rows.slice(1) });
    expect(names(container)).toEqual([]);
    await fireEvent.click(getByRole('button', { name: 'Clear filters' }));
    expect(names(container)).toHaveLength(2);
    expect(getByRole('button', { name: /^vaulted/ }).getAttribute('aria-pressed')).toBe('false');
    expect(getByRole('combobox', { name: 'Advice' }).textContent).toContain('Any');
    expect(onfiltered).toHaveBeenLastCalledWith(expect.anything(), false);
  });

  it('keeps saying what it hides when a rescan leaves no row with that answer', async () => {
    const { container, getByRole, rerender } = render(ResultsTable, { results: listed(answers), deltas: new Map(), visibleColumns: ['name', 'advice'] });
    await pick(getByRole, /^reprint/);
    await rerender({ results: listed(answers.slice(0, 2)) });
    expect(names(container)).toEqual([]);
    expect(getByRole('combobox', { name: 'Advice' }).textContent).toContain('reprint · 0');
    await fireEvent.click(getByRole('button', { name: 'Clear filters' }));
    expect(names(container)).toHaveLength(2);
    expect(getByRole('combobox', { name: 'Advice' }).textContent).toContain('Any');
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

  // Stack value is copies at the clearing price, so with no price at all it
  // is missing, and with nothing to sell it is a real 0.
  it('keeps a real zero stack value apart from an item with no price', () => {
    const { container, unmount } = render(ResultsTable, { results: [{ ...ROW, sellable: 0, potential_plat: 0 }], deltas: new Map(), visibleColumns: columns });
    expect(cell(container, 'potential_plat').querySelector('.missing')).toBeNull();
    expect(cell(container, 'potential_plat').textContent).toMatch(/\b0\b/);
    unmount();
    const none = render(ResultsTable, { results: [{ ...ROW, low_sell: 0, low5_avg: 0, avg_price: 0, clearing_price: 1, potential_plat: 0 }], deltas: new Map(), visibleColumns: columns });
    expect(cell(none.container, 'potential_plat').querySelector('.missing')).not.toBeNull();
  });

  // The price each copy is valued at shows only where it is not the Low ask
  // beside it, so the row explains itself.
  it('shows the price a stack is valued at when it is not the low ask', () => {
    const at = (row: Partial<SellRow>) => {
      const { container, unmount } = render(ResultsTable, { results: [{ ...ROW, ...row }], deltas: new Map(), visibleColumns: columns });
      const text = cell(container, 'potential_plat').querySelector('.ask-avg')?.textContent ?? null;
      unmount();
      return text;
    };
    expect(at({ low_sell: 1, clearing_price: 38, potential_plat: 76 })).toBe('@38');
    expect(at({ low_sell: 10, clearing_price: 10, potential_plat: 20 })).toBeNull();
    expect(at({ low_sell: 1, clearing_price: 38, sellable: 0, potential_plat: 0 })).toBeNull();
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

describe('a part of a set that sells better whole', () => {
  const part = { ...ROW, name: 'Akjagara Prime Link', owned: 2, sellable: 2, ducats: 45, plat_per_100d: 11, breaks_set: 2 };
  const table = (row: SellRow, onlistpart?: (row: SellRow) => void) => render(ResultsTable, { props: { results: [row], visibleColumns: ['name', 'ducats'], onlistpart } });
  it('says so under the name, is no ducat deal, and lists on its own', async () => {
    const onlistpart = vi.fn();
    const view = table(part, onlistpart);
    expect(view.getByText(/2 belong to a set that sells better whole/)).toBeTruthy();
    expect(view.queryByText('deal')).toBeNull();
    await fireEvent.click(view.getByRole('button', { name: 'List Akjagara Prime Link on WFM' }));
    expect(onlistpart).toHaveBeenCalledWith(expect.objectContaining({ name: 'Akjagara Prime Link' }));
  });
  it('keeps the deal while a copy is spare, which the picks and the batch list', () => {
    const view = table({ ...part, owned: 3, sellable: 3 }, vi.fn());
    expect(view.getByText('deal')).toBeTruthy();
    expect(view.getByText(/2 belong to a set that sells better whole/)).toBeTruthy();
    expect(view.queryByRole('button', { name: 'List Akjagara Prime Link on WFM' })).toBeNull();
  });
});
