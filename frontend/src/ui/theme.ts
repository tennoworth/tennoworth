// public/theme-boot.js re-implements the mode resolution inline for first
// paint; if the rules here change, change them there too.

import type { SettingsStore } from '../contracts/state-store';

export const LOOK = 'yorha';

export type Mode = 'light' | 'dark';
export type ModePref = Mode | 'system';

export const DEFAULT_MODE_PREF: ModePref = 'system';

export function isModePref(v: string | null | undefined): v is ModePref {
  return v === 'light' || v === 'dark' || v === 'system';
}

const DARK_MQ = '(prefers-color-scheme: dark)';

export function systemMode(): Mode {
  return typeof matchMedia === 'function' && matchMedia(DARK_MQ).matches ? 'dark' : 'light';
}

export function resolveMode(pref: ModePref): Mode {
  return pref === 'system' ? systemMode() : pref;
}

export function applyTheme(mode: Mode): void {
  const el = document.documentElement;
  if (el.dataset.look !== LOOK) el.dataset.look = LOOK;
  if (el.dataset.mode !== mode) el.dataset.mode = mode;
}

export function readThemePref(store: SettingsStore): ModePref {
  const mode = store.getSetting('theme.mode');
  return isModePref(mode) ? mode : DEFAULT_MODE_PREF;
}

export function initTheme(store: SettingsStore) {
  let pref = readThemePref(store);
  const mq = typeof matchMedia === 'function' ? matchMedia(DARK_MQ) : null;

  let mode = resolveMode(pref);
  const listeners = new Set<(mode: Mode) => void>();
  const paint = () => {
    const next = resolveMode(pref);
    applyTheme(next);
    if (next === mode) return;
    mode = next;
    listeners.forEach((fn) => fn(next));
  };
  const onSystemChange = () => {
    if (pref === 'system') paint();
  };
  mq?.addEventListener('change', onSystemChange);
  paint();

  return {
    get modePref() {
      return pref;
    },
    get mode() {
      return mode;
    },
    subscribe(fn: (mode: Mode) => void): () => void {
      listeners.add(fn);
      return () => listeners.delete(fn);
    },
    setModePref(next: ModePref) {
      pref = next;
      paint();
      void store.setSetting('theme.mode', next);
    },
    destroy() {
      listeners.clear();
      mq?.removeEventListener('change', onSystemChange);
    },
  };
}

export type ThemeController = ReturnType<typeof initTheme>;
