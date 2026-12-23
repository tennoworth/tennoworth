/// <reference types="node" />
import { describe, expect, it, vi } from 'vitest';
import { bugReportUrl, captureDiagnostics, capturedSnapshot, feedbackLink, feedbackProblems, feedbackSnapshot, reportText, webviewMajor, type FeedbackState } from './feedback';
import { problemSignatures, type ComponentStates, type ProblemEntry } from '../../contracts/diagnostics';
import { DesktopCmdError } from '../../contracts/errors';
import type { UpdateStatus } from '../../contracts/update';
import { readFileSync } from 'node:fs';

// Vite refuses to serve dot-directories, so the form is read from disk,
// relative to frontend/ where the suite runs.
const bugForm = readFileSync('../.github/ISSUE_TEMPLATE/bug-report.yml', 'utf8');

const state: FeedbackState = {
  capturedAt: '2026-09-09T00:00:00Z', build: 'abc1234', appVersion: '0.8.0', platform: 'linux', view: 'landing',
  phase: 'error', scanning: false, scanError: { category: 'numeric_out_of_range', httpStatus: null },
  autoScan: null, wfmSession: 'logged_out', wfmError: null,
  marketLoaded: true, marketError: null, theme: 'dark', width: 1280, height: 720,
  gamingMode: false, webview: null,
};

const unknown = { state: 'unknown' } as const;
const components: ComponentStates = {
  scan: unknown, definitions: unknown, update: unknown, overlay: unknown, trades: unknown, sign_in: unknown,
  presence: unknown, watches: unknown, listings: unknown, storage: { state: 'working' },
  market: { state: 'failing', area: 'market', code: 'http_error', http_status: 503 },
};
const entry = (area: ProblemEntry['area'], code: ProblemEntry['code'], more: Partial<ProblemEntry> = {}): ProblemEntry =>
  ({ hour: '2026-12-01T12:00:00Z', version: '0.10.111', area, code, count: 1, ...more });

describe('feedback diagnostics', () => {
  it('prefills the existing GitHub form with a reviewable snapshot', () => {
    const snapshot = feedbackSnapshot(state, null, null);
    const link = feedbackLink(snapshot, true);
    const url = new URL(link.url);
    expect(url.origin).toBe('https://github.com');
    expect(url.searchParams.get('template')).toBe('bug-report.yml');
    expect(url.searchParams.get('surface')).toBe('Desktop app');
    expect(url.searchParams.get('operating-system')).toBe('Linux');
    expect(url.searchParams.get('attachments')).toContain(JSON.stringify(snapshot, null, 2));
    expect(snapshot.inventory.error).toBe('numeric_out_of_range');
    expect(snapshot.update.status).toBe('unavailable');
    expect(link.needsAttachment).toBe(false);
  });

  it('reports the installed version even when the updater never answers', () => {
    const snapshot = feedbackSnapshot(state, null, null);
    expect(snapshot.app.version).toBe('0.8.0');
    expect(new URL(feedbackLink(snapshot, false).url).searchParams.get('version')).toBe('0.8.0 (build abc1234)');
    const unknown = feedbackSnapshot({ ...state, appVersion: null }, null, null);
    expect(new URL(feedbackLink(unknown, false).url).searchParams.get('version')).toBe('Unknown version (build abc1234)');
    const update = { current_version: '0.8.1', checked: true, outcome: 'offline', available: false, support: 'supported', version: null, notes: null } as UpdateStatus;
    expect(feedbackSnapshot(state, update, null).app.version).toBe('0.8.1');
    expect(feedbackSnapshot(state, update, null).update).toMatchObject({ checked: true, outcome: 'offline', available: false });
  });

  it('excludes diagnostics when unchecked', () => {
    const url = new URL(feedbackLink(feedbackSnapshot(state, null, null), false).url);
    expect(url.searchParams.has('attachments')).toBe(false);
  });

  it('does not serialize arbitrary errors or extra account/inventory properties', () => {
    const snapshot = feedbackSnapshot({
      ...state,
      scanError: { category: 'unclassified_error', httpStatus: null },
      marketError: { category: 'timeout', httpStatus: null },
      wfmError: new DesktopCmdError('wfm', '/v2/me returned 403 Forbidden: secret-user-value', 'unclassified_error', 403),
      autoScan: { enabled: true, cadenceMinutes: 30, adoptAutomatically: true, held: false, gameRunning: true, lastScanAt: null, lastError: 'secret-user-value HTTP 500', lastFailure: { category: 'unclassified_error', httpStatus: 500 }, nextCheckAt: null, awaitingLoad: false },
      accountId: 'secret-user-value', inventory: ['private item'],
    } as FeedbackState, null, null);
    const text = JSON.stringify(snapshot);
    expect(text).not.toContain('secret-user-value');
    expect(text).not.toContain('private');
    expect(snapshot.inventory.error).toBe('unclassified_error');
    expect(snapshot.market.error).toBe('timeout');
    expect(snapshot.wfm).toEqual({ session: 'logged_out', error: 'wfm', httpStatus: 403 });
    expect(snapshot.autoScan).toMatchObject({ enabled: true, gameRunning: true, error: 'unclassified_error', httpStatus: 500 });
  });

  it('uses a file fallback when the encoded URL is too large', () => {
    const snapshot = feedbackSnapshot({ ...state, view: 'x'.repeat(7000) }, null, null);
    const link = feedbackLink(snapshot, true);
    expect(link.needsAttachment).toBe(true);
    expect(link.url.length).toBeLessThan(6000);
    expect(new URL(link.url).searchParams.has('attachments')).toBe(false);
  });
});

describe('problem signatures', () => {
  it('lists each once, worst first, whatever the counts', () => {
    expect(problemSignatures([
      entry('overlay', 'ocr_failed', { count: 900 }),
      entry('scan', 'endpoint_rejected', { http_status: 403 }),
      entry('scan', 'endpoint_rejected', { http_status: 403, version: '0.10.110' }),
      entry('wfm', 'auth_rejected'),
      entry('update', 'install_failed'),
      entry('wfm', 'listing_unknown_outcome'),
    ])).toEqual([
      'wfm.listing_unknown_outcome', 'update.install_failed', 'scan.endpoint_rejected.403',
      'wfm.auth_rejected', 'overlay.ocr_failed',
    ]);
  });

  it('come first in the report, and leaving the history out removes the ones only it had', () => {
    const history = [entry('storage', 'open_failed'), entry('market', 'http_error', { http_status: 503 })];
    const full = feedbackSnapshot(state, null, null, components, history);
    expect(full).toMatchObject({ schema: 3, signatures: ['storage.open_failed', 'market.http_error.503'], components, history });
    expect(reportText(full).startsWith('Problem signatures:\n- storage.open_failed\n- market.http_error.503\n')).toBe(true);
    expect(new URL(feedbackLink(full, true).url).searchParams.get('attachments')).toBe(reportText(full));
    expect(feedbackLink(full, false).url).not.toContain('open_failed');

    const without = feedbackSnapshot(state, null, null, components, 'left_out');
    expect(without.signatures).toEqual(['market.http_error.503']);
    expect(reportText(without)).not.toContain('open_failed');
  });

  it('says unknown when neither can be read', () => {
    expect(feedbackSnapshot(state, null, null)).toMatchObject({ signatures: [], components: 'unknown', history: 'unknown' });
  });

  it('stay in the link when the rest needs a file', () => {
    const history = Array.from({ length: 200 }, () => entry('storage', 'open_failed'));
    const link = feedbackLink(feedbackSnapshot(state, null, null, components, history), true);
    expect(link.needsAttachment).toBe(true);
    expect(link.url.length).toBeLessThanOrEqual(6000);
    const text = new URL(link.url).searchParams.get('attachments')!;
    expect(text).toContain('- storage.open_failed\n- market.http_error.503');
    expect(text).not.toContain('"schema"');
  });
});

it('reads only the major version of WebView2', () => {
  expect(webviewMajor('Mozilla/5.0 (Windows NT 10.0) Chrome/131.0.0.0 Safari/537.36 Edg/131.0.2903.70')).toBe(131);
  expect(webviewMajor('Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/605.1.15 Version/18.0 Safari/605.1.15')).toBeNull();
});

describe('feedback problems', () => {
  it('names each failing area in words, without error text', () => {
    const snapshot = feedbackSnapshot({
      ...state,
      scanError: { category: 'game_not_running', httpStatus: null },
      wfmError: new DesktopCmdError('signin_window_failed', 'The page crashed at /home/user'),
      marketError: null,
    }, null, { operation: 'install', status: 'failed', error: 'signature_error' });
    expect(feedbackProblems(snapshot)).toEqual([
      { area: 'Scan', summary: 'Warframe was not running' },
      { area: 'warframe.market sign-in', summary: 'the sign-in window failed' },
      { area: 'Update', summary: 'a signature check failed' },
    ]);
  });

  it.each([
    ['offline', 'the server could not be reached'],
    ['rejected', 'the server returned an error'],
    ['invalid_manifest', 'the update information could not be read'],
    ['unavailable', 'the check could not run'],
  ])('names an update check that ended %s', (error, summary) => {
    const snapshot = feedbackSnapshot({ ...state, scanError: null }, null, { operation: 'check', status: 'failed', error });
    expect(feedbackProblems(snapshot)).toEqual([{ area: 'Update', summary }]);
  });

  it('adds the HTTP status and is empty when nothing failed', () => {
    const rejected = feedbackSnapshot({ ...state, scanError: { category: 'endpoint_rejected', httpStatus: 403 } }, null, null);
    expect(feedbackProblems(rejected)).toEqual([{ area: 'Scan', summary: 'the inventory request was refused (HTTP 403)' }]);
    expect(feedbackProblems(feedbackSnapshot({ ...state, scanError: null }, null, null))).toEqual([]);
  });
});

describe('bug report links', () => {
  // GitHub drops a prefill whose id the form lacks, or that targets a dropdown,
  // without any error - the report just arrives with the field empty.
  it('prefill only fields the form has as text inputs', () => {
    const fields = new Map([...bugForm.matchAll(/- type: (\w+)\n\s+id: ([\w-]+)/g)].map(m => [m[2], m[1]]));
    const snapshot = feedbackSnapshot(state, null, null);
    const url = new URL(feedbackLink(snapshot, true).url);
    const keys = [...url.searchParams.keys()].filter(k => k !== 'template');
    expect(keys.sort()).toEqual(['attachments', 'operating-system', 'surface', 'version']);
    for (const key of keys) expect(['input', 'textarea']).toContain(fields.get(key));
    expect(url.searchParams.get('template')).toBe('bug-report.yml');
  });

  it('prefills only the fields it is given', () => {
    const url = new URL(bugReportUrl({ surface: 'Website', version: 'build abc1234' }));
    expect(url.searchParams.get('surface')).toBe('Website');
    expect(url.searchParams.get('version')).toBe('build abc1234');
    expect(url.searchParams.has('operating-system')).toBe(false);
    expect(url.searchParams.has('attachments')).toBe(false);
  });
});

describe('reading the app state', () => {
  const sources = {
    operation: () => null,
    updateStatus: async (): Promise<UpdateStatus> => { throw new Error('refused'); },
    componentStates: async () => components,
    problemHistory: async () => ({ available: true, enabled: true, saved: true, entries: [entry('scan', 'credentials_not_found'), entry('storage', 'open_failed')] }),
  };

  it('keeps what answered when one read fails and another never does', async () => {
    vi.useFakeTimers();
    try {
      const { now, settled } = captureDiagnostics(state, { ...sources, problemHistory: () => new Promise(() => {}) });
      expect(now).toMatchObject({ update: null, components: null, history: 'unknown' });
      await vi.advanceTimersByTimeAsync(1500);
      expect(await settled).toMatchObject({ update: null, components, history: 'unknown' });
    } finally {
      vi.useRealTimers();
    }
  });

  it('leaves recent problems and their codes out when the player does', async () => {
    const capture = await captureDiagnostics(state, sources).settled;
    expect(capturedSnapshot(capture, true).signatures).toContain('storage.open_failed');
    const without = capturedSnapshot(capture, false);
    expect(without.history).toBe('left_out');
    expect(without.signatures).toEqual(['market.http_error.503']);
  });

  it('fits a full problem history in a GitHub comment', () => {
    const entries = Array.from({ length: 200 }, () => entry('scan', 'credentials_not_found', { http_status: 403, location: 'src/services/inventory/auto_scan.rs:1234' }));
    const text = reportText(feedbackSnapshot(state, null, null, components, entries));
    expect(text.length).toBeLessThan(60_000);
    expect(JSON.parse(text.split('```json\n')[1].split('\n```')[0]).history).toHaveLength(200);
  });
});
