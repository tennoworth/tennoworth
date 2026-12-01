import type { ProblemEntry, ProblemHistory } from './generated/desktop';

export type { ProblemEntry, ProblemHistory } from './generated/desktop';

/** The local problem history. Nothing in it is ever sent by the app. */
export interface DiagnosticsCapability {
  getDiagnostics(): Promise<ProblemHistory>;
  /** Turning it off also deletes the history. May be partly done when it rejects, so read it again. */
  setDiagnosticsEnabled(enabled: boolean): Promise<ProblemHistory>;
  clearDiagnostics(): Promise<ProblemHistory>;
}

/** The text one kind of problem is grouped and searched by, across versions. */
export function problemSignature(entry: Pick<ProblemEntry, 'area' | 'code'>): string {
  return `${entry.area}.${entry.code}`;
}
