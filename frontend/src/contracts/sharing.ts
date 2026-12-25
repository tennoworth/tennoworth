import type { SharingLevel, SharingStatus } from './generated/desktop';

export type { SharingLevel, SharingStatus } from './generated/desktop';

/** Lowest first. Each level includes the ones before it. */
export const SHARING_LEVELS = ['nothing', 'count', 'prices', 'diagnostics'] as const satisfies readonly SharingLevel[];

export interface SharingCapability {
  getSharing(): Promise<SharingStatus>;
  /** Shares exactly what the level covers. When it rejects, whatever the level
   *  leaves out has stopped for this session, so read the status again. */
  setSharingLevel(level: SharingLevel): Promise<SharingStatus>;
  /** Extends an existing price consent to riven sales from now on. */
  includeRivenSales(): Promise<SharingStatus>;
  /** Send again what a damaged record stopped, from now on. Turns nothing on. */
  repairSharing(): Promise<SharingStatus>;
  /** Deletes this install's price reports from the weeks the service still holds raw. */
  erasePriceReports(): Promise<void>;
}
