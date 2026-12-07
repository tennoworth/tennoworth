import { afterEach, beforeEach, expect, test } from "bun:test";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { join } from "node:path";

import { acquire, status } from "./gate-lock";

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
  const lock = await Promise.race([
    acquire("next", { root, slots: 2, pollMs: 20, onWait: holders => waits.push(holders.length) }),
    Bun.sleep(500).then(() => null),
  ]);
  expect(lock).toBeNull();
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
