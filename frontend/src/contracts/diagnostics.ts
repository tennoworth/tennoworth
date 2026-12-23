import type { ComponentStates, ProblemEntry, ProblemHistory } from './generated/desktop';

export type { ComponentStates, ProblemEntry, ProblemHistory } from './generated/desktop';

/** The local problem history. A bug report holds it only if the user keeps it in;
 *  the Diagnostics sharing level sends its codes (contracts/sharing.ts). */
export interface DiagnosticsCapability {
  getDiagnostics(): Promise<ProblemHistory>;
  /** Turning it off also deletes the history. May be partly done when it rejects, so read it again. */
  setDiagnosticsEnabled(enabled: boolean): Promise<ProblemHistory>;
  clearDiagnostics(): Promise<ProblemHistory>;
  /** How each part of the app last did in this run, whether or not the history is on. */
  componentStates(): Promise<ComponentStates>;
  /** True once after a run that ended in a crash. */
  takeCrashNotice(): Promise<boolean>;
}

type ProblemKind = Pick<ProblemEntry, 'area' | 'code' | 'http_status'>;

/** The text one kind of problem is grouped and searched by, across versions. */
export function problemSignature({ area, code, http_status }: ProblemKind): string {
  return http_status == null ? `${area}.${code}` : `${area}.${code}.${http_status}`;
}

// What to look at first. Never the count: one broken install can retry all day.
const AREA_RANK: Record<ProblemEntry['area'], number> = {
  crash: 0, storage: 0, update: 1, webview: 1, scan: 2, definitions: 2, frontend: 3, market: 3, overlay: 3, trades: 3, wfm: 3,
};
const CODE_RANK: Partial<Record<ProblemEntry['code'], number>> = {
  listing_unknown_outcome: 0, startup_failed: 0,
  // A forced quit or a power cut looks the same.
  abnormal_exit: 3,
  // WebView2 starts another graphics process.
  gpu_exited: 3,
  auth_rejected: 2, keyring_unavailable: 2,
};

/** Each signature once, worst first, then in the order given. */
export function problemSignatures(problems: ProblemKind[]): string[] {
  const rank = ({ area, code }: ProblemKind) => CODE_RANK[code] ?? AREA_RANK[area];
  return [...new Set([...problems].sort((a, b) => rank(a) - rank(b)).map(problemSignature))];
}
