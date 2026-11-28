import { resolveInvoke } from './runtime';
import { listenForTauriEvent } from './desktop-update';

// The main window draws its own title bar (the status strip), so its buttons
// call the window plugin directly. Close goes through CloseRequested like the
// system button did, so it still hides to the tray.
const call = <T = void>(command: string) => resolveInvoke()<T>(`plugin:window|${command}`, { label: 'main' });

export interface WindowChrome {
  minimize(): Promise<void>;
  toggleMaximize(): Promise<void>;
  close(): Promise<void>;
  isMaximized(): Promise<boolean>;
  /** Called after every resize; maximizing is one. Returns a disposer. */
  onResized(cb: () => void): () => void;
}

export const windowChrome: WindowChrome = {
  minimize: () => call('minimize'),
  toggleMaximize: () => call('toggle_maximize'),
  close: () => call('close'),
  isMaximized: () => call<boolean>('is_maximized'),
  onResized: (cb) => listenForTauriEvent('tauri://resize', cb),
};
