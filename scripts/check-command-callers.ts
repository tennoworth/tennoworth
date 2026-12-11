// Every IPC command the desktop registers must have a caller in the webview
// or the probe: a registered command nothing calls is dead IPC surface the
// webview can still reach. A Bun check rather than a Cargo test so it runs on
// every change - a frontend-only diff that removes the last caller never
// starts the Rust jobs.
import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { fail, read, ROOT } from './lib/repo.ts';

const HANDLER = 'rust/tennoworth-desktop/src/shell/startup.rs';
const PROBE = 'rust/tennoworth-desktop/src/shell/probe.rs';

/** The command names in `generate_handler![...]`, by their last path segment. */
export function registered(startup: string): string[] {
  const start = startup.indexOf('generate_handler![');
  if (start < 0) return [];
  const end = startup.indexOf('])', start);
  return startup
    .slice(start + 'generate_handler!['.length, end < 0 ? undefined : end)
    .split(',')
    .map(path => path.trim().split('::').pop()!)
    .filter(Boolean);
}

/** The webview's non-test sources. The dev preview mocks commands by name,
 *  and a mock outliving the last real caller must not count as one. */
export function webviewSources(dir: string): string {
  let out = '';
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) {
      if (entry.name !== 'dev') out += webviewSources(path);
    } else if (/\.(ts|svelte)$/.test(entry.name) && !entry.name.includes('.test.')) {
      out += readFileSync(path, 'utf8');
    }
  }
  return out;
}

/** A call passes the name as an argument - `invoke('name')`, or through a
 *  helper as `tracked('restart', 'name')` - so a bare mention in a comment
 *  does not count. */
export function uncalled(commands: string[], callers: string): string[] {
  return commands.filter(command =>
    !['(', ', '].some(open => ["'", '"', '`'].some(q => callers.includes(`${open}${q}${command}${q}`))));
}

if (import.meta.main) {
  const commands = registered(read(HANDLER));
  // A broken parse must not pass by finding nothing to check.
  if (commands.length <= 50) fail(`the ${HANDLER} handler parse found ${commands.length} commands`);
  const missing = uncalled(commands, webviewSources(join(ROOT, 'frontend/src')) + read(PROBE));
  if (missing.length) {
    fail(`no webview code or probe calls ${missing.join(', ')}: a registered command with no caller is dead IPC surface the webview can still reach, so remove it`);
  }
  console.log(`check-command-callers: ok (${commands.length} commands)`);
}
