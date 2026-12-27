import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import ProtectedPlan from './ProtectedPlan.svelte';
import { ProtectionController } from './protection.svelte';
import type { Allocation, ProtectionState } from '../../contracts/protection';
import { ipcAnswer } from '../../dev/testing/test-utils';
import starts from '../../../../tests/fixtures/keep-settings/new-rule-start.json';
import released from '../../../../tests/fixtures/keep-settings/released.json';

afterEach(cleanup);

const allocation = (owned: number, inUse: number, listed: number): Allocation =>
  ({ owned, protected: inUse, estimated: owned - inUse, listed, available: Math.max(0, owned - inUse - listed) });

function mount(state: ProtectionState) {
  const controller = { state, savedPlan: state.plan, loading: false, saving: false, error: null, refresh: async () => {}, save: async () => null } as unknown as ProtectionController;
  return render(ProtectedPlan, { props: {
    controller, owned: new Map(), market: null, onconnect() {}, reserveCopies: 0,
    unavailableCount: 0, unavailable: false, onscan() {},
  } });
}

// Native decides whether an allocation conflicts (ProtectionState.conflicts,
// tested in Rust); the status shows that verdict whatever the rows hold.
describe('ProtectedPlan status', () => {
  const base: ProtectionState = { plan: { reserves: {}, goal: null }, snapshot_id: 1, items: { barrel: allocation(3, 0, 1) }, ranked: {}, issues: [], conflicts: false, rows: {}, protectable: [], unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false, listings_checked: { count: 0, of: 0 }, unchecked_why: null, own_sets: {} };

  it('reports the rules applied when native finds no conflict', () => {
    const view = mount({ ...base, ranked: { arcane_energize: { 5: allocation(3, 1, 3) } } });
    expect(view.container.querySelector('.keep-status')?.textContent).toBe('✓ Applied');
  });

  it('asks for review when native reports a conflict', () => {
    const view = mount({ ...base, ranked: { arcane_energize: { 5: allocation(3, 1, 2) } }, conflicts: true });
    expect(view.container.querySelector('.keep-status')?.textContent).toBe('Some quantities need review');
    expect(view.container.querySelector('.ui-notice[data-tone="warn"]')).not.toBeNull();
  });

  it('points to My orders, in a neutral tone, when listings may exceed what is owned', () => {
    const view = mount({ ...base, may_conflict: true });
    expect(view.container.querySelector('.keep-status')?.textContent).toBe('Some listings may need a check');
    expect(view.container.querySelector('.keep-status.verified')).toBeNull();
    const notice = [...view.container.querySelectorAll('.ui-notice')].find((el) => el.textContent?.includes('Check them in My orders'));
    expect(notice?.getAttribute('data-tone')).toBeNull();
  });

  // Listings no verdict measured are no proof the rules hold.
  it('stops short of Applied while no listing could be checked', () => {
    const view = mount({ ...base, listings_unchecked: true });
    expect(view.container.querySelector('.keep-status')?.textContent).toBe('Applied · your listings could not be checked against the scan');
    expect(view.container.querySelector('.keep-status.verified')).toBeNull();
  });

  // The scan's own reason, when it gives one: the game says the inventory
  // changed, and only a scan checks the listings again.
  it('says the inventory changed since the scan when that is why', () => {
    const view = mount({ ...base, listings_unchecked: true, unchecked_why: 'inventory_changed' });
    expect(view.container.querySelector('.keep-status')?.textContent).toBe('Applied · inventory changed since your last scan - scan to check listings');
    expect(view.container.querySelector('.keep-status.verified')).toBeNull();
  });

  // A listing made or raised since the scan is checked by the next one; a
  // rank-0 listing no scan measures is not counted (native's listings_checked).
  it('says how many listings were checked when some changed since the scan', () => {
    const view = mount({ ...base, listings_checked: { count: 2, of: 3 } });
    expect(view.container.querySelector('.keep-status')?.textContent).toBe('Applied · 2 of 3 listings checked against your last scan; the others changed since it');
    expect(view.container.querySelector('.keep-status.verified')).toBeNull();
    view.unmount();
    const none = mount({ ...base, listings_checked: { count: 0, of: 3 } });
    expect(none.container.querySelector('.keep-status')?.textContent).toBe('Applied · your listings changed since your last scan - scan to check them');
    none.unmount();
    const every = mount({ ...base, listings_checked: { count: 3, of: 3 } });
    expect(every.container.querySelector('.keep-status.verified')?.textContent).toBe('✓ Applied');
  });
});

// Native says which items can be kept (ProtectionState.protectable): a fish
// held only in sizes is kept as the fish, and a ranked row is not offered.
describe('ProtectedPlan choices and details', () => {
  const row = (slug: string, name: string, extra = {}) => ({ slug, name, count: 2, type: 'Misc', subtype: null, kept_lvl: null, leveled: 0, ...extra });
  const owned = new Map([
    ['murkray|small', row('murkray', 'Murkray', { subtype: 'small' })], ['murkray|large', row('murkray', 'Murkray', { subtype: 'large' })],
    ['barrel|', row('barrel', 'Barrel')], ['arcane_energize||5', row('arcane_energize', 'Arcane Energize', { rank: 5, in_use: 1 })],
  ]);
  const state: ProtectionState = { plan: { reserves: {}, goal: null }, snapshot_id: 1, issues: [], conflicts: false, rows: {}, unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false, listings_checked: { count: 0, of: 0 }, unchecked_why: null, own_sets: {},
    items: { barrel: allocation(2, 0, 0), murkray: allocation(4, 0, 0) }, ranked: { arcane_energize: { 5: allocation(2, 1, 1) } }, protectable: ['barrel', 'murkray'] };
  const open = (props: Record<string, unknown> = {}) => {
    const controller = { state, savedPlan: state.plan, loading: false, saving: false, error: null, editRequests: 0, readSettings: async () => ({ plan: state.plan, keep_copies: 0, keep_ranked: false }), refresh: async () => {}, save: async () => null } as unknown as ProtectionController;
    return render(ProtectedPlan, { props: { controller, owned, market: null, onconnect() {}, reserveCopies: 0, unavailableCount: 0, unavailable: false, onscan() {}, ...props } });
  };

  it('offers the items native can keep, a fish by its name', async () => {
    HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
    const view = open();
    (view.getByRole('button', { name: 'Change what I keep' }) as HTMLButtonElement).click();
    const picker = await view.findByRole('combobox', { name: 'Item to keep' });
    picker.click();
    const options = (await view.findAllByRole('option')).map(option => option.textContent?.trim());
    expect(options).toEqual(['Choose an owned item', 'Barrel', 'Murkray']);
  });

  // The editor reads the saved settings itself, so it never waits for the
  // quantities or shows less than what is stored.
  describe('saved settings', () => {
    type Settings = { plan: { reserves: Record<string, number>; goal: string | null } | null; keep_copies: number | null; keep_ranked: boolean | null };
    async function editor(read: () => Promise<Settings>, market: Record<string, unknown> = { items: { barrel: {}, murkray: {} } }, rows = owned) {
      HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
      HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.open = false; };
      const save = vi.fn(async () => {});
      // The quantities never arrive: warframe.market is slow or unreachable.
      const controller = new ProtectionController({ desktopProtectionState: () => new Promise(() => {}), desktopKeepSettings: read, desktopSaveProtectionPlan: save });
      const view = open({ controller, reserveCopies: 0, market, owned: rows });
      const press = async (name: string) => fireEvent.click(await view.findByRole('button', { name }));
      const pick = async (name: string) => {
        await fireEvent.click(await view.findByRole('combobox', { name: 'Item to keep' }));
        await fireEvent.click(await view.findByRole('option', { name }));
      };
      await press('Change what I keep');
      await view.findByRole('button', { name: 'Cancel' });
      const extra = (name: string) => view.getByRole('spinbutton', { name: `Copies of ${name} to keep` }) as HTMLInputElement;
      return { view, save, press, pick, extra, controller };
    }

    // tests/fixtures/keep-settings holds rows the released app wrote; Rust
    // reads the same file, so these are the settings those rows open as.
    describe('from the released app', () => {
      const open = () => editor(async () => ipcAnswer({ ...released.settings, keep_ranked: false }), { ...released.market, items: { ...released.market.items, barrel: {} } });

      it('saves them back unchanged', async () => {
        const { save, press } = await open();
        await press('Save keep rules');
        expect(save).toHaveBeenLastCalledWith(released.settings.plan, null, null);
      });

      it('changes only what the player edits', async () => {
        const { save, press, pick, extra, view } = await open();
        await pick('Barrel');
        await fireEvent.input(extra('Barrel'), { target: { value: '2' } });
        await fireEvent.input(extra('Primed Flow'), { target: { value: '7' } });
        await fireEvent.input(view.getByLabelText('Copies of every item'), { target: { value: '3' } });
        await press('Save keep rules');
        expect(save).toHaveBeenLastCalledWith({ ...released.settings.plan, reserves: { ...released.settings.plan.reserves, barrel: 2, primed_flow: 7 } }, 3, null);
      });
    });

    it('adds a chosen item at once, and only points to one that has a rule', async () => {
      const { view, save, press, pick, extra } = await editor(async () => ({ plan: { reserves: { barrel: 10 }, goal: null }, keep_copies: 1, keep_ranked: false }));
      await pick('Barrel');
      expect(extra('Barrel').value).toBe('10');
      await vi.waitFor(() => expect(document.activeElement).toBe(extra('Barrel')));
      await pick('Murkray');
      expect(extra('Murkray').value).toBe('2');
      await vi.waitFor(() => expect(document.activeElement).toBe(extra('Murkray')));
      expect((view.getByLabelText('Copies of every item') as HTMLInputElement).value).toBe('1');
      expect(view.queryByRole('button', { name: 'Set quantity' })).toBeNull();
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith({ reserves: { barrel: 10, murkray: 2 }, goal: null }, null, null);
    });

    it('says when a rule changes nothing, and leaves stored rules alone', async () => {
      const { view, save, press, pick, extra } = await editor(async () => ({ plan: { reserves: { barrel: 1 }, goal: null }, keep_copies: 1, keep_ranked: false }));
      const note = (name: string) => extra(name).closest('li')!.textContent!.includes('Copies of every item already keeps this many');
      // Stored before, and doing nothing: it says so and keeps its number.
      expect([extra('Barrel').value, note('Barrel')]).toEqual(['1', true]);
      await pick('Murkray');
      expect([extra('Murkray').value, note('Murkray')]).toEqual(['2', false]);
      await fireEvent.input(extra('Murkray'), { target: { value: '2' } });
      await fireEvent.input(view.getByLabelText('Copies of every item'), { target: { value: '4' } });
      expect([note('Barrel'), note('Murkray')]).toEqual([true, true]);
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith({ reserves: { barrel: 1, murkray: 2 }, goal: null }, 4, null);
    });

    // Rust checks the same cases: that native answers `native`, that the start
    // keeps one more copy than that or, with none left, holds them all alone.
    const PART_SET = { test_set: { name: 'Test', parts: [{ slug: 'part', component_name: 'Part', quantity: 2 }] } };
    const held = (count: number, leveled: number) => new Map([['part|', row('part', 'Part', { count, leveled })], ['part||5', row('part', 'Part', { rank: 5, count: 9 })]]);
    const kept = (view: { container: HTMLElement }) => view.container.textContent!.includes('Every copy you own is already kept.');
    describe.each([['the quantities read', true], ['no quantities yet', false]] as const)('a new rule with %s', (_, answered) => {
      // A trade since the scan is native's to know.
      it.each(starts.cases.filter(c => answered || !c.traded).map(c => [c.name, c] as const))('starts where native keeps the item: %s', async (_, c) => {
        const plan = { reserves: {}, goal: c.set_parts ? 'test_set' : null };
        const { view, controller, pick, extra, press, save } = await editor(async () => ({ plan, keep_copies: c.every, keep_ranked: true }), { items: { part: {} }, set_to_parts: PART_SET }, held(c.count, c.leveled));
        if (answered) controller.state = { ...state, plan, items: { part: { ...allocation(0, 0, 0), ...c.native } }, protectable: ['part'] };
        await pick('Part');
        expect(extra('Part').value).toBe(String(c.start));
        expect(kept(view)).toBe(c.start === 0);
        expect(view.container.textContent!.includes('this rule changes nothing now')).toBe(c.start > 0 && c.native.protected >= c.native.owned);
        await press('Save keep rules');
        expect(save).toHaveBeenLastCalledWith({ ...plan, reserves: c.start ? { part: c.start } : {} }, null, null);
      });
    });

    it('still keeps an item picked while every copy was kept, once the count of every item drops', async () => {
      let stored: Settings = { plan: { reserves: {}, goal: null }, keep_copies: 1, keep_ranked: false };
      const { view, save, pick, press } = await editor(async () => ipcAnswer(stored), { items: { part: {} } }, held(1, 0));
      save.mockImplementation((async (plan: Settings['plan'], copies: number | null) => { stored = { plan: plan ?? stored.plan, keep_copies: copies ?? stored.keep_copies, keep_ranked: stored.keep_ranked }; }) as never);
      await pick('Part');
      await press('Save keep rules');
      await press('Change what I keep');
      await fireEvent.input(await view.findByLabelText('Copies of every item'), { target: { value: '0' } });
      await press('Save keep rules');
      expect(stored).toEqual({ plan: { reserves: { part: 1 }, goal: null }, keep_copies: 0, keep_ranked: false });
    });

    it('counts an item again without the saved rule just removed', async () => {
      const plan = { reserves: { part: 3 }, goal: null };
      const { controller, pick, press, extra } = await editor(async () => ({ plan, keep_copies: 1, keep_ranked: false }), { items: { part: {} } }, held(5, 0));
      controller.state = { ...state, plan, items: { part: allocation(5, 3, 0) }, protectable: ['part'] };
      expect(extra('Part').value).toBe('3');
      await press('Remove Part');
      await pick('Part');
      expect(extra('Part').value).toBe('2');
    });

    it('works an untouched start out again for a new set or count, and leaves every other number', async () => {
      const market = { items: { part: {}, barrel: {}, murkray: {} }, set_to_parts: PART_SET };
      const rows = new Map([...held(2, 0), ...owned]);
      const { view, pick, extra } = await editor(async () => ({ plan: { reserves: { barrel: 1 }, goal: null }, keep_copies: 1, keep_ranked: false }), market, rows);
      const every = (value: string) => fireEvent.input(view.getByLabelText('Copies of every item'), { target: { value } });
      const goal = async (name: string) => {
        await fireEvent.click(view.getByRole('combobox', { name: 'Keep parts for a set' }));
        await fireEvent.click(await view.findByRole('option', { name }));
      };
      await pick('Part');
      await pick('Murkray');
      expect(extra('Part').value).toBe('2');
      await goal('Test');
      expect(extra('Part').value).toBe('0');
      expect(kept(view)).toBe(true);
      await goal('No crafting goal');
      expect(extra('Part').value).toBe('2');
      await every('0');
      expect([extra('Part').value, extra('Murkray').value]).toEqual(['1', '1']);
      await fireEvent.input(extra('Part'), { target: { value: '7' } });
      await goal('Test');
      await every('1');
      expect([extra('Part').value, extra('Murkray').value, extra('Barrel').value]).toEqual(['7', '2', '1']);
    });

    it('says that neither number protects ranked mods and arcanes', async () => {
      const { view } = await editor(async () => ({ plan: { reserves: {}, goal: null }, keep_copies: 1, keep_ranked: false }));
      const note = view.getByText('Neither this number nor an item rule protects ranked mods and arcanes. Sell can offer any that are not in use.');
      expect(view.getByLabelText('Copies of every item').compareDocumentPosition(note) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(note.compareDocumentPosition(view.getByRole('combobox', { name: 'Item to keep' })) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
      expect(view.queryByText(/Leveled copies/)).toBeNull();
    });

    it('keeps the suggestion through Try again', async () => {
      let answer: Settings | null = { plan: { reserves: {}, goal: null }, keep_copies: 0, keep_ranked: false };
      const { view, press, controller } = await editor(async () => { if (!answer) throw new Error('database is locked'); return answer; });
      const settings = answer;
      await press('Cancel');
      answer = null;
      controller.requestEdit(1);
      await view.findByRole('button', { name: 'Try again' });
      answer = settings;
      await press('Try again');
      expect((await view.findByLabelText('Copies of every item') as HTMLInputElement).value).toBe('1');
      expect(view.getByText(/A suggestion, not saved yet/)).toBeTruthy();
    });

    it('goes from a quantity back to the search on Enter, and saves nothing', async () => {
      const { view, save, extra, pick } = await editor(async () => ({ plan: { reserves: {}, goal: null }, keep_copies: 0, keep_ranked: false }));
      await pick('Barrel');
      await vi.waitFor(() => expect(document.activeElement).toBe(extra('Barrel')));
      // The Enter that chose the item is still held.
      await fireEvent.keyDown(extra('Barrel'), { key: 'Enter', repeat: true });
      expect(document.activeElement).toBe(extra('Barrel'));
      await fireEvent.input(extra('Barrel'), { target: { value: '' } });
      await fireEvent.keyDown(extra('Barrel'), { key: 'Enter' });
      expect(document.activeElement).toBe(extra('Barrel'));
      expect(view.getByRole('alert').textContent).toBe('Choose a whole quantity from 0 to 1000000.');
      await fireEvent.input(extra('Barrel'), { target: { value: '3' } });
      await fireEvent.keyDown(extra('Barrel'), { key: 'Enter' });
      expect(document.activeElement).toBe(view.getByRole('searchbox', { name: 'Find an owned item' }));
      const copies = view.getByLabelText('Copies of every item');
      await fireEvent.keyDown(copies, { key: 'Enter', repeat: true });
      expect(save).not.toHaveBeenCalled();
      await fireEvent.keyDown(copies, { key: 'Enter' });
      expect(save).toHaveBeenCalledWith({ reserves: { barrel: 3 }, goal: null }, null, null);
    });

    it('opens on a suggested count without storing it, and only over a stored 0', async () => {
      const stored = { plan: { reserves: {}, goal: null }, keep_copies: 0 as number | null, keep_ranked: false };
      const { view, save, press, controller } = await editor(async () => ipcAnswer(stored));
      const copies = () => view.getByLabelText('Copies of every item') as HTMLInputElement;
      const suggest = async () => { await press('Cancel'); controller.requestEdit(1); await view.findByRole('button', { name: 'Cancel' }); };
      expect(copies().value).toBe('0');
      await suggest();
      expect(copies().value).toBe('1');
      expect(view.getByText('A suggestion, not saved yet. It applies once you press Save keep rules.')).toBeTruthy();
      await press('Cancel');
      expect(save).not.toHaveBeenCalled();
      await press('Change what I keep');
      expect((await view.findByLabelText('Copies of every item') as HTMLInputElement).value).toBe('0');
      expect(view.queryByText(/A suggestion/)).toBeNull();
      for (const keep of [3, null]) {
        stored.keep_copies = keep;
        await suggest();
        expect(copies().value).toBe(keep === null ? '' : '3');
        expect(view.queryByText(/A suggestion/)).toBeNull();
      }
      stored.keep_copies = 0;
      await suggest();
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith({ reserves: {}, goal: null }, 1, null);
    });

    it('saves nothing while any rule has no whole quantity', async () => {
      const { view, save, press, extra } = await editor(async () => ({ plan: { reserves: { barrel: 10, murkray: 2 }, goal: null }, keep_copies: 1, keep_ranked: false }));
      for (const bad of ['', '1.5', '-1', '1000001']) {
        await fireEvent.input(extra('Murkray'), { target: { value: bad } });
        await press('Save keep rules');
        expect(extra('Murkray').getAttribute('aria-invalid'), bad).toBe('true');
        expect(extra('Barrel').getAttribute('aria-invalid')).toBeNull();
        expect(document.activeElement).toBe(extra('Murkray'));
        expect(view.getByRole('alert').textContent).toBe('Choose a whole quantity from 0 to 1000000.');
      }
      expect(save).not.toHaveBeenCalled();
    });

    // An older build's count can be past today's limit; it goes back as it is.
    it('keeps a rule for an item the market data dropped, and says why nothing of it is listed', async () => {
      const { view, save, press } = await editor(async () => ({ plan: { reserves: { barrel: 1, retired_part: 2000000 }, goal: null }, keep_copies: 1, keep_ranked: false }));
      const row = (await view.findByRole('button', { name: 'Remove Retired Part' })).closest('li')!;
      expect(row.textContent).toContain('Retired Part ×2000000');
      expect(row.textContent).toContain('Not on the market now');
      expect(row.querySelector('input')).toBeNull();
      expect(view.getByRole('button', { name: 'Remove Barrel' }).closest('li')!.textContent).not.toContain('Not on the market');
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith({ reserves: { barrel: 1, retired_part: 2000000 }, goal: null }, null, null);
    });

    it('removes a rule, and the cursor goes to the item picker after the last one', async () => {
      const { view, save, press } = await editor(async () => ({ plan: { reserves: { retired_part: 5 }, goal: null }, keep_copies: 1, keep_ranked: false }));
      await press('Remove Retired Part');
      await vi.waitFor(() => expect(document.activeElement).toBe(view.getByRole('combobox', { name: 'Item to keep' })));
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith({ reserves: {}, goal: null }, null, null);
    });

    it('shows a refused save where the player is looking', async () => {
      const scrolled = vi.fn();
      HTMLElement.prototype.scrollIntoView = function (this: HTMLElement) { scrolled(this.id); };
      const { view, save, press } = await editor(async () => ({ plan: { reserves: {}, goal: null }, keep_copies: 1, keep_ranked: false }));
      save.mockRejectedValueOnce(new Error('Wait for the current listing operation.'));
      await press('Save keep rules');
      expect((await view.findByRole('alert')).textContent).toBe('Wait for the current listing operation.');
      await vi.waitFor(() => expect(scrolled).toHaveBeenCalledWith('keep-error'));
    });

    // The quantities fail for the same reason, and the strip says so too.
    it.each([
      ['the rules', { plan: null, keep_copies: 0, keep_ranked: false }, 'Your saved item rules and crafting goal cannot be read'],
      ['the count', { plan: { reserves: {}, goal: null }, keep_copies: null, keep_ranked: false }, 'Your saved number of copies cannot be read'],
      ['the ranked choice', { plan: { reserves: {}, goal: null }, keep_copies: 1, keep_ranked: null }, 'Your saved choice for ranked mods and arcanes cannot be read'],
    ])('says once that %s cannot be read', async (_, settings, message) => {
      const { view, controller } = await editor(async () => settings);
      controller.error = 'Protected plan could not be read. Review protection before selling.';
      await view.findByText(new RegExp(message));
      const dialog = view.container.querySelector('dialog')!;
      expect(dialog.querySelectorAll('[data-tone="bad"]')).toHaveLength(1);
    });

    it('leaves rules that cannot be read alone unless told to replace them and the goal', async () => {
      const { view, save, press, pick } = await editor(async () => ({ plan: null, keep_copies: 0, keep_ranked: false }));
      const notice = await view.findByText(/cannot be read/);
      expect(notice.textContent).toContain('crafting goal');
      expect(view.queryByRole('combobox', { name: 'Keep parts for a set' })).toBeNull();
      expect(view.queryByText('No saved crafting goal')).toBeNull();
      await fireEvent.input(view.getByLabelText('Copies of every item'), { target: { value: '2' } });
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith(null, 2, null);
      await press('Change what I keep');
      await fireEvent.click(await view.findByRole('checkbox', { name: 'Replace my saved item rules and crafting goal' }));
      await pick('Murkray');
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith({ reserves: { murkray: 1 }, goal: null }, null, null);
    });

    describe('ranked mods and arcanes', () => {
      const plan = { reserves: {}, goal: null };
      const off = 'Neither this number nor an item rule protects ranked mods and arcanes.';
      const on = 'on top of the unranked ones: first those in use, then the highest ranks.';
      const box = (view: { getByRole: (role: 'checkbox', options: { name: string }) => HTMLElement }) => view.getByRole('checkbox', { name: 'Also keep ranked mods and arcanes' }) as HTMLInputElement;

      it('is off as stored, says so, and saves only what the player changes', async () => {
        const { view, save, press } = await editor(async () => ({ plan, keep_copies: 1, keep_ranked: false }));
        expect(box(view).checked).toBe(false);
        expect(view.container.textContent).toContain(off);
        await fireEvent.click(box(view));
        expect(view.container.textContent).toContain(on);
        expect(view.container.textContent).not.toContain(off);
        await press('Save keep rules');
        expect(save).toHaveBeenLastCalledWith(plan, null, true);
      });

      it('opens ticked when it is on, and can be switched off again', async () => {
        const { view, save, press } = await editor(async () => ({ plan, keep_copies: 1, keep_ranked: true }));
        expect(box(view).checked).toBe(true);
        expect(view.container.textContent).toContain(on);
        await press('Save keep rules');
        expect(save).toHaveBeenLastCalledWith(plan, null, null);
        await press('Change what I keep');
        await fireEvent.click(await view.findByRole('checkbox', { name: 'Also keep ranked mods and arcanes' }));
        await press('Save keep rules');
        expect(save).toHaveBeenLastCalledWith(plan, null, false);
      });

      it('says a choice that cannot be read holds listing, and saves it ticked', async () => {
        const { view, save, press, controller } = await editor(async () => ({ plan: null, keep_copies: 1, keep_ranked: null }));
        controller.error = 'The setting for keeping ranked mods and arcanes is invalid.';
        await view.findByText(/Your saved choice for ranked mods and arcanes cannot be read/);
        expect(view.container.querySelector('dialog')!.textContent).not.toContain(controller.error);
        expect(box(view).checked).toBe(true);
        await press('Save keep rules');
        expect(save).toHaveBeenLastCalledWith(null, null, true);
      });

      // The nine ranked copies owned are counted apart from the unranked ones.
      it('changes nothing for unranked copies or an item rule', async () => {
        const { view, pick, extra } = await editor(async () => ({ plan, keep_copies: 1, keep_ranked: false }), { items: { part: {} } }, held(3, 0));
        const covered = () => view.container.textContent!.includes('this rule changes nothing now');
        await fireEvent.click(box(view));
        await pick('Part');
        expect(extra('Part').value).toBe('2');
        await fireEvent.input(extra('Part'), { target: { value: '1' } });
        expect(covered()).toBe(true);
        await fireEvent.click(box(view));
        expect(covered()).toBe(true);
      });

      it('says it keeps nothing while the number is 0', async () => {
        const { view } = await editor(async () => ({ plan, keep_copies: 0, keep_ranked: false }));
        const zero = 'Copies of every item is 0, so this keeps no ranked copies yet. Set it to 1 or more.';
        const says = () => [off, on, zero].filter(text => view.container.textContent!.includes(text));
        const every = (value: string) => fireEvent.input(view.getByLabelText('Copies of every item'), { target: { value } });
        expect(says()).toEqual([off]);
        await fireEvent.click(box(view));
        expect(says()).toEqual([zero]);
        await every('1');
        expect(says()).toEqual([on]);
        await every('');
        expect(says()).toEqual([on]);
      });

      it('keeps the choice when the save is refused', async () => {
        const { view, save, press } = await editor(async () => ({ plan, keep_copies: 1, keep_ranked: false }));
        save.mockRejectedValueOnce(new Error('database is locked'));
        await fireEvent.click(box(view));
        await press('Save keep rules');
        expect((await view.findByRole('alert')).textContent).toContain('database is locked');
        expect(box(view).checked).toBe(true);
      });
    });

    it('offers nothing to save until the settings are read', async () => {
      let answer: Settings | null = null;
      const { view, press } = await editor(async () => { if (!answer) throw new Error('database is locked'); return answer; });
      expect((await view.findByRole('alert')).textContent).toContain('could not be read');
      expect(view.queryByRole('button', { name: 'Save keep rules' })).toBeNull();
      answer = { plan: { reserves: { barrel: 3 }, goal: null }, keep_copies: 0, keep_ranked: false };
      await press('Try again');
      expect((await view.findByRole('spinbutton', { name: 'Copies of Barrel to keep' }) as HTMLInputElement).value).toBe('3');
      expect(view.queryByRole('alert')).toBeNull();
    });
  });

  it.each([[true, 1, '1 copy of each item, plus 1 ranked copy of each mod and arcane'], [true, 2, '2 copies of each item, plus 2 ranked copies of each mod and arcane'], [true, 0, '0 copies of each item'], [false, 1, '1 copy of each item']])('sums up in the strip what is kept: ranked %s, %i copies', (savedRanked, reserveCopies, text) => {
    const controller = { state, savedPlan: state.plan, savedRanked, loading: false, saving: false, error: null, editRequests: 0 } as unknown as ProtectionController;
    const view = open({ controller, reserveCopies });
    expect(view.container.querySelector('.keep-rules')!.textContent!.split(' · ')[0]).toBe(text);
  });

  it('lists ranked copies in the quantity details', () => {
    const view = open();
    const cells = [...view.container.querySelectorAll('tbody tr td:first-child')].map(cell => cell.textContent);
    expect(cells).toEqual(['Arcane Energize · rank 5', 'Barrel', 'Murkray']);
  });
});

// A goal whose set the market data no longer resolves: the notice asks for
// another goal, and choosing the same set again cannot work, so it says so.
describe('ProtectedPlan with an unresolved goal', () => {
  const market = { items: {}, set_to_parts: { ash_prime_set: { name: 'Ash Prime', parts: [{ slug: 'ash_prime_blueprint', component_name: 'Blueprint', quantity: 1 }] } } } as never;
  const state: ProtectionState = { plan: { reserves: {}, goal: 'ash_prime_set' }, snapshot_id: 1, issues: [], conflicts: false, rows: {}, unknown: 0, unchecked: 0, may_conflict: false, listings_unchecked: false, listings_checked: { count: 0, of: 0 }, unchecked_why: null, own_sets: {},
    items: {}, ranked: {}, protectable: [], goal_unresolved: true };
  const open = (over: Partial<ProtectionState> = {}) => {
    const next = { ...state, ...over };
    const controller = { state: next, savedPlan: next.plan, loading: false, saving: false, error: null, editRequests: 0, readSettings: async () => ({ plan: next.plan, keep_copies: 0, keep_ranked: false }), refresh: async () => {}, save: async () => null } as unknown as ProtectionController;
    return render(ProtectedPlan, { props: { controller, owned: new Map(), market, onconnect() {}, reserveCopies: 0, unavailableCount: 0, unavailable: false, onscan() {} } });
  };

  it('labels the saved goal unresolved even while the market still lists its set', async () => {
    HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
    const view = open();
    (view.getByRole('button', { name: 'Change what I keep' }) as HTMLButtonElement).click();
    const picker = await view.findByRole('combobox', { name: 'Keep parts for a set' });
    picker.click();
    const options = (await view.findAllByRole('option')).map(option => option.textContent?.trim());
    expect(options).toContain('Ash Prime · recipe unresolved');
    expect(options).not.toContain('Ash Prime');
  });

  it('still shows a listing conflict under the goal notice', () => {
    const view = open({ conflicts: true });
    expect(view.container.querySelector('.ui-notice[data-tone="bad"]')?.textContent).toContain('choose another goal or none');
    expect(view.container.querySelector('.ui-notice[data-tone="warn"]')).not.toBeNull();
  });
});
