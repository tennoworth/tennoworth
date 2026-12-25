import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor, within } from '@testing-library/svelte';
import PrivacySettings from './PrivacySettings.svelte';
import type { DesktopCapabilities } from '../../contracts/desktop';
import { SHARING_LEVELS, type SharingLevel, type SharingStatus } from '../../contracts/sharing';
import checkIn from '../../../../tests/fixtures/usage/check-in.json';
import contract from '../../../../tests/fixtures/diagnostics-report.json';
afterEach(cleanup);

const at = (level: SharingLevel): SharingStatus => {
  const i = SHARING_LEVELS.indexOf(level);
  return { level, available: true, chosen: true, count: i >= 1, prices: i >= 2, rivens: i >= 2, diagnostics: i >= 3, sent_this_week: 0, blocked: [], unsaved: null };
};
const pricesOnly: SharingStatus = { ...at('prices'), level: null, chosen: false, count: false };

function mount(start: SharingStatus, overrides: Partial<DesktopCapabilities> = {}, historyOn = true) {
  const state = { sharing: start, history: { available: true, enabled: historyOn, saved: true, entries: [] } };
  const save = vi.fn(async (level: SharingLevel): Promise<SharingStatus> => (state.sharing = at(level)));
  const transport = {
    getSharing: vi.fn(async () => state.sharing),
    setSharingLevel: save,
    repairSharing: vi.fn(async (): Promise<SharingStatus> => (state.sharing = { ...state.sharing, blocked: [] })),
    includeRivenSales: vi.fn(async () => (state.sharing = { ...state.sharing, rivens: true })),
    erasePriceReports: vi.fn(async () => {}),
    getDiagnostics: vi.fn(async () => state.history),
    setDiagnosticsEnabled: vi.fn(async (enabled: boolean) => (state.history = { ...state.history, enabled })),
    ...overrides,
  };
  const onfeedback = vi.fn();
  const view = render(PrivacySettings, { transport: transport as unknown as DesktopCapabilities, onfeedback });
  return { transport, save, state, onfeedback, view };
}

const rung = (name: string) => screen.getByRole('radio', { name: new RegExp(`^${name.replace('+', '\\+')}`) }) as HTMLButtonElement;
const chosen = () => screen.getAllByRole('radio').filter((el) => el.getAttribute('aria-checked') === 'true').map((el) => el.querySelector('.step')?.textContent);
const kinds = async () => within(await screen.findByRole('list', { name: 'What is sent now' })).getAllByRole('listitem').map((el) => el.querySelector('b')?.textContent);
const ready = () => waitFor(() => expect(rung('Nothing').disabled).toBe(false));

describe('sharing scale', () => {
  it.each([
    ['nothing', 'Nothing', 0, 'Nothing is shared.'],
    ['count', 'Daily count', 1, 'Sharing the daily count.'],
    ['prices', '+ Prices', 2, 'Sharing the daily count and sale prices from now on.'],
    ['diagnostics', '+ Diagnostics', 3, 'Sharing the daily count, sale prices and diagnostics from now on.'],
  ] as const)('%s says what is sent and what is not', async (level, name, sent, status) => {
    const { transport } = mount(at(level));
    await ready();
    expect(chosen()).toEqual([name]);
    expect(await kinds()).toEqual([0, 1, 2].map((i) => (i < sent ? 'Sent' : 'Not sent')));
    expect(document.querySelector('.status')?.textContent).toContain(status);
    expect(transport.setSharingLevel).not.toHaveBeenCalled();
  });

  it('describes every kind in full before it is chosen', async () => {
    mount(at('nothing'));
    const list = (await screen.findByRole('list', { name: 'What is sent now' })).textContent ?? '';
    for (const words of ['random token that changes daily', 'item, quantity, price, sale or purchase, and day', 'weapon and roll verdict', 'Rating a verdict sends your answer', 'roughly how often it happened, the app version, and Windows or Linux']) expect(list).toContain(words);
  });

  it('moves with the arrow keys without choosing', async () => {
    const { transport } = mount(at('nothing'));
    await ready();
    // jsdom lays nothing out, and roving skips what is not on screen.
    vi.spyOn(HTMLElement.prototype, 'getClientRects').mockReturnValue([{}] as unknown as DOMRectList);
    rung('Nothing').focus();
    await fireEvent.keyDown(rung('Nothing'), { key: 'ArrowRight' });
    expect(document.activeElement).toBe(rung('Daily count'));
    await fireEvent.keyDown(rung('Daily count'), { key: 'End' });
    expect(document.activeElement).toBe(rung('+ Diagnostics'));
    expect(transport.setSharingLevel).not.toHaveBeenCalled();
    vi.restoreAllMocks();
    await fireEvent.click(rung('+ Diagnostics'));
    await waitFor(() => expect(chosen()).toEqual(['+ Diagnostics']));
    expect(transport.setSharingLevel).toHaveBeenCalledExactlyOnceWith('diagnostics');
    // Choosing it again is not a new choice.
    await fireEvent.click(rung('+ Diagnostics'));
    expect(transport.setSharingLevel).toHaveBeenCalledOnce();
  });

  it('leaves prices without the count alone until a level is picked', async () => {
    const { transport } = mount(pricesOnly);
    await ready();
    expect(chosen()).toEqual([]);
    expect(screen.getByText(/stays exactly as it is until you pick a level/)).toBeTruthy();
    expect(await kinds()).toEqual(['Not sent', 'Sent', 'Not sent']);
    expect(transport.setSharingLevel).not.toHaveBeenCalled();
    await fireEvent.click(rung('+ Prices'));
    await waitFor(() => expect(chosen()).toEqual(['+ Prices']));
    expect(screen.queryByText(/stays exactly as it is/)).toBeNull();
  });

  it('asks an install from before riven sales to include them, and claims nothing until then', async () => {
    const { transport } = mount({ ...at('prices'), rivens: false });
    const row = await screen.findByTestId('include-rivens');
    expect(row.textContent).toContain('never the riven’s stats');
    const list = (await screen.findByRole('list', { name: 'What is sent now' })).textContent;
    expect(list).not.toContain('roll verdict');
    // Ratings need only the price consent, so they are sent all the same.
    expect(list).toContain('Rating a verdict sends your answer');
    expect(list).toContain('once five installs report it');
    expect(transport.includeRivenSales).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Include riven sales' }));
    await waitFor(() => expect(screen.queryByTestId('include-rivens')).toBeNull());
    expect(screen.getByRole('list', { name: 'What is sent now' }).textContent).toContain('roll verdict');
  });

  it('says a failed raise shares nothing new, and Try again repeats it', async () => {
    let fail = true;
    const { save } = mount(at('count'));
    save.mockImplementation(async (level) => { if (fail) throw new Error('disk full'); return at(level); });
    await ready();
    await fireEvent.click(rung('+ Diagnostics'));
    expect((await screen.findByRole('alert')).textContent).toContain('Nothing new is shared.');
    expect(chosen()).toEqual(['Daily count']);
    fail = false;
    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(chosen()).toEqual(['+ Diagnostics']));
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('says a failed lowering would start again with the app', async () => {
    const { save, state } = mount(at('diagnostics'));
    save.mockImplementation(async () => { state.sharing = { ...at('nothing'), unsaved: { level: 'nothing', survives_restart: false } }; throw new Error('disk full'); });
    await ready();
    await fireEvent.click(rung('Nothing'));
    expect((await screen.findByRole('alert')).textContent).toMatch(/would start again with TennoWorth\. Nothing from the time it was stopped is ever sent\. Try again before closing it/);
    expect(screen.getByRole('alert').textContent).toContain('Couldn’t save “Nothing”');
    // In force, but not saved, so it is not marked as the choice.
    expect(chosen()).toEqual(['+ Diagnostics']);
    expect(document.querySelector('.status')?.textContent).toContain('Nothing is shared.');
  });

  it('moves the mark only once a choice is saved', async () => {
    const { save, state } = mount(at('prices'));
    await ready();
    const moves: string[] = [];
    const watch = new MutationObserver((changes) => {
      for (const { target } of changes) moves.push(`${(target as Element).querySelector('.step')?.textContent} ${(target as Element).getAttribute('aria-checked')}`);
    });
    watch.observe(screen.getByRole('radiogroup'), { subtree: true, attributeFilter: ['aria-checked'] });
    const seen = async () => { await new Promise((resolve) => setTimeout(resolve, 0)); return moves.splice(0); };
    let finish = (_: boolean) => {};
    const answer = (saved: SharingStatus, refused: SharingStatus = saved) => save.mockImplementationOnce(() => new Promise((resolve, reject) => {
      finish = (ok) => { state.sharing = ok ? saved : refused; if (ok) resolve(saved); else reject(new Error('disk full')); };
    }));

    // Raising: nothing while it is being saved, nothing when it is refused.
    answer(at('diagnostics'), at('prices'));
    await fireEvent.click(rung('+ Diagnostics'));
    expect(await seen()).toEqual([]);
    finish(false);
    await screen.findByRole('alert');
    expect(await seen()).toEqual([]);
    // Lowering that nothing could keep: in force, but the mark waits.
    answer(at('count'), { ...at('count'), unsaved: { level: 'count', survives_restart: false } });
    await fireEvent.click(rung('Daily count'));
    finish(false);
    await waitFor(() => expect(document.querySelector('.status')?.textContent).toContain('Sharing the daily count.'));
    expect(await seen()).toEqual([]);
    expect(chosen()).toEqual(['+ Prices']);
    answer(at('count'));
    await fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    expect(await seen()).toEqual([]);
    finish(true);
    await waitFor(() => expect(chosen()).toEqual(['Daily count']));
    expect((await seen()).sort()).toEqual(['+ Prices false', 'Daily count true']);
    watch.disconnect();
  });

  it('still says an unsaved level after leaving Settings, and lets it be chosen again', async () => {
    const { save, state, view } = mount(at('diagnostics'));
    const refuse = async () => { state.sharing = { ...at('nothing'), unsaved: { level: 'nothing', survives_restart: true } }; throw new Error('disk full'); };
    save.mockImplementation(refuse);
    await ready();
    await fireEvent.click(rung('Nothing'));
    await screen.findByRole('alert');
    await view.rerender({ active: false });
    await view.rerender({ active: true });
    await new Promise((resolve) => setTimeout(resolve, 0));
    expect(screen.getByRole('alert').textContent).toMatch(/stays stopped after a restart/);
    save.mockImplementation(async (level) => (state.sharing = at(level)));
    await fireEvent.click(rung('Nothing'));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    expect(save).toHaveBeenCalledTimes(2);
  });

  it('repairs prices shared without the daily count without choosing a level', async () => {
    const { transport } = mount({ ...at('prices'), level: null, count: false, blocked: ['prices'] });
    await fireEvent.click(await screen.findByRole('button', { name: 'Start fresh' }));
    await waitFor(async () => expect(await kinds()).toEqual(['Not sent', 'Sent', 'Not sent']));
    expect(transport.setSharingLevel).not.toHaveBeenCalled();
  });

  it('tries the unsaved lower level again, not a higher one refused after it', async () => {
    const { save, state } = mount(at('diagnostics'));
    save.mockImplementation(async () => { state.sharing = { ...at('nothing'), unsaved: { level: 'nothing', survives_restart: false } }; throw new Error('disk full'); });
    await ready();
    await fireEvent.click(rung('Nothing'));
    await screen.findByRole('alert');
    await fireEvent.click(rung('+ Prices'));
    await waitFor(() => expect(save).toHaveBeenCalledTimes(2));
    save.mockImplementation(async (level) => (state.sharing = at(level)));
    await fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    expect(save).toHaveBeenLastCalledWith('nothing');
    expect(chosen()).toEqual(['Nothing']);
  });

  it('forgets a failed choice once the app saved it by itself', async () => {
    const { save, state, view } = mount(at('diagnostics'));
    save.mockImplementation(async () => { state.sharing = { ...at('nothing'), unsaved: { level: 'nothing', survives_restart: false } }; throw new Error('disk full'); });
    await ready();
    await fireEvent.click(rung('Nothing'));
    await screen.findByRole('alert');
    state.sharing = at('nothing');
    await view.rerender({ active: false });
    await view.rerender({ active: true });
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
  });

  it('says an unsaved level when the app is reloaded, and Try again saves that level', async () => {
    const { save } = mount({ ...at('nothing'), unsaved: { level: 'nothing', survives_restart: false } });
    expect((await screen.findByRole('alert')).textContent).toContain('would start again with TennoWorth');
    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    expect(save).toHaveBeenCalledExactlyOnceWith('nothing');
  });

  it('never says Sent for what a damaged record stops, and Start fresh repairs it', async () => {
    const { transport } = mount({ ...at('diagnostics'), blocked: ['prices', 'diagnostics'] });
    await ready();
    expect(await kinds()).toEqual(['Sent', 'Not sent', 'Not sent']);
    expect(document.querySelector('.status')?.textContent).toContain('Not everything on this level is being sent');
    expect(screen.getAllByText(/^Stopped: a saved record/)).toHaveLength(2);
    expect(screen.getByRole('alert').textContent).toContain('no longer be deletable');
    vi.mocked(transport.repairSharing).mockRejectedValueOnce(new Error('disk full'));
    await fireEvent.click(screen.getByRole('button', { name: 'Start fresh' }));
    await waitFor(() => expect(screen.getByRole('alert').textContent).toContain('Couldn’t start fresh'));
    await fireEvent.click(screen.getByRole('button', { name: 'Start fresh' }));
    await waitFor(async () => expect(await kinds()).toEqual(['Sent', 'Sent', 'Sent']));
    expect(transport.setSharingLevel).not.toHaveBeenCalled();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('claims no level when it cannot read one', async () => {
    mount(at('prices'), { getSharing: vi.fn(async () => { throw new Error(); }) });
    expect((await screen.findByRole('alert')).textContent).toContain('Could not read what is shared');
    expect(chosen()).toEqual([]);
    expect(rung('Nothing').disabled).toBe(true);
    expect(screen.queryByRole('list', { name: 'What is sent now' })).toBeNull();
  });

  it('is disabled, deletion included, where nothing is ever sent', async () => {
    mount({ ...at('nothing'), available: false });
    await screen.findByText(/Sharing is disabled in this build/);
    expect(screen.getAllByRole('radio').every((el) => (el as HTMLButtonElement).disabled)).toBe(true);
    expect((screen.getByRole('button', { name: 'Delete recent reports' }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('counts the sales shared this week', async () => {
    mount({ ...at('prices'), sent_this_week: 3 });
    expect((await screen.findByText(/shared this week/)).textContent).toMatch(/3\s*sales shared this week/);
  });
});

describe('what the terms promise', () => {
  it('matches the native client and the report contract', async () => {
    mount(at('nothing'));
    const terms = document.querySelector('.terms')?.textContent ?? '';
    expect(checkIn.retry_interval_seconds).toBe(60);
    expect(terms).toContain('once a minute');
    expect(terms).toContain(`at most ${checkIn.max_attempts_per_day} times that day`);
    for (const withheld of ['who you traded with', 'time of day', 'inventory', 'file paths or error text']) expect(terms).toContain(withheld);
    expect(terms).toContain('Trades from before you enabled this are never sent');
    expect(terms).toContain('Cloudflare');
    expect(terms).toContain('one player’s whole report');
    expect(terms).toContain('After a crash, a forced shutdown or, on Linux, sometimes signing out of the computer, sales not sent yet are left out');
    expect(terms).toContain('except the one stat you pick when you correct a roll verdict');
    const bounds = Object.fromEntries(contract.counts.map((c) => [c.times, c.count]));
    expect([bounds[1], bounds[2], bounds[9], bounds[10]]).toEqual(['one', 'few', 'few', 'many']);
    expect(terms).toContain('“once”, “2 to 9 times” or “10 or more”');
    const list = await screen.findByRole('list', { name: 'What is sent now' });
    const example = /For example (\w+),/.exec(list.textContent ?? '')?.[1];
    expect(contract.codes.scan).toContain(example);
  });
});

describe('diagnostics and the problem history', () => {
  it('turning the history off stops the codes and says so', async () => {
    mount(at('diagnostics'));
    await ready();
    const box = screen.getByRole('checkbox', { name: /Keep a problem history/ }) as HTMLInputElement;
    await waitFor(() => expect(box.disabled).toBe(false));
    expect(screen.getByText(/turning this off stops that too/)).toBeTruthy();
    expect(await kinds()).toEqual(['Sent', 'Sent', 'Sent']);
    await fireEvent.click(box);
    await waitFor(async () => expect(await kinds()).toEqual(['Sent', 'Sent', 'Not sent']));
    expect(screen.getByText(/no codes to send/)).toBeTruthy();
    expect(document.querySelector('.status')?.textContent).toContain('Diagnostics send nothing while the problem history is off');
  });
});

describe('deleting price reports', () => {
  const button = () => screen.getByRole('button', { name: 'Delete recent reports' }) as HTMLButtonElement;

  it('asks first, and Escape backs out with nothing deleted', async () => {
    const { transport } = mount(at('prices'));
    await waitFor(() => expect(button().disabled).toBe(false));
    await fireEvent.click(button());
    const cancel = await screen.findByRole('button', { name: 'Cancel' });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    await fireEvent.keyDown(cancel, { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(button()));
    // Escape on the button that opened the question closes it too.
    await fireEvent.click(button());
    await screen.findByRole('button', { name: 'Cancel' });
    await fireEvent.keyDown(button(), { key: 'Escape' });
    await waitFor(() => expect(screen.queryByRole('button', { name: 'Cancel' })).toBeNull());
    expect(transport.erasePriceReports).not.toHaveBeenCalled();
  });

  it('works at Nothing too, and confirms only what the service accepted', async () => {
    const { transport } = mount(at('nothing'));
    await waitFor(() => expect(button().disabled).toBe(false));
    await fireEvent.click(button());
    await fireEvent.click(await screen.findByRole('button', { name: 'Delete reports' }));
    await screen.findByText('Recent reports deleted from the service.');
    expect(transport.erasePriceReports).toHaveBeenCalledOnce();
  });

  it('says nothing was removed when it fails', async () => {
    mount(at('prices'), { erasePriceReports: async () => { throw new Error(); } });
    await waitFor(() => expect(button().disabled).toBe(false));
    await fireEvent.click(button());
    await fireEvent.click(await screen.findByRole('button', { name: 'Delete reports' }));
    expect((await screen.findByRole('alert')).textContent).toMatch(/Nothing was removed/);
    expect(screen.queryByText('Recent reports deleted from the service.')).toBeNull();
  });
});

it('opens the report the player writes', async () => {
  const { onfeedback } = mount(at('nothing'));
  await fireEvent.click(screen.getByRole('button', { name: 'Send feedback' }));
  expect(onfeedback).toHaveBeenCalledOnce();
});
