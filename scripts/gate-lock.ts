// Run a heavy command (Cargo test/clippy/build, the Playwright suites, the
// desktop bundle) only when no other checkout on this machine is running one.
//
//   bun scripts/gate-lock.ts [--] <command> [args...]
//   bun scripts/gate-lock.ts --status
//
// Every worktree of a clone shares one Git common directory, so the lock lives
// there and all of them queue on it. A slot is a directory, because mkdir is
// atomic on every platform; its owner file names the process holding it, and a
// waiter takes over a slot whose owner on this host has died. A command run
// under the lock inherits TENNOWORTH_GATE_HELD, so a gated tool that gates its
// own steps does not wait on itself.
//
//   TENNOWORTH_GATE_SLOTS  how many gated commands may run at once (default 1)
//   TENNOWORTH_GATE_DIR    lock directory (default <git common dir>/tennoworth-gate)
import { spawn, spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { join, resolve } from "node:path";

export interface Owner {
  pid: number;
  host: string;
  token: string;
  command: string;
  cwd: string;
  since: string;
}

const HELD_ENV = "TENNOWORTH_GATE_HELD";
// A slot whose owner file never appeared belongs to a process that died
// between mkdir and the write.
const OWNERLESS_GRACE_MS = 10_000;

export function lockRoot(env = process.env, cwd = process.cwd()): string {
  if (env.TENNOWORTH_GATE_DIR) return resolve(env.TENNOWORTH_GATE_DIR);
  const git = spawnSync("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd, encoding: "utf8" });
  return git.status === 0 ? join(git.stdout.trim(), "tennoworth-gate") : join(tmpdir(), "tennoworth-gate");
}

export function slotCount(env = process.env): number {
  const n = Number(env.TENNOWORTH_GATE_SLOTS ?? 1);
  return Number.isInteger(n) && n >= 1 ? n : 1;
}

function readOwner(dir: string): Owner | null {
  try {
    return JSON.parse(readFileSync(join(dir, "owner.json"), "utf8")) as Owner;
  } catch {
    return null;
  }
}

function alive(pid: number): boolean {
  try {
    process.kill(pid, 0);
    return true;
  } catch (error) {
    // EPERM: the process exists but belongs to someone else.
    return (error as NodeJS.ErrnoException).code === "EPERM";
  }
}

function stale(dir: string, owner: Owner | null, now: number): boolean {
  if (!owner) {
    try {
      return now - statSync(dir).mtimeMs > OWNERLESS_GRACE_MS;
    } catch {
      return false;
    }
  }
  // Another host's process cannot be checked from here; never take its slot.
  return owner.host === hostname() && !alive(owner.pid);
}

function tryTake(dir: string, owner: Owner): boolean {
  try {
    mkdirSync(dir);
  } catch (error) {
    if ((error as NodeJS.ErrnoException).code === "EEXIST") return false;
    throw error;
  }
  writeFileSync(join(dir, "owner.json"), JSON.stringify(owner));
  return true;
}

// Move a dead owner's slot aside, then confirm what was moved is the one judged
// dead: a waiter that lost the race to another taker puts the live slot back.
function reclaim(dir: string, judged: Owner | null): void {
  const aside = `${dir}.stale-${process.pid}-${Date.now()}`;
  try {
    renameSync(dir, aside);
  } catch {
    return;
  }
  const moved = readOwner(aside);
  if (moved?.token !== judged?.token) {
    try {
      renameSync(aside, dir);
      return;
    } catch {
      // Someone took the slot meanwhile; the moved owner keeps running unlocked.
    }
  }
  rmSync(aside, { recursive: true, force: true });
}

export interface Held {
  slot: string;
  release(): void;
}

function held(dir: string, token: string): Held {
  return {
    slot: dir,
    release() {
      if (readOwner(dir)?.token === token) rmSync(dir, { recursive: true, force: true });
    },
  };
}

export async function acquire(command: string, options: {
  root?: string;
  slots?: number;
  pollMs?: number;
  onWait?: (holders: Owner[]) => void;
} = {}): Promise<Held> {
  const root = options.root ?? lockRoot();
  const slots = options.slots ?? slotCount();
  const pollMs = options.pollMs ?? 1000;
  mkdirSync(root, { recursive: true });
  const owner: Owner = {
    pid: process.pid,
    host: hostname(),
    token: `${process.pid}-${Date.now()}-${Math.random().toString(36).slice(2)}`,
    command,
    cwd: process.cwd(),
    since: new Date().toISOString(),
  };
  let reported = 0;
  for (;;) {
    const holders: Owner[] = [];
    for (let i = 0; i < slots; i++) {
      const dir = join(root, `slot-${i}`);
      if (tryTake(dir, owner)) {
        return held(dir, owner.token);
      }
      const current = readOwner(dir);
      if (stale(dir, current, Date.now())) {
        reclaim(dir, current);
        if (tryTake(dir, owner)) {
          return held(dir, owner.token);
        }
      } else if (current) {
        holders.push(current);
      }
    }
    const now = Date.now();
    if (options.onWait && now - reported >= 60_000) {
      options.onWait(holders);
      reported = now;
    }
    await new Promise(r => setTimeout(r, pollMs + Math.random() * pollMs * 0.5));
  }
}

export function status(root = lockRoot(), slots = slotCount()): string[] {
  const lines: string[] = [];
  for (let i = 0; i < slots; i++) {
    const owner = readOwner(join(root, `slot-${i}`));
    lines.push(owner
      ? `slot-${i}: pid ${owner.pid} on ${owner.host} since ${owner.since}: ${owner.command} (in ${owner.cwd})`
      : `slot-${i}: free`);
  }
  return lines;
}

const SIGNALS = { SIGINT: 2, SIGTERM: 15, SIGHUP: 1 } as const;

async function main(argv: string[]): Promise<number> {
  if (argv[0] === "--status") {
    console.log(status().join("\n"));
    return 0;
  }
  const args = argv[0] === "--" ? argv.slice(1) : argv;
  if (args.length === 0) {
    console.error("usage: bun scripts/gate-lock.ts [--] <command> [args...] | --status");
    return 2;
  }
  const command = args.join(" ");
  const run = () => new Promise<number>(done => {
    const child = spawn(args[0]!, args.slice(1), {
      stdio: "inherit",
      env: { ...process.env, [HELD_ENV]: "1" },
      shell: process.platform === "win32",
    });
    for (const signal of Object.keys(SIGNALS) as (keyof typeof SIGNALS)[]) {
      process.on(signal, () => child.kill(signal));
    }
    child.on("error", error => {
      console.error(`gate-lock: ${error.message}`);
      done(127);
    });
    child.on("exit", (code, signal) => done(code ?? 128 + (SIGNALS[signal as keyof typeof SIGNALS] ?? 1)));
  });
  if (process.env[HELD_ENV]) return run();
  const lock = await acquire(command, {
    onWait: holders => console.error(holders.length
      ? `gate-lock: waiting for ${holders.map(h => `pid ${h.pid} (${h.command})`).join(", ")}`
      : "gate-lock: waiting for a slot"),
  });
  process.on("exit", () => lock.release());
  try {
    return await run();
  } finally {
    lock.release();
  }
}

if (import.meta.main) process.exit(await main(process.argv.slice(2)));
