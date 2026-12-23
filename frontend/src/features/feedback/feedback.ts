import { diagnosticCode, diagnosticError, diagnosticHttpStatus, type DiagnosticDetail } from '../../contracts/errors';
import type { AutoScanStatus } from '../../contracts/desktop';
import type { UpdateStatus } from '../../contracts/update';
import { problemSignatures, type ComponentStates, type ProblemEntry, type ProblemHistory } from '../../contracts/diagnostics';

const issueUrl = 'https://github.com/tennoworth/tennoworth/issues/new';
export const improvementUrl = `${issueUrl}?template=improvement.yml`;
// Leave room for browser/OS URL handling; larger snapshots travel as files.
const maxIssueUrlLength = 6000;

export type WfmSession = 'logged_out' | 'locked' | 'unlocked' | 'unknown';

export interface FeedbackState {
  capturedAt: string;
  build: string;
  /** From the native health check, so the report has a version even when the updater never answers. */
  appVersion: string | null;
  platform: string | null;
  view: string;
  phase: string;
  scanning: boolean;
  scanError: DiagnosticDetail | null;
  autoScan: AutoScanStatus | null;
  wfmSession: WfmSession;
  wfmError: unknown;
  marketLoaded: boolean;
  marketError: DiagnosticDetail | null;
  theme: string;
  width: number;
  height: number;
  gamingMode: boolean;
  /** WebView2's major version. WebKitGTK's user agent does not carry its own. */
  webview: number | null;
}

/** Newest first, or why there are none. */
export type ReportedHistory = ProblemEntry[] | 'off' | 'left_out' | 'unknown';

export function webviewMajor(userAgent: string): number | null {
  const major = /\bEdg\/(\d{1,4})\./.exec(userAgent)?.[1];
  return major ? Number(major) : null;
}

type Operation = { operation: string; status: string; error: string | null };

export function feedbackSnapshot(
  state: FeedbackState, update: UpdateStatus | null, operation: Operation | null,
  components: ComponentStates | null = null, history: ReportedHistory = 'unknown',
) {
  const failing = Object.values(components ?? {}).flatMap((part) => part.state === 'failing' ? [part] : []);
  return {
    schema: 3,
    signatures: problemSignatures([...failing, ...(Array.isArray(history) ? history : [])]),
    capturedAt: state.capturedAt,
    app: { version: update?.current_version ?? state.appVersion, build: state.build, platform: state.platform },
    surface: 'desktop',
    screen: state.view,
    inventory: {
      phase: state.phase,
      scanning: state.scanning,
      error: state.scanError?.category ?? null,
      httpStatus: state.scanError?.httpStatus ?? null,
    },
    autoScan: state.autoScan
      ? {
        enabled: state.autoScan.enabled,
        gameRunning: state.autoScan.gameRunning,
        held: state.autoScan.held,
        error: state.autoScan.lastError ? (state.autoScan.lastFailure?.category ?? 'unclassified_error') : null,
        httpStatus: state.autoScan.lastFailure?.httpStatus ?? null,
      }
      : null,
    wfm: {
      session: state.wfmSession,
      error: diagnosticCode(state.wfmError) ?? diagnosticError(state.wfmError),
      httpStatus: diagnosticHttpStatus(state.wfmError),
    },
    market: { loaded: state.marketLoaded, error: state.marketError?.category ?? null },
    update: update ? { checked: update.checked, outcome: update.outcome, available: update.available, support: update.support, version: update.version, lastOperation: operation } : { status: 'unavailable', lastOperation: operation },
    environment: { gamingMode: state.gamingMode, webview: state.webview },
    appearance: { theme: state.theme, width: state.width, height: state.height },
    components: components ?? 'unknown' as const,
    history,
  };
}

export type FeedbackSnapshot = ReturnType<typeof feedbackSnapshot>;

export interface DiagnosticsCapture {
  state: FeedbackState;
  operation: Operation | null;
  update: UpdateStatus | null;
  components: ComponentStates | null;
  history: ReportedHistory;
}

export interface DiagnosticsSources {
  operation(): Operation | null;
  updateStatus(): Promise<UpdateStatus>;
  componentStates(): Promise<ComponentStates>;
  problemHistory(): Promise<ProblemHistory>;
}

/** What is known at once, and the same capture with the answers added. A read
 *  that fails or never answers stays unknown and holds up none of the others. */
export function captureDiagnostics(state: FeedbackState, sources: DiagnosticsSources): { now: DiagnosticsCapture; settled: Promise<DiagnosticsCapture> } {
  const now: DiagnosticsCapture = { state, operation: sources.operation(), update: null, components: null, history: 'unknown' };
  const settled = Promise.all([answer(sources.updateStatus), answer(sources.componentStates), answer(sources.problemHistory)])
    .then(([update, components, history]): DiagnosticsCapture => ({
      ...now, update, components,
      history: !history?.available ? 'unknown' : history.enabled ? [...history.entries].reverse() : 'off',
    }));
  return { now, settled };
}

async function answer<T>(read: () => Promise<T>): Promise<T | null> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  try {
    return await Promise.race([read(), new Promise<null>((resolve) => { timer = setTimeout(() => resolve(null), 1500); })]);
  } catch {
    return null;
  } finally {
    clearTimeout(timer);
  }
}

export const hasRecentProblems = (capture: DiagnosticsCapture | null) => Array.isArray(capture?.history) && capture.history.length > 0;

export function capturedSnapshot(capture: DiagnosticsCapture, includeHistory: boolean): FeedbackSnapshot {
  return feedbackSnapshot(capture.state, capture.update, capture.operation, capture.components, hasRecentProblems(capture) && !includeHistory ? 'left_out' : capture.history);
}

const categoryText: Record<string, string> = {
  game_not_running: 'Warframe was not running',
  credentials_not_found: 'the game session was not found in memory',
  scan_busy: 'a scan was already running',
  endpoint_rejected: 'the inventory request was refused',
  permission_denied: 'permission was denied',
  numeric_out_of_range: 'a number was out of range',
  not_found: 'something was not found',
  timeout: 'the request timed out',
  signature_error: 'a signature check failed',
  connection_error: 'the connection failed',
  unclassified_error: 'an unrecognized error',
  keyring_unavailable: 'the system keyring did not answer',
  key_file_unreadable: 'the sign-in key file could not be read',
  key_unsaved: 'the sign-in key could not be saved',
  signin_window_failed: 'the sign-in window failed',
  wfm: 'warframe.market returned an error',
  internal: 'an internal error',
  offline: 'the server could not be reached',
  rejected: 'the server returned an error',
  invalid_manifest: 'the update information could not be read',
  unavailable: 'the check could not run',
};

export interface FeedbackProblem {
  area: string;
  summary: string;
}

/** The failures a report will carry, in words, so the reporter can see what it is about before leaving the app. */
export function feedbackProblems(snapshot: FeedbackSnapshot): FeedbackProblem[] {
  const describe = (category: string, status: number | null) => {
    const text = categoryText[category] ?? category.replaceAll('_', ' ');
    return status ? `${text} (HTTP ${status})` : text;
  };
  const problems: FeedbackProblem[] = [];
  if (snapshot.inventory.error) problems.push({ area: 'Scan', summary: describe(snapshot.inventory.error, snapshot.inventory.httpStatus) });
  if (snapshot.autoScan?.error) problems.push({ area: 'Automatic scan', summary: describe(snapshot.autoScan.error, snapshot.autoScan.httpStatus) });
  if (snapshot.wfm.error) problems.push({ area: 'warframe.market sign-in', summary: describe(snapshot.wfm.error, snapshot.wfm.httpStatus) });
  if (snapshot.market.error) problems.push({ area: 'Market data', summary: describe(snapshot.market.error, null) });
  const failed = snapshot.update.lastOperation;
  if (failed?.status === 'failed') problems.push({ area: 'Update', summary: describe(failed.error ?? 'unclassified_error', null) });
  return problems;
}

/** Prefill values for bug-report.yml; each key is a field id in that form. */
export function bugReportUrl(fields: { surface: string; version: string; os?: string | null; attachments?: string }) {
  const params = new URLSearchParams({ template: 'bug-report.yml', surface: fields.surface, version: fields.version });
  if (fields.os) params.set('operating-system', fields.os);
  if (fields.attachments) params.set('attachments', fields.attachments);
  return `${issueUrl}?${params}`;
}

export const signatureText = (signatures: string[]) => signatures.length ? `Problem signatures:\n${signatures.map((signature) => `- ${signature}`).join('\n')}\n\n` : '';

/** What the Diagnostics field is filled with, and what Copy report copies. */
export function reportText(snapshot: FeedbackSnapshot): string {
  const spaced = JSON.stringify(snapshot, null, 2);
  // GitHub refuses a comment past 65,536 characters, and a full problem history nears it.
  const json = spaced.length > 32_000 ? JSON.stringify(snapshot) : spaced;
  return `${signatureText(snapshot.signatures)}App-state snapshot (no error text):\n\n\`\`\`json\n${json}\n\`\`\``;
}

export function feedbackLink(snapshot: FeedbackSnapshot, includeState: boolean) {
  const os = snapshot.app.platform === 'windows' ? 'Windows' : snapshot.app.platform === 'linux' ? 'Linux' : null;
  const fields = { surface: 'Desktop app', version: `${snapshot.app.version ?? 'Unknown version'} (build ${snapshot.app.build})`, os };
  if (!includeState) return { url: bugReportUrl(fields), needsAttachment: false };
  const full = bugReportUrl({ ...fields, attachments: reportText(snapshot) });
  if (full.length <= maxIssueUrlLength) return { url: full, needsAttachment: false };
  // The file carries the rest. The least serious signatures are dropped first.
  for (let keep = snapshot.signatures.length; keep > 0; keep -= 1) {
    const url = bugReportUrl({ ...fields, attachments: signatureText(snapshot.signatures.slice(0, keep)) });
    if (url.length <= maxIssueUrlLength) return { url, needsAttachment: true };
  }
  return { url: bugReportUrl(fields), needsAttachment: true };
}
