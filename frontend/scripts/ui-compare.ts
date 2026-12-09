// Before/after screenshots of a UI change, for review without building the app.
//
//   bun scripts/ui-compare.ts [--base <ref>] [--route <path>]... [--out <dir>] [--pr <n>]
//
// Checks out the merge base of <ref> (default github/develop, else develop) and
// HEAD into a temporary worktree, serves each tree with the Vite dev server, and
// captures every route in both themes at narrow, short and wide sizes with the
// clock held at one instant, so relative times match. Each shot gets a
// before | after | changes image; shots with no changed pixel are listed, not
// shown. --pr posts the changed ones as a comment (gh uploads them, publicly on
// this repository); without it, open <out>/summary.md.
//
// The view rules and the preview's planners are WebAssembly built from each
// tree, so this needs the frontend toolchain (Rust + wasm32), and the builds run
// under ../../scripts/gate-lock.ts.
import { chromium, type Browser } from '@playwright/test';
import { createHash } from 'node:crypto';
import { acquire, unwritable } from '../../scripts/gate-lock';
import { spawn, spawnSync, type ChildProcess } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { createServer } from 'node:net';
import { tmpdir } from 'node:os';
import { join, relative, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export const SIZES = {
  narrow: { width: 375, height: 812 },
  short: { width: 1280, height: 600 },
  wide: { width: 1920, height: 1080 },
} as const;
export const THEMES = ['light', 'dark'] as const;
export const DEFAULT_ROUTES = ['/', '/?preview-desktop&sample'];

export interface Shot { route: string; size: keyof typeof SIZES; theme: (typeof THEMES)[number] }
export type Side = 'before' | 'after' | 'both';
export interface Result extends Shot { name: string; changed: number; total: number; image?: string; unstable?: Side; matchesBase?: boolean }

// Each side's renderings, as hashes, from separate loads. A view changed when
// "after" produced a rendering "before" never did; which side varies between
// loads says whether a flicker predates the change. A rendering the base made
// and the change no longer makes is not reported: it reads as a fixed flicker.
export function classify(before: string[], after: string[]): { changed: boolean; unstable?: Side; matchesBase: boolean } {
  const b = new Set(before), a = new Set(after);
  const unstable: Side | undefined = b.size > 1 && a.size > 1 ? 'both' : b.size > 1 ? 'before' : a.size > 1 ? 'after' : undefined;
  return { changed: [...a].some(x => !b.has(x)), unstable, matchesBase: [...a].some(x => b.has(x)) };
}

// Loads per side before judging, and how far "before" is pushed to find an
// "after" rendering among its own before blaming the change. A flicker need not
// be even, and a rare base layout can stay hidden however far this goes, which
// is why an after-only flicker is reported as uncertain rather than as caused.
export const LOADS = { first: 2, differing: 4, clean: 6, before: 12 } as const;

export interface Options { base?: string; routes: string[]; out?: string; pr?: number }

export function parseArgs(argv: string[]): Options {
  const options: Options = { routes: [] };
  for (let i = 0; i < argv.length; i++) {
    const flag = argv[i];
    const value = argv[i + 1];
    if (value === undefined || value.startsWith('--')) throw new Error(`ui-compare: ${flag} needs a value`);
    if (flag === '--base') options.base = value;
    else if (flag === '--route') options.routes.push(value.startsWith('/') ? value : `/${value}`);
    else if (flag === '--out') options.out = value;
    else if (flag === '--pr' && /^\d+$/.test(value)) options.pr = Number(value);
    else throw new Error(`ui-compare: unknown or malformed argument ${flag} ${value}`);
    i++;
  }
  if (options.routes.length === 0) options.routes = [...DEFAULT_ROUTES];
  return options;
}

export function shots(routes: string[]): Shot[] {
  return routes.flatMap(route => (Object.keys(SIZES) as Shot['size'][])
    .flatMap(size => THEMES.map(theme => ({ route, size, theme }))));
}

export function shotName({ route, size, theme }: Shot): string {
  const path = route.replace(/^\/+/, '').replace(/[^A-Za-z0-9]+/g, '-').replace(/^-|-$/g, '') || 'home';
  return `${path}--${size}-${theme}`;
}

export function summary(results: Result[], base: string, head: string): string {
  const changed = results.filter(r => r.image);
  const lines = [
    `### UI before / after`,
    '',
    `Before \`${base.slice(0, 7)}\`, after \`${head.slice(0, 7)}\`. Each image is before, after, and the changed pixels in red.`,
    '',
  ];
  if (changed.length === 0) lines.push('No captured view changed.', '');
  for (const r of changed) {
    const share = (100 * r.changed / r.total).toFixed(r.changed / r.total < 0.001 ? 3 : 1);
    const note = r.unstable === 'after' && !r.matchesBase
      ? '; it also renders differently from load to load since this change'
      : r.unstable === 'after'
      ? `; uncertain: some loads still match the base and others do not, so either this change made the view flicker or the base flickers rarely (${LOADS.before} base loads never showed it)`
      : r.unstable ? '; it also varies from load to load, so some red may be that rather than this change' : '';
    lines.push(`**\`${r.route}\`, ${r.size} ${SIZES[r.size].width}×${SIZES[r.size].height}, ${r.theme}**: ${share}% of pixels changed${note}`, '');
    lines.push(`![${r.route} ${r.size} ${r.theme}](./${r.image})`, '');
  }
  const unstable = results.filter(r => !r.image && (r.unstable === 'before' || r.unstable === 'both'));
  if (unstable.length) {
    lines.push(`Unstable before this change, so not compared: ${unstable.map(r => `\`${r.route}\` ${r.size} ${r.theme}`).join(', ')}. Loads of the base tree rendered differently; that page bug predates this change.`, '');
  }
  const same = results.filter(r => !r.image && !unstable.includes(r));
  if (same.length) lines.push(`Unchanged: ${same.map(r => `\`${r.route}\` ${r.size} ${r.theme}`).join(', ')}.`);
  return `${lines.join('\n').trimEnd()}\n`;
}

function git(args: string[], cwd: string): string {
  const result = spawnSync('git', args, { cwd, encoding: 'utf8' });
  if (result.status !== 0) throw new Error(`git ${args.join(' ')}: ${result.stderr.trim()}`);
  return result.stdout.trim();
}

function run(command: string[], cwd: string, env: Record<string, string> = {}): void {
  const result = spawnSync(command[0]!, command.slice(1), { cwd, stdio: 'inherit', env: { ...process.env, ...env } });
  if (result.status !== 0) throw new Error(`${command.join(' ')} failed in ${cwd}`);
}

function freePort(): Promise<number> {
  return new Promise((done, fail) => {
    const server = createServer();
    server.once('error', fail);
    server.listen(0, '127.0.0.1', () => {
      const { port } = server.address() as { port: number };
      server.close(() => done(port));
    });
  });
}

async function serve(frontend: string): Promise<{ url: string; stop(): void }> {
  const port = await freePort();
  const child: ChildProcess = spawn(join(frontend, 'node_modules', '.bin', 'vite'),
    ['--host', '127.0.0.1', '--port', String(port), '--strictPort'],
    // Without Git the footer's build stamp reads "dev" on both sides instead of
    // two different commits.
    { cwd: frontend, stdio: ['ignore', 'pipe', 'pipe'], detached: process.platform !== 'win32', env: { ...process.env, GIT_DIR: join(frontend, 'no-git') } });
  const stop = () => {
    if (child.exitCode !== null) return;
    try {
      if (process.platform === 'win32') child.kill();
      else process.kill(-child.pid!, 'SIGTERM');
    } catch { /* already gone */ }
  };
  const url = `http://127.0.0.1:${port}`;
  const deadline = Date.now() + 60_000;
  for (;;) {
    if (child.exitCode !== null) throw new Error(`vite exited (${child.exitCode}) in ${frontend}`);
    try {
      if ((await fetch(url)).ok) return { url, stop };
    } catch { /* not listening yet */ }
    if (Date.now() > deadline) { stop(); throw new Error(`vite did not start in ${frontend}`); }
    await new Promise(r => setTimeout(r, 300));
  }
}

// A fresh dev server's first page load optimizes dependencies and delivers the
// fonts late, and the table fit it renders differs from every later load.
async function warmUp(browser: Browser, url: string, routes: string[]): Promise<void> {
  const page = await browser.newPage();
  for (const route of new Set(routes)) await page.goto(url + route, { waitUntil: 'networkidle' });
  await page.close();
}

async function load(browser: Browser, url: string, shot: Shot, at: number): Promise<{ png: Buffer; settled: boolean }> {
  const context = await browser.newContext({ viewport: SIZES[shot.size], colorScheme: shot.theme, reducedMotion: 'reduce' });
  const page = await context.newPage();
  // Date only: timers still run, so delayed sample responses still arrive.
  await page.clock.setFixedTime(at);
  await page.goto(url + shot.route, { waitUntil: 'networkidle' });
  await page.evaluate(async () => {
    await document.fonts.ready;
    await new Promise(r => requestAnimationFrame(() => requestAnimationFrame(r)));
  });
  // Tables refit and shimmers fade over several frames after load; capture
  // once two screenshots in a row agree.
  const take = () => page.screenshot({ animations: 'disabled', caret: 'hide' });
  let png = await take();
  let settled = false;
  for (let i = 0; i < 16 && !settled; i++) {
    await page.waitForTimeout(500);
    const next = await take();
    settled = next.equals(png);
    png = next;
  }
  await context.close();
  return { png, settled };
}

// Diff and composite in the browser: no image library needed.
async function compare(browser: Browser, dir: string, shot: Shot): Promise<{ changed: number; total: number }> {
  const folder = join(dir, shotName(shot));
  const before = readFileSync(join(folder, 'before.png')).toString('base64');
  const after = readFileSync(join(folder, 'after.png')).toString('base64');
  const { width } = SIZES[shot.size];
  const panel = Math.min(width, 640);
  const page = await browser.newPage({ viewport: { width: panel * 3 + 32, height: 400 } });
  const counts = await page.evaluate(async ({ before, after, panel }) => {
    const load = (b64: string) => new Promise<HTMLImageElement>((done, fail) => {
      const img = new Image();
      img.onload = () => done(img);
      img.onerror = fail;
      img.src = `data:image/png;base64,${b64}`;
    });
    const [a, b] = await Promise.all([load(before), load(after)]);
    const w = Math.max(a.width, b.width), h = Math.max(a.height, b.height);
    const pixels = (img: HTMLImageElement) => {
      const c = new OffscreenCanvas(w, h);
      const ctx = c.getContext('2d')!;
      ctx.drawImage(img, 0, 0);
      return ctx.getImageData(0, 0, w, h).data;
    };
    const pa = pixels(a), pb = pixels(b);
    const diff = document.createElement('canvas');
    diff.width = w; diff.height = h;
    const dctx = diff.getContext('2d')!;
    const out = dctx.createImageData(w, h);
    let changed = 0;
    for (let i = 0; i < pa.length; i += 4) {
      const delta = Math.abs(pa[i]! - pb[i]!) + Math.abs(pa[i + 1]! - pb[i + 1]!) + Math.abs(pa[i + 2]! - pb[i + 2]!);
      const grey = (pb[i]! + pb[i + 1]! + pb[i + 2]!) / 3;
      if (delta > 24) {
        changed++;
        out.data.set([220, 30, 30, 255], i);
      } else {
        out.data.set([grey, grey, grey, 70], i);
      }
    }
    dctx.putImageData(out, 0, 0);
    document.body.style.cssText = 'margin:0;padding:8px;background:#888;font:600 14px sans-serif;color:#111;display:flex;gap:8px;align-items:flex-start';
    for (const [title, el] of [['Before', a], ['After', b], ['Changes', diff]] as const) {
      const figure = document.createElement('figure');
      figure.style.cssText = `margin:0;width:${panel}px`;
      const caption = document.createElement('figcaption');
      caption.textContent = title;
      caption.style.cssText = 'padding:0 0 4px';
      (el as HTMLElement).style.cssText = `display:block;width:${panel}px;height:auto;background:#fff`;
      figure.append(caption, el as HTMLElement);
      document.body.append(figure);
    }
    return { changed, total: w * h };
  }, { before, after, panel });
  if (counts.changed > 0) await page.screenshot({ path: join(dir, `${shotName(shot)}.png`), fullPage: true });
  await page.close();
  return counts;
}

async function main(): Promise<number> {
  const options = parseArgs(process.argv.slice(2));
  const frontend = resolve(fileURLToPath(new URL('..', import.meta.url)));
  const root = git(['rev-parse', '--show-toplevel'], frontend);
  const ref = options.base ?? (spawnSync('git', ['rev-parse', '-q', '--verify', 'github/develop^{commit}'], { cwd: root }).status === 0 ? 'github/develop' : 'develop');
  const base = git(['merge-base', ref, 'HEAD'], root);
  const head = git(['rev-parse', 'HEAD'], root);
  if (spawnSync('cargo', ['--version']).status !== 0) throw new Error('ui-compare: needs cargo with the wasm32-unknown-unknown target (see CONTRIBUTING.md)');
  if (options.pr !== undefined && !spawnSync('gh', ['pr', 'comment', '--help'], { encoding: 'utf8' }).stdout?.includes('--attach')) {
    throw new Error('ui-compare: --pr needs gh 2.99 or later (gh pr comment --attach)');
  }
  const out = resolve(options.out ?? join(frontend, 'test-results', 'ui-compare'));
  rmSync(out, { recursive: true, force: true });
  const list = shots(options.routes);
  for (const shot of list) mkdirSync(join(out, shotName(shot)), { recursive: true });
  if (git(['status', '--porcelain', '--untracked-files=no', '--', 'frontend', 'rust'], root)) {
    console.error('ui-compare: "after" is the working tree, including uncommitted changes.');
  }

  const scratch = mkdtempSync(join(tmpdir(), 'ui-compare-'));
  const baseTree = join(scratch, 'base');
  const servers: { stop(): void }[] = [];
  const cleanup = () => {
    for (const server of servers) server.stop();
    spawnSync('git', ['worktree', 'remove', '--force', baseTree], { cwd: root });
    rmSync(scratch, { recursive: true, force: true });
  };
  process.on('SIGINT', () => { cleanup(); process.exit(130); });
  process.on('SIGTERM', () => { cleanup(); process.exit(143); });
  let browser: Browser | undefined;
  try {
    git(['worktree', 'add', '--detach', baseTree, base], root);
    const baseFrontend = join(baseTree, 'frontend');
    // The base tree builds into a fixed directory beside HEAD's target, so later
    // runs reuse it. Not HEAD's own directory: Cargo can take one tree's output
    // as fresh for the other's identically named crates.
    const { target_directory } = JSON.parse(spawnSync('cargo', ['metadata', '--format-version', '1', '--no-deps'],
      { cwd: join(root, 'rust'), encoding: 'utf8' }).stdout) as { target_directory: string };
    const gate = ['bun', join(root, 'scripts', 'gate-lock.ts'), '--'];
    run(['bun', 'install', '--frozen-lockfile'], baseFrontend);
    for (const [tree, target] of [[frontend, target_directory], [baseFrontend, join(target_directory, 'ui-compare-base')]] as const) {
      run([...gate, 'bun', 'run', 'build:web-domain'], tree, { CARGO_TARGET_DIR: target });
      run([...gate, 'bun', 'run', 'build:domain-wasm'], tree, { CARGO_TARGET_DIR: target });
    }
    const [after, before] = [await serve(frontend), await serve(baseFrontend)];
    servers.push(after, before);
    // The captures load every view many times over; queue them like a build.
    const lock = process.env.TENNOWORTH_GATE_HELD ? undefined : await acquire('ui-compare captures', {
      onWait: () => console.error('ui-compare: waiting for the machine-wide lock (bun ../scripts/gate-lock.ts --status)'),
    }).catch(error => {
      if (!unwritable(error)) throw error;
      console.error('ui-compare: cannot write the machine-wide lock; capturing unlocked');
      return undefined;
    });
    if (lock) process.on('exit', () => lock.release());
    const at = Date.now();
    browser = await chromium.launch();
    await warmUp(browser, before.url, options.routes);
    await warmUp(browser, after.url, options.routes);
    const unsettled: string[] = [];
    const results: Result[] = [];
    for (const shot of list) {
      const loads: Record<'before' | 'after', Buffer[]> = { before: [], after: [] };
      const one = async (label: 'before' | 'after') => {
        const { png, settled } = await load(browser!, (label === 'before' ? before : after).url, shot, at);
        if (!settled) unsettled.push(`${label} ${shotName(shot)}`);
        loads[label].push(png);
      };
      const hashes = (side: Buffer[]) => side.map(png => createHash('sha256').update(png).digest('hex'));
      const judge = () => classify(hashes(loads.before), hashes(loads.after));
      while (loads.before.length < LOADS.first) { await one('before'); await one('after'); }
      if (new Set([...hashes(loads.before), ...hashes(loads.after)]).size > 1) {
        while (loads.before.length < LOADS.differing) { await one('before'); await one('after'); }
      }
      // A clean difference (one rendering a side) needs fewer base loads to rule
      // out a rare base layout than a flicker does.
      const enough = () => {
        const v = judge();
        return !v.unstable ? LOADS.clean : LOADS.before;
      };
      while (judge().changed && loads.before.length < enough()) await one('before');
      const verdict = judge();
      writeFileSync(join(out, shotName(shot), 'before.png'), loads.before[0]!);
      writeFileSync(join(out, shotName(shot), 'after.png'), loads.after.find(png => !loads.before.some(b => b.equals(png))) ?? loads.after[0]!);
      const counts = await compare(browser, out, shot);
      const show = verdict.changed || verdict.unstable === 'after';
      results.push({ ...shot, ...counts, name: shotName(shot), unstable: verdict.unstable, matchesBase: verdict.matchesBase, image: show && counts.changed > 0 ? `${shotName(shot)}.png` : undefined });
    }
    if (unsettled.length) console.error(`ui-compare: still changing after 8 s, so these may differ by motion alone: ${[...new Set(unsettled)].join(', ')}`);
    writeFileSync(join(out, 'summary.md'), summary(results, base, head));
    const changed = results.filter(r => r.image);
    console.log(`ui-compare: ${changed.length} of ${results.length} views changed; ${relative(process.cwd(), join(out, 'summary.md'))}`);
    if (options.pr !== undefined) {
      if (changed.length > 50) throw new Error('ui-compare: more than 50 changed views; pass fewer --route values');
      const attach = changed.flatMap(r => ['--attach', join(out, r.image!)]);
      run(['gh', 'pr', 'comment', String(options.pr), '--body-file', join(out, 'summary.md'), ...attach], out);
    }
    return 0;
  } finally {
    await browser?.close();
    cleanup();
    if (existsSync(baseTree)) console.error(`ui-compare: could not remove ${baseTree}`);
  }
}

if (import.meta.main) {
  main().then(code => process.exit(code), error => {
    console.error(error instanceof Error ? error.message : error);
    process.exit(1);
  });
}
