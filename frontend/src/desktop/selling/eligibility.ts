/**
 * When a listing batch may be sent, and what the button should offer instead.
 * This is the app's listing gate: a wrong precedence either blocks a user who
 * could list or lets them post with a quantity nobody verified.
 */
import { t } from '../../i18n/i18n.svelte';

export interface EligibilityInputs {
  /** A game scan produced the displayed inventory. */
  hasSnapshot: boolean;
  pullingInventory: boolean;
  /** The protection allocation describes the displayed inventory. */
  allocationMatches: boolean;
  hasProtection: boolean;
  /** Snapshot the protection state was computed against. */
  protectionSnapshotId: number | null;
  /** Snapshot currently displayed. */
  nativeSnapshotId: number | null;
  /** The saved crafting goal's recipe no longer resolves, so nothing can be
   *  listed until the player reviews it; guidance still estimates. */
  goalUnresolved: boolean;
  /** A protection read failed, so its numbers cannot be trusted. */
  protectionError: string | null;
  /** The account can make listing requests without another unlock. */
  wfmUnlocked: boolean;
  /** A sign-in is saved, so Unlock opens it rather than asking to sign in. */
  wfmSignedIn?: boolean;
  /** Listable rows whose copies native could not place. */
  unknown: number;
  /** Listable rows native placed without current WFM listings. */
  unchecked: number;
}

/**
 * Why a listing batch cannot be sent, or null when it can.
 *
 * Ordered by how fundamental the problem is, because each message names a
 * different next action and only one can be shown. A scan in progress outranks a
 * protection problem because the protection read is about to be replaced; a
 * missing allocation outranks a stale snapshot id because there is nothing to
 * compare.
 */
export function listingBlockReason(inputs: EligibilityInputs): string | null {
  if (!inputs.hasSnapshot) {
    return t('listing.block.noScan');
  }
  if (inputs.pullingInventory) {
    return t('listing.block.scanning');
  }
  if (!inputs.allocationMatches || !inputs.hasProtection) {
    return t('listing.block.noProtection');
  }
  if (inputs.protectionSnapshotId !== inputs.nativeSnapshotId) {
    return t('listing.block.staleScan');
  }
  if (inputs.goalUnresolved) {
    return t('listing.block.goalUnresolved');
  }
  if (inputs.protectionError || inputs.unknown) {
    return t('listing.block.someUnknown');
  }
  if (!inputs.wfmUnlocked) {
    return t(inputs.wfmSignedIn ? 'listing.block.unlock' : 'listing.block.connect');
  }
  if (inputs.unchecked) {
    return t('listing.block.unchecked');
  }
  return null;
}

/** What the listing button does, which is also how the user clears the gate. */
export type ListingAction = 'scan' | 'recheck' | 'keep' | 'listings';
export function listingAction(inputs: EligibilityInputs): ListingAction {
  if (!inputs.hasSnapshot) return 'scan';
  if (!inputs.allocationMatches || !inputs.hasProtection) return 'recheck';
  if (inputs.protectionSnapshotId !== inputs.nativeSnapshotId) return 'scan';
  if (inputs.goalUnresolved) return 'keep';
  return inputs.protectionError || inputs.unknown ? 'recheck' : 'listings';
}

const ACTION_LABEL = { scan: 'listing.action.scan', recheck: 'listing.action.recheck', keep: 'listing.action.reviewGoal', listings: 'sell.checkListings' } as const;

export function listingActionLabel(inputs: EligibilityInputs): string {
  const action = listingAction(inputs);
  // The listings check starts with the dialog the account needs, so say that.
  if (action === 'listings' && !inputs.wfmUnlocked) return t(inputs.wfmSignedIn ? 'listing.action.unlock' : 'listing.action.signIn');
  return t(ACTION_LABEL[action]);
}
