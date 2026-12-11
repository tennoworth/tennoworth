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

  it('leaves a category it does not know to be shown as is', () => {
    expect(typeLabelKey('Railjack')).toBeNull();
    expect(typeLabelKey('toString')).toBeNull();
  });
});
