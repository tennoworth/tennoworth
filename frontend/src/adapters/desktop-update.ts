import { diagnosticError } from '../contracts/errors';
import { UPDATE_AVAILABLE_EVENT, UPDATE_PROGRESS_EVENT, type UpdateProgress, type UpdateStatus } from '../contracts/update';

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
    lastOperation = { operation, status: 'failed', error: diagnosticError(error) };
    throw error;
  }
}

export function updateStatus(): Promise<UpdateStatus> {
  return resolveInvoke()<UpdateStatus>('update_status');
}

export function checkUpdate(): Promise<UpdateStatus> {
  return trackedUpdate<UpdateStatus>('check', 'check_update', ({ support, outcome }) => {
    if (support !== 'supported') return { status: 'skipped', error: null };
    if (outcome !== 'ok') return { status: 'failed', error: outcome };
    return { status: 'completed', error: null };
  });
}

export async function installUpdate(): Promise<void> {
  await trackedUpdate('install', 'install_update');
}

export async function restartApp(): Promise<void> {
  await trackedUpdate('restart', 'restart_app');
}

export function onUpdateAvailable(cb: (s: UpdateStatus) => void): () => void {
  return listenForTauriEvent(UPDATE_AVAILABLE_EVENT, cb);
}

export function onUpdateProgress(cb: (p: UpdateProgress) => void): () => void {
  return listenForTauriEvent(UPDATE_PROGRESS_EVENT, cb);
}

export function listenForTauriEvent<T>(event: string, cb: (payload: T) => void): () => void {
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
    try {
      unlisten?.();
    } catch {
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
