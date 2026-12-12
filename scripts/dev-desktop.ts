// Run the desktop app as "TennoWorth Dev": the real native shell and system
// webview, with the webview loaded from the Vite dev server so a frontend edit
// reloads in place instead of waiting for `build:desktop` and a Cargo build.
//
//   bun scripts/dev-desktop.ts [--port <n>]
//
// The dev identity keeps its own database, sign-in and pending-plan journal,
// so it runs beside an installed TennoWorth without touching that profile or
// taking its single-instance lock. Both read the same game log, so sign only
// one of them in (CONTRIBUTING, "Native desktop development"). It builds into its own Cargo target
// directory: a dev build loads its pages from the dev server, and replacing
// the ordinary debug binary with one would break the probe and a plain launch.
import { spawn, type ChildProcess } from 'node:child_process';
import { existsSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { ROOT, fail } from './lib/repo.ts';

export const DEV_IDENTIFIER = 'app.tennoworth.dev';
export const DEFAULT_PORT = 5181;
const SERVER_WAIT_MS = 180_000;
// Longer than the app's own exit work (its SIGTERM handler allows 8 s).
const APP_EXIT_WAIT_MS = 10_000;
// An app that leaves this soon with success found another TennoWorth Dev
// holding the single-instance lock and raised that one's window instead.
const HANDED_OVER_MS = 5_000;

/** The configuration merged over tauri.conf.json at compile time. */
export function devTauriConfig(port: number): string {
  return JSON.stringify({
    identifier: DEV_IDENTIFIER,
    productName: 'TennoWorth Dev',
    build: { devUrl: `http://127.0.0.1:${port}/` },
  });
}

/** Where the dev identity keeps what the app otherwise stores under the
 *  shared `~/.config/wfminv` (sign-in, its key, the pending-plan journal):
 *  the dev identity's own config directory, as Tauri would name it. */
export function devConfigDir(
  env: NodeJS.ProcessEnv = process.env,
  platform: NodeJS.Platform = process.platform,
  home = homedir(),
): string {
  if (platform === 'win32') return join(env.APPDATA ?? join(home, 'AppData', 'Roaming'), DEV_IDENTIFIER);
  if (platform === 'darwin') return join(home, 'Library', 'Application Support', DEV_IDENTIFIER);
  return join(env.XDG_CONFIG_HOME || join(home, '.config'), DEV_IDENTIFIER);
}

/** Cargo runs from rust/, so a relative CARGO_TARGET_DIR is read from there. */
export function devTargetDir(env: NodeJS.ProcessEnv = process.env): string {
  return join(resolve(ROOT, 'rust', env.CARGO_TARGET_DIR || 'target'), 'dev-profile');
}

/** Compile-time environment: the merged config, the flag that turns off
 *  self-update and defaults the sale follow-up off, the sign-in path, and the
 *  separate target. The sign-in path is built in so the binary keeps to it
 *  however it is started; moving it also moves the key and the pending-plan
 *  journal beside it, and keeps the key out of the installed app's keyring
 *  entry. */
export function buildEnv(port: number, configDir: string, env: NodeJS.ProcessEnv = process.env): NodeJS.ProcessEnv {
  return {
    ...env,
    TAURI_CONFIG: devTauriConfig(port),
    TENNOWORTH_DEV_BUILD: '1',
    TENNOWORTH_DEV_JWT_PATH: join(configDir, 'wfminv', 'wfm-jwt.enc'),
    CARGO_TARGET_DIR: devTargetDir(env),
  };
}

/** Run-time environment: the log lines also go to a JSON-lines file. */
export function runEnv(configDir: string, env: NodeJS.ProcessEnv = process.env): NodeJS.ProcessEnv {
  return {
    ...env,
    TENNOWORTH_LOG_FILE: env.TENNOWORTH_LOG_FILE || join(configDir, 'logs', 'desktop.jsonl'),
  };
}

export function parsePort(argv: string[]): number {
  const at = argv.indexOf('--port');
  if (at === -1) return DEFAULT_PORT;
  const port = Number(argv[at + 1]);
  if (!Number.isInteger(port) || port < 1 || port > 65535) fail(`--port needs a port number, got ${argv[at + 1] ?? 'nothing'}`);
  return port;
}

async function answers(url: string): Promise<boolean> {
  try {
    return (await fetch(url)).ok;
  } catch {
    return false;
  }
}

async function waitForServer(url: string, server: ChildProcess): Promise<void> {
  const deadline = Date.now() + SERVER_WAIT_MS;
  while (Date.now() < deadline) {
    if (server.exitCode !== null) fail(`the dev server exited (${server.exitCode}) before it answered`);
    if (await answers(url)) return;
    await Bun.sleep(500);
  }
  fail(`the dev server did not answer at ${url} within ${SERVER_WAIT_MS / 1000}s`);
}

const exited = (child: ChildProcess) => child.exitCode !== null || child.signalCode !== null;

async function main() {
  const port = parsePort(process.argv.slice(2));
  const url = `http://127.0.0.1:${port}/`;
  if (!existsSync(join(ROOT, 'frontend', 'node_modules'))) fail('frontend dependencies are missing; run `bun install` in frontend/');
  // Another checkout's server here would serve its pages to this build.
  if (await answers(url)) fail(`something already serves ${url}; stop it or pass --port`);

  const server = spawn('bun', ['run', 'dev', '--port', String(port), '--strictPort'], {
    cwd: join(ROOT, 'frontend'),
    env: { ...process.env, TENNOWORTH_DESKTOP_DEV: '1' },
    stdio: 'inherit',
  });
  let build: ChildProcess | undefined;
  let app: ChildProcess | undefined;
  let stopping = false;

  // The app's exit work (saying Invisible to warframe.market, closing the
  // session) runs on SIGTERM, not on the SIGINT a terminal's Ctrl+C sends, so
  // on Linux the app is kept out of the terminal's process group and asked to
  // stop. A Windows console's Ctrl+C reaches it directly.
  const stop = async (code: number) => {
    if (stopping) return;
    stopping = true;
    if (build && !exited(build)) build.kill();
    if (app && !exited(app)) {
      const done = new Promise((r) => app!.once('exit', r));
      app.kill('SIGTERM');
      await Promise.race([done, Bun.sleep(APP_EXIT_WAIT_MS)]);
      if (!exited(app)) app.kill('SIGKILL');
    }
    if (!exited(server)) server.kill();
    process.exit(code);
  };
  process.on('SIGINT', () => void stop(130));
  process.on('SIGTERM', () => void stop(143));
  // A closed terminal hangs up only its own process group, not the app's.
  process.on('SIGHUP', () => void stop(129));
  server.on('exit', (code) => {
    if (stopping) return;
    console.error(`dev-desktop: the dev server exited (${code}); stopping the app`);
    void stop(1);
  });

  await waitForServer(url, server);

  const configDir = devConfigDir();
  // Not spawnSync: the signal handlers above must be able to stop the build.
  build = spawn(
    'bun',
    [join(ROOT, 'scripts', 'gate-lock.ts'), '--', 'cargo', 'build', '-p', 'tennoworth-desktop', '--features', 'dev-harness'],
    { cwd: join(ROOT, 'rust'), env: buildEnv(port, configDir), stdio: 'inherit' },
  );
  const status = await new Promise<number | null>((r) => {
    build!.once('exit', (code) => r(code));
    build!.once('error', (e) => {
      console.error(`dev-desktop: could not start the build: ${e.message}`);
      r(null);
    });
  });
  if (stopping) return;
  if (status !== 0) {
    console.error('dev-desktop: the desktop build failed');
    return stop(1);
  }

  const env = runEnv(configDir);
  const exe = join(devTargetDir(), 'debug', process.platform === 'win32' ? 'tennoworth-desktop.exe' : 'tennoworth-desktop');
  console.log(`dev-desktop: ${DEV_IDENTIFIER} from ${url}; sign-in and log under ${configDir}`);
  // On Windows a detached child would get a console window of its own.
  app = spawn(exe, [], { cwd: ROOT, env, stdio: 'inherit', detached: process.platform !== 'win32' });
  app.on('error', (e) => {
    console.error(`dev-desktop: could not start ${exe}: ${e.message}`);
    void stop(1);
  });
  const started = Date.now();
  app.on('exit', (code, signal) => {
    if (!stopping && code === 0 && Date.now() - started < HANDED_OVER_MS) {
      console.error('dev-desktop: another TennoWorth Dev is already running (its window was raised); quit it from its tray first');
      return void stop(1);
    }
    void stop(code ?? (signal ? 1 : 0));
  });
}

if (import.meta.main) await main();
