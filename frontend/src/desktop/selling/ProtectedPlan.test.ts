import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import ProtectedPlan from './ProtectedPlan.svelte';
import type { ProtectionController } from './protection.svelte';
import type { Allocation, ProtectionState } from '../../contracts/protection';

afterEach(cleanup);

const allocation = (owned: number, inUse: number, listed: number): Allocation =>
  ({ owned, protected: inUse, estimated: owned - inUse, listed, available: Math.max(0, owned - inUse - listed), own_listed: listed });

function mount(state: ProtectionState) {
  const controller = { state, savedPlan: state.plan, loading: false, saving: false, error: null, refresh: async () => {}, save: async () => true } as unknown as ProtectionController;
  return render(ProtectedPlan, { props: {
    controller, owned: new Map(), market: null, onconnect() {}, reserveCopies: 0, keepError: null,
    onsetKeep: async () => {}, unavailableCount: 0, unavailable: false, onscan() {},
  } });
}

// Native decides whether an allocation conflicts (ProtectionState.conflicts,
// tested in Rust); the status shows that verdict whatever the rows hold.
describe('ProtectedPlan status', () => {
  const base: ProtectionState = { plan: { reserves: {}, goal: null }, snapshot_id: 1, items: { barrel: allocation(3, 0, 1) }, ranked: {}, issues: [], conflicts: false, rows: {}, protectable: [], unknown: 0, unchecked: 0 };

  it('reports the rules applied when native finds no conflict', () => {
    const view = mount({ ...base, ranked: { arcane_energize: { 5: allocation(3, 1, 3) } } });
    expect(view.container.querySelector('.keep-status')?.textContent).toBe('✓ Applied');
  });

  it('asks for review when native reports a conflict', () => {
    const view = mount({ ...base, ranked: { arcane_energize: { 5: allocation(3, 1, 2) } }, conflicts: true });
    expect(view.container.querySelector('.keep-status')?.textContent).toBe('Some quantities need review');
    expect(view.container.querySelector('.ui-notice[data-tone="warn"]')).not.toBeNull();
  });
});
