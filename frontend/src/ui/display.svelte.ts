import { getContext, setContext } from 'svelte';
import type { SettingsStore } from '../contracts/state-store';

export type Display = 'visual' | 'compact';

export function isDisplay(value: string | null | undefined): value is Display {
  return value === 'visual' || value === 'compact';
}

export class DisplayController {
  value = $state<Display>('visual');

  constructor(private store: SettingsStore) {
    const saved = store.getSetting('display');
    this.value = isDisplay(saved) ? saved : 'visual';
    this.#stamp();
  }

  set(next: Display): void {
    if (next === this.value) return;
    this.value = next;
    this.#stamp();
    void this.store.setSetting('display', next);
  }

  #stamp(): void {
    document.documentElement.dataset.density = this.value;
  }
}

const KEY = Symbol('display');

export function provideDisplay(display: DisplayController): void {
  setContext(KEY, display);
}

export function useDisplay(): DisplayController | undefined {
  return getContext<DisplayController | undefined>(KEY);
}
