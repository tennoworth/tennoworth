import type { CmdError, ErrorCategory } from './generated/desktop';

export type { ErrorCategory };

/** The fixed category vocabulary generated from Rust. Kept as the runtime
 *  validation list so only fixed identifiers can enter diagnostics/feedback. */
export const ERROR_CATEGORIES: readonly ErrorCategory[] = [
  'game_not_running', 'credentials_not_found', 'scan_busy', 'endpoint_rejected',
  'permission_denied', 'numeric_out_of_range', 'not_found', 'timeout',
  'signature_error', 'connection_error', 'unclassified_error',
];

export function isErrorCategory(value: unknown): value is ErrorCategory {
  return typeof value === 'string' && (ERROR_CATEGORIES as readonly string[]).includes(value);
}

export class DesktopCmdError extends Error implements CmdError {
  code: string;
  category?: ErrorCategory;
  http_status?: number;
  constructor(code: string, message: string, category?: unknown, httpStatus?: unknown) {
    super(message);
    this.name = 'DesktopCmdError';
    this.code = code;
    if (isErrorCategory(category)) this.category = category;
    if (typeof httpStatus === 'number' && Number.isInteger(httpStatus)) this.http_status = httpStatus;
  }
}

/** One fixed diagnostic category and HTTP status, with no message text. */
export interface DiagnosticDetail {
  category: ErrorCategory;
  httpStatus: number | null;
}

export function humanError(e: unknown): string {
  return e instanceof Error ? e.message : String(e);
}

/**
 * Normalize a rejection to an Error: a Tauri command rejection arrives as
 * `{ code, message, category?, http_status? }` and becomes a `DesktopCmdError`;
 * everything else is left alone or stringified. Never reads message prose.
 */
export function asError(error: unknown): Error {
  if (error instanceof Error) return error;
  if (error && typeof error === 'object') {
    const o = error as { code?: unknown; message?: unknown; category?: unknown; http_status?: unknown };
    if (typeof o.code === 'string' && typeof o.message === 'string') {
      return new DesktopCmdError(o.code, o.message, o.category, o.http_status);
    }
  }
  return new Error(String(error));
}

/**
 * The fixed diagnostic category an error was classified under at its source,
 * or `null` when there is no error. Never reads message text: a JS-origin error
 * with no typed category reports `unclassified_error`.
 */
export function diagnosticError(error: unknown): ErrorCategory | null {
  if (!error) return null;
  const known = asError(error);
  if (known instanceof DesktopCmdError) return known.category ?? 'unclassified_error';
  return 'unclassified_error';
}

/** The HTTP status captured where the error was produced, never parsed from text. */
export function diagnosticHttpStatus(error: unknown): number | null {
  if (!error) return null;
  const known = asError(error);
  if (known instanceof DesktopCmdError) return known.http_status ?? null;
  return null;
}

/** The category/status pair a captured failure reports, for typed state. */
export function errorDetail(error: unknown): DiagnosticDetail | null {
  if (!error) return null;
  return { category: diagnosticError(error) ?? 'unclassified_error', httpStatus: diagnosticHttpStatus(error) };
}

/** A native command's error code. Codes are fixed identifiers; anything else is not reported. */
export function diagnosticCode(error: unknown): string | null {
  if (!(error instanceof DesktopCmdError)) return null;
  return /^[a-z][a-z0-9_]{0,39}$/.test(error.code) ? error.code : 'unclassified_error';
}
