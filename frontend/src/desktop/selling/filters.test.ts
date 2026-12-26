import { describe, expect, it, vi } from 'vitest';
import type { SettingsStore } from '../../contracts/state-store';
import type { Market, OwnedRecord } from '../../contracts/data';
import type { ScoredInventoryFact, Verdict } from '../../contracts/generated/domain';
import { answerOf } from './advice';
import { FilterController, parseColumnChoice } from './filters.svelte';
import { presetFilterValues, PRESETS } from '../../domain/presets';
import { computeResults } from '../../domain/filter-engine';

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
    const filters = new FilterController(store({ 'sell-columns': '{"holdsell":["name","advice","owned"]}' }), 0, async (n) => n);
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
