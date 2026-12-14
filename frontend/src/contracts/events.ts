export { LIVE_TOP_PROGRESS_EVENT } from './generated/desktop';

export { WATCH_FIRED_EVENT } from './generated/desktop';

/** After a scan the app started on its own: the automatic scanner, or the tray's Rescan. */
export { INVENTORY_SCANNED_EVENT } from './generated/desktop';

export {
  TRADE_DETECTED_EVENT,
  LEDGER_CHANGED_EVENT,
  RECORDING_CHANGED_EVENT,
  ALLOWANCE_CHANGED_EVENT,
  NOTIFICATIONS_EVENT,
  MARKET_REFRESHED_EVENT,
  ANNOUNCEMENTS_CHANGED_EVENT,
} from './generated/desktop';

export { PRESENCE_CHANGED_EVENT } from './generated/desktop';

export { WATCH_OFFER_EVENT } from './generated/desktop';

export { RELIC_OVERLAY_UPDATE_EVENT, RELIC_OVERLAY_HIDE_EVENT } from './generated/desktop';

/** Confidence below which a reading is shown as "check name"; the Wayland
 *  overlay draws from the same Rust const. */
export { RELIC_RECOMMENDATION_CONFIDENCE } from './generated/desktop';
