import type { SharingStatus } from '../../contracts/sharing';

/** Which sentence says what is shared. A level that is on is not always sent:
 *  a damaged record stops a kind, and Diagnostics need the problem history. */
export function sharingSentence(status: SharingStatus, historyOff: boolean) {
  if (status.blocked.length) return 'sharing.now.blocked' as const;
  if (status.diagnostics && historyOff) return 'sharing.now.historyOff' as const;
  return `sharing.now.${status.level ?? 'pricesOnly'}` as const;
}
