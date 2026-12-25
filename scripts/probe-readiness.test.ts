import { describe, expect, test } from 'bun:test';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFileSync } from 'node:child_process';
import { runInNewContext } from 'node:vm';

const source = readFileSync(new URL('../rust/tennoworth-desktop/src/shell/probe.rs', import.meta.url), 'utf8');
const script = source.split('const PROBE_JS: &str = r#"')[1].split('"#;')[0]
  .replace('__RUNTAG__', 'fixture').replace('__FIXTURE__', '{}')
  .replace('__DOMAIN_CASES__', readFileSync(new URL('../tests/fixtures/domain-ipc.json', import.meta.url), 'utf8'));

function harness(settleFetch = false) {
  let now = 0;
  let mounted = false;
  let fetches = 0;
  const calls: { command: string; args?: { payload: string } }[] = [];
  const timers: { at: number; callback: () => void }[] = [];
  runInNewContext(script, {
    Date: class extends Date { static now() { return now; } },
    setTimeout(callback: () => void, ms: number) { timers.push({ at: now + ms, callback }); },
    document: {
      readyState: 'complete', title: 'Fixture', body: { innerText: '' },
      addEventListener() {},
      querySelector(selector: string) { return selector === '#app' ? { childElementCount: mounted ? 1 : 0 } : null; },
    },
    window: { __TAURI__: { core: { invoke(command: string, args?: { payload: string }) {
      calls.push({ command, args }); return Promise.resolve(null);
    } } } },
    location: { origin: 'tauri://localhost', href: 'tauri://localhost', protocol: 'tauri:' },
    localStorage: { getItem() { return null; }, setItem() {} },
    console: { error() {} },
    // Stop after startup evidence is captured; later scenarios are native gates.
    fetch() {
      fetches++;
      return settleFetch
        ? Promise.resolve({ ok: true, status: 200, type: 'basic', text: () => Promise.resolve('{}') })
        : new Promise(() => {});
    },
  });
  return {
    mount() { mounted = true; },
    get fetches() { return fetches; },
    calls,
    async advance(ms: number) {
      const end = now + ms;
      while (timers.length && timers[0].at <= end) {
        const timer = timers.shift()!; now = timer.at; timer.callback();
        await Promise.resolve(); await Promise.resolve();
      }
      now = end;
      await Promise.resolve(); await Promise.resolve();
    },
  };
}

describe('native probe startup readiness', () => {
  test('waits for a late shell mount before starting scenarios', async () => {
    const h = harness();
    await h.advance(1400);
    expect(h.fetches).toBe(0);
    h.mount();
    await h.advance(50);
    expect(h.fetches).toBe(1);
    expect(h.calls).toEqual([]);
  });

  test('reports and exits when the shell never mounts', async () => {
    const h = harness();
    await h.advance(15000);
    expect(h.fetches).toBe(0);
    const report = h.calls.find(call => call.command === 'probe_report');
    expect(JSON.parse(report!.args!.payload).fatal).toContain('did not mount');
    expect(h.calls.some(call => call.command === 'probe_exit')).toBe(true);
  });

  test('reports and exits after a scenario assertion fails', async () => {
    const h = harness(true);
    h.mount();
    await h.advance(50);
    await new Promise(resolve => globalThis.setTimeout(resolve, 0));
    const report = h.calls.find(call => call.command === 'probe_report');
    expect(JSON.parse(report!.args!.payload).fatal).toContain('Probe usage reporting was not disabled');
    expect(h.calls.some(call => call.command === 'probe_exit')).toBe(true);
  });

  test('reports and exits when a scenario stalls without settling', async () => {
    // harness() leaves fetch unsettled, so the chain hangs after the first
    // request and only the watchdog can end the run.
    const h = harness();
    h.mount();
    await h.advance(50);
    expect(h.fetches).toBe(1);
    expect(h.calls.some(call => call.command === 'probe_exit')).toBe(false);
    await h.advance(90000);
    await new Promise(resolve => globalThis.setTimeout(resolve, 0));
    const report = h.calls.find(call => call.command === 'probe_report');
    expect(JSON.parse(report!.args!.payload).fatal).toContain('watchdog');
    expect(h.calls.some(call => call.command === 'probe_exit')).toBe(true);
  });
});

// The page script's own check, so the shapes below test what the probe runs.
const validSessionState = runInNewContext(
  script.slice(script.indexOf('  function count('), script.indexOf('  function checkDomain()')) + '; validSessionState',
) as (v: unknown) => boolean;

describe('Trade Session state check', () => {
  const copies = { free: 3, estimated: 5, listed: 2, listed_per_trade: 1, holds: 5, hidden: false, cap: 5 };
  const read = { allowance: { confidence: 'scanned', remaining: 8 }, copies: { arcane_energize: copies }, orders_read: true, listings: 1, bulk_slugs: [] };
  const unread = { ...read, orders_read: false, listings: null,
    copies: { arcane_energize: { ...copies, free: null, listed: null, listed_per_trade: null, holds: null, cap: 5 } } };

  test('accepts the state with its orders read and unread', () => {
    expect(validSessionState(read)).toBe(true);
    expect(validSessionState(unread)).toBe(true);
    expect(validSessionState({ ...unread, copies: {}, allowance: { confidence: 'unknown', remaining: null } })).toBe(true);
  });

  test('rejects a malformed state', () => {
    for (const bad of [
      null,
      { ...read, copies: undefined, quantities: {} },
      { ...read, orders_read: undefined },
      { ...read, listings: null },
      { ...unread, listings: 0 },
      { ...read, allowance: { confidence: 'guessed', remaining: 8 } },
      { ...read, allowance: { confidence: 'scanned', remaining: -1 } },
      { ...read, bulk_slugs: null },
      { ...read, copies: { arcane_energize: { ...copies, cap: undefined } } },
      { ...read, copies: { arcane_energize: { ...copies, free: null } } },
      { ...read, copies: { arcane_energize: { ...copies, hidden: 'no' } } },
      { ...unread, copies: { arcane_energize: { ...copies } } },
    ]) expect(validSessionState(bad)).toBe(false);
  });
});

const passingReport = {
  announcementsIpc: true,
  announcementDismissal: true,
  updateNotesUiVerified: true,
  updateNotesVerified: true,
  wfm: {
    cancelIdle: { ok: true },
    loginDialogOpen: true,
    access: {
      ok: true,
      value: {
        restrictions: JSON.parse(readFileSync(new URL('../tests/fixtures/pacing.json', import.meta.url), 'utf8')),
        revision: 0,
        queue_count: 0,
      },
    },
  },
  usageExcluded: true,
  domainRejectedInvalid: true,
  sellAdvice: { asked: 20, answered: 20, history: 'current' },
  domainOperations: ['normalize_inventory', 'score_inventory', 'trade_session', 'history', 'relic_plan', 'set_recos', 'ducat_plan', 'build_plan', 'baro_value'],
  done: true,
  consoleErrors: [],
  cspViolations: [],
  appMounted: true,
  desktopBadge: true,
  scanButtonFound: true,
  scanRejection: { ok: false, code: 'scan_failed', category: 'game_not_running', message: 'Warframe is not running.' },
  scanComponent: { state: 'failing', area: 'scan', code: 'game_not_running' },
  backupRoundTrip: true,
  scanBannerText: 'Warframe does not appear to be running.',
  estimateListing: { listOffered: false, action: 'Scan game' },
  columnGuide: { found: true, open: true, entries: 8, dialogHeight: 448, listHeight: 372, firstEntryVisible: true },
  debugNotify: { count: 3, total_plat: 2175 },
};

test.skipIf(process.platform === 'win32')('packaged probe runs the supplied AppImage without rebuilding it', () => {
  const root = mkdtempSync(join(tmpdir(), 'tennoworth-package-probe-'));
  const bin = join(root, 'bin');
  const evidence = join(root, 'evidence');
  const artifact = join(root, 'TennoWorth.AppImage');
  try {
    mkdirSync(bin);
    for (const [name, body] of [
      ['xvfb-run', 'if [ "${1:-}" = "-a" ]; then shift; fi\nexec "$@"'],
      ['dbus-run-session', 'while [ "${1:-}" != "--" ]; do shift; done\nshift\nexec "$@"'],
    ]) {
      const path = join(bin, name);
      writeFileSync(path, `#!/bin/sh\n${body}\n`);
      chmodSync(path, 0o755);
    }
    symlinkSync(process.execPath, join(bin, 'bun'));
    writeFileSync(artifact, `#!/bin/sh
test "${'${APPIMAGE_EXTRACT_AND_RUN:-}'}" = 1
printf '%s' '${JSON.stringify(passingReport)}' > "${'${TENNOWORTH_PROBE_OUT}'}"
`);
    chmodSync(artifact, 0o755);

    const output = execFileSync('bash', ['scripts/probe-smoke-linux.sh', '--artifact', artifact], {
      cwd: new URL('..', import.meta.url),
      env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, TENNOWORTH_PROBE_EVIDENCE_DIR: evidence },
      encoding: 'utf8',
    });
    expect(output).toContain('probe-smoke: OK');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test.each([
  ['a refused command', 'ERR:not allowed'],
  ['no verdicts', { asked: 20, answered: 0, history: 'current' }],
  ['no history state', { asked: 20, answered: 20 }],
])('the gate rejects advice that came back with %s', (_, sellAdvice) => {
  const root = mkdtempSync(join(tmpdir(), 'tennoworth-probe-gate-'));
  const path = join(root, 'probe-report.json');
  try {
    writeFileSync(path, JSON.stringify({ ...passingReport, sellAdvice }));
    expect(() => execFileSync(process.execPath, ['scripts/check-probe-report.ts', path], { cwd: new URL('..', import.meta.url), encoding: 'utf8', stdio: 'pipe' })).toThrow('sell_advice');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('the gate rejects a Column guide that opened without visible entries', () => {
  const root = mkdtempSync(join(tmpdir(), 'tennoworth-probe-gate-'));
  const path = join(root, 'probe-report.json');
  // WebKitGTK 2.52 collapsed the guide's form to its padding: open, populated,
  // and inside the viewport, with a zero-height list.
  const collapsed = { ...passingReport, columnGuide: { found: true, open: true, entries: 8, dialogHeight: 38, listHeight: 0, firstEntryVisible: false } };
  try {
    writeFileSync(path, JSON.stringify(passingReport));
    expect(execFileSync(process.execPath, ['scripts/check-probe-report.ts', path], { cwd: new URL('..', import.meta.url), encoding: 'utf8' })).toContain('Probe smoke gate ok');
    writeFileSync(path, JSON.stringify(collapsed));
    let stderr = '';
    try {
      execFileSync(process.execPath, ['scripts/check-probe-report.ts', path], { cwd: new URL('..', import.meta.url), encoding: 'utf8', stdio: 'pipe' });
    } catch (error) {
      stderr = String((error as { stderr?: string }).stderr);
    }
    expect(stderr).toContain('Column guide did not show its entries');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('the gate rejects an unverified estimate that offers listing', () => {
  const root = mkdtempSync(join(tmpdir(), 'tennoworth-probe-gate-'));
  const path = join(root, 'probe-report.json');
  const listable = { ...passingReport, estimateListing: { listOffered: true, action: null } };
  try {
    writeFileSync(path, JSON.stringify(listable));
    let stderr = '';
    try {
      execFileSync(process.execPath, ['scripts/check-probe-report.ts', path], { cwd: new URL('..', import.meta.url), encoding: 'utf8', stdio: 'pipe' });
    } catch (error) {
      stderr = String((error as { stderr?: string }).stderr);
    }
    expect(stderr).toContain('an unverified estimate did not require a game scan');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('the gate rejects a scan rejection without the typed category', () => {
  const root = mkdtempSync(join(tmpdir(), 'tennoworth-probe-gate-'));
  const path = join(root, 'probe-report.json');
  const untyped = { ...passingReport, scanRejection: { ok: false, code: 'scan_failed', message: 'refused' } };
  try {
    writeFileSync(path, JSON.stringify(untyped));
    let stderr = '';
    try {
      execFileSync(process.execPath, ['scripts/check-probe-report.ts', path], { cwd: new URL('..', import.meta.url), encoding: 'utf8', stdio: 'pipe' });
    } catch (error) {
      stderr = String((error as { stderr?: string }).stderr);
    }
    expect(stderr).toContain('scan_inventory rejection did not carry the typed game_not_running category');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('the gate rejects a scan failure without the visible error notice', () => {
  const root = mkdtempSync(join(tmpdir(), 'tennoworth-probe-gate-'));
  const path = join(root, 'probe-report.json');
  const missingNotice = { ...passingReport, scanBannerText: null };
  try {
    writeFileSync(path, JSON.stringify(missingNotice));
    let stderr = '';
    try {
      execFileSync(process.execPath, ['scripts/check-probe-report.ts', path], { cwd: new URL('..', import.meta.url), encoding: 'utf8', stdio: 'pipe' });
    } catch (error) {
      stderr = String((error as { stderr?: string }).stderr);
    }
    expect(stderr).toContain('the scan error notice did not show the not-running message');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});

test('the gate rejects a report whose backup commands did not round-trip', () => {
  const root = mkdtempSync(join(tmpdir(), 'tennoworth-probe-gate-'));
  const path = join(root, 'probe-report.json');
  const notRoundTripped = { ...passingReport, backupRoundTrip: false };
  try {
    writeFileSync(path, JSON.stringify(notRoundTripped));
    let stderr = '';
    try {
      execFileSync(process.execPath, ['scripts/check-probe-report.ts', path], { cwd: new URL('..', import.meta.url), encoding: 'utf8', stdio: 'pipe' });
    } catch (error) {
      stderr = String((error as { stderr?: string }).stderr);
    }
    expect(stderr).toContain('encrypted backup commands did not round-trip in the real app');
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});
