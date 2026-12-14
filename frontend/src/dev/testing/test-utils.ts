// @ts-nocheck - test scaffolding; the modules under test carry the real types.

export function installTauri(invoke, listen) {
  globalThis.__TAURI_INTERNALS__ = { invoke };
  globalThis.__TAURI__ = { core: { invoke }, ...(listen ? { event: { listen } } : {}) };
}

export function removeTauri() {
  delete globalThis.__TAURI_INTERNALS__;
  delete globalThis.__TAURI__;
}

export function ipcAnswer<T>(value: T): T {
  return JSON.parse(JSON.stringify(value));
}
