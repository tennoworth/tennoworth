import { resolveInvoke } from './runtime';
import { listenForTauriEvent } from './desktop-update';

// The main window draws its own title bar (the status strip), so its buttons
// call the window plugin directly. Close goes through CloseRequested like the
// system button did, so it still hides to the tray.
const call = <T = void>(command: string, args: Record<string, unknown> = {}) => resolveInvoke()<T>(`plugin:window|${command}`, { label: 'main', ...args });

export type ResizeEdge = 'North' | 'NorthEast' | 'East' | 'SouthEast' | 'South' | 'SouthWest' | 'West' | 'NorthWest';

export interface WindowChrome {
  minimize(): Promise<void>;
  toggleMaximize(): Promise<void>;
  close(): Promise<void>;
  isMaximized(): Promise<boolean>;
  startResize(edge: ResizeEdge): Promise<void>;
  /** Called after every resize; maximizing is one. Returns a disposer. */
  onResized(cb: () => void): () => void;
}

export const windowChrome: WindowChrome = {
  minimize: () => call('minimize'),
  toggleMaximize: () => call('toggle_maximize'),
  close: () => call('close'),
  isMaximized: () => call<boolean>('is_maximized'),
  startResize: (edge) => call('start_resize_dragging', { value: edge }),
  onResized: (cb) => listenForTauriEvent('tauri://resize', cb),
};
