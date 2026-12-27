import type { ToastMessage } from './Toast.svelte';

interface PushOptions {
  /** What the message is about, as `<subject>` or `<subject>:<action>`: a later
   *  success about the same thing clears a lingering error, and focus returns
   *  to that thing's control when the error goes. */
  about?: string;
  /** Fade even when it is an error, for input checks the player is still looking at. */
  fade?: boolean;
}

/** `lasting`: nothing but a success fades and no message replaces another, for
 *  results the player was not there to see. */
export function createToastQueue(duration: number, { lasting = false } = {}) {
  let toasts = $state<ToastMessage[]>([]);
  let sequence = 0;
  let disposed = false;
  const timers = new Map<number, number>();
  // A persistent error set aside while a fading one shows; it comes back
  // when the fading one goes, so a typo never hides an earlier failure.
  let held: ToastMessage | null = null;

  function remove(id: number): void {
    const timer = timers.get(id);
    if (timer !== undefined) {
      window.clearTimeout(timer);
      timers.delete(id);
    }
    toasts = toasts.filter(toast => toast.id !== id);
  }

  // However a fading error goes (its fade, ×, or its own action working),
  // the failure it covered comes back.
  function dismiss(id: number): void {
    const fadingError = toasts.some(toast => toast.id === id && toast.kind === 'error' && timers.has(id));
    remove(id);
    if (fadingError && held && !disposed) {
      toasts = [...toasts, held];
      held = null;
    }
  }

  // A confirmation fades; an error stays until dismissed, so a player who
  // looked away still learns why an action failed. Only one error shows at a
  // time: a stack of them would cover the table it is about.
  function push(text: string, kind: ToastMessage['kind'] = 'success', options: PushOptions = {}): void {
    if (disposed) return;
    if (kind === 'error' && !lasting) {
      for (const toast of toasts) {
        if (toast.kind !== 'error') continue;
        if (options.fade && !timers.has(toast.id)) held = toast;
        remove(toast.id);
      }
      if (!options.fade) held = null;
    } else if (options.about !== undefined) {
      resolve(options.about);
    }
    const id = ++sequence;
    toasts = [...toasts, { id, kind, text, about: options.about }];
    if (kind === 'success' || (!lasting && kind !== 'error') || options.fade) timers.set(id, window.setTimeout(() => dismiss(id), duration));
  }

  /** The action an error was about has since worked: its error no longer
   *  applies. A bare subject clears every action's error on it. */
  function resolve(about: string): void {
    const matches = (toast: ToastMessage | null) => toast?.kind === 'error' && toast.about !== undefined && (toast.about === about || toast.about.startsWith(`${about}:`));
    if (matches(held)) held = null;
    for (const toast of toasts) if (matches(toast)) dismiss(toast.id);
  }

  function dispose(): void {
    disposed = true;
    for (const timer of timers.values()) window.clearTimeout(timer);
    timers.clear();
  }

  return { get toasts() { return toasts; }, push, resolve, dismiss, dispose };
}
