import { asError, diagnosticError } from '../contracts/errors';
import { UPDATE_AVAILABLE_EVENT, UPDATE_PROGRESS_EVENT, type UpdateProgress, type UpdateStatus } from '../contracts/update';
// Desktop auto-update surface. Desktop-only by construction - every entry
// point invokes a Tauri command, so nothing here is reachable in the hosted
// build (the update banner renders only in desktop mode; the hosted SPA
// updates by redeploy). Deliberately NOT on the DesktopCapabilities seam:
// updates are a desktop-shell concern with no hosted analogue, like the tray.
//
// Contract with the Rust side (tennoworth-desktop/src/shell/update.rs): the
// check never rejects - `outcome` says whether it worked, and a failed check
// keeps an update found earlier. Only `installUpdate` can reject (download
// failure, bad signature), after the user clicked or turned automatic updates
// on; the caller shows the message and the running app is untouched.


import { resolveInvoke } from './runtime';

type Settled = { status: string; error: string | null };
let lastOperation: ({ operation: string } & Settled) | null = null;
export function updateDiagnostics() { return lastOperation ? { ...lastOperation } : null; }
async function trackedUpdate<T>(
  operation: string,
  command: string,
  settle: (result: T) => Settled = () => ({ status: 'completed', error: null }),
): Promise<T> {
  lastOperation = { operation, status: 'running', error: null };
  try {
    const result = await resolveInvoke()<T>(command);
    lastOperation = { operation, ...settle(result) };
    return result;
  } catch (error) {
    const failure = asError(error);
    lastOperation = { operation, status: 'failed', error: diagnosticError(failure) };
    throw failure;
  }
}

/** The last check's outcome - no network. Pull side of the mount handshake. */
export function updateStatus(): Promise<UpdateStatus> {
  return resolveInvoke()<UpdateStatus>('update_status');
}

/** Fetch the signed updater manifest now. Nothing is downloaded or installed. */
export function checkUpdate(): Promise<UpdateStatus> {
  return trackedUpdate<UpdateStatus>('check', 'check_update', ({ support, outcome }) => {
    if (support !== 'supported') return { status: 'skipped', error: null };
    if (outcome !== 'ok') return { status: 'failed', error: outcome };
    return { status: 'completed', error: null };
  });
}

/** Download + install the pending update: on click, or under automatic updates. */
export async function installUpdate(): Promise<void> {
  await trackedUpdate('install', 'install_update');
}

/** Relaunch to switch to the installed version ("apply on restart"). */
export async function restartApp(): Promise<void> {
  await trackedUpdate('restart', 'restart_app');
}

/**
 * Push side: the Rust launch check emits this when it finds an update.
 * Registration is best-effort (no-op when the event API is absent) because the
 * mount also pulls updateStatus() - an emit that beat the listener is never
 * lost, and a check that finishes after mount still lands here.
 */
export function onUpdateAvailable(cb: (s: UpdateStatus) => void): () => void {
  return listenForTauriEvent(UPDATE_AVAILABLE_EVENT, cb);
}

/** Download progress while `installUpdate` runs. */
export function onUpdateProgress(cb: (p: UpdateProgress) => void): () => void {
  return listenForTauriEvent(UPDATE_PROGRESS_EVENT, cb);
}

/**
 * Register a Rust-emitted event listener. Best-effort: the hosted build has no
 * Tauri event API, so a missing listen is a silent no-op and a rejected
 * registration is swallowed - both are the expected shape for the "desktop
 * enhancement in a browser app" split this app lives in. The returned
 * function is safe to call before asynchronous registration finishes.
 */
export function listenForTauriEvent<T>(event: string, cb: (payload: T) => void): () => void {
  // SAFETY: Tauri's webview injects __TAURI__.event.listen at runtime; the cast
  // only names that injected shape for the optional read below.
  const w = globalThis as unknown as {
    __TAURI__?: {
      event?: {
        listen?: (
          name: string,
          handler: (e: { payload: T }) => void,
        ) => Promise<unknown>;
      };
    };
  };
  const listen = w.__TAURI__?.event?.listen;
  if (!listen) return () => {};

  let disposed = false;
  let unlisten: (() => void) | undefined;
  void listen(event, (e) => {
    if (!disposed) cb(e.payload);
  })
    .then((registered) => {
      if (typeof registered !== 'function') return;
      if (disposed) {
        registered();
      } else {
        unlisten = registered as () => void;
      }
    })
    .catch(() => {});

  return () => {
    if (disposed) return;
    disposed = true;
    // Teardown is best-effort for the same reason registration is.
    try {
      unlisten?.();
    } catch {
      // A failed unlisten cannot be retried or change the listener's state.
    }
    unlisten = undefined;
  };
}

export function updateNotes(): Promise<import('../contracts/update').UpdateNotesStatus> {
  return resolveInvoke()('update_notes');
}
export function acknowledgeUpdateNotes(version: string): Promise<void> {
  return resolveInvoke()('acknowledge_update_notes', { version });
}
export function updateNotesCanPresent(): Promise<boolean> {
  return resolveInvoke()('update_notes_can_present');
}
