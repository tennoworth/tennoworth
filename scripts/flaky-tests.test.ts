import { expect, test } from "bun:test";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import { flakyTests } from "./flaky-tests";

const report = {
  suites: [
    {
      title: "layout.spec.ts",
      file: "layout.spec.ts",
      specs: [
        { title: "fits narrow", file: "layout.spec.ts", line: 4, tests: [{ projectName: "chromium", status: "expected" }] },
      ],
      suites: [
        {
          title: "sell view",
          file: "layout.spec.ts",
          specs: [
            {
              title: "keeps the edit",
              file: "layout.spec.ts",
              line: 12,
              tests: [
                { projectName: "chromium", status: "flaky" },
                { projectName: "webkit", status: "unexpected" },
              ],
            },
            { title: "skips", file: "layout.spec.ts", line: 20, tests: [{ projectName: "webkit", status: "skipped" }] },
          ],
        },
      ],
    },
  ],
};

test("names only the tests that passed on retry, with their describe path and project", () => {
  expect(flakyTests(report)).toEqual(["layout.spec.ts:12 › sell view › keeps the edit [chromium]"]);
  expect(flakyTests({})).toEqual([]);
});

function run(args: string[], env: Record<string, string> = {}) {
  return Bun.spawnSync(["bun", join(import.meta.dir, "flaky-tests.ts"), ...args], {
    env: { ...process.env, GITHUB_STEP_SUMMARY: "", ...env },
  });
}

test("annotates each flaky test and lists it in the job summary", () => {
  const dir = mkdtempSync(join(tmpdir(), "flaky-tests-"));
  try {
    const path = join(dir, "report.json");
    const summary = join(dir, "summary.md");
    writeFileSync(path, JSON.stringify(report));
    writeFileSync(summary, "");
    const result = run([path], { GITHUB_STEP_SUMMARY: summary });
    expect(result.exitCode).toBe(0);
    expect(result.stdout.toString()).toContain("::warning title=Flaky browser test::layout.spec.ts:12");
    expect(readFileSync(summary, "utf8")).toContain("### Flaky browser tests (1)");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("a missing report passes quietly, a malformed one fails", () => {
  const dir = mkdtempSync(join(tmpdir(), "flaky-tests-"));
  try {
    expect(run([join(dir, "absent.json")]).exitCode).toBe(0);
    writeFileSync(join(dir, "bad.json"), "{");
    expect(run([join(dir, "bad.json")]).exitCode).not.toBe(0);
    expect(run([]).exitCode).toBe(2);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
