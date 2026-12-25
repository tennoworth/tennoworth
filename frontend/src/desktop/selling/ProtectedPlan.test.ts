import { afterEach, describe, expect, it, vi } from 'vitest';
import { cleanup, fireEvent, render } from '@testing-library/svelte';
import ProtectedPlan from './ProtectedPlan.svelte';
import { ProtectionController } from './protection.svelte';
import type { Allocation, ProtectionState } from '../../contracts/protection';

afterEach(cleanup);

const allocation = (owned: number, inUse: number, listed: number): Allocation =>
  ({ owned, protected: inUse, estimated: owned - inUse, listed, available: Math.max(0, owned - inUse - listed) });

function mount(state: ProtectionState) {
  const controller = { state, savedPlan: state.plan, loading: false, saving: false, error: null, refresh: async () => {}, save: async () => null } as unknown as ProtectionController;
  return render(ProtectedPlan, { props: {
    controller, owned: new Map(), market: null, onconnect() {}, reserveCopies: 0, keepError: null,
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
    const controller = { state, savedPlan: state.plan, loading: false, saving: false, error: null, editRequests: 0, readSettings: async () => ({ plan: state.plan, keep_copies: 0 }), refresh: async () => {}, save: async () => null } as unknown as ProtectionController;
    return render(ProtectedPlan, { props: { controller, owned, market: null, onconnect() {}, reserveCopies: 0, keepError: null, unavailableCount: 0, unavailable: false, onscan() {}, ...props } });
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
    type Settings = { plan: { reserves: Record<string, number>; goal: string | null } | null; keep_copies: number | null };
    async function editor(read: () => Promise<Settings>) {
      HTMLDialogElement.prototype.showModal ??= function (this: HTMLDialogElement) { this.open = true; };
      HTMLDialogElement.prototype.close ??= function (this: HTMLDialogElement) { this.open = false; };
      const save = vi.fn(async () => {});
      // The quantities never arrive: warframe.market is slow or unreachable.
      const controller = new ProtectionController({ desktopProtectionState: () => new Promise(() => {}), desktopKeepSettings: read, desktopSaveProtectionPlan: save });
      const view = open({ controller, reserveCopies: 0, market: { items: { barrel: {}, murkray: {} } } });
      const press = async (name: string) => fireEvent.click(await view.findByRole('button', { name }));
      const pick = async (name: string) => {
        await fireEvent.click(await view.findByRole('combobox', { name: 'Item to keep' }));
        await fireEvent.click(await view.findByRole('option', { name }));
      };
      await press('Change what I keep');
      return { view, save, press, pick };
    }

    it('shows the saved rule of a chosen item while the quantities are still being read', async () => {
      const { view, save, press, pick } = await editor(async () => ({ plan: { reserves: { barrel: 10 }, goal: null }, keep_copies: 1 }));
      await pick('Barrel');
      expect((view.getByLabelText('Extra copies') as HTMLInputElement).value).toBe('10');
      expect((view.getByLabelText('Copies of every item') as HTMLInputElement).value).toBe('1');
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith({ reserves: { barrel: 10 }, goal: null }, null);
    });

    it('shows and removes a rule for an item the market data dropped', async () => {
      const { view, save, press } = await editor(async () => ({ plan: { reserves: { retired_part: 5 }, goal: null }, keep_copies: 1 }));
      await view.findByText('Retired Part ×5');
      await press('Remove Retired Part');
      await vi.waitFor(() => expect(document.activeElement).toBe(view.getByRole('combobox', { name: 'Item to keep' })));
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith({ reserves: {}, goal: null }, null);
    });

    it('leaves rules that cannot be read alone unless told to replace them and the goal', async () => {
      const { view, save, press, pick } = await editor(async () => ({ plan: null, keep_copies: 0 }));
      const notice = await view.findByText(/cannot be read/);
      expect(notice.textContent).toContain('crafting goal');
      expect(view.queryByRole('combobox', { name: 'Keep parts for a set' })).toBeNull();
      expect(view.queryByText('No saved crafting goal')).toBeNull();
      await fireEvent.input(view.getByLabelText('Copies of every item'), { target: { value: '2' } });
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith(null, 2);
      await press('Change what I keep');
      await fireEvent.click(await view.findByRole('checkbox', { name: 'Replace my saved item rules and crafting goal' }));
      await pick('Murkray');
      await press('Save keep rules');
      expect(save).toHaveBeenLastCalledWith({ reserves: { murkray: 1 }, goal: null }, null);
    });

    it('offers nothing to save until the settings are read', async () => {
      let answer: Settings | null = null;
      const { view, press } = await editor(async () => { if (!answer) throw new Error('database is locked'); return answer; });
      expect((await view.findByRole('alert')).textContent).toContain('could not be read');
      expect(view.queryByRole('button', { name: 'Save keep rules' })).toBeNull();
      answer = { plan: { reserves: { barrel: 3 }, goal: null }, keep_copies: 0 };
      await press('Try again');
      await view.findByText('Barrel ×3');
      expect(view.queryByRole('alert')).toBeNull();
    });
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
    const controller = { state: next, savedPlan: next.plan, loading: false, saving: false, error: null, editRequests: 0, readSettings: async () => ({ plan: next.plan, keep_copies: 0 }), refresh: async () => {}, save: async () => null } as unknown as ProtectionController;
    return render(ProtectedPlan, { props: { controller, owned: new Map(), market, onconnect() {}, reserveCopies: 0, keepError: null, unavailableCount: 0, unavailable: false, onscan() {} } });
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
