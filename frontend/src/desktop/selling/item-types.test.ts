import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { TRADEABLE_CATEGORIES } from '../../contracts/generated/web';
import { EN } from '../../i18n/en';
import { CATALOG_CATEGORIES, typeLabelKey } from './item-types';

describe('item type names', () => {
  it('names every inventory and catalog category a row can carry', () => {
    for (const type of [...TRADEABLE_CATEGORIES, ...CATALOG_CATEGORIES]) {
      const key = typeLabelKey(type);
      expect(key, type).not.toBeNull();
      expect(Object.hasOwn(EN, key!), `${type} -> ${key}`).toBe(true);
    }
  });

  // The committed snapshot pair is refreshed at release preparation, so a
  // category warframestat starts giving tradeable items fails here before a
  // desktop ship instead of reaching players as raw English.
  it('names every category the committed market data gives a tradeable item', () => {
    const market = JSON.parse(readFileSync('public/market.json', 'utf8')) as {
      catalog: Record<string, string>; path_to_info: Record<string, { category?: string | null }>;
    };
    const catalog = JSON.parse(readFileSync('public/wfstat-catalog.json', 'utf8')) as [string, { name: string; category?: string }][];
    // Enemy matches are avatar paths that share a name with a market item; an
    // inventory never holds them.
    const notInventory = new Set(['Enemy']);
    const categories = new Set<string>();
    for (const info of Object.values(market.path_to_info)) if (info.category) categories.add(info.category);
    for (const [, item] of catalog) {
      if (item.category && Object.hasOwn(market.catalog, item.name.toLowerCase())) categories.add(item.category);
    }
    const unnamed = [...categories].filter((c) => !notInventory.has(c) && typeLabelKey(c) === null);
    expect(categories.size).toBeGreaterThan(10);
    expect(unnamed).toEqual([]);
  });

  it('offers one Misc: the MiscItems section reads as Misc', () => {
    expect(typeLabelKey('MiscItems')).toBe(typeLabelKey('Misc'));
  });

  it('leaves a category it does not know to be shown as is', () => {
    expect(typeLabelKey('Railjack')).toBeNull();
    expect(typeLabelKey('toString')).toBeNull();
  });
});
