import { afterAll, describe, expect, spyOn, test } from "bun:test";

import { Buffer } from "node:buffer";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { announce, carriesRelease, main as deliverAnnouncement, shouldCrosspost } from "../.github/actions/announce-release/deliver.mjs";
import { LINUX_INSTALL_COMMAND } from "../frontend/src/site/showcase/install-command";
import {
  announcementPayload,
  appNotesCatalog,
  liveMarketDecision,
  lockedTauriVersion,
  nextVersion,
  releaseNotesBody,
  releaseVersionProblem,
  releaseNotesTemplate,
  splitSnapshotFrame,
  tauriCliPinProblems,
  validateReleaseNotes,
  validateSnapshotValues,
} from "./release";

const NOW = Date.parse("2026-09-02T12:00:00Z");

describe("approved desktop release revision", () => {
  const workflow = Bun.YAML.parse(readFileSync(
    new URL("../.github/workflows/release-desktop.yml", import.meta.url), "utf8",
  )) as any;
  const guard = workflow.jobs.preflight.steps.find(
    (step: any) => step.name === "Verify approved release revision",
  );
  const approved = "a".repeat(40);

  test("requires the expected SHA and checks it before building", () => {
    expect(workflow.on.workflow_dispatch.inputs.expected_sha.required).toBe(true);
    expect(workflow.jobs.preflight.steps[0]).toBe(guard);
    expect(guard.env).toEqual({
      EXPECTED_SHA: "${{ inputs.expected_sha }}",
      ACTUAL_SHA: "${{ github.sha }}",
    });
  });

  for (const [expected, actual, passes] of [
    [approved, approved, true],
    [approved, "b".repeat(40), false],
    ["", approved, false],
    ["a".repeat(7), approved, false],
    ["z".repeat(40), "z".repeat(40), false],
    ["$(exit 0)", approved, false],
  ] as const) {
    test(`dispatch revision ${JSON.stringify(expected)} / ${actual.slice(0, 7)}`, () => {
      const result = Bun.spawnSync(["bash", "-c", guard.run], {
        env: { ...process.env, EXPECTED_SHA: expected, ACTUAL_SHA: actual },
      });
      expect(result.exitCode === 0).toBe(passes);
    });
  }
});

function validMarket() {
  return {
    updated_at: "2026-09-02T10:00:00Z",
    platform: "pc",
    item_count: 1,
    catalog_count: 1,
    source: "fixture",
    catalog: { "primed continuity": "primed_continuity" },
    items: { primed_continuity: { low_sell: 10 } },
    path_to_info: {},
    set_to_parts: {},
    relic_rewards: {},
    vault_status: {},
    baro: {},
    surface_fetched_at: {},
  };
}

const validResolver = [["/Lotus/Fixture", { name: "Fixture", category: "Misc" }]];

describe("release snapshot validation", () => {
  test("accepts a current, internally consistent pair", () => {
    expect(
      validateSnapshotValues(validMarket(), validResolver, {
        maxAgeHours: 24,
        nowMs: NOW,
      }),
    ).toEqual({
      updatedAt: "2026-09-02T10:00:00Z",
      itemCount: 1,
      catalogCount: 1,
      resolverCount: 1,
    });
  });

  test("rejects missing shape, count drift, and malformed resolver rows", () => {
    const missing = validMarket();
    delete (missing as Partial<ReturnType<typeof validMarket>>).items;
    expect(() => validateSnapshotValues(missing, validResolver)).toThrow(
      "missing required keys: items",
    );

    const drifted = validMarket();
    drifted.item_count = 2;
    expect(() => validateSnapshotValues(drifted, validResolver)).toThrow(
      "items contains 1",
    );

    expect(() => validateSnapshotValues(validMarket(), [["missing-info"]])).toThrow(
      "entry 0 is not a [path, info] pair",
    );
  });

  test("rejects stale, invalid, and future timestamps for a release", () => {
    const stale = validMarket();
    stale.updated_at = "2026-08-31T10:00:00Z";
    expect(() =>
      validateSnapshotValues(stale, validResolver, { maxAgeHours: 24, nowMs: NOW }),
    ).toThrow("release limit is 24 h");

    const waived = validateSnapshotValues(stale, validResolver, { maxAgeHours: 24, nowMs: NOW, allowStale: true });
    expect(waived.staleAllowed).toBe("market.json is 50.0 h old; release limit is 24 h, allowed by --allow-stale-market");
    // The waiver covers age only: shape and future checks still apply.
    const staleDrifted = { ...stale, item_count: 2 };
    expect(() =>
      validateSnapshotValues(staleDrifted, validResolver, { maxAgeHours: 24, nowMs: NOW, allowStale: true }),
    ).toThrow("items contains 1");
    expect(
      validateSnapshotValues(validMarket(), validResolver, { maxAgeHours: 24, nowMs: NOW, allowStale: true }),
    ).not.toHaveProperty("staleAllowed");

    const invalid = validMarket();
    invalid.updated_at = "not-a-date";
    expect(() => validateSnapshotValues(invalid, validResolver)).toThrow(
      "updated_at is invalid",
    );

    const future = validMarket();
    future.updated_at = "2026-09-02T12:11:00Z";
    expect(() => validateSnapshotValues(future, validResolver, { nowMs: NOW })).toThrow(
      "updated_at is in the future",
    );
    expect(() => validateSnapshotValues(future, validResolver, { maxAgeHours: 24, nowMs: NOW, allowStale: true })).toThrow(
      "updated_at is in the future",
    );
  });
});

describe("live snapshot for the website build", () => {
  const at = (updated_at: string) => ({ ...validMarket(), updated_at });

  test("installs only a strictly newer live snapshot", () => {
    expect(liveMarketDecision(at("2026-09-01T10:00:00Z"), at("2026-09-02T10:00:00Z"), NOW)).toEqual({
      install: true,
      updatedAt: "2026-09-02T10:00:00Z",
    });
    expect(liveMarketDecision(at("2026-09-02T10:00:00Z"), at("2026-09-02T10:00:00Z"), NOW).install).toBe(false);
    expect(liveMarketDecision(at("2026-09-02T11:00:00Z"), at("2026-09-02T10:00:00Z"), NOW).install).toBe(false);
  });

  test("has no age limit, so a stalled scrape still beats an older committed copy", () => {
    expect(liveMarketDecision(at("2026-08-01T10:00:00Z"), at("2026-08-20T10:00:00Z"), NOW).install).toBe(true);
  });

  test("replaces an unusable committed copy with any valid live one", () => {
    expect(liveMarketDecision({}, at("2026-09-02T10:00:00Z"), NOW).install).toBe(true);
  });

  test("rejects a live body that would not pass the release shape checks", () => {
    const drifted = validMarket();
    drifted.item_count = 2;
    expect(() => liveMarketDecision(at("2026-09-01T10:00:00Z"), drifted, NOW)).toThrow("items contains 1");
    expect(() => liveMarketDecision(at("2026-09-01T10:00:00Z"), at("2026-09-02T12:11:00Z"), NOW)).toThrow(
      "in the future",
    );
    expect(() => liveMarketDecision(at("2026-09-01T10:00:00Z"), "<html>", NOW)).toThrow("must be an object");
  });
});

test("the website refresh reads the snapshot line the website build writes", () => {
  const read = (name: string) =>
    Bun.YAML.parse(readFileSync(fileURLToPath(new URL(`../.github/workflows/${name}`, import.meta.url)), "utf8")) as any;
  const jobs = read("build-web.yml").jobs;
  const steps = jobs.build.steps as any[];
  const live = steps.findIndex((step) => step.id === "snapshot");
  expect(steps[live].run).toContain("bun scripts/release.ts snapshot-live");
  expect(live).toBeLessThan(steps.findIndex((step) => step.name === "Build"));
  expect(jobs.build.outputs.snapshot).toBe("${{ steps.snapshot.outputs.updated_at }}");
  const publish = jobs.publish.steps as any[];
  const body: string = publish.find((step) => step.uses === "./.github/actions/publish-rolling-release").with.body;
  expect(body.split("\n")).toContain("Snapshot: ${{ needs.build.outputs.snapshot }}");

  const refresh = read("refresh-web.yml").jobs.refresh.steps[0].run as string;
  expect(refresh).toContain("sed -n 's/^Snapshot: //p'");
  expect(refresh).toContain("gh workflow run build-web.yml --ref main");
  // Without a recorded snapshot, dispatching would repeat every hour.
  expect(refresh.indexOf('if [ -z "$published" ]')).toBeGreaterThan(-1);
  expect(refresh.indexOf('if [ -z "$published" ]')).toBeLessThan(refresh.indexOf("gh workflow run"));
});

describe("production snapshot framing", () => {
  test("splits two exact byte payloads", () => {
    const market = Buffer.from('{"market":true}\n');
    const resolver = Buffer.from('[["path",{}]]\n');
    const frame = Buffer.concat([
      Buffer.from(`${market.length}\n${resolver.length}\n`),
      market,
      resolver,
    ]);

    const split = splitSnapshotFrame(frame);
    expect(split.market.equals(market)).toBe(true);
    expect(split.resolver.equals(resolver)).toBe(true);
  });

  test("rejects malformed sizes and a truncated or extended payload", () => {
    expect(() => splitSnapshotFrame(Buffer.from("wat\n1\nx"))).toThrow(
      "invalid snapshot sizes",
    );
    expect(() => splitSnapshotFrame(Buffer.from("2\n1\nxy"))).toThrow(
      "truncated or had trailing data",
    );
    expect(() => splitSnapshotFrame(Buffer.from("1\n1\nxyz"))).toThrow(
      "truncated or had trailing data",
    );
  });
});

const validReleaseNotes = `# 🐧 TennoWorth Desktop 0.6.7

TennoWorth Desktop 0.6.7 is ready.

This patch makes relic reward recognition more dependable on Linux.

## Changelog (2)

### Linux

- Keep the reward crop aligned across more display shapes.
  - This nested detail does not inflate the change count.

### Reliability

- Preserve stable reward names between capture attempts.

## Updating

TennoWorth checks for updates automatically. Downloads are available below.`;

describe("desktop release-note contract", () => {
  test("accepts one contextual title emoji and counted plain categories", () => {
    expect(validateReleaseNotes(validReleaseNotes, "0.6.7")).toEqual({
      icon: "🐧",
      changeCount: 2,
      categoryCount: 2,
    });

    const windows = validReleaseNotes.replace("🐧", "🪟");
    expect(validateReleaseNotes(windows, "0.6.7").icon).toBe("🪟");
  });

  test("extracts one version without imposing the new contract on history", () => {
    const changelog = `# Changelog

## 0.6.7 - 2026-09-04

${validReleaseNotes}

## 0.6.6 - 2026-09-03

- Historical notes stay readable.`;
    expect(releaseNotesBody(changelog, "0.6.7")).toBe(validReleaseNotes);
    expect(releaseNotesBody(changelog, "0.6.6")).toBe(
      "- Historical notes stay readable.",
    );
  });

  test("rejects the deliberately incomplete prepare scaffold", () => {
    const scaffold = releaseNotesTemplate("0.6.7", "2026-09-04");
    const body = releaseNotesBody(`# Changelog\n\n${scaffold}`, "0.6.7");
    expect(() => validateReleaseNotes(body, "0.6.7")).toThrow(
      "template placeholders",
    );
  });

  test("requires exactly one emoji and keeps it in the release title", () => {
    expect(() =>
      validateReleaseNotes(validReleaseNotes.replace("🐧 ", ""), "0.6.7"),
    ).toThrow("first line must be");

    expect(() =>
      validateReleaseNotes(
        validReleaseNotes.replace("### Linux", "### 🐧 Linux"),
        "0.6.7",
      ),
    ).toThrow("exactly one emoji");

    expect(() =>
      validateReleaseNotes(validReleaseNotes, "0.6.8"),
    ).toThrow("TennoWorth Desktop 0.6.8");
  });

  test("requires the introduction, honest count, categories, and updating copy", () => {
    const oneParagraph = validReleaseNotes.replace(
      "TennoWorth Desktop 0.6.7 is ready.\n\n",
      "",
    );
    expect(() => validateReleaseNotes(oneParagraph, "0.6.7")).toThrow(
      "announcement paragraph",
    );

    expect(() =>
      validateReleaseNotes(
        validReleaseNotes.replace("## Changelog (2)", "## Changelog (3)"),
        "0.6.7",
      ),
    ).toThrow("declares 3 changes but contains 2");

    expect(() =>
      validateReleaseNotes(
        validReleaseNotes.replace("### Linux\n\n", ""),
        "0.6.7",
      ),
    ).toThrow("must begin with a plain category heading");

    expect(() =>
      validateReleaseNotes(
        validReleaseNotes.replace("### Reliability", "### Empty\n\n### Reliability"),
        "0.6.7",
      ),
    ).toThrow('the category "Empty" has no change bullets');

    expect(() =>
      validateReleaseNotes(
        validReleaseNotes.replace(
          "## Updating\n\nTennoWorth checks for updates automatically. Downloads are available below.",
          "## Updating",
        ),
        "0.6.7",
      ),
    ).toThrow('the "## Updating" section is empty');
  });
});


test("snapshot CLI resolves its checkout from paths containing spaces and URL characters", () => {
  const root = mkdtempSync(join(tmpdir(), "tennoworth release # %-"));
  try {
    const script = join(root, "scripts", "release.ts");
    const publicDir = join(root, "frontend", "public");
    mkdirSync(join(root, "scripts"), { recursive: true });
    mkdirSync(publicDir, { recursive: true });
    copyFileSync(fileURLToPath(new URL("./release.ts", import.meta.url)), script);
    cpSync(fileURLToPath(new URL("./release", import.meta.url)), join(root, "scripts", "release"), { recursive: true });
    cpSync(fileURLToPath(new URL("./lib", import.meta.url)), join(root, "scripts", "lib"), { recursive: true });
    writeFileSync(join(publicDir, "market.json"), JSON.stringify({
      ...validMarket(), updated_at: new Date(Date.now() - 1000).toISOString(),
    }));
    writeFileSync(join(publicDir, "wfstat-catalog.json"), JSON.stringify(validResolver));
    const output = execFileSync(process.execPath, [script, "snapshot-check"], {
      cwd: tmpdir(), encoding: "utf8", stdio: ["ignore", "pipe", "pipe"],
    });
    expect(output).toContain("1 items, 1 market names, 1 resolver paths");
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
});


describe("the release age override on the snapshot commands", () => {
  // A scratch checkout with a 60 h old committed pair, and an `ssh` stub that
  // serves an equally old production pair in the box's frame format.
  const scratch = () => {
    const root = mkdtempSync(join(tmpdir(), "release-stale-"));
    const publicDir = join(root, "frontend", "public");
    const bin = join(root, "bin");
    mkdirSync(join(root, "scripts"), { recursive: true });
    mkdirSync(publicDir, { recursive: true });
    mkdirSync(bin);
    copyFileSync(fileURLToPath(new URL("./release.ts", import.meta.url)), join(root, "scripts", "release.ts"));
    cpSync(fileURLToPath(new URL("./release", import.meta.url)), join(root, "scripts", "release"), { recursive: true });
    cpSync(fileURLToPath(new URL("./lib", import.meta.url)), join(root, "scripts", "lib"), { recursive: true });
    const old = new Date(Date.now() - 60 * 3_600_000).toISOString();
    const committed = JSON.stringify({ ...validMarket(), updated_at: new Date(Date.now() - 61 * 3_600_000).toISOString() });
    writeFileSync(join(publicDir, "market.json"), committed);
    writeFileSync(join(publicDir, "wfstat-catalog.json"), JSON.stringify(validResolver));
    const market = JSON.stringify({ ...validMarket(), updated_at: old });
    const resolver = JSON.stringify(validResolver);
    writeFileSync(join(root, "frame"), `${Buffer.byteLength(market)}\n${Buffer.byteLength(resolver)}\n${market}${resolver}`);
    writeFileSync(join(bin, "ssh"), `#!/bin/sh\ncat > /dev/null\ncat '${join(root, "frame")}'\n`);
    chmodSync(join(bin, "ssh"), 0o755);
    for (const args of [["init", "-q"], ["add", "frontend/public"], ["-c", "user.name=t", "-c", "user.email=t@t", "commit", "-qm", "pair"]]) {
      execFileSync("git", args, { cwd: root });
    }
    const run = (...args: string[]) => spawnSync(process.execPath, [join(root, "scripts", "release.ts"), ...args], {
      cwd: root, encoding: "utf8", env: { ...process.env, PATH: `${bin}:${process.env.PATH}` },
    });
    return { root, run, publicDir };
  };

  test("snapshot-check --release refuses a stale pair unless the override is given", () => {
    const { root, run } = scratch();
    try {
      const refused = run("snapshot-check", "--release");
      expect(refused.status).not.toBe(0);
      expect(refused.stderr).toContain("release limit is 24 h");
      const waived = run("snapshot-check", "--release", "--allow-stale-market");
      expect(waived.status, waived.stderr).toBe(0);
      expect(waived.stdout).toMatch(/^stale snapshot: market\.json is 61\.0 h old; release limit is 24 h, allowed by --allow-stale-market$/m);
      expect(run("snapshot-check", "--allow-stale-market").status).not.toBe(0);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  test("snapshot copies a stale production pair only with the override", () => {
    const { root, run, publicDir } = scratch();
    try {
      const before = readFileSync(join(publicDir, "market.json"), "utf8");
      const refused = run("snapshot");
      expect(refused.status).not.toBe(0);
      expect(refused.stderr).toContain("production snapshot rejected: market.json is 60.0 h old");
      expect(readFileSync(join(publicDir, "market.json"), "utf8")).toBe(before);
      const copied = run("snapshot", "--allow-stale-market");
      expect(copied.status, copied.stderr).toBe(0);
      expect(copied.stdout).toContain("stale snapshot: market.json is 60.0 h old; release limit is 24 h, allowed by --allow-stale-market");
      expect(readFileSync(join(publicDir, "market.json"), "utf8")).not.toBe(before);
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });
});

describe("three-digit release patch", () => {
  for (const [current, bump, next] of [
    ["0.8.7", "patch", "0.8.100"],
    ["0.8.100", "patch", "0.8.101"],
    ["0.8.998", "patch", "0.8.999"],
    ["0.8.7", "minor", "0.9.100"],
    ["0.8.250", "minor", "0.9.100"],
    ["0.8.7", "major", "1.0.100"],
    ["0.8.7", "0.8.100", "0.8.100"],
    ["0.8.100", "0.8.250", "0.8.250"],
  ] as const) {
    test(`${current} ${bump} -> ${next}`, () => {
      expect(nextVersion(current, bump)).toBe(next);
    });
  }

  test("refuses to prepare past the last patch, outside the range, or backwards", () => {
    expect(() => nextVersion("0.8.999", "patch")).toThrow("prepare minor instead");
    for (const bump of ["0.8.8", "0.8.99", "0.8.1000", "0.9.0", "1.0.0"]) {
      expect(() => nextVersion("0.8.7", bump)).toThrow("three-digit patch");
    }
    expect(() => nextVersion("0.8.200", "0.8.150")).toThrow("not greater");
    for (const bump of ["0.8.0100", "beta"]) {
      expect(() => nextVersion("0.8.7", bump)).toThrow("not major, minor, patch, or an X.Y.Z");
    }
  });

  test("names the range for new releases and accepts only three digits", () => {
    for (const ok of ["0.8.100", "0.8.999", "1.0.100", "12.34.567"]) {
      expect(releaseVersionProblem(ok)).toBeNull();
    }
    for (const bad of ["0.8.7", "0.8.99", "0.8.1000", "0.8.100-beta.1", "0.8"]) {
      expect(releaseVersionProblem(bad)).not.toBeNull();
    }
  });

  // The rule must bind a version being released, but not the repo sitting at
  // a pre-scheme published release between releases.
  for (const [pinned, release, rejected] of [
    ["0.8.7", null, false],
    ["0.8.8", null, true],
    ["0.8.100", null, false],
    ["0.8.8", "0.8.8", true],
    ["0.8.100", "0.8.100", false],
  ] as const) {
    test(`check ${release ? `--release ${release}` : ""} with ${pinned} pinned after desktop-v0.8.7`, () => {
      const root = mkdtempSync(join(tmpdir(), "tennoworth-check-"));
      try {
        mkdirSync(join(root, "scripts"), { recursive: true });
        mkdirSync(join(root, "rust", "tennoworth-desktop"), { recursive: true });
        copyFileSync(fileURLToPath(new URL("./release.ts", import.meta.url)), join(root, "scripts", "release.ts"));
        cpSync(fileURLToPath(new URL("./release", import.meta.url)), join(root, "scripts", "release"), { recursive: true });
        cpSync(fileURLToPath(new URL("./lib", import.meta.url)), join(root, "scripts", "lib"), { recursive: true });
        writeFileSync(join(root, "rust", "tennoworth-desktop", "Cargo.toml"), `[package]\nname = "tennoworth-desktop"\nversion = "${pinned}"\n`);
        writeFileSync(join(root, "rust", "Cargo.lock"), `[[package]]\nname = "tennoworth-desktop"\nversion = "${pinned}"\n`);
        const git = (...args: string[]) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.invalid", "-c", "commit.gpgsign=false", "-c", "tag.gpgsign=false", ...args], { cwd: root, stdio: "ignore" });
        git("init", "-q");
        git("commit", "-q", "--allow-empty", "-m", "seed");
        git("tag", "desktop-v0.8.7");
        const args = [join(root, "scripts", "release.ts"), "check", ...(release ? ["--release", release] : [])];
        const result = Bun.spawnSync([process.execPath, ...args], { cwd: root });
        expect(result.stderr.toString().includes("three-digit patch")).toBe(rejected);
      } finally {
        rmSync(root, { recursive: true, force: true });
      }
    });
  }

  test("release preflight applies the rule before the shell builds a tag", () => {
    const steps = (Bun.YAML.parse(readFileSync(
      new URL("../.github/workflows/release-desktop.yml", import.meta.url), "utf8",
    )) as any).jobs.preflight.steps as { name?: string; run?: string }[];
    const check = steps.findIndex((s) => s.run === 'bun scripts/release.ts check --release "$VERSION"');
    const tag = steps.findIndex((s) => s.name === "Validate the tag and the release history");
    expect(check).toBeGreaterThanOrEqual(0);
    expect(check).toBeLessThan(tag);
  });
});

test("cached update offers keep immutable downloads across releases", () => {
  const workflow = readFileSync(new URL("../.github/workflows/release-desktop.yml", import.meta.url), "utf8");
  const step = workflow.split("      - name: Assemble latest.json\n")[1];
  const script = step.split("          python3 - <<'PY'\n")[1].split("\n          PY")[0]
    .split("\n").map(line => line.slice(10)).join("\n");
  const root = mkdtempSync(join(tmpdir(), "tennoworth updater-"));
  try {
    mkdirSync(join(root, "dist"));
    const manifests = ["0.7.102", "0.7.103"].map(version => {
      writeFileSync(join(root, "dist", `TennoWorth_${version}_x64-setup.exe.sig`), "windows-signature");
      writeFileSync(join(root, "dist", "TennoWorth-x86_64.AppImage.sig"), "linux-signature");
      execFileSync(process.platform === "win32" ? "python" : "python3", ["-c", script], {
        cwd: root, env: { ...process.env, VERSION: version, GH_REPO: "example/market" }, stdio: "pipe",
      });
      return JSON.parse(readFileSync(join(root, "manifest", "latest.json"), "utf8"));
    });
    for (const manifest of manifests) {
      expect(Object.keys(manifest.platforms).sort()).toEqual(["linux-x86_64", "windows-x86_64", "windows-x86_64-nsis"]);
      const base = `https://github.com/example/market/releases/download/desktop-v${manifest.version}`;
      expect(manifest.platforms["windows-x86_64"]).toEqual({ signature: "windows-signature", url: `${base}/TennoWorth_${manifest.version}_x64-setup.exe` });
      expect(manifest.platforms["windows-x86_64-nsis"]).toEqual(manifest.platforms["windows-x86_64"]);
      expect(manifest.platforms["linux-x86_64"]).toEqual({ signature: "linux-signature", url: `${base}/TennoWorth-x86_64.AppImage` });
    }
    expect(manifests[0].platforms["linux-x86_64"].url).not.toBe(manifests[1].platforms["linux-x86_64"].url);
  } finally { rmSync(root, { recursive: true, force: true }); }
});

describe('bundled app notes', () => {
  const source = readFileSync(new URL('../CHANGELOG.md', import.meta.url), 'utf8');
  const changelog = ['0.7.103', '0.7.102', '0.7.101'].map(v => `## ${v} - 2026-09-08\n\n${releaseNotesBody(source, v)}\n`).join('\n');
  test('keeps intermediate releases and a single canonical plain-English source', () => {
    const notes = appNotesCatalog(changelog, '0.7.103');
    expect(notes.releases.map(r => r.version)).toEqual(['0.7.101', '0.7.102', '0.7.103']);
    expect(notes.releases[1].changes).toHaveLength(4);
    expect(notes.releases[0].changes[0].platforms).toEqual(['linux']);
    expect(notes.releases[2].changes[0].body).not.toContain('<!--');
  });
  test('rejects missing intermediate notes, future versions, duplicate releases, and invalid IDs', () => {
    expect(() => appNotesCatalog(changelog.replace(/ <!-- app-note \{"id":"appimage-links"[^\n]+ -->/, ''), '0.7.103')).toThrow('no app notes');
    expect(() => appNotesCatalog(changelog, '0.7.102')).toThrow('future');
    expect(() => appNotesCatalog(changelog.replace('## 0.7.102 -', '## 0.7.103 -'), '0.7.103')).toThrow('duplicate');
    expect(() => appNotesCatalog(changelog.replace('"id":"scan-metadata"', '"id":"bad id"'), '0.7.103')).toThrow('ID');
    expect(() => appNotesCatalog(changelog.replace('"kind":"fixed"', '"kind":"fixed","supersedes":["missing"]'), '0.7.103')).toThrow('supersession');
  });
  test('orders the same stable version boundaries as the native selector', () => {
    const cases = JSON.parse(readFileSync(new URL('../tests/fixtures/update-notes/versions.json', import.meta.url), 'utf8'));
    const body = releaseNotesBody(source, '0.7.103');
    const history = cases.ascending.toReversed().map((v: string) => `## ${v} - 2026-09-08\n\n${body.replaceAll('0.7.103', v)}\n`).join('\n');
    expect(appNotesCatalog(history, '1.0.0').releases.map(r => r.version)).toEqual(cases.ascending.slice(1));
  });
  test('rejects non-stable versions using the shared native fixture', () => {
    const cases = JSON.parse(readFileSync(new URL('../tests/fixtures/update-notes/versions.json', import.meta.url), 'utf8'));
    for (const version of cases.invalid) expect(() => appNotesCatalog(changelog, version)).toThrow();
  });
});

/** Runs a workflow step's script with the named commands stubbed on PATH.
 *  Returns what it wrote to GITHUB_OUTPUT and GITHUB_STEP_SUMMARY, and the
 *  files the stubs left in RUNNER_TEMP. */
function runStep(script: string, env: Record<string, string>, stubs: Record<string, string>) {
  const dir = mkdtempSync(join(tmpdir(), "workflow-step-"));
  try {
    const bin = join(dir, "bin");
    const temp = join(dir, "temp");
    mkdirSync(bin);
    mkdirSync(temp);
    for (const [name, body] of Object.entries(stubs)) {
      writeFileSync(join(bin, name), `#!/bin/bash\n${body}\n`);
      chmodSync(join(bin, name), 0o755);
    }
    const output = join(dir, "output");
    const summary = join(dir, "summary");
    writeFileSync(output, "");
    writeFileSync(summary, "");
    const result = spawnSync("bash", ["--noprofile", "--norc", "-eo", "pipefail", "-c", script], {
      env: { ...process.env, PATH: `${bin}:${process.env.PATH}`, RUNNER_TEMP: temp, GITHUB_OUTPUT: output, GITHUB_STEP_SUMMARY: summary, ...env },
      encoding: "utf8",
    });
    const files = Object.fromEntries(readdirSync(temp).map(name => [name, readFileSync(join(temp, name), "utf8")]));
    return { status: result.status, stdout: result.stdout, stderr: result.stderr, output: readFileSync(output, "utf8"), summary: readFileSync(summary, "utf8"), files };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

describe('publish-rolling-release', () => {
  const action = Bun.YAML.parse(readFileSync(new URL('../.github/actions/publish-rolling-release/action.yml', import.meta.url), 'utf8')) as any;

  test('a files entry that matches nothing fails the release', () => {
    // softprops at the pinned commit declares the input and defaults it to
    // false, which only warns and leaves the previous assets in place.
    const release = action.runs.steps.find((step: any) => String(step.uses).startsWith('softprops/action-gh-release@'));
    expect(release.uses).toStartWith('softprops/action-gh-release@8a0cd651e5b2365bd640854a3fa5dfc70e4875f3');
    expect(release.with.fail_on_unmatched_files).toBe(true);
  });

  test('the tag moves when it exists, is left to the release when absent, and an API error fails', () => {
    const move = action.runs.steps.find((step: any) => step.name === 'Point the rolling tag at the built commit');
    const gh = [
      'echo "$*" >> "$RUNNER_TEMP/calls"',
      'case "$*" in',
      '  "api -X PATCH"*) exit 0 ;;',
      '  *) case "$TAG_STATE" in',
      '       exists) echo \'{"ref":"refs/tags/web-latest"}\' ;;',
      '       missing) echo "gh: Not Found (HTTP 404)" >&2; exit 1 ;;',
      '       *) echo "gh: Server Error (HTTP 502)" >&2; exit 1 ;;',
      '     esac ;;',
      'esac',
    ].join('\n');
    const env = { GITHUB_REPOSITORY: 'tennoworth/tennoworth', TAG: 'web-latest', GITHUB_SHA: 'b'.repeat(40) };
    const patched = (calls = '') => calls.split('\n').some(line => line.startsWith('api -X PATCH'));
    const exists = runStep(move.run, { ...env, TAG_STATE: 'exists' }, { gh });
    expect({ status: exists.status, patched: patched(exists.files.calls) }).toEqual({ status: 0, patched: true });
    const missing = runStep(move.run, { ...env, TAG_STATE: 'missing' }, { gh });
    expect({ status: missing.status, patched: patched(missing.files.calls) }).toEqual({ status: 0, patched: false });
    const broken = runStep(move.run, { ...env, TAG_STATE: 'error' }, { gh });
    expect({ status: broken.status, patched: patched(broken.files.calls) }).toEqual({ status: 1, patched: false });
    expect(broken.stdout).toContain('HTTP 502');
  });
});

describe('release signing isolation', () => {
  type Step = { name?: string; uses?: string; env?: Record<string, string>; run?: string; with?: Record<string, unknown> };
  type Job = {
    needs?: string[] | string; environment?: string; env?: Record<string, string>; steps?: Step[];
    uses?: string; with?: Record<string, unknown>; secrets?: unknown; if?: string; permissions?: Record<string, string>;
  };
  type Workflow = { on: Record<string, any>; permissions?: Record<string, string>; jobs: Record<string, Job> };
  const load = (name: string) => Bun.YAML.parse(
    readFileSync(new URL(`../.github/workflows/${name}`, import.meta.url), 'utf8'),
  ) as Workflow;
  const release = load('release-desktop.yml');
  const build = load('release-build.yml');
  const dryRun = load('release-dry-run.yml');
  const jobs = release.jobs;

  /** Whether a job can read the updater signing key, at job or step level. */
  const carriesKey = (job: Job | undefined): boolean =>
    JSON.stringify(job?.env ?? {}).includes('TAURI_SIGNING_PRIVATE_KEY')
    || (job?.steps ?? []).some(step => JSON.stringify(step.env ?? {}).includes('TAURI_SIGNING_PRIVATE_KEY'));

  const buildArgs = (job: string): string =>
    String((build.jobs[job]?.steps ?? []).find(step => step.with?.args)?.with?.args ?? '');

  test('the build jobs cannot read the updater signing key', () => {
    // It used to be a job-level environment variable on both build jobs, so every
    // setup, dependency-install and build step could read it - and a build step
    // compiles third-party code.
    expect(Object.keys(build.jobs).sort()).toEqual(['build-linux', 'build-windows']);
    for (const [name, job] of Object.entries(build.jobs)) {
      expect(carriesKey(job), `${name} must not expose the signing key`).toBe(false);
      expect(job.environment, `${name} must not enter a protected environment`).toBeUndefined();
    }
    expect(JSON.stringify(build), 'release-build must never name a secret').not.toContain('secrets.');
    expect(Object.keys(build.on)).toEqual(['workflow_call']);
    expect(build.on.workflow_call.secrets, 'release-build must accept no secrets').toBeUndefined();
    expect(build.permissions).toEqual({ contents: 'read' });
  });

  test('both callers build the same workflow and pass it no secrets', () => {
    expect(jobs.build.uses).toBe('./.github/workflows/release-build.yml');
    expect(jobs.build.with).toEqual({ sha: '${{ needs.preflight.outputs.sha }}' });
    expect(jobs.build.needs).toBe('preflight');
    expect(jobs.build.secrets).toBeUndefined();
    expect(jobs.build.permissions).toEqual({ contents: 'read' });

    expect(Object.keys(dryRun.on)).toEqual(['pull_request']);
    expect(Object.keys(dryRun.jobs)).toEqual(['build']);
    expect(dryRun.jobs.build.uses).toBe('./.github/workflows/release-build.yml');
    expect(dryRun.jobs.build.if).toBe("startsWith(github.head_ref, 'release/') || startsWith(github.head_ref, 'deps/') || startsWith(github.head_ref, 'dependabot/cargo/') || startsWith(github.head_ref, 'dependabot/github_actions/')");
    expect(dryRun.jobs.build.secrets).toBeUndefined();
    expect(dryRun.permissions).toEqual({ contents: 'read' });
    expect(dryRun.jobs.build.permissions).toEqual({ contents: 'read' });
  });

  test('one dedicated protected job is the only place the key appears', () => {
    expect(jobs.sign, 'expected a dedicated sign job').toBeDefined();
    expect(jobs.sign.environment, 'the sign job must sit behind the protected environment').toBe('desktop-release');
    expect([...(jobs.sign.needs ?? [])].sort()).toEqual(['build', 'preflight']);
    // Scoped to the signing step, not the whole job.
    expect(JSON.stringify(jobs.sign.env ?? {}), 'sign job env must be key-free').not.toContain('TAURI_SIGNING_PRIVATE_KEY');
    expect(carriesKey(jobs.sign), 'the sign job must actually sign').toBe(true);
    for (const name of Object.keys(jobs)) {
      if (name === 'sign') continue;
      expect(carriesKey(jobs[name]), `${name} must not carry the signing key`).toBe(false);
    }
  });

  test('the builds emit unsigned bundles and publish consumes only signed ones', () => {
    for (const job of ['build-windows', 'build-linux']) {
      expect(buildArgs(job), `${job} must disable build-time updater signing`).toContain('"createUpdaterArtifacts":false');
    }
    expect([...(jobs.publish.needs ?? [])].sort()).toEqual(['build', 'preflight', 'sign']);
    const downloads = (jobs.publish.steps ?? []).filter(step => step.uses?.includes('download-artifact'));
    expect(downloads, 'publish must download exactly one artifact').toHaveLength(1);
    expect(downloads[0].with?.name, 'publish must consume only the signed bundles').toBe('signed-bundles');
  });

  test('desktop-latest carries only the manifest, through the shared rolling-release action', () => {
    const job = jobs['desktop-latest'];
    expect([...(job.needs ?? [])]).toContain('publish');
    const steps = job.steps ?? [];
    const rolling = steps.filter(step => step.uses === './.github/actions/publish-rolling-release');
    expect(rolling).toHaveLength(1);
    // Without the action on disk the step fails with "Can't find action.yml"
    // after the release is already public, and a re-run fails the same way.
    const checkout = steps.slice(0, steps.indexOf(rolling[0])).filter(step => step.uses?.startsWith('actions/checkout@'));
    expect(checkout.map(step => step.with)).toEqual([{
      ref: '${{ needs.preflight.outputs.sha }}',
      'sparse-checkout': '.github/actions',
      'persist-credentials': false,
    }]);
    expect(rolling[0].with?.tag_name).toBe('desktop-latest');
    expect(rolling[0].with?.files).toBe('dist/latest.json');
    const downloads = steps.filter(step => step.uses?.includes('download-artifact'));
    expect(downloads.map(step => step.with?.name)).toEqual(['updater-manifest']);
    // The action moves the tag to github.sha; preflight refuses a run whose
    // commit is not the approved one, so that is the release commit.
    expect(jobs.preflight.steps?.[0]?.env).toEqual({ EXPECTED_SHA: '${{ inputs.expected_sha }}', ACTUAL_SHA: '${{ github.sha }}' });
    expect(JSON.stringify(steps)).not.toContain('gh release');
  });

  test('one market-age override waives both preflight age checks, recorded only when something was waived', () => {
    const input = release.on.workflow_dispatch.inputs.allow_stale_market;
    expect(input).toMatchObject({ type: 'boolean', default: false, required: false });
    const steps = jobs.preflight.steps ?? [];
    const live = steps.find(step => step.name === 'Verify signed live data')!;
    const committed = steps.find(step => step.name === 'Repository snapshot is release-fresh')!;
    for (const step of [live, committed]) expect(step.env).toEqual({ ALLOW_STALE_MARKET: '${{ inputs.allow_stale_market }}' });
    // The stubbed bun prints what the real scripts print; WAIVED says whether
    // the age was over the limit.
    const bun = [
      'echo "$*" >> "$RUNNER_TEMP/calls"',
      'if [ "$WAIVED" = 1 ]; then',
      '  echo "ok market: 2026-12-01T03:59:00Z, older than 8 h, allowed by --allow-stale-market"',
      '  echo "snapshot 2026-12-01T03:59:00Z: 1 items, 1 market names, 1 resolver paths"',
      '  echo "stale snapshot: market.json is 60.0 h old; release limit is 24 h, allowed by --allow-stale-market"',
      'else',
      '  echo "ok market: 2026-12-03T15:00:00Z"',
      '  echo "snapshot 2026-12-03T15:00:00Z: 1 items, 1 market names, 1 resolver paths"',
      'fi',
      'echo "ok history: 2026-12-01T03:00:00Z"',
      'exit "${BUN_STATUS:-0}"',
    ].join('\n');
    const both = (env: Record<string, string>) => [live, committed].map(step => runStep(step.run!, env, { bun }));

    const [offLive, offCommitted] = both({ ALLOW_STALE_MARKET: 'false', WAIVED: '0' });
    expect(offLive.files.calls).toBe('scripts/check-public-endpoints.ts --only market,history --attempts 1\n');
    expect(offCommitted.files.calls).toBe('scripts/release.ts snapshot-check --release\n');
    for (const run of [offLive, offCommitted]) {
      expect(run.status).toBe(0);
      expect({ summary: run.summary, output: run.output }).toEqual({ summary: '', output: '' });
    }
    // A failed check fails the step, through the tee.
    for (const allow of ['false', 'true'])
      for (const run of both({ ALLOW_STALE_MARKET: allow, WAIVED: '1', BUN_STATUS: '1' })) expect(run.status).not.toBe(0);

    const [onLive, onCommitted] = both({ ALLOW_STALE_MARKET: 'true', WAIVED: '1' });
    expect(onLive.files.calls).toBe('scripts/check-public-endpoints.ts --only market,history --attempts 1 --allow-stale-market\n');
    expect(onCommitted.files.calls).toBe('scripts/release.ts snapshot-check --release --allow-stale-market\n');
    const liveNote = 'The live market snapshot age check was waived: 2026-12-01T03:59:00Z, older than 8 h, allowed by --allow-stale-market.';
    expect(onLive.status).toBe(0);
    expect(onLive.summary).toBe(`### Market age check waived\n\n${liveNote}\n`);
    expect(onLive.stdout).toContain(`::warning title=Market age check waived::${liveNote}`);
    const committedNote = 'The committed snapshot age check was waived: market.json is 60.0 h old; release limit is 24 h, allowed by --allow-stale-market.';
    expect(onCommitted.status).toBe(0);
    expect(onCommitted.summary).toBe(`### Snapshot age check waived\n\n${committedNote}\n`);
    expect(onCommitted.stdout).toContain(`::warning title=Snapshot age check waived::${committedNote}`);

    // Ticked on fresh data: nothing was waived, so nothing is recorded.
    for (const run of both({ ALLOW_STALE_MARKET: 'true', WAIVED: '0' })) {
      expect(run.status).toBe(0);
      expect(run.summary).toBe('');
      expect(run.stdout).not.toContain('::warning');
    }

    // The public release notes never carry it.
    expect((jobs.preflight as any).outputs).not.toHaveProperty('market_override');
    const draft = (jobs.publish.steps ?? []).find(step => step.name === 'Create the draft release and upload every asset')!;
    expect(JSON.stringify(draft)).not.toMatch(/override|stale/i);
  });

  test('every release AppImage boots its bundled OCR after the repack', () => {
    // The only Linux check that OCR loads from the shipped bundle; it used to
    // live in an on-demand workflow that almost never ran.
    const steps = build.jobs['build-linux']?.steps ?? [];
    const repack = steps.findIndex(step => step.name === 'Strip bundled libwayland and repack the AppImage');
    const packageProbe = steps.findIndex(step => step.name === 'Probe the final AppImage');
    const probe = steps.findIndex(step => step.run?.includes('TENNOWORTH_OCR_BOOT_PROBE=1'));
    expect(repack).toBeGreaterThanOrEqual(0);
    expect(packageProbe).toBeGreaterThan(repack);
    expect(probe, 'the OCR boot probe must run on the probed, repacked AppImage').toBeGreaterThan(packageProbe);
    const gate = steps[probe] as Record<string, unknown>;
    expect(gate['continue-on-error'], 'a failed OCR boot must fail the build').toBeUndefined();
    expect(gate.if, 'the OCR boot must run on every build').toBeUndefined();
    expect(steps[probe]?.run).not.toContain('|| true');
    expect(steps[probe]?.run).toContain('dist/TennoWorth-x86_64.AppImage');
    expect(steps[probe]?.run).toContain("grep -Fx 'OCR_BOOT_PROBE_OK backend=x11-window'");
  });

  test('every Windows release boots OCR from the installed package before uninstalling', () => {
    const steps = build.jobs['build-windows']?.steps ?? [];
    const install = steps.find(step => step.name === 'Install and probe the final NSIS package');
    const run = install?.run ?? '';
    expect(install, 'the installed-package step must exist').toBeDefined();
    expect((install as Record<string, unknown>)['continue-on-error']).toBeUndefined();
    expect((install as Record<string, unknown>).if).toBeUndefined();
    const ocr = run.indexOf("$env:TENNOWORTH_OCR_BOOT_PROBE = '1'");
    expect(ocr, 'the OCR boot must run the installed executable').toBeGreaterThan(run.indexOf('$app = Get-ChildItem $installRoot'));
    expect(ocr, 'the OCR boot must run before the uninstall').toBeLessThan(run.indexOf('} finally {'));
    expect(ocr, 'the app probe must stop first: probe mode would mask the OCR boot').toBeGreaterThan(run.indexOf('Remove-Item Env:TENNOWORTH_PROBE'));
    expect(run).toContain("-notmatch '^OCR_BOOT_PROBE_OK backend=windows-window'");
  });

  test('the attestation covers the signed list, from a job with no secret and no source', () => {
    const attest = jobs.attest as any;
    expect(attest.needs).toBe('sign');
    expect(attest.permissions).toEqual({ 'id-token': 'write', attestations: 'write' });
    expect(attest.environment).toBeUndefined();
    expect(JSON.stringify(attest)).not.toContain('secrets.');
    expect(attest.steps.map((step: any) => String(step.uses ?? step.run).split('@')[0]))
      .toEqual(['actions/download-artifact', 'sha256sum --strict -c SHA256SUMS', 'actions/attest']);
    expect(attest.steps[0].with).toEqual({ name: 'signed-bundles', path: 'dist' });
    expect(attest.steps[2].with).toEqual({ 'subject-checksums': 'dist/SHA256SUMS' });
    for (const [name, job] of Object.entries<any>(jobs)) {
      if (name !== 'attest') expect(job.permissions?.['id-token'], name).toBeUndefined();
    }
    const security = readFileSync(new URL('../SECURITY.md', import.meta.url), 'utf8');
    // Without the ref, a file attested from any branch would verify.
    expect(security).toContain(`gh attestation verify TennoWorth-x86_64.AppImage \\
  --repo tennoworth/tennoworth \\
  --signer-workflow tennoworth/tennoworth/.github/workflows/release-desktop.yml \\
  --source-ref refs/heads/main`);
  });

  test('only the sign job can read the checksum key, and every copy of its public half agrees', () => {
    const holds = (job: Job | undefined) => JSON.stringify(job ?? {}).includes('secrets.CHECKSUMS_SIGNING_KEY');
    expect(holds(jobs.sign)).toBe(true);
    expect(JSON.stringify(jobs.sign.env ?? {})).not.toContain('CHECKSUMS_SIGNING_KEY');
    for (const name of Object.keys(jobs)) if (name !== 'sign') expect(holds(jobs[name]), name).toBe(false);

    const key = String((release as Workflow & { env: Record<string, string> }).env.CHECKSUMS_PUBLIC_KEY);
    const raw = Buffer.from(key, 'base64');
    expect(raw.length, 'an Ed25519 minisign public key is 42 bytes').toBe(42);
    expect(raw.subarray(0, 2).toString(), 'Ed25519, which every minisign verifies').toBe('Ed');
    const security = readFileSync(new URL('../SECURITY.md', import.meta.url), 'utf8');
    expect(security).toContain(`minisign -Vm SHA256SUMS -P ${key}`);
    expect(security).toMatch(/Every desktop release with downloads\s+\(`desktop-v0\.10\.100` and later\) carries/);
    expect(security).toMatch(/Every release from\s+`desktop-v0\.10\.112` on carries\s+`SHA256SUMS\.minisig`; a later release without\s+one is not ours\./);
    expect(security).toMatch(/Releases from\s+`desktop-v0\.10\.100` through `desktop-v0\.10\.111` carry only the plain/);
    expect(security).toMatch(/downloads for the unsupported 0\.3–0\.9\s+releases were removed/);
    expect(security).not.toContain('Every desktop release on GitHub carries one');
    expect(security).not.toContain('Releases up to `desktop-v0.10.111` predate checksum signing');
    const readme = readFileSync(new URL('../README.md', import.meta.url), 'utf8');
    expect(readme).toContain(`minisign -Vm SHA256SUMS -P ${key} | grep -qxF "Trusted comment: tennoworth-checksums $tag"`);
    expect(readme).toContain('tag=$(curl -fsSLI -o /dev/null -w \'%{url_effective}\'');
    expect(readme).toContain('command -v minisign');
    // The notes live on the release page, which is what the signature guards
    // against: a key printed there could be replaced with the files.
    const notes = String((jobs.publish.steps ?? []).find(step => step.name?.startsWith('Create the draft release'))?.run);
    expect(notes).not.toContain(key);
    expect(notes).toContain('SECURITY.md');
    for (const platform of ['Windows', 'Linux']) {
      const start = notes.indexOf(`**${platform}**`);
      expect(start, platform).toBeGreaterThan(-1);
      const section = notes.slice(start, notes.indexOf('\n\n', start));
      expect(section, platform).toContain('SHA256SUMS');
      expect(section, platform).toContain('SHA256SUMS.minisig');
      expect(section, platform).not.toContain('.sha256');
    }
    expect(JSON.stringify(jobs.publish.steps), 'publish verifies the list it is handed, never makes its own').not.toContain('xargs sha256sum');
  });

  test('the README Linux install block matches the hosted site command', () => {
    const readme = readFileSync(new URL('../README.md', import.meta.url), 'utf8');
    const linux = readme.slice(readme.indexOf('### Linux'), readme.indexOf('Both builds update themselves'));
    const block = linux.match(/```bash\n([\s\S]*?)\n```/)?.[1];
    expect(block, 'README Linux install block').toBe(LINUX_INSTALL_COMMAND);
  });

  test('the README Linux install block fails closed on signature and checksum failures', () => {
    const readme = readFileSync(new URL('../README.md', import.meta.url), 'utf8');
    const linux = readme.slice(readme.indexOf('### Linux'), readme.indexOf('Both builds update themselves'));
    const block = linux.match(/```bash\n([\s\S]*?)\n```/)?.[1];
    expect(block, 'README Linux install block').toBeDefined();

    const dir = mkdtempSync(join(tmpdir(), 'readme-linux-'));
    try {
      const bin = join(dir, 'bin');
      const empty = join(dir, 'empty');
      mkdirSync(bin);
      mkdirSync(empty);
      const log = join(dir, 'calls.log');
      const stub = (name: string, body: string) => {
        const file = join(bin, name);
        writeFileSync(file, `#!/bin/bash\n${body}\n`);
        chmodSync(file, 0o755);
      };
      stub('curl', `
echo "curl $*" >> "$LOG"
url="\${@: -1}"
if [[ "$url" == */releases/latest ]]; then
  printf 'https://github.com/tennoworth/tennoworth/releases/tag/%s' "\${TAG:-desktop-v9.9.9}"
  exit 0
fi
name="\${url##*/}"
if [[ "$name" == 'TennoWorth-x86_64.AppImage' ]]; then
  printf '#!/bin/bash\necho launch >> "$LOG"\n' > "$name"
else
  printf 'stub %s\n' "$name" > "$name"
fi`);
      stub('minisign', `
echo "minisign $*" >> "$LOG"
case "\${MINISIGN_MODE:-ok}" in
  fail) echo "signature failed" >&2; exit 1;;
  wrong) echo "Trusted comment: tennoworth-checksums desktop-v0.0.1"; exit 0;;
  *) echo "Trusted comment: tennoworth-checksums \${TAG:-desktop-v9.9.9}"; exit 0;;
esac`);
      stub('sha256sum', `
echo "sha256sum $*" >> "$LOG"
if [[ "\${SHA_MODE:-ok}" == fail ]]; then echo "FAILED" >&2; exit 1; fi`);

      const run = (env: Record<string, string> = {}, path = `${bin}:/usr/bin:/bin`) => {
        writeFileSync(log, '');
        return spawnSync('/usr/bin/bash', ['-c', block!], {
          cwd: dir, encoding: 'utf8',
          env: { ...process.env, PATH: path, LOG: log, TAG: 'desktop-v9.9.9', ...env },
        });
      };

      const ok = run();
      expect(ok.status, ok.stderr).toBe(0);
      const calls = readFileSync(log, 'utf8').trim().split('\n');
      expect(calls[0]).toContain('releases/latest');
      expect(calls.some((line) => line.startsWith('curl ') && line.includes('/releases/download/desktop-v9.9.9/TennoWorth-x86_64.AppImage'))).toBe(true);
      const minisign = calls.findIndex((line) => line.startsWith('minisign '));
      const checksum = calls.findIndex((line) => line.startsWith('sha256sum '));
      const launch = calls.indexOf('launch');
      expect(minisign).toBeGreaterThan(0);
      expect(checksum).toBeGreaterThan(minisign);
      expect(launch).toBeGreaterThan(checksum);

      for (const [env, label] of [
        [{ MINISIGN_MODE: 'fail' }, 'failed signature'],
        [{ MINISIGN_MODE: 'wrong' }, 'wrong trusted comment'],
        [{ SHA_MODE: 'fail' }, 'failed checksum'],
      ] as const) {
        const result = run(env as Record<string, string>);
        expect(result.status, `${label}: ${result.stderr}`).not.toBe(0);
        const runLog = readFileSync(log, 'utf8');
        expect(runLog, label).not.toContain('launch');
        if (label !== 'failed checksum') expect(runLog, label).not.toContain('sha256sum ');
      }

      const missing = run({}, empty);
      expect(missing.status).not.toBe(0);
      expect(missing.stderr).toContain('install minisign first');
      expect(readFileSync(log, 'utf8')).toBe('');
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });

  // audit's market-data job installs minisign, so CI never skips these.
  test.if(!!process.env.CI && process.platform !== 'win32')('CI has minisign for the signing tests', () => {
    expect(Bun.which('minisign')).not.toBeNull();
  });

  describe.skipIf(!Bun.which('minisign') || process.platform === 'win32')('SHA256SUMS signing, run with real minisign', () => {
    const stepRun = (job: string, name: string) => {
      const step = (jobs[job].steps ?? []).find(s => s.name === name);
      expect(step?.run, `${job} has a "${name}" step`).toBeDefined();
      return String(step?.run);
    };
    const signScript = stepRun('sign', 'Assemble and sign SHA256SUMS');
    const verifyScript = stepRun('publish', 'Verify the signed SHA256SUMS');

    const root = mkdtempSync(join(tmpdir(), 'checksums-'));
    afterAll(() => rmSync(root, { recursive: true, force: true }));
    const bin = join(root, 'bin');
    mkdirSync(bin);
    writeFileSync(join(bin, 'sudo'), '#!/bin/sh\nexit 0\n', { mode: 0o755 });
    const keypair = (name: string) => {
      const pub = join(root, `${name}.pub`);
      const sec = join(root, `${name}.key`);
      // minisign 2 needs -E for Ed25519; 0.x only makes Ed25519 and has no -E.
      try { execFileSync('minisign', ['-G', '-E', '-W', '-p', pub, '-s', sec], { stdio: 'ignore' }); }
      catch { execFileSync('minisign', ['-G', '-W', '-p', pub, '-s', sec], { stdio: 'ignore' }); }
      return { pub: readFileSync(pub, 'utf8').trim().split('\n')[1], sec: readFileSync(sec, 'utf8') };
    };
    const release = keypair('release');
    const other = keypair('other');

    let n = 0;
    const bundles = () => {
      const dir = join(root, `signed-${n++}`);
      mkdirSync(dir);
      for (const file of ['TennoWorth_1.0.0_x64-setup.exe', 'TennoWorth_1.0.0_x64-setup.exe.sig', 'TennoWorth-x86_64.AppImage', 'TennoWorth-x86_64.AppImage.sig', 'TennoWorth-x86_64.AppImage.sha256']) {
        writeFileSync(join(dir, file), `${file} bytes\n`);
      }
      return dir;
    };
    const run = (script: string, cwd: string, env: Record<string, string>) => Bun.spawnSync(['bash', '-c', script], {
      cwd, env: { PATH: `${bin}:${process.env.PATH}`, RUNNER_TEMP: root, TAG: 'desktop-v1.0.0', ...env },
    });
    const sign = (dir: string, env: Record<string, string> = {}) =>
      run(signScript, dir, { CHECKSUMS_SIGNING_KEY: release.sec, CHECKSUMS_PUBLIC_KEY: release.pub, ...env });
    const verify = (dir: string, env: Record<string, string> = {}) =>
      run(verifyScript, dir, { CHECKSUMS_PUBLIC_KEY: release.pub, ...env });

    test('a signed release verifies, and the list names every asset but the sidecar', () => {
      const dir = bundles();
      const signed = sign(dir);
      expect(signed.exitCode, signed.stderr.toString()).toBe(0);
      const listed = readFileSync(join(dir, 'SHA256SUMS'), 'utf8');
      expect(listed).toContain('TennoWorth_1.0.0_x64-setup.exe.sig');
      expect(listed).not.toContain('.sha256');
      expect(existsSync(join(root, 'checksums.key')), 'the key file is removed').toBe(false);
      const checked = verify(dir);
      expect(checked.exitCode, checked.stderr.toString() + checked.stdout.toString()).toBe(0);
    });

    test('the sign job refuses a missing key and a key SECURITY.md does not print', () => {
      expect(sign(bundles(), { CHECKSUMS_SIGNING_KEY: '' }).stdout.toString()).toContain('No checksum signing key');
      const mismatch = sign(bundles(), { CHECKSUMS_SIGNING_KEY: other.sec });
      expect(mismatch.exitCode).not.toBe(0);
      expect(mismatch.stdout.toString()).toContain('Checksum key mismatch');
    });

    test('publish refuses a tampered asset, an unlisted one, and a list signed for another release', () => {
      const tampered = bundles();
      sign(tampered);
      writeFileSync(join(tampered, 'TennoWorth-x86_64.AppImage'), 'swapped\n');
      const swapped = verify(tampered);
      expect(swapped.exitCode).not.toBe(0);
      expect(swapped.stdout.toString()).toContain('TennoWorth-x86_64.AppImage: FAILED');

      const extra = bundles();
      sign(extra);
      writeFileSync(join(extra, 'payload.exe'), 'x\n');
      expect(verify(extra).stdout.toString()).toContain('Unlisted asset');

      const replayed = bundles();
      sign(replayed, { TAG: 'desktop-v0.9.0' });
      expect(verify(replayed).stdout.toString()).toContain('Bad checksum signature');
    });
  });
});

describe('Tauri CLI pin', () => {
  const lock = (version: string) => `[[package]]\nname = "tauri"\nversion = "${version}"\n`;
  const release = (pin: string, script = 'bun x ${{ env.TAURI_CLI }}') => ({
    path: 'release.yml',
    text: [
      'env:',
      `  TAURI_CLI: '${pin}'`,
      'jobs:',
      '  build:',
      '    steps:',
      '      - uses: tauri-apps/tauri-action@84b9d35b5fc46c1e45415bdb6144030364f7ebc5',
      '        with:',
      `          tauriScript: ${script}`,
      '      - run: bun x "$TAURI_CLI" signer sign app',
    ].join('\n'),
  });

  test('accepts one exact pin on the crate line', () => {
    expect(lockedTauriVersion(lock('2.11.5'))).toBe('2.11.5');
    expect(tauriCliPinProblems([release('@tauri-apps/cli@2.11.5')], lock('2.11.5'))).toEqual([]);
    expect(tauriCliPinProblems([release('@tauri-apps/cli@2.11.0')], lock('2.11.5'))).toEqual([]);
  });

  test('a tauri crate bump without a CLI bump names the CLI line to move to', () => {
    const problems = tauriCliPinProblems([release('@tauri-apps/cli@2.11.5')], lock('2.12.7'));
    expect(problems).toHaveLength(1);
    expect(problems[0]).toContain('has tauri 2.12.7');
    expect(problems[0]).toContain('newest @tauri-apps/cli 2.12.x');
    expect(tauriCliPinProblems([release('@tauri-apps/cli@2.13.0')], lock('2.11.5'))).toHaveLength(1);
  });

  test('rejects a range, a second pin, workflows that disagree and an unpinned build', () => {
    expect(tauriCliPinProblems([release('@tauri-apps/cli@v2')], lock('2.11.5'))[0]).toContain('exact');
    expect(tauriCliPinProblems([release('@tauri-apps/cli@^2.11.5')], lock('2.11.5'))[0]).toContain('exact');
    const second = release('@tauri-apps/cli@2.11.5');
    second.text += '\n      - run: bun x @tauri-apps/cli@2.11.4 signer sign app';
    expect(tauriCliPinProblems([second], lock('2.11.5'))[0]).toContain('outside TAURI_CLI');
    const other = { ...release('@tauri-apps/cli@2.11.4'), path: 'other.yml' };
    expect(tauriCliPinProblems([release('@tauri-apps/cli@2.11.5'), other], lock('2.11.5'))[0]).toContain('different Tauri CLIs');
    expect(tauriCliPinProblems([release('@tauri-apps/cli@2.11.5', 'npx tauri')], lock('2.11.5'))[0]).toContain('tauriScript');
    const bare = { path: 'bare.yml', text: 'jobs:\n  b:\n    steps:\n      - uses: tauri-apps/tauri-action@x\n' };
    expect(tauriCliPinProblems([bare], lock('2.11.5'))[0]).toContain('declares no workflow-level TAURI_CLI');
    expect(tauriCliPinProblems([bare], '')).toHaveLength(1);
    expect(tauriCliPinProblems([release('@tauri-apps/cli@2.11.5')], '')[0]).toContain('no tauri package');
  });

  test('the repository workflows agree with rust/Cargo.lock', () => {
    const dir = new URL('../.github/workflows/', import.meta.url);
    const workflows = readdirSync(dir).filter(name => name.endsWith('.yml'))
      .map(name => ({ path: name, text: readFileSync(new URL(name, dir), 'utf8') }));
    expect(tauriCliPinProblems(workflows, readFileSync(new URL('../rust/Cargo.lock', import.meta.url), 'utf8'))).toEqual([]);
    const pinned = workflows.filter(w => w.text.includes('tauri-apps/tauri-action@')).map(w => w.path).sort();
    expect(pinned).toEqual(['ocr-windows-test.yml', 'release-build.yml']);
  });
});

test('raw desktop updates do not enable archive extraction', () => {
  const manifest = Bun.TOML.parse(readFileSync(new URL('../rust/tennoworth-desktop/Cargo.toml', import.meta.url), 'utf8')) as any;
  const updater = manifest.dependencies['tauri-plugin-updater'];
  expect(updater['default-features']).toBe(false);
  expect(updater.features).toEqual(['rustls-tls']);
  const lock = Bun.TOML.parse(readFileSync(new URL('../rust/Cargo.lock', import.meta.url), 'utf8')) as any;
  expect(lock.package.some((entry: any) => entry.name === 'zip')).toBe(false);
});

describe('Discord release announcement', () => {
  const source = readFileSync(new URL('../CHANGELOG.md', import.meta.url), 'utf8');
  const long = releaseNotesBody(source, '0.10.112');
  const short = releaseNotesBody(source, '0.10.113');
  const page = (version: string) => `https://github.com/tennoworth/tennoworth/releases/tag/desktop-v${version}`;
  const size = (payload: any) => payload.embeds[0].title.length + payload.embeds[0].description.length;

  test('a one-change release keeps its title, introduction, bullet and download link', () => {
    const payload = announcementPayload(short, '0.10.113');
    expect(payload.allowed_mentions).toEqual({ parse: [] });
    const [embed] = payload.embeds;
    expect(embed.title).toBe('🩹 TennoWorth Desktop 0.10.113');
    expect(embed.url).toBe(page('0.10.113'));
    expect(embed.color).toBe(0x99aab5);
    const description = embed.description;
    expect(description).toStartWith('TennoWorth Desktop 0.10.113 is ready.\n\nThis hotfix is for everyone who scans');
    expect(description).toContain('**Scanning**\n- **Inventory scans work again** Warframe\'s December 11 update');
    expect(description).toEndWith(`The scan now also finds it in the game's login data.\n\nTennoWorth updates itself; downloads: ${page('0.10.113')}`);
    expect(description).not.toContain('<!--');
    expect(description).not.toContain('app-note');
    expect(description).not.toContain('## ');
  });

  test('a release over the embed limit keeps every category with bold lead-ins only', () => {
    const full = long.replace(/ <!-- app-note [^\n]+ -->$/gm, '');
    expect(full.length).toBeGreaterThan(4096);
    const payload = announcementPayload(long, '0.10.112');
    const description = payload.embeds[0].description;
    expect(description.length).toBeLessThanOrEqual(4096);
    expect(size(payload)).toBeLessThanOrEqual(6000);
    for (const category of ['Selling', 'Listings', 'Trading', 'Scanning and prices', 'Reliability and security']) {
      expect(description).toContain(`**${category}**\n- **`);
    }
    expect(description).toContain('- **No prices under 5p**\n');
    expect(description).not.toContain('Every send is checked');
    expect(description.match(/^- \*\*[^*]+\*\*$/gm)).toHaveLength(15);
    expect(description).toEndWith(`TennoWorth updates itself; downloads: ${page('0.10.112')}`);
    expect(description).not.toContain('<!--');
  });

  test('when even the lead-ins do not fit, the text is cut at a line and links the full notes', () => {
    const padded = long.replace(/^- \*\*([^*]+)\*\*/gm, (_, lead) => `- **${lead} ${'and more '.repeat(40).trim()}**`);
    const payload = announcementPayload(padded, '0.10.112');
    const description = payload.embeds[0].description;
    expect(description.length).toBeLessThanOrEqual(4096);
    expect(size(payload)).toBeLessThanOrEqual(6000);
    expect(description).toEndWith(`\n…\n\nFull notes: ${page('0.10.112')}\n\nTennoWorth updates itself; downloads: ${page('0.10.112')}`);
    expect(description.split('\n…\n')[0]).toMatch(/\*\*$/);
  });

  test('mentions in the notes never ping', () => {
    const pinging = short.replace('so scans failed.', 'so scans failed. @everyone @here <@&123456789012345678>');
    const payload = announcementPayload(pinging, '0.10.113');
    expect(payload.embeds[0].description).toContain('@everyone');
    expect(payload.allowed_mentions).toEqual({ parse: [] });
  });

  test('notes that fail the release contract are not announced', () => {
    expect(() => announcementPayload(short, '0.10.112')).toThrow('TennoWorth Desktop 0.10.112');
    expect(() => announcementPayload(releaseNotesTemplate('0.10.114', '2026-12-13'), '0.10.114')).toThrow('placeholders');
  });

  test('a message announces a release only by its exact release URL', () => {
    const url = page('0.10.11');
    expect(carriesRelease({ embeds: [{ url }] }, url)).toBe(true);
    expect(carriesRelease({ content: `Out now: ${url}.` }, url)).toBe(true);
    expect(carriesRelease({ embeds: [{ description: `downloads: ${url}` }] }, url)).toBe(true);
    expect(carriesRelease({ embeds: [{ url: page('0.10.113') }] }, url)).toBe(false);
    expect(carriesRelease({ content: `${url}.1` }, url)).toBe(false);
    expect(carriesRelease({ content: 'TennoWorth Desktop 0.10.11' }, url)).toBe(false);
    expect(carriesRelease({}, url)).toBe(false);
  });

  test('only an announcement channel crossposts, and only once', () => {
    expect(shouldCrosspost(5, { id: '1' })).toBe(true);
    expect(shouldCrosspost(5, { id: '1', flags: 1 })).toBe(false);
    expect(shouldCrosspost(0, { id: '1' })).toBe(false);
  });

  const TOKEN = 'MTIz.fake-bot-token.secret';
  const CHANNEL = '123456789012345678';
  const BOT = '876543210987654321';
  /** A fake Discord: the channel's type, its recent messages, and which calls fail. */
  function discord(options: { type?: number; messages?: any[]; last?: string; fail?: RegExp; throws?: RegExp } = {}) {
    const calls: { method: string; url: string; headers: Record<string, string>; body?: any }[] = [];
    const fetch = async (url: string, init: any) => {
      const call = { method: init.method, url, headers: init.headers, body: init.body === undefined ? undefined : JSON.parse(init.body) };
      calls.push(call);
      const route = `${call.method} ${new URL(url).pathname}`;
      if (options.throws?.test(route)) throw new Error(`connect failed with ${init.headers.Authorization}`);
      if (options.fail?.test(route)) return new Response(`{"message":"Missing Access","token":"${TOKEN}"}`, { status: 403 });
      if (route.endsWith('/messages') && call.method === 'GET') return Response.json(options.messages ?? []);
      if (route === `GET /api/v10/channels/${CHANNEL}`) return Response.json({ id: CHANNEL, type: options.type ?? 0, last_message_id: options.messages?.length ? options.messages[0].id : (options.last ?? null) });
      if (route === 'GET /api/v10/users/@me') return Response.json({ id: BOT });
      if (route === `POST /api/v10/channels/${CHANNEL}/messages`) return Response.json({ id: '999', flags: 0 });
      if (route.endsWith('/crosspost')) return Response.json({ id: '999', flags: 1 });
      return new Response('not found', { status: 404 });
    };
    return { calls, fetch, routes: () => calls.map(call => `${call.method} ${new URL(call.url).pathname}${new URL(call.url).search}`) };
  }
  const payload = announcementPayload(short, '0.10.113');

  test('posts once to a plain channel, with the bot token in the header only', async () => {
    const fake = discord({ messages: [{ id: '1', embeds: [{ url: page('0.10.112') }] }] });
    const result = await announce({ payload, channel: CHANNEL, token: TOKEN, fetch: fake.fetch });
    expect(result).toEqual({ outcome: 'posted', messageId: '999', crossposted: false, warnings: [] });
    expect(fake.routes()).toEqual([
      `GET /api/v10/channels/${CHANNEL}`,
      `GET /api/v10/channels/${CHANNEL}/messages?limit=50`,
      `POST /api/v10/channels/${CHANNEL}/messages`,
    ]);
    expect(fake.calls[2].body).toEqual(payload);
    for (const call of fake.calls) {
      expect(call.url).toStartWith('https://discord.com/api/v10/');
      expect(call.url).not.toContain(TOKEN);
      expect(call.headers.Authorization).toBe(`Bot ${TOKEN}`);
    }
  });

  test('a release already in the channel is not posted again', async () => {
    const fake = discord({ messages: [{ id: '42', content: 'hello' }, { id: '7', embeds: [{ url: page('0.10.113') }] }] });
    const result = await announce({ payload, channel: CHANNEL, token: TOKEN, fetch: fake.fetch });
    expect(result).toEqual({ outcome: 'present', messageId: '7', crossposted: false, warnings: [] });
    expect(fake.calls.filter(call => call.method === 'POST')).toEqual([]);
  });

  test('an announcement channel publishes the post to following servers', async () => {
    const fake = discord({ type: 5 });
    const result = await announce({ payload, channel: CHANNEL, token: TOKEN, fetch: fake.fetch });
    expect(result).toEqual({ outcome: 'posted', messageId: '999', crossposted: true, warnings: [] });
    expect(fake.routes().at(-1)).toBe(`POST /api/v10/channels/${CHANNEL}/messages/999/crosspost`);

    const earlier = discord({ type: 5, messages: [{ id: '7', flags: 0, author: { id: BOT }, embeds: [{ url: page('0.10.113') }] }] });
    expect(await announce({ payload, channel: CHANNEL, token: TOKEN, fetch: earlier.fetch }))
      .toEqual({ outcome: 'present', messageId: '7', crossposted: true, warnings: [] });
    const someoneElse = discord({ type: 5, messages: [{ id: '7', flags: 0, author: { id: '1' }, content: page('0.10.113') }] });
    expect(await announce({ payload, channel: CHANNEL, token: TOKEN, fetch: someoneElse.fetch }))
      .toEqual({ outcome: 'present', messageId: '7', crossposted: false, warnings: [] });
    expect(someoneElse.calls.filter(call => call.method === 'POST')).toEqual([]);
    const published = discord({ type: 5, messages: [{ id: '7', flags: 1, embeds: [{ url: page('0.10.113') }] }] });
    await announce({ payload, channel: CHANNEL, token: TOKEN, fetch: published.fetch });
    expect(published.calls.filter(call => call.method === 'POST')).toEqual([]);
  });

  test('a history the bot cannot read is a failure, not a first announcement', async () => {
    const fake = discord({ last: '555' });
    await expect(announce({ payload, channel: CHANNEL, token: TOKEN, fetch: fake.fetch })).rejects.toThrow('Read Message History');
    expect(fake.calls.filter(call => call.method === 'POST')).toEqual([]);
  });

  test('a failed crosspost is a warning, not a failure', async () => {
    const fake = discord({ type: 5, fail: /crosspost$/ });
    const result = await announce({ payload, channel: CHANNEL, token: TOKEN, fetch: fake.fetch });
    expect(result.outcome).toBe('posted');
    expect(result.crossposted).toBe(false);
    expect(result.warnings).toHaveLength(1);
    expect(result.warnings[0]).toContain('HTTP 403');
    expect(result.warnings[0]).not.toContain(TOKEN);
  });

  test('refuses a missing token, a malformed channel and a payload without its release URL before any request', async () => {
    const fake = discord();
    await expect(announce({ payload, channel: CHANNEL, token: '', fetch: fake.fetch })).rejects.toThrow('DISCORD_BOT_TOKEN');
    await expect(announce({ payload, channel: '../guilds/1', token: TOKEN, fetch: fake.fetch })).rejects.toThrow('channel id');
    await expect(announce({ payload: { embeds: [{}] }, channel: CHANNEL, token: TOKEN, fetch: fake.fetch })).rejects.toThrow('release URL');
    expect(fake.calls).toEqual([]);
  });

  async function report(env: Record<string, string>, payloadText: string | undefined, fetch: any) {
    const dir = mkdtempSync(join(tmpdir(), 'announce-'));
    const summary = join(dir, 'summary');
    const logged: string[] = [];
    const log = spyOn(console, 'log').mockImplementation((...args: unknown[]) => { logged.push(args.join(' ')); });
    try {
      const status = await deliverAnnouncement({ ...env, GITHUB_STEP_SUMMARY: summary }, payloadText, fetch);
      return { status, stdout: logged.join('\n'), summary: existsSync(summary) ? readFileSync(summary, 'utf8') : '' };
    } finally {
      log.mockRestore();
      rmSync(dir, { recursive: true, force: true });
    }
  }
  const env = { DISCORD_BOT_TOKEN: TOKEN, DISCORD_RELEASE_CHANNEL: CHANNEL };

  test('a Discord failure is a warning and a summary line, and never shows the token', async () => {
    for (const fake of [discord({ fail: /messages$/ }), discord({ throws: /channels/ })]) {
      const out = await report(env, JSON.stringify(payload), fake.fetch);
      expect(out.status).toBe(1);
      expect(out.stdout).toStartWith('::warning title=Discord announcement failed::');
      expect(out.summary).toContain('Not announced:');
      expect(out.stdout + out.summary).not.toContain(TOKEN);
    }
    const unrendered = await report(env, '', discord().fetch);
    expect(unrendered.status).toBe(1);
    expect(unrendered.summary).toContain('no announcement was rendered');
  });

  test('a success is recorded in the run summary, and a crosspost warning annotated', async () => {
    const posted = await report(env, JSON.stringify(payload), discord({ type: 5, fail: /crosspost$/ }).fetch);
    expect(posted.status).toBe(0);
    expect(posted.summary).toContain(`Posted ${page('0.10.113')} (message 999).`);
    expect(posted.stdout).toContain('::warning title=Discord announcement::crosspost failed');
    expect(posted.stdout + posted.summary).not.toContain(TOKEN);
  });

  test('the dry run prints the payload and sends nothing', () => {
    const run = spawnSync('bun', ['scripts/release.ts', 'announce', '--release', '0.10.113', '--dry-run'], {
      cwd: fileURLToPath(new URL('..', import.meta.url)),
      env: { ...process.env, DISCORD_BOT_TOKEN: TOKEN, DISCORD_RELEASE_CHANNEL: CHANNEL },
      encoding: 'utf8',
    });
    expect(run.status).toBe(0);
    expect(JSON.parse(run.stdout)).toEqual(payload);
    expect(run.stdout + run.stderr).not.toContain(TOKEN);
  });

  test('the release announces from publish, after the flip, without failing it or adding an approval', () => {
    const workflow = Bun.YAML.parse(readFileSync(new URL('../.github/workflows/release-desktop.yml', import.meta.url), 'utf8')) as any;
    const render = workflow.jobs.preflight.steps.find((step: any) => step.id === 'announcement');
    expect(render['continue-on-error']).toBe(true);
    expect(render.run).toContain('bun scripts/release.ts announce --release "$VERSION" --dry-run');
    expect(workflow.jobs.preflight.outputs.announcement).toBe('${{ steps.announcement.outputs.payload }}');

    const publish = workflow.jobs.publish.steps;
    const step = publish.at(-1);
    expect(step.uses).toBe('./.github/actions/announce-release');
    expect(step['continue-on-error']).toBe(true);
    expect(step.with).toEqual({
      payload: '${{ needs.preflight.outputs.announcement }}',
      channel: '${{ vars.DISCORD_RELEASE_CHANNEL }}',
      token: '${{ secrets.DISCORD_BOT_TOKEN }}',
    });
    expect(publish.findIndex((s: any) => s.name === 'Publish')).toBeLessThan(publish.length - 1);
    const environments = Object.values<any>(workflow.jobs).filter(job => job.environment).length;
    expect(environments).toBe(2);
    expect(JSON.stringify(workflow).match(/DISCORD_BOT_TOKEN/g)).toHaveLength(1);

    const action = Bun.YAML.parse(readFileSync(new URL('../.github/actions/announce-release/action.yml', import.meta.url), 'utf8')) as any;
    expect(action.runs.steps.map((s: any) => s.run).join('\n')).toContain('node "$GITHUB_ACTION_PATH/deliver.mjs"');
  });

  test('the manual announcement needs the protected environment and a published release', () => {
    const workflow = Bun.YAML.parse(readFileSync(new URL('../.github/workflows/announce-release.yml', import.meta.url), 'utf8')) as any;
    expect(Object.keys(workflow.on)).toEqual(['workflow_dispatch']);
    expect(workflow.permissions).toEqual({ contents: 'read' });
    const job = workflow.jobs.announce;
    expect(job.environment).toBe('desktop-release');
    const names = job.steps.map((step: any) => step.name ?? step.uses);
    expect(names.indexOf('The release is published')).toBeLessThan(names.indexOf('Announce in Discord'));
    const check = job.steps.find((step: any) => step.name === 'The release is published');
    const gh = 'echo "$GH_STATE"';
    const state = (GH_STATE: string, VERSION = '0.10.113') => runStep(check.run, { GH_STATE, VERSION, GITHUB_REPOSITORY: 'tennoworth/tennoworth' }, { gh }).status;
    expect(state('false false')).toBe(0);
    expect(state('true false')).toBe(1);
    expect(state('false true')).toBe(1);
    expect(state('false false', '0.10.113; rm -rf /')).toBe(1);
    expect(job.steps.at(-1).run).toBe('bun scripts/release.ts announce --release "$VERSION"');
  });
});
