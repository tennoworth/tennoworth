// Drive a running dev build (bun scripts/dev-desktop.ts) through its control
// socket: run JavaScript in a window, call commands through the webview's IPC,
// emit events, list windows, query the database read-only, read its log and
// take a window screenshot.
//
//   bun scripts/devctl.ts ping | windows | devtools [--window <label>]
//   bun scripts/devctl.ts eval [--window <label>] [--timeout <s>] [--body] <js>
//   bun scripts/devctl.ts invoke [--window <label>] [--timeout <s>] <command> [<json args>]
//   bun scripts/devctl.ts emit <event> [<json payload>]
//   bun scripts/devctl.ts sql [--timeout <s>] <query>
//   bun scripts/devctl.ts logs [--lines <n>] [--level <level>] [--follow]
//   bun scripts/devctl.ts screenshot <out.png> [--window <label>]
//   bun scripts/devctl.ts mcp
//
// `eval` takes an expression unless --body says the text is a function body
// with its own `return`; it is parsed here first, so a syntax error is reported
// at once. eval, invoke and sql wait 15 s unless --timeout says otherwise (at
// most 120). `mcp` serves these operations (all but devtools and
// following the log) as tools over stdio, one call at a time, for clients that
// speak the Model Context Protocol. The socket and its
// token are described in rust/tennoworth-desktop/src/shell/devctl.rs.
import { spawnSync } from 'node:child_process';
import { existsSync, readFileSync, rmSync, statSync } from 'node:fs';
import { createConnection } from 'node:net';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { createInterface } from 'node:readline';
import { devConfigDir } from './dev-desktop.ts';

export interface Handshake {
  port: number;
  token: string;
  pid: number;
  /** The JSON log the app writes, when it writes one. */
  log?: string | null;
}

export type Request = Record<string, unknown> & { op: string };
type Reply = { ok: true; value: unknown } | { ok: false; error: string };

export class DevctlError extends Error {}

export function readHandshake(configDir = devConfigDir()): Handshake {
  const path = join(configDir, 'devctl.json');
  if (!existsSync(path)) throw new DevctlError(`no dev app has run here yet (${path} is missing); start bun scripts/dev-desktop.ts`);
  const parsed = JSON.parse(readFileSync(path, 'utf8')) as Partial<Handshake>;
  if (typeof parsed.port !== 'number' || typeof parsed.token !== 'string' || typeof parsed.pid !== 'number') {
    throw new DevctlError(`${path} is not a devctl handshake`);
  }
  return parsed as Handshake;
}

// Above the socket's own longest wait (120 s), so its answer arrives first.
const REPLY_DEADLINE_MS = 130_000;

/** One request on its own connection: one JSON line out, one back. */
export function send(request: Request, handshake = readHandshake()): Promise<unknown> {
  return new Promise((resolve, reject) => {
    const socket = createConnection({ host: '127.0.0.1', port: handshake.port });
    socket.setTimeout(REPLY_DEADLINE_MS, () => {
      socket.destroy();
      reject(new DevctlError(`no reply from the dev app within ${REPLY_DEADLINE_MS / 1000}s`));
    });
    // After a reply this changes nothing; without one the call would wait forever.
    socket.on('close', () => reject(new DevctlError('the dev app closed the connection without replying')));
    let buffer = '';
    socket.setEncoding('utf8');
    socket.on('connect', () => socket.write(`${JSON.stringify({ ...request, token: handshake.token })}\n`));
    socket.on('data', (chunk: string) => {
      buffer += chunk;
      const end = buffer.indexOf('\n');
      if (end === -1) return;
      socket.end();
      const reply = JSON.parse(buffer.slice(0, end)) as Reply;
      if (reply.ok) resolve(reply.value);
      else reject(new DevctlError(reply.error));
    });
    socket.on('error', (e) =>
      reject(new DevctlError(`no dev app answers on port ${handshake.port} (last run pid ${handshake.pid}): ${e.message}`)),
    );
  });
}

/** An expression becomes `return (...)`; a trailing `;` would make that a
 *  syntax error, which the socket can only report as a missing reply. */
export const evalBody = (js: string, body: boolean) => (body ? js : `return (${js.trim().replace(/;$/, '')});`);

const LEVELS = ['TRACE', 'DEBUG', 'INFO', 'WARN', 'ERROR'];

export interface LogLine {
  timestamp: string;
  level: string;
  target: string;
  fields: { message?: string } & Record<string, unknown>;
}

/** The last `lines` entries at `level` or above, from the JSON-lines log. */
export function readLog(text: string, lines: number, level = 'TRACE'): LogLine[] {
  if (!(lines >= 1)) throw new DevctlError('--lines needs a positive number');
  const floor = LEVELS.indexOf(level.toUpperCase());
  if (floor === -1) throw new DevctlError(`unknown level ${level}; use one of ${LEVELS.join(', ')}`);
  const entries: LogLine[] = [];
  for (const raw of text.split('\n')) {
    if (!raw.trim()) continue;
    try {
      const entry = JSON.parse(raw) as LogLine;
      if (LEVELS.indexOf(entry.level) >= floor) entries.push(entry);
    } catch {
      /* a line cut short by a write in progress */
    }
  }
  return entries.slice(-lines);
}

export const formatLog = (e: LogLine) => `${e.timestamp} ${e.level.padEnd(5)} ${e.target}: ${e.fields.message ?? JSON.stringify(e.fields)}`;

function logPath(): string {
  // The app reports where it logs; dev-desktop.ts keeps a TENNOWORTH_LOG_FILE
  // of the user's own, so the default path is only a fallback.
  try {
    const { log } = readHandshake();
    if (log) return log;
  } catch {}
  return join(devConfigDir(), 'logs', 'desktop.jsonl');
}

const AsyncFunction = Object.getPrototypeOf(async () => {}).constructor as new (body: string) => unknown;

/** Parses the body here first: in the page a syntax error stops the script
 *  before it can reply, and the caller would only see the timeout. */
export function checkSyntax(body: string): string {
  try {
    new AsyncFunction(body);
  } catch (e) {
    throw new DevctlError(`${(e as Error).name}: ${(e as Error).message}`);
  }
  return body;
}

/** The X display the app runs on, from its own environment, so a screenshot
 *  finds an app started under Xvfb as well as on the desktop. */
function appDisplay(pid: number): NodeJS.ProcessEnv {
  try {
    const env: NodeJS.ProcessEnv = {};
    for (const pair of readFileSync(`/proc/${pid}/environ`, 'utf8').split('\0')) {
      const at = pair.indexOf('=');
      if (at > 0) env[pair.slice(0, at)] = pair.slice(at + 1);
    }
    return env;
  } catch {
    return {};
  }
}

/** A PNG of one window. X11 only: a Wayland window has no outside capture
 *  without a portal prompt, so the app must run under X11 or Xvfb. */
export async function screenshot(out: string, window = 'main', handshake = readHandshake()): Promise<string> {
  if (process.platform !== 'linux') throw new DevctlError('screenshot is implemented for Linux (X11) only');
  const windows = (await send({ op: 'windows' }, handshake)) as { label: string; title: string | null }[];
  const title = windows.find((w) => w.label === window)?.title;
  if (!title) throw new DevctlError(`no window \`${window}\``);
  const app = appDisplay(handshake.pid);
  if (app.WAYLAND_DISPLAY && !app.GDK_BACKEND?.startsWith('x11')) {
    throw new DevctlError('the app runs on Wayland; start it with GDK_BACKEND=x11 (or under xvfb-run) to take screenshots');
  }
  const env = { ...process.env, DISPLAY: app.DISPLAY ?? process.env.DISPLAY, XAUTHORITY: app.XAUTHORITY ?? process.env.XAUTHORITY };
  const pattern = `^${title.replace(/[.*+?^${}()|[\]\\]/g, '\\$&')}$`;
  // By pid too: an installed TennoWorth beside it has windows of the same titles.
  const found = spawnSync('xdotool', ['search', '--all', '--pid', String(handshake.pid), '--name', pattern], { env, encoding: 'utf8' });
  const id = found.stdout?.trim().split('\n').filter(Boolean).pop();
  if (!id) throw new DevctlError(`window "${title}" not found on display ${env.DISPLAY} (xdotool: ${found.error?.message ?? (found.stderr || 'no match')})`);
  const shot = spawnSync('import', ['-window', id, out], { env, encoding: 'utf8' });
  if (shot.status !== 0) throw new DevctlError(`import failed: ${shot.error?.message ?? shot.stderr}`);
  return out;
}

function option(argv: string[], name: string): string | undefined {
  const at = argv.indexOf(name);
  if (at === -1) return undefined;
  const value = argv[at + 1];
  argv.splice(at, 2);
  return value;
}

function flag(argv: string[], name: string): boolean {
  const at = argv.indexOf(name);
  if (at === -1) return false;
  argv.splice(at, 1);
  return true;
}

const json = (text: string | undefined, what: string) => {
  if (text === undefined) return undefined;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    throw new DevctlError(`${what} is not JSON: ${text}`);
  }
};

const print = (value: unknown) => console.log(typeof value === 'string' ? value : JSON.stringify(value, null, 2));

// --- MCP over stdio --------------------------------------------------------

interface Tool {
  name: string;
  description: string;
  inputSchema: Record<string, unknown>;
  run: (args: Record<string, unknown>) => Promise<{ type: string; [k: string]: unknown }[]>;
}

const str = (description: string) => ({ type: 'string', description });
const timeoutArg = { type: 'number', description: 'Milliseconds to wait (default 15000, at most 120000).' };
const windowArg = str('Window label: main (default), relic-overlay or game-notice.');
const asText = (value: unknown) => [{ type: 'text', text: typeof value === 'string' ? value : JSON.stringify(value, null, 2) }];

export const TOOLS: Tool[] = [
  {
    name: 'devctl_windows',
    description: 'List the running dev app\'s windows (label, title, visible, url, size), plus its pid, version and identifier.',
    inputSchema: { type: 'object', properties: {} },
    run: async () => asText({ app: await send({ op: 'ping' }), windows: await send({ op: 'windows' }) }),
  },
  {
    name: 'devctl_eval',
    description: 'Run JavaScript in a window of the running dev app and return its JSON result. `js` is an expression unless `body` is true (then a function body with its own return). Awaits promises.',
    inputSchema: {
      type: 'object',
      properties: { js: str('Expression or function body.'), body: { type: 'boolean' }, window: windowArg, timeout_ms: timeoutArg },
      required: ['js'],
    },
    run: async (a) =>
      asText(await send({ op: 'eval', js: checkSyntax(evalBody(String(a.js), a.body === true)), window: a.window, timeout_ms: a.timeout_ms })),
  },
  {
    name: 'devctl_invoke',
    description: 'Call a Tauri command through the webview IPC, exactly as the frontend would (capabilities apply). Example: cmd "eelog_status".',
    inputSchema: {
      type: 'object',
      properties: { cmd: str('Command name.'), args: { type: 'object', description: 'Command arguments (camelCase keys, as the frontend passes them).' }, window: windowArg, timeout_ms: timeoutArg },
      required: ['cmd'],
    },
    run: async (a) => asText(await send({ op: 'invoke', cmd: a.cmd, args: a.args ?? {}, window: a.window, timeout_ms: a.timeout_ms })),
  },
  {
    name: 'devctl_emit',
    description: 'Emit an app event from Rust to every window, as the backend would (for example inventory-scanned).',
    inputSchema: { type: 'object', properties: { event: str('Event name.'), payload: { description: 'Any JSON payload.' } }, required: ['event'] },
    run: async (a) => asText(await send({ op: 'emit', event: a.event, payload: a.payload ?? null })),
  },
  {
    name: 'devctl_sql',
    description: 'Run one read-only SQL statement against the dev app\'s SQLite database (writes are refused). At most 500 rows.',
    inputSchema: { type: 'object', properties: { query: str('SQL statement.'), timeout_ms: timeoutArg }, required: ['query'] },
    run: async (a) => asText(await send({ op: 'sql', query: a.query, timeout_ms: a.timeout_ms })),
  },
  {
    name: 'devctl_logs',
    description: 'The last log lines of the dev app (JSON-lines log), newest last.',
    inputSchema: { type: 'object', properties: { lines: { type: 'number' }, level: str('Minimum level: TRACE, DEBUG, INFO, WARN or ERROR.') } },
    run: async (a) => {
      const path = logPath();
      if (!existsSync(path)) throw new DevctlError(`no log yet at ${path}`);
      return asText(readLog(readFileSync(path, 'utf8'), Number(a.lines ?? 50), String(a.level ?? 'TRACE')).map(formatLog).join('\n') || '(no lines)');
    },
  },
  {
    name: 'devctl_screenshot',
    description: 'A PNG screenshot of one dev app window (Linux, X11 or Xvfb only).',
    inputSchema: { type: 'object', properties: { window: windowArg } },
    run: async (a) => {
      const out = join(tmpdir(), `devctl-shot-${Date.now()}.png`);
      await screenshot(out, String(a.window ?? 'main'));
      const data = readFileSync(out).toString('base64');
      rmSync(out, { force: true });
      return [{ type: 'image', data, mimeType: 'image/png' }];
    },
  },
];

type Rpc = { jsonrpc: '2.0'; id?: number | string | null; method: string; params?: Record<string, unknown> };

export const PROTOCOL_VERSIONS = ['2025-06-18', '2025-03-26', '2024-11-05'];

export async function answerRpc(message: Rpc): Promise<Record<string, unknown> | undefined> {
  const reply = (result: unknown) => ({ jsonrpc: '2.0', id: message.id, result });
  switch (message.method) {
    case 'initialize':
      return reply({
        protocolVersion: PROTOCOL_VERSIONS.includes(message.params?.protocolVersion as string)
          ? message.params?.protocolVersion
          : PROTOCOL_VERSIONS[0],
        capabilities: { tools: {} },
        serverInfo: { name: 'tennoworth-devctl', version: '1' },
      });
    case 'ping':
      return reply({});
    case 'tools/list':
      return reply({ tools: TOOLS.map(({ name, description, inputSchema }) => ({ name, description, inputSchema })) });
    case 'tools/call': {
      const name = message.params?.name as string;
      const tool = TOOLS.find((t) => t.name === name);
      if (!tool) return { jsonrpc: '2.0', id: message.id, error: { code: -32602, message: `unknown tool ${name}` } };
      try {
        return reply({ content: await tool.run((message.params?.arguments as Record<string, unknown>) ?? {}) });
      } catch (e) {
        return reply({ content: asText((e as Error).message), isError: true });
      }
    }
    default:
      if (message.id === undefined) return undefined;
      return { jsonrpc: '2.0', id: message.id, error: { code: -32601, message: `unknown method ${message.method}` } };
  }
}

async function serveMcp() {
  const lines = createInterface({ input: process.stdin });
  for await (const line of lines) {
    if (!line.trim()) continue;
    let message: unknown;
    try {
      message = JSON.parse(line);
    } catch {
      process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', id: null, error: { code: -32700, message: 'parse error' } })}\n`);
      continue;
    }
    if (typeof message !== 'object' || message === null || Array.isArray(message)) {
      process.stdout.write(`${JSON.stringify({ jsonrpc: '2.0', id: null, error: { code: -32600, message: 'invalid request' } })}\n`);
      continue;
    }
    const answer = await answerRpc(message as Rpc);
    if (answer) process.stdout.write(`${JSON.stringify(answer)}\n`);
  }
}

/** The complete lines written after byte `from`, and the byte offset just
 *  past them; a line still being written waits for the next read. */
export function newLines(bytes: Buffer, from: number): { text: string; next: number } {
  const start = from > bytes.length ? 0 : from;
  const end = bytes.lastIndexOf(0x0a) + 1;
  if (end <= start) return { text: '', next: start };
  return { text: bytes.subarray(start, end).toString('utf8'), next: end };
}

async function follow(path: string, level: string) {
  let offset = existsSync(path) ? newLines(readFileSync(path), 0).next : 0;
  for (;;) {
    await Bun.sleep(500);
    if (!existsSync(path) || statSync(path).size === offset) continue;
    const { text, next } = newLines(readFileSync(path), offset);
    offset = next;
    if (text) for (const entry of readLog(text, Number.MAX_SAFE_INTEGER, level)) console.log(formatLog(entry));
  }
}

async function main(argv: string[]) {
  const window = option(argv, '--window');
  const timeout = option(argv, '--timeout');
  const timeout_ms = timeout === undefined ? undefined : Number(timeout) * 1000;
  if (timeout_ms !== undefined && !(timeout_ms > 0)) throw new DevctlError('--timeout needs a number of seconds');
  const [command, ...rest] = argv;
  switch (command) {
    case 'ping':
      return print(await send({ op: 'ping' }));
    case 'windows':
      return print(await send({ op: 'windows' }));
    case 'devtools':
      return print(await send({ op: 'devtools', window }));
    case 'eval': {
      const body = flag(rest, '--body');
      if (!rest[0]) throw new DevctlError('eval needs JavaScript');
      return print(await send({ op: 'eval', window, timeout_ms, js: checkSyntax(evalBody(rest.join(' '), body)) }));
    }
    case 'invoke':
      if (!rest[0]) throw new DevctlError('invoke needs a command name');
      return print(await send({ op: 'invoke', window, timeout_ms, cmd: rest[0], args: json(rest[1], 'args') ?? {} }));
    case 'emit':
      if (!rest[0]) throw new DevctlError('emit needs an event name');
      return print(await send({ op: 'emit', event: rest[0], payload: json(rest[1], 'payload') ?? null }));
    case 'sql':
      if (!rest[0]) throw new DevctlError('sql needs a query');
      return print(await send({ op: 'sql', timeout_ms, query: rest.join(' ') }));
    case 'logs': {
      const lines = Number(option(rest, '--lines') ?? 50);
      const level = option(rest, '--level') ?? 'TRACE';
      const path = logPath();
      if (existsSync(path)) for (const e of readLog(readFileSync(path, 'utf8'), lines, level)) console.log(formatLog(e));
      if (flag(rest, '--follow')) await follow(path, level);
      return;
    }
    case 'screenshot':
      if (!rest[0]) throw new DevctlError('screenshot needs an output path');
      return print(await screenshot(rest[0], window ?? 'main'));
    case 'mcp':
      return serveMcp();
    default:
      throw new DevctlError(`unknown command ${command ?? '(none)'}; see the top of scripts/devctl.ts`);
  }
}

if (import.meta.main) {
  try {
    await main(process.argv.slice(2));
  } catch (e) {
    console.error(`devctl: ${(e as Error).message}`);
    process.exit(1);
  }
}
