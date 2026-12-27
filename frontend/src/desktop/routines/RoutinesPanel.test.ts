import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, screen, waitFor } from '@testing-library/svelte';
import { renderDesktop as render } from '../../dev/preview/render-desktop';
import type { Market } from '../../contracts/data';
import type { StateStore } from '../../contracts/state-store';
import RoutinesPanel from './RoutinesPanel.svelte';
import { RoutineController } from './controller.svelte';

afterEach(cleanup);

function store(): StateStore {
  const values = new Map<string, string>();
  return {
    mode: 'local', hydrate: async () => {},
    getSetting: key => values.get(key) ?? null,
    setSetting: async (key, value) => { values.set(key, value); },
    loadSnapshot: async () => null, saveSnapshot: async () => {}, clearSnapshot: async () => {},
  };
}

const NOW = Date.parse('2026-09-14T12:00:00Z');

function renderMonthly(state: StateStore = store()) {
  render(RoutinesPanel, { props: { routine: new RoutineController(state, NOW), market: null, onopencalendar: () => {}, now: NOW } });
  return fireEvent.click(screen.getByRole('button', { name: 'Monthly' }));
}

async function addGoals(...texts: string[]) {
  const add = screen.getByLabelText('Add a monthly goal');
  for (const text of texts) {
    await fireEvent.input(add, { target: { value: text } });
    await fireEvent.click(screen.getByRole('button', { name: 'Add goal' }));
  }
}

function goalTitles(): (string | null)[] {
  return [...document.querySelectorAll('.checklist-items .task-copy strong')].map(node => node.textContent);
}

// jsdom reports a zero-size box, which would make every pointer position the
// bottom half and hide the top-half branch.
function stubRowHeight(row: HTMLElement, height: number): void {
  row.getBoundingClientRect = () => ({ top: 100, height, bottom: 100 + height, left: 0, right: 0, width: 0, x: 0, y: 100, toJSON: () => ({}) }) as DOMRect;
}

// jsdom has no DragEvent, so testing-library falls back to a plain Event and
// drops clientY - which the drop geometry depends on.
function dragAt(type: string, clientY: number): MouseEvent {
  return new MouseEvent(type, { clientY, bubbles: true, cancelable: true });
}

describe('RoutinesPanel', () => {
  it('links to Calendar for what is coming instead of listing it', async () => {
    const onopencalendar = vi.fn();
    const market = { baro: { activation: '2099-01-01T00:00:00Z', expiry: '2099-01-03T00:00:00Z', location: 'Pluto Relay' }, de: { deals: [{ item: 'Lex', expiry: '2099-01-01T00:00:00Z' }] } } as unknown as Market;
    render(RoutinesPanel, { props: { routine: new RoutineController(store(), NOW), market, now: NOW, onopencalendar } });
    expect(screen.queryByText(/Darvo/)).toBeNull();
    await fireEvent.click(screen.getByRole('button', { name: 'Open calendar' }));
    expect(onopencalendar).toHaveBeenCalledOnce();
  });

  it('shows selectable daily tasks by default and persists completion', async () => {
    const state = store();
    render(RoutinesPanel, { props: { routine: new RoutineController(state, NOW), market: null, onopencalendar: () => {}, now: NOW } });
    const tribute = screen.getByRole('checkbox', { name: /Claim the Daily Tribute/ }) as HTMLInputElement;
    expect(tribute.checked).toBe(false);
    expect(screen.getByText('0 of 5 complete')).toBeTruthy();
    await fireEvent.click(tribute);
    await waitFor(() => expect(screen.getByText('1 of 5 complete')).toBeTruthy());
    expect(state.getSetting('routine-checklist')).toContain('login-tribute');
  });

  it('adds a game activity to the weekly list and takes it out of the picker', async () => {
    const state = store();
    render(RoutinesPanel, { props: { routine: new RoutineController(state, NOW), market: null, onopencalendar: () => {}, now: NOW } });
    await fireEvent.click(screen.getByRole('button', { name: 'Weekly' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Add The Icebind' }));
    expect(await screen.findByRole('checkbox', { name: /The Icebind/ })).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Add The Icebind' })).toBeNull();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Add 1999 Calendar' })));
    expect(state.getSetting('routine-checklist')).toContain('icebind');
  });

  it('removes a daily item, offers it again, and keeps focus on the next remove', async () => {
    render(RoutinesPanel, { props: { routine: new RoutineController(store(), NOW), market: null, onopencalendar: () => {}, now: NOW } });
    await fireEvent.click(screen.getByRole('button', { name: 'Remove Claim the Daily Tribute' }));
    await waitFor(() => expect(screen.queryByRole('checkbox', { name: /Claim the Daily Tribute/ })).toBeNull());
    expect(screen.getByRole('button', { name: 'Add Claim the Daily Tribute' })).toBeTruthy();
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Remove Keep the Foundry busy' })));
    expect(screen.getByText('0 of 4 complete')).toBeTruthy();
  });

  it('adds a custom item and stops offering adds at the cap', async () => {
    render(RoutinesPanel, { props: { routine: new RoutineController(store(), NOW), market: null, onopencalendar: () => {}, now: NOW } });
    const field = screen.getByLabelText('Add your own item') as HTMLInputElement;
    for (let i = 1; i <= 15; i += 1) {
      await fireEvent.input(field, { target: { value: `Errand ${i}` } });
      await fireEvent.click(screen.getByRole('button', { name: 'Add item' }));
    }
    expect(await screen.findByRole('checkbox', { name: /Errand 15/ })).toBeTruthy();
    expect(field.value).toBe('');
    expect(screen.getByText('Up to 20 items. Remove one to add another.')).toBeTruthy();
    expect(field.disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Add Fill the daily Focus cap' }) as HTMLButtonElement).disabled).toBe(true);
  });

  it('moves a daily item with up and down and keeps focus on it', async () => {
    const state = store();
    render(RoutinesPanel, { props: { routine: new RoutineController(state, NOW), market: null, onopencalendar: () => {}, now: NOW } });
    expect((screen.getByRole('button', { name: 'Move Claim the Daily Tribute up' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Move Complete the Sortie down' }) as HTMLButtonElement).disabled).toBe(true);
    await fireEvent.click(screen.getByRole('button', { name: 'Move Complete the Sortie up' }));
    await waitFor(() => expect(goalTitles().slice(3)).toEqual(['Complete the Sortie', 'Check Steel Path Incursions']));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Move Complete the Sortie up' })));
    expect(JSON.parse(state.getSetting('routine-checklist')!).lists.daily.at(3)).toBe('sortie');
  });

  it('drags a weekly item to the top', async () => {
    render(RoutinesPanel, { props: { routine: new RoutineController(store(), NOW), market: null, onopencalendar: () => {}, now: NOW } });
    await fireEvent.click(screen.getByRole('button', { name: 'Weekly' }));
    const rows = [...document.querySelectorAll<HTMLElement>('.checklist-items li')];
    const handles = [...document.querySelectorAll<HTMLElement>('[data-drag-handle]')];
    stubRowHeight(rows[0], 100);
    await fireEvent.dragStart(handles[2]);
    await fireEvent(rows[0], dragAt('drop', 105));
    await waitFor(() => expect(goalTitles()).toEqual(['Review Nightwave acts', 'Maroo’s Ayatan Treasure Hunt', 'Archon Hunt']));
  });

  it('keeps the keyboard in the field after an add, and on the limit note once the list is full', async () => {
    render(RoutinesPanel, { props: { routine: new RoutineController(store(), NOW), market: null, onopencalendar: () => {}, now: NOW } });
    const field = screen.getByLabelText('Add your own item') as HTMLInputElement;
    for (let i = 1; i <= 15; i += 1) {
      field.focus();
      await fireEvent.input(field, { target: { value: `Errand ${i}` } });
      await fireEvent.keyDown(field, { key: 'Enter' });
      if (i < 15) await waitFor(() => expect(document.activeElement).toBe(field));
    }
    await waitFor(() => expect(document.activeElement).toBe(screen.getByText('Up to 20 items. Remove one to add another.')));
  });

  it('opens an edit in its field, saves on Enter and cancels on Escape', async () => {
    render(RoutinesPanel, { props: { routine: new RoutineController(store(), NOW), market: null, onopencalendar: () => {}, now: NOW } });
    await fireEvent.click(screen.getByRole('button', { name: 'Edit Keep the Foundry busy' }));
    const field = screen.getByLabelText('Item text') as HTMLInputElement;
    await waitFor(() => expect(document.activeElement).toBe(field));
    await fireEvent.input(field, { target: { value: 'Never saved' } });
    await fireEvent.keyDown(field, { key: 'Escape' });
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Edit Keep the Foundry busy' })));
    await fireEvent.click(screen.getByRole('button', { name: 'Edit Keep the Foundry busy' }));
    await fireEvent.input(screen.getByLabelText('Item text'), { target: { value: 'Build Forma every day' } });
    await fireEvent.keyDown(screen.getByLabelText('Item text'), { key: 'Enter' });
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Edit Build Forma every day' })));
  });

  it('adds a monthly goal on Enter and keeps the field for the next one', async () => {
    await renderMonthly();
    const field = screen.getByLabelText('Add a monthly goal') as HTMLInputElement;
    field.focus();
    await fireEvent.input(field, { target: { value: 'List three ranked mods' } });
    await fireEvent.keyDown(field, { key: 'Enter' });
    await waitFor(() => expect(goalTitles()).toEqual(['List three ranked mods']));
    expect(field.value).toBe('');
    await waitFor(() => expect(document.activeElement).toBe(field));
  });

  it('marks a ticked item as completed in the page language, as text', async () => {
    render(RoutinesPanel, { props: { routine: new RoutineController(store(), NOW), market: null, onopencalendar: () => {}, now: NOW } });
    await fireEvent.click(screen.getAllByRole('checkbox')[0]);
    expect(document.querySelector('.checklist-items li.done')?.textContent).toContain('Completed');
  });

  it('edits a built-in daily item into the player\'s own item and returns focus to it', async () => {
    render(RoutinesPanel, { props: { routine: new RoutineController(store(), NOW), market: null, onopencalendar: () => {}, now: NOW } });
    await fireEvent.click(screen.getByRole('button', { name: 'Edit Keep the Foundry busy' }));
    await fireEvent.input(screen.getByLabelText('Item text'), { target: { value: 'Build Forma every day' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save item' }));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Edit Build Forma every day' })));
    expect(goalTitles()[1]).toBe('Build Forma every day');
    expect(screen.getByRole('button', { name: 'Add Keep the Foundry busy' })).toBeTruthy();
  });

  it('offers personal monthly goals without inventing a game reset', async () => {
    await renderMonthly();
    expect(screen.getByText(/not a Warframe reset schedule/)).toBeTruthy();
    expect(screen.getByText(/Add a monthly goal to build/)).toBeTruthy();
    await addGoals('Prepare three ranked mods');
    expect(await screen.findByRole('checkbox', { name: /Prepare three ranked mods/ })).toBeTruthy();
    expect((screen.getByLabelText('Add a monthly goal') as HTMLInputElement).value).toBe('');
  });

  it('ticks goals independently and renames one without touching the other', async () => {
    await renderMonthly();
    await addGoals('List ranked mods', 'Prepare Prime sets');

    const first = screen.getByRole('checkbox', { name: /List ranked mods/ }) as HTMLInputElement;
    const second = screen.getByRole('checkbox', { name: /Prepare Prime sets/ }) as HTMLInputElement;
    await fireEvent.click(first);
    await waitFor(() => expect(screen.getByText('1 of 2 complete')).toBeTruthy());
    expect(second.checked).toBe(false);

    await fireEvent.click(screen.getByRole('button', { name: 'Edit List ranked mods' }));
    await fireEvent.input(screen.getByLabelText('Goal text'), { target: { value: 'List four ranked mods' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save goal' }));
    await waitFor(() => expect(screen.getByRole('checkbox', { name: /List four ranked mods/ })).toBeTruthy());
    expect(screen.queryByRole('checkbox', { name: /List ranked mods/ })).toBeNull();
    expect(screen.getByText('0 of 2 complete')).toBeTruthy();
  });

  it('abandons an edit on cancel', async () => {
    await renderMonthly();
    await addGoals('List ranked mods');
    await fireEvent.click(screen.getByRole('button', { name: 'Edit List ranked mods' }));
    await fireEvent.input(screen.getByLabelText('Goal text'), { target: { value: 'Discarded' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(screen.getByRole('checkbox', { name: /List ranked mods/ })).toBeTruthy();
    expect(screen.queryByText('Discarded')).toBeNull();
  });

  it('removes only the chosen goal and shows the empty state when the last one goes', async () => {
    const state = store();
    await renderMonthly(state);
    await addGoals('List ranked mods', 'Prepare Prime sets');

    await fireEvent.click(screen.getByRole('button', { name: 'Remove Prepare Prime sets' }));
    await waitFor(() => expect(screen.queryByRole('checkbox', { name: /Prepare Prime sets/ })).toBeNull());
    expect(screen.getByRole('checkbox', { name: /List ranked mods/ })).toBeTruthy();

    await fireEvent.click(screen.getByRole('button', { name: 'Remove List ranked mods' }));
    await waitFor(() => expect(screen.getByText(/Add a monthly goal to build/)).toBeTruthy());
    expect(JSON.parse(state.getSetting('routine-checklist')!).monthlyGoals).toEqual([]);
  });

  it('reorders goals with up and down controls and disables the ends', async () => {
    await renderMonthly();
    await addGoals('First goal', 'Second goal', 'Third goal');
    expect((screen.getByRole('button', { name: 'Move First goal up' }) as HTMLButtonElement).disabled).toBe(true);
    expect((screen.getByRole('button', { name: 'Move Third goal down' }) as HTMLButtonElement).disabled).toBe(true);

    await fireEvent.click(screen.getByRole('button', { name: 'Move Third goal up' }));
    await waitFor(() => expect(goalTitles()).toEqual(['First goal', 'Third goal', 'Second goal']));
    await fireEvent.click(screen.getByRole('button', { name: 'Move First goal down' }));
    await waitFor(() => expect(goalTitles()).toEqual(['Third goal', 'First goal', 'Second goal']));
  });

  it('keeps focus in the list after a remove', async () => {
    await renderMonthly();
    await addGoals('First goal', 'Second goal');

    await fireEvent.click(screen.getByRole('button', { name: 'Remove First goal' }));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Remove Second goal' })));

    await fireEvent.click(screen.getByRole('button', { name: 'Remove Second goal' }));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByLabelText('Add a monthly goal')));
  });

  it('returns focus to the row after an edit finishes', async () => {
    await renderMonthly();
    await addGoals('First goal', 'Second goal');

    await fireEvent.click(screen.getByRole('button', { name: 'Edit First goal' }));
    await fireEvent.input(screen.getByLabelText('Goal text'), { target: { value: 'Renamed goal' } });
    await fireEvent.click(screen.getByRole('button', { name: 'Save goal' }));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Edit Renamed goal' })));

    await fireEvent.click(screen.getByRole('button', { name: 'Edit Second goal' }));
    await fireEvent.click(screen.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Edit Second goal' })));
  });

  it('falls back to the other direction when a move disables the control it used', async () => {
    await renderMonthly();
    await addGoals('First goal', 'Second goal');

    await fireEvent.click(screen.getByRole('button', { name: 'Move Second goal up' }));
    await waitFor(() => expect(goalTitles()).toEqual(['Second goal', 'First goal']));
    await waitFor(() => expect(document.activeElement).toBe(screen.getByRole('button', { name: 'Move Second goal down' })));
  });

  it('reorders goals by dragging a handle onto the top half of another row', async () => {
    await renderMonthly();
    await addGoals('First goal', 'Second goal', 'Third goal');
    const rows = [...document.querySelectorAll<HTMLElement>('.checklist-items li')];
    const handles = [...document.querySelectorAll<HTMLElement>('[data-drag-handle]')];
    expect(handles).toHaveLength(3);
    expect(rows[0].draggable).toBe(false);
    stubRowHeight(rows[0], 100);

    await fireEvent.dragStart(handles[2]);
    await fireEvent(rows[0], dragAt('dragover', 105));
    expect(rows[0].classList.contains('drop-before')).toBe(true);
    await fireEvent(rows[0], dragAt('drop', 105));
    await waitFor(() => expect(goalTitles()).toEqual(['Third goal', 'First goal', 'Second goal']));
    expect((screen.getByRole('checkbox', { name: /First goal/ }) as HTMLInputElement).checked).toBe(false);
    expect(rows[0].classList.contains('drop-before')).toBe(false);
  });

  it('marks a drop at the end of the list and clears the marking when the drag ends', async () => {
    await renderMonthly();
    await addGoals('First goal', 'Second goal');
    const rows = [...document.querySelectorAll<HTMLElement>('.checklist-items li')];
    const handles = [...document.querySelectorAll<HTMLElement>('[data-drag-handle]')];
    stubRowHeight(rows[1], 100);

    await fireEvent.dragStart(handles[0]);
    await fireEvent(rows[1], dragAt('dragover', 180));
    const list = document.querySelector('.checklist-items')!;
    expect(list.classList.contains('drop-end')).toBe(true);

    await fireEvent.dragEnd(handles[0]);
    expect(list.classList.contains('drop-end')).toBe(false);
    expect(goalTitles()).toEqual(['First goal', 'Second goal']);
  });

  it('leaves the order alone when a drag ends outside a row', async () => {
    await renderMonthly();
    await addGoals('First goal', 'Second goal');
    const handles = [...document.querySelectorAll<HTMLElement>('[data-drag-handle]')];

    await fireEvent.dragStart(handles[1]);
    await fireEvent.dragEnd(handles[1]);
    expect(goalTitles()).toEqual(['First goal', 'Second goal']);
    expect(document.querySelector('.checklist-items')!.className).not.toContain('drop-end');
  });
});
