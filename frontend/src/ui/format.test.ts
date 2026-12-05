import { describe, it, expect } from 'vitest';

import {
  wfmItemUrl, baroLocation, humanWindow, humanBuildTime, plat,
  ownedBreakdown, keptNoteTitle, marketFreshness, notificationDate, ago, shortStamp,
  loadoutNames, inUseNoteTitle,
} from './format.js';

describe('wfmItemUrl', () => {
  it('builds the canonical item page', () => {
    expect(wfmItemUrl('axi_k2_relic')).toBe('https://warframe.market/items/axi_k2_relic');
  });
});

describe('baroLocation', () => {
  it('cleans up internal node names', () => {
    expect(baroLocation('TennoConHUB2')).toBe('TennoCon Relay');
    expect(baroLocation('SolarisUnitedHub1')).toBe('Fortuna backroom');
  });

  it('passes display names through untouched', () => {
    expect(baroLocation('Strata Relay (Earth)')).toBe('Strata Relay (Earth)');
  });
});

describe('humanWindow', () => {
  it('drops to the two largest units', () => {
    expect(humanWindow((3 * 24 * 60 + 4 * 60 + 30) * 60000)).toBe('3d 4h'); // minutes hidden
    expect(humanWindow((4 * 60 + 12) * 60000)).toBe('4h 12m');
    expect(humanWindow(12 * 60000)).toBe('12m');
  });

  it('renders exact boundaries without carrying into a bogus unit', () => {
    expect(humanWindow(24 * 60 * 60000)).toBe('1d 0h');
    expect(humanWindow(60 * 60000)).toBe('1h 0m');
    expect(humanWindow(0)).toBe('0m');
  });

  it('floors rather than rounds up', () => {
    expect(humanWindow(59_999)).toBe('0m');
  });

  // The Baro feed goes absent during warframestat outages and market.json can
  // bake an empty surface, so these arrive in practice. "NaNd NaNh" on the
  // countdown is worse than admitting we don't know.
  it('refuses to render an unknown window', () => {
    expect(humanWindow(null)).toBe('-');
    expect(humanWindow(undefined)).toBe('-');
    expect(humanWindow(NaN)).toBe('-');
    expect(humanWindow(Infinity)).toBe('-');
    expect(humanWindow(-1)).toBe('-');
  });
});

describe('plat', () => {
  it('can omit grouping while leaving the currency suffix to the caller', () => {
    expect(plat(2499.6, { useGrouping: false })).toBe('2500');
    expect(plat(0, { useGrouping: false })).toBe('0');
    expect(plat(null, { useGrouping: false })).toBe('-');
  });

  it('rounds and thousands-separates', () => {
    // en-US separators; the suite runs with a fixed locale.
    expect(plat(2500)).toBe((2500).toLocaleString());
    expect(plat(2499.6)).toBe((2500).toLocaleString());
    expect(plat(12)).toBe('12');
  });

  // The reason this helper exists: the review modal used avg.toFixed(0) while
  // the table used Math.round().toLocaleString(), so a maxed arcane read
  // "2500" in one place and "2,500" in the other.
  it('agrees with the table rendering it used to diverge from', () => {
    expect(plat(2500)).toBe(Math.round(2500).toLocaleString());
  });

  it('renders a missing value rather than NaN', () => {
    expect(plat(null)).toBe('-');
    expect(plat(undefined)).toBe('-');
    expect(plat(NaN)).toBe('-');
  });
});

describe('ownedBreakdown', () => {
  it('splits held-back copies into leveled and reserve-kept', () => {
    // 10 owned, 4 sellable, 2 of the 6 held back are leveled.
    expect(ownedBreakdown(10, 4, 2)).toEqual({ heldBack: 6, leveledPart: 2, keptPart: 4 });
  });

  it('clamps leveled to what is actually held back', () => {
    // 5 leveled but only 2 held back (reserve is 0) - an unclamped subtraction
    // would render "-3 kept".
    expect(ownedBreakdown(10, 8, 5)).toEqual({ heldBack: 2, leveledPart: 2, keptPart: 0 });
  });

  it('treats a missing leveled count as zero', () => {
    expect(ownedBreakdown(3, 1, null)).toEqual({ heldBack: 2, leveledPart: 0, keptPart: 2 });
    expect(ownedBreakdown(3, 1, undefined)).toEqual({ heldBack: 2, leveledPart: 0, keptPart: 2 });
  });

  it('holds nothing back when everything is sellable', () => {
    expect(ownedBreakdown(4, 4, 0)).toEqual({ heldBack: 0, leveledPart: 0, keptPart: 0 });
  });
});

describe('keptNoteTitle', () => {
  it('pluralises copy/copies', () => {
    expect(keptNoteTitle(1)).toContain('1 copy ');
    expect(keptNoteTitle(2)).toContain('2 copies ');
  });
});

describe('loadoutNames / inUseNoteTitle', () => {
  const usedBy = {
    loadouts: [
      { list: 'Suits', name: 'Saryn Prime' },
      { list: 'OperatorLoadOuts', name: null },
      { list: 'AdultOperatorLoadOuts', name: null },
      { list: 'Hoverboards', name: null },
      { list: 'MechSuits', name: null },
    ],
    unplaced: 1,
  };

  it('names a loadout no item carries, and words one it cannot name once', () => {
    expect(loadoutNames(usedBy)).toEqual(['Saryn Prime', 'Operator', 'Drifter', 'another loadout']);
    expect(loadoutNames(null)).toEqual([]);
  });

  it('says where the copies are and how many the scan could not place', () => {
    const title = inUseNoteTitle(3, usedBy);
    expect(title).toContain('2 copies are equipped on Saryn Prime, Operator, Drifter and another loadout');
    expect(title).toContain("1 copy is held back because the scan couldn't tell");
  });

  it('keeps the general note for a scan saved before loadouts were recorded', () => {
    expect(inUseNoteTitle(1)).toBe(inUseNoteTitle(1, null));
    expect(inUseNoteTitle(1)).toContain('or the scan could not tell');
  });
});

describe('humanBuildTime', () => {
  it('reads foundry time the way the game shows it', () => {
    expect(humanBuildTime(0)).toBe('instant');
    expect(humanBuildTime(43200)).toBe('12h');
    expect(humanBuildTime(259200)).toBe('3d');
    expect(humanBuildTime(259200 + 43200)).toBe('3d 12h');
  });
});


describe('marketFreshness', () => {
  const now = Date.parse('2026-10-02T12:00:00Z');
  it.each([
    [0, 'fresh'], [4, 'fresh'], [4 + 1 / 3.6e6, 'aging'],
    [24, 'aging'], [24 + 1 / 3.6e6, 'stale'], [-1, 'fresh'],
  ] as const)('classifies a snapshot aged %s hours as %s', (hours, expected) => {
    expect(marketFreshness(new Date(now - hours * 3.6e6).toISOString(), now)).toBe(expected);
  });
  it('keeps absent and malformed stamps on their existing paths', () => {
    expect(marketFreshness(null, now)).toBe('unknown');
    expect(marketFreshness(undefined, now)).toBe('unknown');
    expect(marketFreshness('', now)).toBe('unknown');
    expect(marketFreshness('invalid', now)).toBe('stale');
  });
});

describe('notificationDate', () => {
  const now = new Date(2027, 0, 1, 0, 5).getTime();
  it('groups by local calendar day across the year boundary', () => {
    expect(notificationDate(new Date(2027, 0, 1, 0, 1).getTime() / 1000, now).label).toBe('Today');
    const yesterday = notificationDate(new Date(2026, 11, 31, 23, 59).getTime() / 1000, now);
    expect(yesterday.label).toBe('Yesterday');
    expect(yesterday.key).toBe('2026-12-31');
    expect(yesterday.iso).toBe(new Date(2026, 11, 31, 23, 59).toISOString());
  });
  it('uses calendar days rather than elapsed 24-hour windows', () => {
    const current = new Date(2026, 9, 26, 0, 5);
    const previous = new Date(2026, 9, 25, 0, 1);
    expect(notificationDate(previous.getTime() / 1000, current.getTime()).label).toBe('Yesterday');
  });
  it('keeps older dates absolute and distinguishes years', () => {
    const older = notificationDate(new Date(2025, 11, 31, 23).getTime() / 1000, now);
    expect(older.key).toBe('2025-12-31');
    expect(older.date).toContain('2025');
    expect(older.label).not.toBe('Yesterday');
  });
  it.each([NaN, Infinity])('does not throw for an unavailable timestamp %s', seconds => {
    expect(notificationDate(seconds, now)).toMatchObject({ label: 'Unknown date', iso: undefined });
  });
});

describe('ago', () => {
  const now = Date.parse('2026-10-05T12:00:00Z');
  it.each([
    [0, 'just now'], [59 / 60, '59 min ago'], [3, '3 h ago'], [72, '3 d ago'],
  ] as const)('reads a stamp %s hours old as "%s"', (hours, expected) => {
    expect(ago(new Date(now - hours * 3.6e6).toISOString(), now)).toBe(expected);
  });
  it('clamps a future stamp and rejects missing or malformed ones', () => {
    expect(ago(now + 120 * 60000, now)).toBe('just now');
    expect(ago(null, now)).toBeNull();
    expect(ago('invalid', now)).toBeNull();
  });
});

describe('shortStamp', () => {
  const now = new Date(2026, 9, 28, 12, 0);

  it('leaves out the year and the seconds for a time this year', () => {
    const text = shortStamp(new Date(2026, 9, 28, 12, 16, 5), now);
    expect(text).not.toMatch(/2026/);
    expect(text).not.toMatch(/\d:\d\d:\d\d/);
    expect(text).toMatch(/28/);
  });

  it('names the year for an older time', () => {
    expect(shortStamp(new Date(2025, 11, 31, 23, 59), now)).toMatch(/2025/);
  });

  it('takes epoch milliseconds and ISO strings like a Date', () => {
    const at = new Date(2026, 3, 2, 9, 30);
    expect(shortStamp(at.getTime(), now)).toBe(shortStamp(at, now));
    expect(shortStamp(at.toISOString(), now)).toBe(shortStamp(at, now));
  });

  it('admits an unreadable time instead of printing Invalid Date', () => {
    expect(shortStamp('not a date', now)).toBe('-');
  });
});
