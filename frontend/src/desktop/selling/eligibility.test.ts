import { describe, expect, it } from 'vitest';
import {
  listingBlockReason,
  listingActionLabel,
  type EligibilityInputs,
} from './eligibility';

function ready(over: Partial<EligibilityInputs> = {}): EligibilityInputs {
  return {
    hasSnapshot: true,
    pullingInventory: false,
    allocationMatches: true,
    hasProtection: true,
    protectionSnapshotId: 7,
    nativeSnapshotId: 7,
    goalUnresolved: false,
    protectionError: null,
    wfmUnlocked: true,
    unknown: 0,
    unchecked: 0,
    ...over,
  };
}

describe('listingBlockReason', () => {
  it.each([
    { name: 'signed out before unread listings', over: { wfmUnlocked: false, unchecked: 1 }, reason: 'Sign in to warframe.market to check your current listings before posting.' },
    { name: 'locked session before unread listings', over: { wfmUnlocked: false, wfmSignedIn: true, unchecked: 1 }, reason: 'Unlock warframe.market to check your current listings before posting.' },
    { name: 'unchecked rows', over: { unchecked: 1 }, reason: 'Current WFM listings could not be checked. Recheck before posting.' },
    { name: 'every row checked', over: { unchecked: 0 }, reason: null },
  ])('checks account and live-listing evidence: $name', ({ over, reason }) => {
    expect(listingBlockReason(ready(over))).toBe(reason);
  });

  it.each([
    { over: { hasSnapshot: false }, reason: /Scan the game/ },
    { over: { pullingInventory: true }, reason: /scan is in progress/ },
    { over: { allocationMatches: false }, reason: /protection is unavailable/ },
    { over: { protectionSnapshotId: 1 }, reason: /latest game scan/ },
    { over: { goalUnresolved: true }, reason: /crafting goal/ },
    { over: { protectionError: 'Unavailable' }, reason: /unavailable for some items/ },
    { over: { unknown: 1 }, reason: /unavailable for some items/ },
  ])('keeps earlier protection blockers ahead of account and live checks ($over)', ({ over, reason }) => {
    expect(listingBlockReason(ready({ wfmUnlocked: false, unchecked: 1, ...over }))).toMatch(reason);
  });

  it('lets a ready inventory through', () => {
    expect(listingBlockReason(ready())).toBeNull();
  });

  // The order matters: each message tells the user a different next action, so
  // when two conditions hold the more fundamental one has to win.
  it('reports the most fundamental blocker first', () => {
    // No snapshot outranks everything - nothing else can be evaluated.
    expect(
      listingBlockReason(
        ready({ hasSnapshot: false, pullingInventory: true, allocationMatches: false }),
      ),
    ).toMatch(/Scan the game/);

    // A scan in progress outranks a protection problem: the protection read is
    // about to be replaced.
    expect(listingBlockReason(ready({ pullingInventory: true, allocationMatches: false }))).toMatch(
      /scan is in progress/,
    );

    // Missing protection outranks a stale snapshot id.
    expect(
      listingBlockReason(
        ready({ hasProtection: false, protectionSnapshotId: 1, nativeSnapshotId: 7 }),
      ),
    ).toMatch(/protection is unavailable/);

    // A stale protection snapshot outranks unknown items.
    expect(
      listingBlockReason(
        ready({
          protectionSnapshotId: 1,
          unknown: 1,
        }),
      ),
    ).toMatch(/does not match the latest game scan/);

    // A failed protection read outranks an unknown quantity.
    expect(
      listingBlockReason(ready({ protectionError: 'ipc down', unknown: 1 })),
    ).toMatch(/unavailable for some items/);
  });

  // The goal blocks listing while every quantity is known as an estimate;
  // without its own reason the gate would fall through to "Check WFM
  // listings", which reruns the same failure.
  it('names the goal ahead of the listings it cannot check, and after the scan', () => {
    const goal = ready({ goalUnresolved: true, unchecked: 1 });
    expect(listingBlockReason(goal)).toMatch(/crafting goal/);
    expect(listingActionLabel(goal)).toBe('Review the goal');
    expect(listingBlockReason(ready({ goalUnresolved: true, protectionSnapshotId: 1 }))).toMatch(/latest game scan/);
  });

  it('distinguishes an allocation mismatch from a stale snapshot', () => {
    // Mismatched allocation means the protection numbers describe a different
    // inventory than the one on screen.
    expect(listingBlockReason(ready({ allocationMatches: false }))).toMatch(/protection is unavailable/);
    // Matching allocation with a different snapshot id is its own message.
    expect(listingBlockReason(ready({ protectionSnapshotId: 1 }))).toMatch(/latest game scan/);
  });

  // An item the allocation cannot place is a blocker even when everything else
  // is healthy: listing it would guess at a protected quantity.
  it('blocks when any listable row has no usable quantity', () => {
    expect(listingBlockReason(ready({ unknown: 1 }))).toMatch(/unavailable for some items/);
  });

  it('has nothing to say about an empty inventory', () => {
    expect(listingBlockReason(ready({ unknown: 0, unchecked: 0 }))).toBeNull();
  });
});

describe('listingActionLabel', () => {
  it('names the action that unblocks the gate', () => {
    expect(listingActionLabel({ hasSnapshot: false } as never)).toBe('Scan game');
    expect(listingActionLabel(ready())).toBe('Check WFM listings');
    // No protection read yet, or one that cannot be reconciled, means recheck.
    expect(listingActionLabel(ready({ allocationMatches: false }))).toBe('Recheck protection');
    expect(listingActionLabel(ready({ hasProtection: false }))).toBe('Recheck protection');
    // A different snapshot means the scan is what is out of date.
    expect(listingActionLabel(ready({ protectionSnapshotId: 1 }))).toBe('Scan game');
    expect(listingActionLabel(ready({ protectionError: 'x' }))).toBe('Recheck protection');
    expect(listingActionLabel(ready({ unknown: 1 }))).toBe('Recheck protection');
    // Nothing unknown means nothing to recheck, not a blocked gate.
    expect(listingActionLabel(ready({ unknown: 0 }))).toBe('Check WFM listings');
    // The listings check opens the account's dialog first, so it says which.
    expect(listingActionLabel(ready({ wfmUnlocked: false }))).toBe('Sign in to warframe.market');
    expect(listingActionLabel(ready({ wfmUnlocked: false, wfmSignedIn: true }))).toBe('Unlock warframe.market');
  });
});
