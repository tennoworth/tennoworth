import { describe, expect, it } from 'vitest';
import type { SettingKey, SettingsStore } from '../../contracts/state-store';
import { FilterController, parseColumnChoice } from './filters.svelte';
import { settleFailedStart } from '../../domain/failed-start';

function memory(rows: Partial<Record<SettingKey, string>>): SettingsStore & { rows: Partial<Record<SettingKey, string>> } {
  return { rows, mode: 'tauri', hydrate: async () => {}, getSetting: (key) => rows[key] ?? null, setSetting: async (key, value) => { rows[key] = value; } };
}
const open = (store: SettingsStore) => new FilterController(store, 0, async (count) => count);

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
