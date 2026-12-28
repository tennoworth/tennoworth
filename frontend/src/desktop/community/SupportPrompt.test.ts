import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import SupportPrompt from './SupportPrompt.svelte';
import SharingPrompt from '../settings/SharingPrompt.svelte';
import type { DesktopCapabilities } from '../../contracts/desktop';
import type { SharingStatus } from '../../contracts/sharing';
import type { SettingsStore } from '../../contracts/state-store';
import { PromptSession } from '../prompts/prompt-session.svelte';
import { PROMPT_ORDER } from '../prompts/policies';
afterEach(cleanup);

const DAY = 86_400_000;
const T0 = Date.UTC(2026, 9, 1);
const off: SharingStatus = { level: 'nothing', available: true, chosen: false, count: false, prices: false, rivens: false, diagnostics: false, sent_this_week: 0, blocked: [], unsaved: null };
function transport(overrides: Partial<DesktopCapabilities> = {}): DesktopCapabilities {
  return { getSharing: async () => off, ...overrides } as unknown as DesktopCapabilities;
}
function session(saved: object | null = null, now = T0) {
  const values = new Map<string, string>(saved ? [['prompts', JSON.stringify(saved)]] : []);
  const store: SettingsStore = { mode: 'local', hydrate: async () => {}, getSetting: key => values.get(key) ?? null, setSetting: async (key, value) => { values.set(key, value); } };
  const s = new PromptSession(store, PROMPT_ORDER, () => now);
  s.launch();
  s.notes('none');
  return { session: s, saved: () => JSON.parse(values.get('prompts') ?? '{}') };
}
const invitation = () => screen.queryByRole('region', { name: 'Choose what you share' });
const support = () => screen.queryByRole('region', { name: 'Support TennoWorth' });

describe('support prompt', () => {
  const NEW_YEAR = new Date(2027, 0, 1, 9).getTime();
  const used = { first_seen: NEW_YEAR - 90 * DAY, launches: 6, prompts: {} };
  const shown = (saved: object, now: number) => {
    const s = session(saved, now);
    s.session.pass('sharing-level-v1');
    render(SupportPrompt, { session: s.session, active: true });
    return s;
  };
  const quiet = async () => { await new Promise(resolve => setTimeout(resolve, 0)); expect(support()).toBeNull(); cleanup(); };

  it('leaves a new player alone for two weeks', async () => {
    const spring = new Date(2027, 3, 20).getTime();
    shown({ ...used, first_seen: spring - 13 * DAY }, spring);
    await quiet();
    shown({ ...used, first_seen: spring - 14 * DAY }, spring);
    await waitFor(() => expect(support()).not.toBeNull());
  });

  it('asks everyone again in the new year, whatever they answered before', async () => {
    for (const record of [{ asks: 1, last_ask: new Date(2026, 9, 12).getTime(), done: true }, { asks: 1, last_ask: new Date(2026, 11, 10).getTime() }]) {
      shown({ ...used, last_ask: record.last_ask, prompts: { 'support-v1': record } }, NEW_YEAR);
      await waitFor(() => expect(support()).not.toBeNull());
      cleanup();
    }
  });

  it('asks once in a calendar year and never in its last two months', async () => {
    const asked = { ...used, last_ask: NEW_YEAR, prompts: { 'support-v1': { asks: 2, last_ask: NEW_YEAR } } };
    shown(asked, new Date(2027, 9, 31).getTime());
    await quiet();
    shown(used, new Date(2026, 10, 1).getTime());
    await quiet();
    shown(used, new Date(2026, 11, 31, 23).getTime());
    await quiet();
    shown(asked, new Date(2028, 0, 2).getTime());
    await waitFor(() => expect(support()).not.toBeNull());
  });

  it('opens the support page, and a click does not end the yearly note', async () => {
    const s = shown(used, NEW_YEAR);
    const link = await screen.findByRole('link', { name: 'Ways to support ↗' });
    expect(link.getAttribute('href')).toBe('https://tennoworth.app/support/');
    expect(screen.getByText(/Every feature stays free either way/)).toBeTruthy();
    expect(screen.getByRole('button', { name: 'Not this year' })).toBeTruthy();
    link.addEventListener('click', event => event.preventDefault());
    await fireEvent.click(link);
    expect(support()).toBeNull();
    expect(s.saved().prompts['support-v1']).toEqual({ asks: 1, last_ask: NEW_YEAR });
  });

  it('gives way to the sharing question on the same launch', async () => {
    const s = session(used, NEW_YEAR);
    render(SupportPrompt, { session: s.session, active: true });
    render(SharingPrompt, { transport: transport(), session: s.session, active: true, onsettings: () => {} });
    await waitFor(() => expect(invitation()).not.toBeNull());
    expect(support()).toBeNull();
  });

  it('shows once the sharing question does not apply', async () => {
    const s = session(used, NEW_YEAR);
    render(SupportPrompt, { session: s.session, active: true });
    render(SharingPrompt, { transport: transport({ getSharing: async () => ({ ...off, level: 'count', count: true }) }), session: s.session, active: true, onsettings: () => {} });
    await waitFor(() => expect(support()).not.toBeNull());
  });
});
