import { describe, expect, it } from 'vitest';
import fixture from '../../../tests/fixtures/scan-error-categories.json';
import { asError, DesktopCmdError, diagnosticCode, diagnosticError, diagnosticHttpStatus, ERROR_CATEGORIES, errorDetail } from './errors';

// Rust's fixture tests prove each scan source produces its failure kind, and
// the desktop proves that kind maps to the fixture category and status. This
// proves the typed error contract carries them to the SPA without reading
// message text.
describe('typed scan failure categories', () => {
  it.each(fixture.cases.map(c => [c.source, c] as const))('%s', (_source, c) => {
    const error = new DesktopCmdError('scan_failed', c.message, c.category, c.httpStatus);
    expect(diagnosticError(error)).toBe(c.category);
    expect(diagnosticHttpStatus(error)).toBe(c.httpStatus);
    expect(errorDetail(error)).toEqual({ category: c.category, httpStatus: c.httpStatus });
  });

  it('keeps every fixture category inside the fixed vocabulary', () => {
    expect(ERROR_CATEGORIES).toHaveLength(11);
    for (const c of fixture.cases) expect(ERROR_CATEGORIES).toContain(c.category);
  });

  it('maps a Rust rejection object to the typed error', () => {
    const rejection = { code: 'scan_failed', message: 'refused', category: 'endpoint_rejected', http_status: 403 };
    const error = asError(rejection);
    expect(error).toBeInstanceOf(DesktopCmdError);
    expect(error.message).toBe('refused');
    expect(diagnosticError(error)).toBe('endpoint_rejected');
    expect(diagnosticHttpStatus(error)).toBe(403);
  });
});

describe('diagnostic classification', () => {
  it('never reads message text', () => {
    expect(diagnosticError('404 Not Found https://example.invalid/latest.json')).toBe('unclassified_error');
    expect(diagnosticError(new Error('bad signature token'))).toBe('unclassified_error');
    expect(diagnosticHttpStatus('Inventory endpoint returned HTTP 502 Bad Gateway (0 bytes).')).toBeNull();
  });

  it('keeps only fixed categories on a typed error', () => {
    const custom = new DesktopCmdError('x', 'message', 'not_a_category', 403);
    expect(diagnosticError(custom)).toBe('unclassified_error');
    expect(diagnosticHttpStatus(custom)).toBe(403);
  });

  it('reports a native error code, not its message', () => {
    expect(diagnosticCode(new DesktopCmdError('signin_window_failed', 'The page crashed at /home/user'))).toBe('signin_window_failed');
    expect(diagnosticCode(new DesktopCmdError('Not A Code', 'x'))).toBe('unclassified_error');
    expect(diagnosticCode(new Error('plain'))).toBeNull();
    expect(diagnosticCode('text')).toBeNull();
  });
});
