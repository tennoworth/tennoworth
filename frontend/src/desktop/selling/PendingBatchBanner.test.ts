import { afterEach, describe, expect, it } from 'vitest';
import { cleanup, render } from '@testing-library/svelte';
import PendingBatchBanner from './PendingBatchBanner.svelte';
import type { PendingPlan } from '../../contracts/data';
import type { ListingController, WfmAccessController } from './controller.svelte';

afterEach(cleanup);

function plan(statuses: PendingPlan['items'][number]['status'][]): PendingPlan {
  return {
    plan_id: 'p', started_at: '2026-09-21T10:00:00Z',
    items: statuses.map((status, index) => ({ slug: `item-${index}`, platinum: 12, quantity: 1, order_type: 'sell' as const, visible: false, status })),
  };
}

function edge(listing: Partial<ListingController>): string[] {
  render(PendingBatchBanner, { props: {
    listing: { pendingPlan: null, resumePhase: 'idle', resumeResults: [], resumeError: null, durabilityError: null, resumeUnresolved: false, ...listing } as unknown as ListingController,
    marketAccess: { mutationsBlocked: false } as WfmAccessController,
    onorders: () => {},
    nameOf: (slug: string) => slug,
  } });
  const banner = document.querySelector('.pending-banner')!;
  return ['act', 'uncertain', 'failed'].filter((name) => banner.classList.contains(name));
}

// The edge carries the phase: a batch to resume is an action, listings whose
// outcome is unknown are a caution, and anything that failed is red.
describe('pending batch banner edge', () => {
  it('is an action while a batch waits to resume', () => {
    expect(edge({ pendingPlan: plan(['ok', 'pending']) })).toEqual(['act']);
  });
  it('is a caution while some listings may be live', () => {
    expect(edge({ pendingPlan: plan(['pending', 'uncertain_mutation']) })).toEqual(['uncertain']);
  });
  it('is red when the batch could not be saved', () => {
    expect(edge({ pendingPlan: plan(['ok', 'pending']), durabilityError: 'Disk full' })).toEqual(['failed']);
  });
  it('is red when a finished batch could not be cleared', () => {
    expect(edge({ pendingPlan: plan(['ok']) })).toEqual(['failed']);
  });
  it('is red when resuming failed', () => {
    expect(edge({ pendingPlan: plan(['pending']), resumePhase: 'error', resumeError: 'Network down' })).toEqual(['failed']);
  });
  it('is plain while resuming and once done', () => {
    expect(edge({ pendingPlan: plan(['pending']), resumePhase: 'running' })).toEqual([]);
    cleanup();
    expect(edge({ resumePhase: 'done', resumeResults: [] })).toEqual([]);
  });
});
