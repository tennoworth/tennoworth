import { readdirSync, readFileSync, existsSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const frontend = fileURLToPath(new URL('../frontend/', import.meta.url));
for (const output of ['dist', 'dist-desktop']) {
  const root = join(frontend, output);
  if (!existsSync(join(root, 'index.html'))) throw new Error(`Build ${output} before checking artifact boundaries`);
  if (existsSync(join(root, 'admin.html'))) throw new Error(`Private dashboard entry leaked into ${output}`);
  for (const file of readdirSync(join(root, 'assets')).filter(file => file.endsWith('.js'))) {
    // The API route is fixed by the server, so a wording change cannot hide a leak.
    const source = readFileSync(join(root, 'assets', file), 'utf8');
    if (['/api/announcements/change', '/api/announcements/events', '/api/jobs/run', 'Publish announcement'].some(marker => source.includes(marker))) throw new Error(`Publisher UI leaked into ${output}`);
  }
}
// The desktop app carries exactly what its webview loads. The website-only
// public/ files stay in dist and out of dist-desktop; a new public/ file has to
// be placed on one side or the other before the desktop build passes.
const { SITE_ONLY_PUBLIC } = await import('../frontend/vite.config.ts');
const desktopPayload = new Set(['announcements.json', 'app-icon', 'assets', 'favicon.svg', 'fonts', 'index.html', 'market.json', 'theme-boot.js', 'wfstat-catalog.json']);
for (const file of readdirSync(join(frontend, 'dist-desktop'))) {
  if (!desktopPayload.has(file)) throw new Error(`Unexpected file in the desktop app: ${file}`);
}
for (const path of SITE_ONLY_PUBLIC) {
  if (!existsSync(join(frontend, 'public', path))) throw new Error(`SITE_ONLY_PUBLIC names ${path}, which public/ no longer carries`);
  if (!existsSync(join(frontend, 'dist', path))) throw new Error(`The website build lost ${path}`);
}
const admin = join(frontend, 'dist-admin');
if (!existsSync(join(admin, 'admin.html'))) throw new Error('Build the private dashboard before checking its artifacts');
const permitted = new Set(['admin.html', 'assets', 'fonts', 'favicon.svg']);
for (const file of readdirSync(admin)) if (!permitted.has(file)) throw new Error(`Unexpected public payload in dashboard: ${file}`);
console.log('Private dashboard and public/desktop artifacts are separate');
