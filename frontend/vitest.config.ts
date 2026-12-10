import { defineConfig } from 'vitest/config';
import { svelte } from '@sveltejs/vite-plugin-svelte';

// Vitest-specific config. Re-uses the Svelte plugin so `<script lang="ts">`
// in tested components transpiles.
export default defineConfig({
  plugins: [svelte()],
  // @testing-library/svelte mounts components through svelte's client API;
  // without the browser condition the server build resolves and mount() dies
  // with lifecycle_function_unavailable.
  resolve: {
    conditions: ['browser'],
  },
  test: {
    environment: 'jsdom',
    // Building a jsdom window per file was over half of the suite's time.
    // The VM pool gives each file a fresh window and module graph in a reused
    // worker, so the run takes about half as long. `process.env` and the Node
    // builtins (`node:fs`, `node:crypto`, ...) are shared by every file a
    // worker runs, so a test that stubs them restores them.
    //
    // Node-provided globals - `structuredClone`, `fetch`, `Response` - return
    // objects from Node's realm, not the window's, and `$state` does not proxy
    // those. A mocked IPC answer goes through `ipcAnswer` (JSON, as Tauri
    // delivers it), never `structuredClone`.
    pool: 'vmThreads',
    globals: false,
    include: ['src/**/*.test.{ts,svelte}'],
    setupFiles: ['src/dev/testing/native-setup.ts'],
  },
});
