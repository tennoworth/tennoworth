import { afterEach, beforeEach, expect, test } from "bun:test";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { join } from "node:path";

import { acquire, lockRoot, status } from "./gate-lock";

const script = join(import.meta.dir, "gate-lock.ts");
let root: string;
let scratch: string;

beforeEach(() => {
  scratch = mkdtempSync(join(tmpdir(), "gate-lock-"));
  root = join(scratch, "lock");
});
afterEach(() => rmSync(scratch, { recursive: true, force: true }));

function gated(args: string[], env: Record<string, string> = {}) {
  return Bun.spawn(["bun", script, "--", ...args], {
    env: { ...process.env, TENNOWORTH_GATE_DIR: root, TENNOWORTH_GATE_HELD: "", ...env },
    stdout: "pipe",
    stderr: "pipe",
  });
}

// Appends "<start> <end>" to the log after holding for a while.
function worker(log: string, ms = 400): string[] {
  return ["bun", "-e", `const s=Date.now();await Bun.sleep(${ms});require("node:fs").appendFileSync(${JSON.stringify(log)}, s+" "+Date.now()+"\\n")`];
}

function intervals(log: string): [number, number][] {
  return readFileSync(log, "utf8").trim().split("\n").map(line => line.split(" ").map(Number) as [number, number]).sort((a, b) => a[0] - b[0]);
}

function overlaps(spans: [number, number][]): boolean {
  return spans.some((span, i) => i > 0 && span[0] < spans[i - 1]![1]);
}

test("two gated commands never run at the same time", async () => {
  const log = join(scratch, "log");
  const runs = [gated(worker(log)), gated(worker(log)), gated(worker(log))];
  expect(await Promise.all(runs.map(r => r.exited))).toEqual([0, 0, 0]);
  const spans = intervals(log);
  expect(spans).toHaveLength(3);
  expect(overlaps(spans)).toBe(false);
  expect(existsSync(join(root, "slot-0"))).toBe(false);
}, 20_000);

test("more slots let that many run together", async () => {
  const log = join(scratch, "log");
  const runs = [gated(worker(log, 1500), { TENNOWORTH_GATE_SLOTS: "2" }), gated(worker(log, 1500), { TENNOWORTH_GATE_SLOTS: "2" })];
  expect(await Promise.all(runs.map(r => r.exited))).toEqual([0, 0]);
  expect(overlaps(intervals(log))).toBe(true);
}, 20_000);

test("passes the command's exit code through and frees the slot after a failure", async () => {
  const run = gated(["bun", "-e", "process.exit(7)"]);
  expect(await run.exited).toBe(7);
  expect(existsSync(join(root, "slot-0"))).toBe(false);
  const missing = gated(["definitely-not-a-command-gate-lock"]);
  expect(await missing.exited).toBe(127);
});

test("takes over a slot whose owner on this host has died", async () => {
  const dead = Bun.spawn(["bun", "-e", "0"]);
  await dead.exited;
  mkdirSync(join(root, "slot-0"), { recursive: true });
  writeFileSync(join(root, "slot-0", "owner.json"), JSON.stringify({
    pid: dead.pid, host: hostname(), token: "old", command: "cargo test", cwd: "/", since: "",
  }));
  const lock = await Promise.race([
    acquire("next", { root, slots: 1, pollMs: 20 }),
    Bun.sleep(3000).then(() => null),
  ]);
  expect(lock).not.toBeNull();
  expect(JSON.parse(readFileSync(join(root, "slot-0", "owner.json"), "utf8")).command).toBe("next");
  lock!.release();
});

test("leaves a live owner's slot alone, and another host's", async () => {
  mkdirSync(join(root, "slot-0"), { recursive: true });
  writeFileSync(join(root, "slot-0", "owner.json"), JSON.stringify({
    pid: process.pid, host: hostname(), token: "live", command: "cargo test", cwd: "/", since: "",
  }));
  mkdirSync(join(root, "slot-1"), { recursive: true });
  writeFileSync(join(root, "slot-1", "owner.json"), JSON.stringify({
    pid: 999_999_999, host: `${hostname()}-elsewhere`, token: "remote", command: "cargo build", cwd: "/", since: "",
  }));
  const waits: number[] = [];
  const stop = new AbortController();
  setTimeout(() => stop.abort(), 500);
  const outcome = await acquire("next", { root, slots: 2, pollMs: 20, signal: stop.signal, onWait: holders => waits.push(holders.length) })
    .then(() => "acquired", () => "still waiting");
  expect(outcome).toBe("still waiting");
  expect(waits[0]).toBe(2);
  expect(status(root, 2)).toEqual([
    expect.stringContaining("cargo test"),
    expect.stringContaining("cargo build"),
  ]);
});

test("a command already under the lock runs nested gated steps without waiting", async () => {
  const outer = await acquire("outer", { root, slots: 1, pollMs: 20 });
  const nested = gated(["bun", "-e", "0"], { TENNOWORTH_GATE_HELD: "1" });
  const code = await Promise.race([nested.exited, Bun.sleep(5000).then(() => "timeout")]);
  outer.release();
  expect(code).toBe(0);
});

test("every clone on the machine shares one lock in the user's cache", () => {
  expect(lockRoot({ HOME: "/home/a" }, "linux")).toMatch(/[/\\]\.cache[/\\]tennoworth-gate$/);
  expect(lockRoot({ XDG_CACHE_HOME: "/var/cache/a" }, "linux")).toBe(join("/var/cache/a", "tennoworth-gate"));
  expect(lockRoot({ LOCALAPPDATA: "C:\\Users\\a\\AppData\\Local" }, "win32")).toBe(join("C:\\Users\\a\\AppData\\Local", "tennoworth-gate"));
  expect(lockRoot({ TENNOWORTH_GATE_DIR: root }, "linux")).toBe(root);
});

test("passes arguments with shell metacharacters through unchanged", async () => {
  const out = join(scratch, "args");
  const run = gated(["bun", "-e", `require("node:fs").writeFileSync(${JSON.stringify(out)}, JSON.stringify(process.argv.slice(1)))`, "/?preview-desktop&sample", "a b|c"]);
  expect(await run.exited).toBe(0);
  expect(JSON.parse(readFileSync(out, "utf8"))).toEqual(["/?preview-desktop&sample", "a b|c"]);
});

// Windows ignores the read-only mode on directories.
test.skipIf(process.platform === "win32")("runs the command unlocked where the lock cannot be written", async () => {
  const blocked = join(scratch, "read-only");
  mkdirSync(join(blocked, "existing"), { recursive: true });
  chmodSync(join(blocked, "existing"), 0o500);
  chmodSync(blocked, 0o500);
  try {
    // A lock directory that cannot be created, and one that exists but cannot take a slot.
    for (const dir of [join(blocked, "lock"), join(blocked, "existing")]) {
      const run = Bun.spawn(["bun", script, "--", "bun", "-e", "0"], {
        env: { ...process.env, TENNOWORTH_GATE_DIR: dir, TENNOWORTH_GATE_HELD: "" },
        stderr: "pipe",
      });
      expect(await run.exited).toBe(0);
      expect(await new Response(run.stderr).text()).toContain("running unlocked");
    }
  } finally {
    chmodSync(blocked, 0o700);
    chmodSync(join(blocked, "existing"), 0o700);
  }
});
