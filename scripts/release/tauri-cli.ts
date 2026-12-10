import { readdirSync } from "node:fs";
import { join } from "node:path";
import { CARGO_LOCK } from "./files";
import { ROOT, read } from "../lib/repo";

// The Tauri CLI builds the bundle around the tauri crate, so it is pinned and
// moves with that crate. tauri-action falls back to `npm install -g
// @tauri-apps/cli@v2` when the project has no CLI dependency, which resolves
// whatever 2.x npm serves on release day: 2.13.0 built 0.10.108 against tauri
// 2.11.5, and its new bundle layout broke the AppImage repack mid-release.
// Each workflow that builds or signs with the CLI declares it once, as
// TAURI_CLI, and every tauri-action use passes it as tauriScript.

const WORKFLOWS = ".github/workflows";
const PIN = /^@tauri-apps\/cli@(\d+)\.(\d+)\.(\d+)$/;
const SCRIPT = "bun x ${{ env.TAURI_CLI }}";

type Workflow = { path: string; text: string };
type Step = { uses?: string; with?: Record<string, unknown>; run?: string };

/** The tauri crate's version in a Cargo.lock, or null when it has none. */
export function lockedTauriVersion(lock: string): string | null {
  return lock.match(/\[\[package\]\]\nname = "tauri"\nversion = "([^"]+)"/)?.[1] ?? null;
}

/** Why the workflows' Tauri CLI pin disagrees with Cargo.lock, if it does. */
export function tauriCliPinProblems(workflows: Workflow[], lock: string): string[] {
  const problems: string[] = [];
  const pins = new Map<string, string>();
  for (const { path, text } of workflows) {
    const parsed = Bun.YAML.parse(text) as { env?: Record<string, unknown>; jobs?: Record<string, { steps?: Step[] }> };
    const steps = Object.values(parsed.jobs ?? {}).flatMap(job => job.steps ?? []);
    const builds = steps.filter(step => step.uses?.startsWith("tauri-apps/tauri-action@"));
    const pin = parsed.env?.TAURI_CLI;
    // Any other spelling of the package is a second pin, or an unpinned one.
    const mentions = text.match(/@tauri-apps\/cli@\S*/g) ?? [];
    if (pin === undefined) {
      if (builds.length > 0 || mentions.length > 0) {
        problems.push(`${path} builds or signs with the Tauri CLI but declares no workflow-level TAURI_CLI pin`);
      }
      continue;
    }
    if (typeof pin !== "string" || !PIN.test(pin)) {
      problems.push(`${path}: TAURI_CLI must be an exact @tauri-apps/cli@X.Y.Z, not ${JSON.stringify(pin)}`);
      continue;
    }
    pins.set(path, pin);
    if (mentions.length !== 1) {
      problems.push(`${path} names @tauri-apps/cli outside TAURI_CLI; use the env value so there is one pin`);
    }
    for (const step of builds) {
      if (step.with?.tauriScript !== SCRIPT) {
        problems.push(`${path}: every tauri-action use must pass tauriScript: ${SCRIPT}, or the action installs an unpinned CLI`);
      }
    }
  }

  const distinct = new Set(pins.values());
  if (distinct.size > 1) {
    problems.push(`the workflows pin different Tauri CLIs: ${[...pins].map(([p, v]) => `${p} ${v}`).join(", ")}`);
  }
  const crate = lockedTauriVersion(lock);
  if (crate === null) {
    if (pins.size > 0) problems.push(`${CARGO_LOCK} has no tauri package to hold the CLI pin against`);
    return problems;
  }
  const crateLine = crate.split(".").slice(0, 2).join(".");
  for (const [path, pin] of pins) {
    const [, major, minor] = pin.match(PIN)!;
    if (`${major}.${minor}` !== crateLine) {
      problems.push(
        `${path} pins ${pin}, but ${CARGO_LOCK} has tauri ${crate}. The CLI and the crate move together: ` +
          `in the change that moves the tauri crate, set TAURI_CLI to the newest @tauri-apps/cli ${crateLine}.x ` +
          `in every workflow that pins it (${[...pins.keys()].join(", ")}).`,
      );
    }
  }
  return problems;
}

export function repositoryTauriCliPinProblems(): string[] {
  const workflows = readdirSync(join(ROOT, WORKFLOWS))
    .filter(name => /\.ya?ml$/.test(name))
    .sort()
    .map(name => ({ path: `${WORKFLOWS}/${name}`, text: read(`${WORKFLOWS}/${name}`) }));
  return tauriCliPinProblems(workflows, read(CARGO_LOCK));
}
