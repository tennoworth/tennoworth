import { DESKTOP_CONTEXT } from './contracts/services';
import { flushSync, mount, hydrate, unmount } from 'svelte';
// Shared theme rules follow shell layout rules so existing specificity ties
// retain the production cascade.
import './shell.css';
import './app.css';
import { createStateStore } from './adapters/state-store';
import { initTheme } from './ui/theme';
import { installDesktopExternalLinkHandler, isDesktopRuntime } from './adapters/runtime';
import { reportPageFailure, watchPageFailures } from './adapters/page-failures';
import { showStartupFailure } from './adapters/startup-failure';
import { settleFailedStart } from './domain/failed-start';
import { MISSING_NATIVE, startNative } from './domain/native';
import desktopRulesUrl from './generated/market-domain-web.wasm?url';
import siteRulesUrl from './generated/market-domain-site.wasm?url';

const surface = new URLSearchParams(location.search).get('surface');
// Before anything that can fail. The hosted site and the overlay and notice
// windows report nothing.
if (isDesktopRuntime() && surface === null) watchPageFailures(window);

// Dev-only design-review seam: `?preview-desktop` on a `vite dev` origin
// installs a stub Tauri runtime BEFORE anything sniffs for it, so the
// desktop-gated views (Rivens, My orders, Watches, Ledger) can be eyeballed
// in a plain browser with a seeded snapshot. The optional sample scenario
// supplies populated or failure responses. The block is tree-shaken out of
// `vite build` (import.meta.env.DEV is false), and the desktop webview ships
// its real runtime long before this line runs.
if (import.meta.env.DEV && new URLSearchParams(location.search).has('preview-desktop')) {
  await (await import('./dev/preview/install-preview')).installPreview();
}

const target = document.getElementById('app');
if (!target) throw new Error('#app mount target missing in index.html');
const publicPayload = document.getElementById('public-page-data');
installDesktopExternalLinkHandler();

// Pick the persistence backend (localStorage vs SQLite-over-IPC) and prime its
// scalar-settings cache BEFORE mounting, so App can read them synchronously at
// component init with no default-value flash - in the browser and the desktop
// build alike. hydrate() never rejects; if it somehow did we still mount rather
// than leave a blank window.
const overlaySurface = surface === 'relic-overlay';
const noticeSurface = surface === 'game-notice';
document.documentElement.classList.toggle('relic-overlay-surface', overlaySurface);
document.documentElement.classList.toggle('game-notice-surface', noticeSurface);
const store = createStateStore();
// The view rules are native (domain/native.ts) and called synchronously from
// components, so every surface waits for the module before it mounts. Fetched
// beside the surface's own startup work, not before it. On the hosted site a
// failed load leaves the prerendered page in place, as a failed chunk does.
// The hosted site loads the build without the desktop-only rules.
const hostedSurface = !overlaySurface && !noticeSurface && store.mode !== 'tauri'
  && !(import.meta.env.DEV && new URLSearchParams(location.search).has('styleguide'));
const nativeReady = fetch(hostedSurface ? siteRulesUrl : desktopRulesUrl)
  .then(response => (response.ok ? response.arrayBuffer() : Promise.reject(new Error(`${MISSING_NATIVE} (${response.status})`))))
  .then(startNative);
// Keep the overlay's transparent, scroll-locked document CSS out of the hosted
// page's initial bundle. A conditional mount does not isolate a static import's
// component CSS: Svelte still emits it globally even when that branch never runs.
const styleguideSurface = import.meta.env.DEV && new URLSearchParams(location.search).has('styleguide');
const app = styleguideSurface && !overlaySurface && !noticeSurface
  ? Promise.all([import('./dev/styleguide/Styleguide.svelte'), nativeReady]).then(([{ default: Styleguide }]) => mount(Styleguide, { target }))
  : noticeSurface
  ? Promise.all([import('./desktop/notice/GameNoticeCard.svelte'), import('./adapters/services'), nativeReady]).then(([{ default: GameNoticeCard }, { createDesktopServices }]) => mount(GameNoticeCard, { target, context: new Map([[DESKTOP_CONTEXT, createDesktopServices()]]) }))
  : overlaySurface
  ? Promise.all([import('./desktop/relics/RelicOverlay.svelte'), import('./adapters/services'), import('./i18n/startup'), nativeReady]).then(async ([{ default: RelicOverlay }, { createDesktopServices }, { startSideWindowLanguage }]) => {
      await startSideWindowLanguage();
      return mount(RelicOverlay, { target, context: new Map([[DESKTOP_CONTEXT, createDesktopServices()]]) });
    })
  : Promise.all([store.hydrate(), nativeReady]).then(() => {
    // public/theme-boot.js already stamped the browser's stored theme before
    // first paint; this re-applies from the store (the desktop build keeps
    // settings in SQLite, which the boot script can't see) and starts following
    // the OS scheme. Before mount, so the theme never changes under the UI.
    const theme = initTheme(store);
    // createStateStore picked the store by the same runtime sniff, so its mode
    // decides the shell, and only the desktop store carries a snapshot.
    if (publicPayload && store.mode !== 'tauri') {
      return import('./site/shell/PublicPage.svelte').then(({ default: PublicPage }) => hydrate(PublicPage, { target, props: { ...JSON.parse(publicPayload.textContent ?? '{}'), theme } }));
    }
    // mount() appends to #app instead of replacing its children. The hosted
    // build prerenders content there, so drop it only once the shell chunk has
    // loaded: a chunk that fails to load must leave the readable page intact.
    return store.mode === 'tauri'
      ? Promise.all([import('./desktop/shell/DesktopShell.svelte'), import('./adapters/services'), import('./i18n/startup')]).then(async ([{ default: DesktopShell }, { createDesktopServices }, { startLanguage }]) => {
          const services = createDesktopServices();
          // Read before mount so the Sell view never scores with a stand-in
          // count. One the native reader refuses starts at 0 here; the keep
          // panel shows why, and listing waits until it is set again.
          const [, keepCopies] = await Promise.all([
            startLanguage(store),
            services.desktopKeepCopies().catch((error: unknown) => { console.warn('Keep-copies count unreadable:', error); return 0; }),
          ]);
          target.replaceChildren();
          const shell = mount(DesktopShell, { target, props: { store, theme, keepCopies }, context: new Map([[DESKTOP_CONTEXT, services]]) });
          // Its first effects are part of the start: one that throws stops the rest.
          try {
            flushSync();
          } catch (error) {
            try { void unmount(shell).catch(() => {}); } catch { /* The failure page replaces it. */ }
            throw error;
          }
          void settleFailedStart(store);
          return shell;
        })
      : import('./site/shell/HostedShell.svelte').then(({ default: HostedShell }) => {
          target.replaceChildren();
          return mount(HostedShell, { target, props: { theme, store } });
        });
  });
// The hosted site keeps its prerendered page instead.
if (store.mode === 'tauri' && surface === null) {
  let leaving = false;
  window.addEventListener('beforeunload', () => { leaving = true; });
  app.catch((error: unknown) => {
    console.error(error);
    showStartupFailure(target, { leaving: () => leaving, report: () => reportPageFailure('startup_failed') });
  });
}
export default app;
