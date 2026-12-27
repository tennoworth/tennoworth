// @ts-nocheck - vitest runs these as JS-style fixtures; full TS shapes here would be busy-work without catching real bugs.
import { describe, it, expect } from 'vitest';
import { PRESETS, presetFilterValues, presetStillMatches } from './presets.js';

// Stack value is the one value of a row. Avg (past sales) and Raw value (the
// cheapest asks) are for whoever adds them from the column menu.
it('shows Stack value and leaves Avg and Raw value to the column menu, in every preset', () => {
  for (const [name, preset] of Object.entries(PRESETS)) {
    if (!preset.columns) continue;
    expect(preset.columns, name).not.toContain('avg_price');
    expect(preset.columns, name).not.toContain('raw_value');
  }
  expect(PRESETS.default.columns).toContain('potential_plat');
});

describe('presetFilterValues', () => {
  it('mirrors the named preset, with activeTags as a fresh Set', () => {
    const v = presetFilterValues('sets');
    expect(v).toMatchObject({ minPrice: 0, hideAtLvl: 11, typeFilter: 'all' });
    expect(v.activeTags).toEqual(new Set(['set']));
  });

  it('returns an independent Set each call, not a shared reference', () => {
    const a = presetFilterValues('sets');
    const b = presetFilterValues('sets');
    a.activeTags.add('mutated');
    expect(b.activeTags.has('mutated')).toBe(false);
    expect(PRESETS.sets.activeTags).toEqual(['set']); // the source data is untouched
  });
});

describe('presetStillMatches', () => {
  it('is true right after applying the preset', () => {
    const v = presetFilterValues('default');
    expect(presetStillMatches('default', v)).toBe(true);
  });

  it('is false once any hand-set field diverges', () => {
    const v = presetFilterValues('default');
    expect(presetStillMatches('default', { ...v, minPrice: v.minPrice + 1 })).toBe(false);
    expect(presetStillMatches('default', { ...v, typeFilter: 'Mods' })).toBe(false);
    expect(presetStillMatches('default', { ...v, activeTags: new Set(['extra']) })).toBe(false);
  });
});
