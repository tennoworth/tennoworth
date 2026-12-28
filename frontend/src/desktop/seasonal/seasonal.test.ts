import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { cleanup, render, screen } from '@testing-library/svelte';
import { flushSync } from 'svelte';
import NewYearCard from './NewYearCard.svelte';
import { inSeason, SeasonalLook } from './season.svelte';
import SupportPrompt from '../community/SupportPrompt.svelte';
import { PromptSession } from '../prompts/prompt-session.svelte';
import { PROMPT_ORDER } from '../prompts/policies';
import type { SettingsStore } from '../../contracts/state-store';

const memory = (saved: Record<string, string> = {}) => {
  const values = new Map(Object.entries(saved));
  const store: SettingsStore = { mode: 'local', hydrate: async () => {}, getSetting: (key) => values.get(key) ?? null, setSetting: async (key, value) => { values.set(key, value); } };
  return { store, values };
};

describe('seasonal look', () => {
  it('runs from 20 December to 6 January, both included', () => {
    const on = (month: number, day: number, hour = 12) => inSeason(new Date(2026, month, day, hour).getTime());
    expect([on(11, 19, 23), on(11, 20, 0), on(11, 31), on(0, 1), on(0, 6, 23), on(0, 7, 0), on(6, 1)]).toEqual([false, true, true, true, true, false, false]);
  });

  it('is on until turned off, and remembers', () => {
    const { store, values } = memory();
    const look = new SeasonalLook(store);
    expect(look.enabled).toBe(true);
    look.set(false);
    expect(values.get('seasonal-look')).toBe('off');
    expect(new SeasonalLook(store).enabled).toBe(false);
  });
});

describe('New Year card', () => {
  beforeEach(() => { vi.useFakeTimers(); vi.spyOn(document, 'hasFocus').mockReturnValue(true); });
  afterEach(() => { cleanup(); vi.useRealTimers(); vi.restoreAllMocks(); });
  const at = (hour: number, minute: number, second = 0, day = 31) => new Date(2026, 11, day, hour, minute, second);
  const OLD_PLAYER = { first_seen: new Date(2026, 5, 1).getTime(), launches: 30, prompts: {} };
  const card = () => screen.queryByRole('complementary', { name: 'New Year' });
  const pass = (ms: number) => { vi.advanceTimersByTime(ms); flushSync(); };
  function open(from: Date, saved: object = OLD_PLAYER, active = true) {
    vi.setSystemTime(from);
    const m = memory({ prompts: JSON.stringify(saved) });
    const session = new PromptSession(m.store, PROMPT_ORDER);
    session.launch();
    session.notes('none');
    const view = render(NewYearCard, { session, active });
    flushSync();
    return { ...view, session, record: () => JSON.parse(m.values.get('prompts')!).prompts['support-v1'] };
  }

  it('counts the last ten seconds down, then greets with that year’s support note', () => {
    const { record } = open(at(23, 0));
    pass(59 * 60_000 + 49_000);
    expect(card()).toBeNull();
    pass(1_000);
    expect(card()?.textContent).toContain('2027 in 0:10');
    pass(9_000);
    expect(card()?.textContent).toContain('2027 in 0:01');
    pass(1_000);
    expect(card()?.textContent).toContain('Happy New Year, Tenno');
    expect(card()?.textContent).toContain('sell in 2026');
    expect(screen.getByRole('status').textContent).toBe('Happy New Year, Tenno');
    expect(screen.getByRole('link', { name: 'Ways to support ↗' }).getAttribute('href')).toBe('https://tennoworth.app/support/');
    expect(record()).toMatchObject({ asks: 1 });
    screen.getByRole('button', { name: 'Not this year' }).click();
    flushSync();
    expect(card()).toBeNull();
    pass(3_600_000);
    expect(card()).toBeNull();
  });

  it('only greets a player who is too new to be asked', () => {
    const { record } = open(at(23, 59), { ...OLD_PLAYER, first_seen: at(12, 0, 0, 25).getTime() });
    pass(60_000);
    expect(card()?.textContent).toContain('May your relics crack gold in 2027.');
    expect(screen.queryByRole('link')).toBeNull();
    expect(record()).toBeUndefined();
  });

  it('waits for a trade or listing review to finish, for up to an hour', async () => {
    const late = open(at(23, 59), OLD_PLAYER, false);
    pass(60_000 + 20 * 60_000);
    expect(card()).toBeNull();
    expect(late.record()).toBeUndefined();
    await late.rerender({ session: late.session, active: true });
    flushSync();
    expect(card()?.textContent).toContain('Happy New Year');
    cleanup();
    const missed = open(at(23, 59), OLD_PLAYER, false);
    missed.session.pass('sharing-level-v1');
    missed.session.claim('support-v1');
    pass(2 * 3_600_000);
    expect(missed.record()).toBeUndefined();
    await missed.rerender({ session: missed.session, active: true });
    flushSync();
    expect(card()).toBeNull();
  });

  it('answers after a listing review with one ask, not a banner as well', async () => {
    const waiting = open(at(23, 59), OLD_PLAYER, false);
    const banner = render(SupportPrompt, { session: waiting.session, active: false });
    waiting.session.pass('sharing-level-v1');
    pass(10 * 60_000);
    await banner.rerender({ session: waiting.session, active: true });
    await waiting.rerender({ session: waiting.session, active: true });
    flushSync();
    expect(card()?.textContent).toContain('sell in 2026');
    expect(screen.queryByRole('region', { name: 'Support TennoWorth' })).toBeNull();
  });

  it('uses the yearly ask up only once the player is at the window', () => {
    vi.mocked(document.hasFocus).mockReturnValue(false);
    const { record } = open(at(23, 59));
    pass(60_000);
    expect(card()?.textContent).toContain('sell in 2026');
    expect(record()).toBeUndefined();
    window.dispatchEvent(new Event('focus'));
    expect(record()).toMatchObject({ asks: 1 });
  });

  it('does not greet an app opened after midnight, or closed during the countdown', () => {
    open(new Date(2027, 0, 1, 0, 5));
    pass(3_600_000);
    expect(card()).toBeNull();
    cleanup();
    open(at(23, 59, 55));
    screen.getByRole('button', { name: 'Dismiss' }).click();
    flushSync();
    pass(10_000);
    expect(card()).toBeNull();
  });
});
