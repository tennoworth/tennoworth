import { describe, expect, it, vi } from 'vitest';
import type { SettingKey, SettingsStore } from '../../contracts/state-store';
import type { Market, OwnedRecord } from '../../contracts/data';
import type { ScoredInventoryFact, Verdict } from '../../contracts/generated/domain';
import { answerOf } from './advice';
import { FilterController, parseColumnChoice } from './filters.svelte';
import { presetFilterValues, PRESETS } from '../../domain/presets';
import { computeResults } from '../../domain/filter-engine';
import { settleFailedStart } from '../../domain/failed-start';

function memory(rows: Partial<Record<SettingKey, string>>): SettingsStore & { rows: Partial<Record<SettingKey, string>> } {
  return { rows, mode: 'tauri', hydrate: async () => {}, getSetting: (key) => rows[key] ?? null, setSetting: async (key, value) => { rows[key] = value; } };
}
const open = (store: SettingsStore) => new FilterController(store, 0);

describe('the page the app opens on', () => {
  it('is the stored one unless the last start failed on it', () => {
    expect(open(memory({ view: 'meta' }))).toMatchObject({ view: 'meta', skippedView: null });
    expect(open(memory({ view: 'meta', 'failed-start': '' }))).toMatchObject({ view: 'meta', skippedView: null });
    // The mark is for another page, so this one never failed.
    expect(open(memory({ view: 'baro', 'failed-start': 'meta' }))).toMatchObject({ view: 'baro', skippedView: null });
    expect(open(memory({ view: 'meta', 'failed-start': 'meta' }))).toMatchObject({ view: 'sell', skippedView: 'meta' });
    // A page this version does not have opens Sell anyway, so nothing was skipped.
    expect(open(memory({ view: 'future', 'failed-start': 'future' }))).toMatchObject({ view: 'sell', skippedView: null });
  });

  it('is replaced once a start on Sell worked, and skipped only that once', async () => {
    const store = memory({ view: 'meta', 'failed-start': 'meta' });
    await settleFailedStart(store);
    expect(store.rows).toEqual({ view: 'sell', 'failed-start': '' });
    expect(open(store).skippedView).toBeNull();
  });

  it('is left alone after a start that did not skip it', async () => {
    const normal = memory({ view: 'meta' });
    await settleFailedStart(normal);
    expect(normal.rows).toEqual({ view: 'meta' });
    const other = memory({ view: 'baro', 'failed-start': 'meta' });
    await settleFailedStart(other);
    expect(other.rows).toEqual({ view: 'baro', 'failed-start': '' });
  });

  it('survives a store that refuses the write', async () => {
    const store = { ...memory({ view: 'meta', 'failed-start': 'meta' }), setSetting: async () => { throw new Error('disk full'); } };
    await expect(settleFailedStart(store)).resolves.toBeUndefined();
  });
});

describe('parseColumnChoice', () => {
  it('reads per-preset column lists', () => {
    expect(parseColumnChoice('{"default":["name","owned"],"custom":["name","ducats"]}'))
      .toEqual({ default: ['name', 'owned'], custom: ['name', 'ducats'] });
  });

  it('falls back to the presets for a missing, malformed or wrong-shaped value', () => {
    for (const raw of [null, '', 'not json', '[]', '"default"', 'null']) expect(parseColumnChoice(raw)).toEqual({});
  });

  it('drops entries that are not non-empty string lists and keeps the rest', () => {
    expect(parseColumnChoice('{"a":[],"b":"name","c":[1,2],"d":["name"]}')).toEqual({ d: ['name'] });
  });
});

describe('the Sell / Wait preset beside the Advice filter', () => {
  const store = (saved: Record<string, string>) => ({ getSetting: (key: string) => saved[key] ?? null, setSetting: vi.fn(async () => {}) }) as unknown as SettingsStore;

  it('opens with its own rows and the columns the player saved for it', () => {
    const filters = new FilterController(store({ 'sell-columns': '{"holdsell":["name","advice","owned"]}' }), 0);
    filters.applyPreset('holdsell');
    expect(filters.columnChoice[filters.columnKey]).toEqual(['name', 'advice', 'owned']);
    expect(PRESETS[filters.activePreset!].adviceOnly).toBe(true);
  });

  it('keeps only rows the Advice filter can pick', () => {
    const { activeTags, ...values } = presetFilterValues('holdsell');
    const slugs = ['sell', 'wait', 'again', 'quiet', 'other'];
    const timing: Record<string, 'peak' | 'neutral'> = { other: 'peak' };
    const owned = new Map(slugs.map((slug) => [slug, { count: 1, name: slug, type: 'Prime', slug, subtype: null, kept_lvl: null, leveled: 0 }])) as unknown as Map<string, OwnedRecord>;
    const market = { items: Object.fromEntries(slugs.map((slug) => [slug, { avg: 50, low_sell: 45, top_buy: 40, vol: 10, ratio: 1 }])) } as unknown as Market;
    const facts = new Map(slugs.map((key) => [key, { key, sellable: 1, clearing_price: 45, sell_score: 10, patience: false, ducats: null, plat_per_100d: null, potential_plat: 45, raw_value: 45, medians_7d: [], median_90d: null, delta_90d_pct: null, timing: timing[key] ?? 'neutral', demand: { usage: null, inherited: false, liquidity: 'unknown', band: null } }])) as unknown as Map<string, ScoredInventoryFact>;
    const advice = new Map([
      ['sell', { advice: 'sell_now', reasons: [] }], ['wait', { advice: 'hold', reasons: [] }], ['quiet', { advice: 'neutral', reasons: [] }],
      ['again', { advice: 'neutral', reasons: [], cause: { kind: 'reprint', until: '2027-01-01' } }],
    ]) as unknown as Map<string, Verdict>;
    const rows = computeResults(owned, market, { ...values, activeTags, minOwned: 1, vaultOnly: false, ducatsOnly: false, minVol: 0, minMedian: 0, typesAny: [], sparesOnly: false, adviceOnly: true }, facts, advice);
    expect(Object.fromEntries(rows.map((r) => [r.slug, answerOf(r)]))).toEqual({ sell: 'sell', wait: 'wait', again: 'reprint' });
  });
});
