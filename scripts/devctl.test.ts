import { describe, expect, test } from 'bun:test';
import { mkdtempSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createServer } from 'node:net';
import { DevctlError, PROTOCOL_VERSIONS, TOOLS, answerRpc, checkSyntax, evalBody, formatLog, newLines, readHandshake, readLog, send } from './devctl.ts';

const line = (level: string, message: string) =>
  JSON.stringify({ timestamp: '2026-12-12T00:00:00Z', level, target: 'tennoworth_desktop::x', fields: { message } });

describe('devctl', () => {
  test('logs keep the newest lines at or above the level, and skip a torn last line', () => {
    const text = [line('INFO', 'a'), line('WARN', 'b'), line('DEBUG', 'c'), line('ERROR', 'd'), '{"timestamp":'].join('\n');
    expect(readLog(text, 10, 'warn').map((e) => e.fields.message)).toEqual(['b', 'd']);
    expect(readLog(text, 2).map((e) => e.fields.message)).toEqual(['c', 'd']);
    expect(formatLog(readLog(text, 1)[0]!)).toBe('2026-12-12T00:00:00Z ERROR tennoworth_desktop::x: d');
    expect(() => readLog(text, 1, 'loud')).toThrow(DevctlError);
    expect(() => readLog(text, 0)).toThrow(/positive/);
  });

  test('eval wraps an expression and leaves a body alone', () => {
    expect(evalBody('document.title', false)).toBe('return (document.title);');
    expect(evalBody(' document.title; ', false)).toBe('return (document.title);');
    expect(evalBody('const a = 1; return a;', true)).toBe('const a = 1; return a;');
  });

  test('a syntax error is reported before anything is sent', () => {
    expect(checkSyntax('return await fetch("/");')).toBe('return await fetch("/");');
    expect(() => checkSyntax(evalBody('document.title +', false))).toThrow(/SyntaxError/);
  });

  test('following the log counts bytes and waits for a line to finish', () => {
    const first = Buffer.from('{"a":"é"}\n');
    const both = Buffer.concat([first, Buffer.from('{"b":"ü"}\n{"c":')]);
    expect(newLines(first, 0)).toEqual({ text: '{"a":"é"}\n', next: first.length });
    expect(newLines(both, first.length)).toEqual({ text: '{"b":"ü"}\n', next: first.length + 11 });
    expect(newLines(both, first.length + 11)).toEqual({ text: '', next: first.length + 11 });
    expect(newLines(first, 999).next).toBe(first.length);
  });

  test('the handshake is required and must have its fields', () => {
    const dir = mkdtempSync(join(tmpdir(), 'devctl-'));
    expect(() => readHandshake(dir)).toThrow(/no dev app has run here/);
    writeFileSync(join(dir, 'devctl.json'), JSON.stringify({ port: 1 }));
    expect(() => readHandshake(dir)).toThrow(/not a devctl handshake/);
    writeFileSync(join(dir, 'devctl.json'), JSON.stringify({ port: 1, token: 't', pid: 2 }));
    expect(readHandshake(dir)).toEqual({ port: 1, token: 't', pid: 2 });
  });

  test('the MCP side answers the handshake, lists the tools and refuses unknown ones', async () => {
    const init = await answerRpc({ jsonrpc: '2.0', id: 1, method: 'initialize', params: { protocolVersion: '2025-06-18' } });
    expect(init).toMatchObject({ id: 1, result: { protocolVersion: '2025-06-18', capabilities: { tools: {} } } });
    const future = await answerRpc({ jsonrpc: '2.0', id: 9, method: 'initialize', params: { protocolVersion: '2099-01-01' } });
    expect(future).toMatchObject({ result: { protocolVersion: PROTOCOL_VERSIONS[0] } });
    expect(await answerRpc({ jsonrpc: '2.0', method: 'notifications/initialized' })).toBeUndefined();

    const list = (await answerRpc({ jsonrpc: '2.0', id: 2, method: 'tools/list' })) as { result: { tools: { name: string }[] } };
    expect(list.result.tools.map((t) => t.name)).toEqual(TOOLS.map((t) => t.name));
    for (const tool of TOOLS) expect(tool.inputSchema.type).toBe('object');

    const unknown = await answerRpc({ jsonrpc: '2.0', id: 3, method: 'tools/call', params: { name: 'nope' } });
    expect(unknown).toMatchObject({ id: 3, error: { code: -32602 } });
    const missing = await answerRpc({ jsonrpc: '2.0', id: 4, method: 'resources/list' });
    expect(missing).toMatchObject({ id: 4, error: { code: -32601 } });
  });

  test('a connection closed without a reply fails instead of waiting forever', async () => {
    const server = createServer((socket) => socket.once('data', () => socket.end()));
    await new Promise<void>((r) => server.listen(0, '127.0.0.1', r));
    const port = (server.address() as { port: number }).port;
    try {
      await expect(send({ op: 'ping' }, { port, token: 't', pid: 1 })).rejects.toThrow(/closed the connection without replying/);
    } finally {
      server.close();
    }
  });
});
