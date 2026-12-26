

export const UPDATE_CHECK_INTERVAL_MS = 30 * 60 * 1000;

export const LATEST_RELEASE_URL = 'https://github.com/tennoworth/tennoworth/releases/latest';


export const UPDATE_SUPPORT = [
  'supported',
  'appimage_required',
  'disabled_test_build',
] as const;

export type UpdateSupport = (typeof UPDATE_SUPPORT)[number];


/** How the last check ended (`UpdateCheckOutcome` in update.rs). */
export const UPDATE_CHECK_OUTCOMES = [
  'not_checked',
  'ok',
  'offline',
  'rejected',
  'invalid_manifest',
  'unavailable',
] as const;

export type UpdateCheckOutcome = (typeof UPDATE_CHECK_OUTCOMES)[number];


export interface UpdateStatus {
  /** False until the launch check (or a manual check) has completed, whether or not it worked. */
  checked: boolean;
  /** Only `ok` means this version is current. */
  outcome: UpdateCheckOutcome;
  /** True beside a failed outcome when an earlier check found the update. */
  available: boolean;
  support: UpdateSupport;
  current_version: string;
  version: string | null;
  notes: string | null;
  /** Linux only: the glibc this build needs and the one this system has. */
  linux_requirement?: LinuxRequirement | null;
}

export interface LinuxRequirement {
  glibc_required: string;
  glibc_found: string | null;
}


/** Event name the Rust close-with-tray path emits so the SPA shows its once-ever tray banner. */
export { TRAY_HINT_EVENT } from './generated/desktop';

/** Event name the Rust launch check emits when it finds an update. */
export { UPDATE_AVAILABLE_EVENT } from './generated/desktop';

/** Event name `install_update` emits while it downloads. */
export { UPDATE_PROGRESS_EVENT } from './generated/desktop';

/** One paced report from the download (`UpdateProgress` in update.rs). */
export interface UpdateProgress {
  downloaded: number;
  /** Null when the server sent no size. */
  total: number | null;
  /** The download is complete and the installer is running. */
  finished: boolean;
}

export interface UpdateChange {
  id: string;
  kind: 'improved' | 'fixed' | 'action';
  title: string;
  body: string;
  platforms: Array<'windows' | 'linux'>;
  supersedes: string[];
}
export interface UpdateRelease { version: string; date: string; changes: UpdateChange[] }
export interface UpdateNotesStatus {
  current_version: string;
  previous_version: string | null;
  auto_show: boolean;
  earlier_version_unknown: boolean;
  partial_history: boolean;
  releases: UpdateRelease[];
  changes: UpdateChange[];
}
export interface UpdateNotesServices {
  updateNotes(): Promise<UpdateNotesStatus>;
  acknowledgeUpdateNotes(version: string): Promise<void>;
  updateNotesCanPresent(): Promise<boolean>;
}
