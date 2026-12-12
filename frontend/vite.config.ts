import { defineConfig, type Plugin } from 'vite';
import { svelte } from '@sveltejs/vite-plugin-svelte';
import { execSync } from 'node:child_process';
import { readFileSync } from 'node:fs';
import { rm } from 'node:fs/promises';
import { basename, join, resolve } from 'node:path';

// public/ files only the website serves: Steam artwork and the social card
// (linked by absolute tennoworth.app URLs), crawler files, and the Cloudflare
// header and asset rules. The desktop webview never requests them, so the
// desktop build (`--outDir dist-desktop`) leaves them out of the app.
export const SITE_ONLY_PUBLIC = ['steam', 'og.png', 'robots.txt', '_headers', '.assetsignore', '.well-known'];

function desktopDropsSiteFiles(): Plugin {
  let outDir = '';
  return {
    name: 'desktop-drops-site-files',
    apply: 'build',
    configResolved(config) { outDir = resolve(config.root, config.build.outDir); },
    async closeBundle() {
      if (basename(outDir) !== 'dist-desktop') return;
      await Promise.all(SITE_ONLY_PUBLIC.map((path) => rm(join(outDir, path), { recursive: true, force: true })));
    },
  };
}

// `bun scripts/dev-desktop.ts` serves this page to the real desktop webview.
// There it runs under the desktop policy, not the site's meta copy, which lacks
// Tauri's IPC scheme and would push every invoke onto the slow fallback. The
// policy is read from tauri.conf.json, its one committed desktop copy; the dev
// server's websocket is added for hot reload, and frame-ancestors is dropped
// because a meta policy cannot carry it.
function desktopDevPolicy(): Plugin {
  return {
    name: 'desktop-dev-policy',
    apply: 'serve',
    transformIndexHtml(html, ctx) {
      if (!process.env.TENNOWORTH_DESKTOP_DEV) return html;
      const conf = JSON.parse(
        readFileSync(resolve(import.meta.dirname, '../rust/tennoworth-desktop/tauri.conf.json'), 'utf8'),
      ) as { app: { security: { csp: string } } };
      const port = ctx.server?.config.server.port;
      if (!port) throw new Error('desktop-dev-policy: no dev server port');
      const policy = conf.app.security.csp
        .split(';')
        .map((d) => d.trim())
        .filter((d) => d && !d.startsWith('frame-ancestors'))
        .map((d) => (d.startsWith('connect-src ') ? `${d} ws://127.0.0.1:${port}` : d))
        .join('; ');
      const meta = /(<meta\s+http-equiv="Content-Security-Policy"\s+content=")[^"]*(")/;
      if (!meta.test(html)) throw new Error('desktop-dev-policy: no CSP meta tag in index.html');
      return html.replace(meta, `$1${policy}$2`);
    },
  };
}

// Build commit, baked in and shown in the footer. The web app is continuously
// deployed with no release tags, so the commit is the ONLY meaningful
// identifier - there is deliberately no __APP_VERSION__ define, and
// package.json carries no version field at all (it used to mirror the desktop
// version; nothing consumed it, and it was the pin that drifted, so it was
// removed - the desktop version lives in rust/tennoworth-desktop/
// Cargo.toml alone). The footer shows the commit, because the web app ships
// continuously and a desktop version number pinned to it would be a lie about
// when this build was made.
// git is present in CI (build-web checks out the repo) and local dev; the box
// never builds, so it just serves what CI baked. 'dev' is the fallback when
// git isn't reachable.
let commit = 'dev';
try {
  commit = execSync('git rev-parse --short HEAD', { stdio: ['ignore', 'pipe', 'ignore'] })
    .toString()
    .trim();
} catch {
  /* not a git checkout - keep 'dev' */
}

// No proxies, and no third-party origins at all. The market snapshot is
// served from /public/market.json and the resolver catalog from
// /public/wfstat-catalog.json - both baked at build time. warframestat.us
// used to be fetched directly, but it dropped its CORS headers on 2026-06-09
// (and varied on Accept-Language, so non-English browsers got names that
// matched nothing on WFM). We never talk to warframe.market from the browser.
// Don't reintroduce a runtime fetch to either.
export default defineConfig({
  plugins: [svelte(), desktopDropsSiteFiles(), desktopDevPolicy()],
  server: { port: 5173, host: '127.0.0.1' },
  define: {
    __APP_COMMIT__: JSON.stringify(commit),
  },
  // Bundled third-party code keeps its license notice (/*! or @license): Vite
  // drops legal comments when it minifies, and MIT requires the notice to
  // travel with the copies we ship.
  build: { rolldownOptions: { output: { comments: { legal: true } } } },
});
