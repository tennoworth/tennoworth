import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import SharingPrompt from './SharingPrompt.svelte';
import type { SharingCapability, SharingLevel, SharingStatus } from '../../contracts/sharing';
import type { SettingsStore } from '../../contracts/state-store';
import { PromptSession } from '../prompts/prompt-session.svelte';
import { PROMPT_ORDER } from '../prompts/policies';
afterEach(cleanup);

const DAY = 86_400_000;
const T0 = Date.UTC(2026, 11, 23);
const ID = 'sharing-level-v1';
const off: SharingStatus = { level: 'nothing', available: true, chosen: false, count: false, prices: false, rivens: false, diagnostics: false, sent_this_week: 0 };
function transport(overrides: Partial<SharingCapability> = {}): SharingCapability {
  return { getSharing: async () => off, setSharingLevel: async (level: SharingLevel) => ({ ...off, level, chosen: true }), ...overrides } as unknown as SharingCapability;
}
function session(saved: object | null = null, now = T0) {
  const values = new Map<string, string>(saved ? [['prompts', JSON.stringify(saved)]] : []);
  const store: SettingsStore = { mode: 'local', hydrate: async () => {}, getSetting: key => values.get(key) ?? null, setSetting: async (key, value) => { values.set(key, value); } };
  const s = new PromptSession(store, PROMPT_ORDER, () => now);
  s.launch();
  s.notes('none');
  return { session: s, saved: () => JSON.parse(values.get('prompts') ?? '{}') };
}
const mount = (options: { transport?: SharingCapability; session?: PromptSession; active?: boolean; onsettings?: () => void } = {}) =>
  render(SharingPrompt, { transport: transport(), session: session().session, active: true, onsettings: () => {}, ...options });
const question = () => screen.queryByRole('region', { name: 'Choose what you share' });
const rung = (name: RegExp) => screen.findByRole('radio', { name });

describe('the one-time sharing question', () => {
  it('asks with no level picked and changes nothing until the player does', async () => {
    const save = vi.fn();
    const s = session();
    mount({ transport: transport({ setSharingLevel: save }), session: s.session });
    await waitFor(() => expect(question()).not.toBeNull());
    expect(screen.getAllByRole('radio').map((el) => el.getAttribute('aria-checked'))).toEqual(['false', 'false', 'false', 'false']);
    expect(screen.getByText(/Nothing is shared now/)).toBeTruthy();
    // Nothing is one of the answers, so there is no second way to say it.
    expect(screen.queryByRole('button', { name: 'Not now' })).toBeNull();
    expect(save).not.toHaveBeenCalled();
    expect(s.saved().prompts[ID]).toEqual({ asks: 1, last_ask: T0 });
  });

  it('holds what each level sends, and who can see it', async () => {
    mount();
    const list = await screen.findByRole('list', { name: 'What each level sends', hidden: true });
    for (const words of ['random token', 'weapon and roll verdict', 'Rating a verdict sends your answer', 'app version, and Windows or Linux']) expect(list.textContent).toContain(words);
    expect(list.closest('details')?.textContent).toContain('Cloudflare');
  });

  it.each([
    [/^Nothing/, 'nothing', 'Nothing is shared.'],
    [/^\+ Diagnostics/, 'diagnostics', 'Sharing the daily count, sale prices and diagnostics from now on.'],
  ] as const)('takes %s as an answer, says what it means and is not asked again', async (name, level, status) => {
    const save = vi.fn(async (next: SharingLevel) => ({ ...off, level: next, chosen: true }));
    const s = session();
    mount({ transport: transport({ setSharingLevel: save }), session: s.session });
    const button = await rung(name);
    button.focus();
    await fireEvent.click(button);
    expect(save).toHaveBeenCalledExactlyOnceWith(level);
    expect((await screen.findByRole('status')).textContent).toContain(status);
    expect(s.saved().prompts[ID].done).toBe(true);
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Settings' })));
    await fireEvent.click(screen.getByRole('button', { name: 'Close' }));
    expect(screen.queryByRole('region')).toBeNull();
  });

  it('hands focus to the view when it is closed', async () => {
    const main = document.createElement('main');
    main.className = 'workspace';
    document.body.append(main);
    mount();
    await fireEvent.click(await rung(/^Nothing/));
    const close = await screen.findByRole('button', { name: 'Close' });
    close.focus();
    await fireEvent.click(close);
    await waitFor(() => expect(document.activeElement).toBe(main));
    main.remove();
  });

  it('stays, unanswered, when the choice cannot be saved', async () => {
    const s = session();
    mount({ transport: transport({ setSharingLevel: async () => { throw new Error(); } }), session: s.session });
    await fireEvent.click(await rung(/^\+ Prices/));
    expect((await screen.findByRole('alert')).textContent).toMatch(/Nothing is shared/);
    expect(question()).not.toBeNull();
    expect(s.saved().prompts[ID].done).toBeUndefined();
  });

  it('steps aside while the shell is busy and returns afterwards', async () => {
    const view = mount();
    await waitFor(() => expect(question()).not.toBeNull());
    await view.rerender({ active: false });
    expect(question()).toBeNull();
    await view.rerender({ active: true });
    await waitFor(() => expect(question()).not.toBeNull());
  });

  it('opens Settings from the confirmation', async () => {
    const onsettings = vi.fn();
    mount({ onsettings });
    await fireEvent.click(await rung(/^Daily count/));
    await fireEvent.click(await screen.findByRole('button', { name: 'Settings' }));
    expect(onsettings).toHaveBeenCalledOnce();
  });

  it.each([
    ['asked inside the last fortnight', { saved: { first_seen: T0, launches: 3, last_ask: T0 - 13 * DAY, prompts: { [ID]: { asks: 1, last_ask: T0 - 13 * DAY } } } }],
    ['Nothing was already chosen in Settings', { status: { ...off, chosen: true } }],
    ['the daily count is already shared', { status: { ...off, level: 'count', count: true } }],
    ['only prices are shared', { status: { ...off, level: null, prices: true } }],
    ['unavailable in this build', { status: { ...off, available: false } }],
    ['inactive', { active: false }],
    ['the level cannot be read', { fail: true }],
  ])('stays hidden when %s', async (_name, c: { saved?: object; status?: object; active?: boolean; fail?: boolean }) => {
    const read = vi.fn(async () => { if (c.fail) throw new Error(); return (c.status ?? off) as SharingStatus; });
    mount({ transport: transport({ getSharing: read }), session: session(c.saved ?? null).session, active: c.active ?? true });
    if (c.active !== false) await waitFor(() => expect(read).toHaveBeenCalled());
    await new Promise(resolve => setTimeout(resolve, 0));
    expect(screen.queryByRole('region')).toBeNull();
  });
});
