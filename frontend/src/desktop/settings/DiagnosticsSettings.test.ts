import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render, screen, waitFor } from '@testing-library/svelte';
import DiagnosticsSettings from './DiagnosticsSettings.svelte';
import { problemSignature, type DiagnosticsCapability, type ProblemHistory } from '../../contracts/diagnostics';

afterEach(cleanup);

const recorded: ProblemHistory = {
  available: true, enabled: true, saved: true,
  entries: [
    { hour: '2026-12-01T10:00:00Z', version: '0.10.111', area: 'storage', code: 'backup_failed', count: 1 },
    { hour: '2026-12-01T12:00:00Z', version: '0.10.111', area: 'scan', code: 'endpoint_rejected', http_status: 403, count: 2 },
  ],
};

function mount(start: ProblemHistory, overrides: Partial<DiagnosticsCapability> = {}, shared: boolean | null = null) {
  const state = { history: start };
  const transport = {
    getDiagnostics: vi.fn(async () => state.history),
    setDiagnosticsEnabled: vi.fn(async (enabled: boolean) => (state.history = { ...state.history, enabled, entries: enabled ? state.history.entries : [] })),
    clearDiagnostics: vi.fn(async () => (state.history = { ...state.history, entries: [] })),
    ...overrides,
  };
  render(DiagnosticsSettings, { props: { transport, shared } });
  return { transport, state };
}

const box = () => screen.getByRole('checkbox', { name: /Keep a problem history/ }) as HTMLInputElement;
const ready = () => waitFor(() => expect(box().disabled).toBe(false));

describe('problem history settings', () => {
  it.each([
    [true, /sends the codes once a day; turning this off stops that too/],
    [false, /Your sharing level does not send it/],
  ])('says whether the sharing level sends it (%s)', async (shared, text) => {
    mount(recorded, {}, shared);
    await ready();
    expect(screen.getByText(text)).toBeTruthy();
    cleanup();
    // Unread, it claims neither.
    mount(recorded);
    await ready();
    expect(screen.queryByText(/sharing level/)).toBeNull();
  });

  it('says it is on and lists the newest problem first', async () => {
    mount(recorded);
    await ready();
    expect(box().checked).toBe(true);
    expect(screen.getByText('3 in the last 7 days.')).toBeTruthy();
    expect([...document.querySelectorAll('.entries code')].map((code) => code.textContent)).toEqual(['scan.endpoint_rejected.403', 'storage.backup_failed']);
    expect(screen.getByText(/version 0\.10\.111 · 2 times$/)).toBeTruthy();
    expect(problemSignature(recorded.entries[0]!)).toBe('storage.backup_failed');
  });

  it('asks before clearing, with the safe choice focused, and Escape keeps the history', async () => {
    const { transport } = mount(recorded);
    await ready();
    await fireEvent.click(screen.getByRole('button', { name: 'Clear history' }));
    // A question the player asked for is not a caution; the delete button carries the red.
    expect(screen.getByRole('group', { name: /Delete the problem history/ }).dataset.tone).toBeUndefined();
    expect(screen.getByRole('button', { name: 'Delete history' }).classList.contains('bad')).toBe(true);
    const cancel = screen.getByRole('button', { name: 'Cancel' });
    await waitFor(() => expect(document.activeElement).toBe(cancel));
    await fireEvent.keyDown(cancel, { key: 'Escape' });
    expect(screen.queryByRole('button', { name: 'Delete history' })).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Clear history' })));
    expect(transport.clearDiagnostics).not.toHaveBeenCalled();

    await fireEvent.click(screen.getByRole('button', { name: 'Clear history' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Delete history' }));
    expect(await screen.findByText('None in the last 7 days.')).toBeTruthy();
    expect(transport.clearDiagnostics).toHaveBeenCalledTimes(1);
    await waitFor(() => expect(document.activeElement).toBe(box()));
  });

  it('asks before turning off a history that would be deleted, and stays on until then', async () => {
    const { transport } = mount(recorded);
    await ready();
    await fireEvent.click(box());
    expect(box().checked).toBe(true);
    expect(transport.setDiagnosticsEnabled).not.toHaveBeenCalled();
    await fireEvent.click(screen.getByRole('button', { name: 'Turn off and delete' }));
    await waitFor(() => expect(box().checked).toBe(false));
    expect(transport.setDiagnosticsEnabled).toHaveBeenCalledWith(false);
  });

  it('turns an empty history off and on without asking', async () => {
    const { transport } = mount({ ...recorded, entries: [] });
    await ready();
    await fireEvent.click(box());
    await waitFor(() => expect(box().checked).toBe(false));
    expect(transport.setDiagnosticsEnabled).toHaveBeenLastCalledWith(false);
    await fireEvent.click(box());
    await waitFor(() => expect(box().checked).toBe(true));
    expect(transport.setDiagnosticsEnabled).toHaveBeenLastCalledWith(true);
    expect(transport.setDiagnosticsEnabled).toHaveBeenCalledTimes(2);
  });

  it('shows what is left when turning off fails, and can try again', async () => {
    let attempts = 0;
    const { state } = mount(recorded, {
      setDiagnosticsEnabled: vi.fn(async (enabled: boolean) => {
        state.history = { ...state.history, enabled };
        if (attempts++ === 0) throw new Error('/home/someone');
        return (state.history = { ...state.history, entries: [] });
      }),
    });
    await ready();
    await fireEvent.click(box());
    await fireEvent.click(screen.getByRole('button', { name: 'Turn off and delete' }));
    const alert = await screen.findByRole('alert');
    expect(alert.textContent).toContain('could not be deleted');
    expect(alert.textContent).not.toContain('someone');
    expect(box().checked).toBe(false);
    expect(screen.getByText('3 in the last 7 days.')).toBeTruthy();

    const again = screen.getByRole('button', { name: 'Try again' });
    await new Promise(requestAnimationFrame);
    again.focus();
    await fireEvent.click(again);
    expect(await screen.findByText('None in the last 7 days.')).toBeTruthy();
    await waitFor(() => expect(screen.queryByRole('alert')).toBeNull());
    await waitFor(() => expect(document.activeElement).toBe(box()));
  });

  it('says when the history cannot be saved or read', async () => {
    mount({ ...recorded, saved: false });
    // Entries being lost is a failure, so it reads in red rather than as a caution.
    expect((await screen.findByText(/last only until TennoWorth closes/)).classList.contains('bad')).toBe(true);
    cleanup();
    const getDiagnostics = vi.fn<DiagnosticsCapability['getDiagnostics']>().mockRejectedValueOnce(new Error('busy')).mockResolvedValue(recorded);
    mount(recorded, { getDiagnostics });
    expect((await screen.findByRole('alert')).textContent).toContain('Could not read');
    await fireEvent.click(screen.getByRole('button', { name: 'Try again' }));
    await ready();
    expect(screen.queryByRole('alert')).toBeNull();
  });

  it('cannot be changed in a launch that records nothing', async () => {
    mount({ available: false, enabled: false, saved: false, entries: [] });
    expect(await screen.findByText(/not available in this launch/)).toBeTruthy();
    expect(box().disabled).toBe(true);
    expect(screen.queryByRole('button', { name: 'Clear history' })).toBeNull();
  });
});
